//! Browser extension <-> app.
//!
//! Chrome starts this same exe with `chrome-extension://<id>/` as an argument and talks to it over
//! stdio. That short-lived process relays one message to the running app through a named pipe that
//! only the current Windows user may open.
use capy_engine::link::{self, Kind};
use capy_engine::queue::{Add, Manager};
use capy_engine::{filename, http, site};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::Manager as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, LocalFree, SetHandleInformation};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
};
use windows_sys::Win32::Security::{GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

const HOST: &str = "app.capyload.host";
/// Fixed by `key` in extension/manifest.json.
const EXTENSION: &str = "chrome-extension://iegddpfcfjkfljhjefpaaaocgdmdakcb/";
/// Chrome's own limit for messages to the extension is 1 MB; nothing we exchange comes close.
const MAX: usize = 1 << 20;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn user_sid() -> Option<String> {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        // u64s: TOKEN_USER needs pointer alignment.
        let mut buf = [0u64; 32];
        let mut n = 0;
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr() as _, size_of_val(&buf) as u32, &mut n);
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s: *mut u16 = null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut s) == 0 {
            return None;
        }
        let len = (0..).take_while(|&i| *s.add(i) != 0).count();
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, len));
        LocalFree(s as _);
        Some(out)
    }
}

fn pipe_name(sid: &str) -> String {
    format!(r"\\.\pipe\capyload-{sid}")
}

// ---------------------------------------------------------------- app side

#[derive(Deserialize, Default)]
#[serde(default)]
struct Msg {
    cmd: String,
    url: String,
    urls: Vec<String>,
    headers: Vec<(String, String)>,
    name: Option<String>,
    /// What the browser saw, to make sure we are being served the same thing.
    size: Option<u64>,
    html: bool,
    kind: Option<Kind>,
    audio: Option<String>,
    /// Found while a page was playing it, so it may be only a piece.
    media: bool,
    /// The post this media belongs to: best quality when the post is public.
    page: Option<String>,
    format: String,
}

#[derive(Serialize)]
struct Reply {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    version: &'static str,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    choices: Option<site::Choices>,
    /// A newer version of the app and the extension.
    #[serde(skip_serializing_if = "Option::is_none")]
    update: Option<String>,
}

impl From<Result<(), String>> for Reply {
    fn from(r: Result<(), String>) -> Self {
        Reply { ok: r.is_ok(), error: r.err(), version: env!("CARGO_PKG_VERSION"), choices: None, update: None }
    }
}

/// Only what is needed to repeat the browser's request.
fn clean(h: Vec<(String, String)>) -> Vec<(String, String)> {
    const KEEP: [&str; 6] = ["cookie", "referer", "user-agent", "authorization", "origin", "accept-language"];
    h.into_iter().filter(|(k, _)| KEEP.contains(&k.to_ascii_lowercase().as_str())).collect()
}

async fn handle(app: &tauri::AppHandle, raw: &[u8]) -> Reply {
    let Ok(m) = serde_json::from_slice::<Msg>(raw) else { return Err("bad message".to_string()).into() };
    let mgr = app.state::<Arc<Manager>>().inner().clone();
    match m.cmd.as_str() {
        "ping" => Ok(()),
        "update" => crate::update::run(app).await.map_err(|e| e.to_string()),
        "show" => {
            crate::show(app);
            Ok(())
        }
        "batch" => {
            let ids: Vec<i64> = m.urls.into_iter().take(10_000).filter_map(|url| mgr.add(Add { url, ..Add::default() }).ok()).collect();
            let r = if ids.is_empty() { Err("no usable links".into()) } else { Ok(()) };
            crate::announce(app, ids);
            r
        }
        "add" | "pair" => add(&mgr, m).await.map(|id| crate::announce(app, vec![id])),
        "formats" => match formats(&mgr, &m.url, clean(m.headers)).await {
            Ok(c) => return Reply { choices: Some(c), ..Ok(()).into() },
            Err(e) => Err(e),
        },
        _ => Err("unknown command".into()),
    }
    .into()
}

/// `headers`: the browser's sign-in, for sites that keep sizes for accounts.
async fn formats(mgr: &Arc<Manager>, page: &str, headers: Vec<(String, String)>) -> Result<site::Choices, String> {
    let l = link::parse(page).map_err(|e| e.to_string())?;
    if !l.url.starts_with("http") {
        return Err("not a web page".into());
    }
    let mut req = http::Request::new(&l.url, "");
    req.proxy = Some(mgr.settings().proxy).filter(|p| !p.is_empty());
    req.headers = headers;
    let mgr = mgr.clone();
    // Its own task: giving up waiting must not cut off a yt-dlp update half way.
    let look = tokio::spawn(async move { site::choices(&mgr.tools, &req).await });
    match tokio::time::timeout(Duration::from_secs(25), look).await {
        Ok(Ok(r)) => r.map_err(|e| e.to_string()),
        _ => Err("timeout".into()),
    }
}

/// The browser gives up its own download only after this succeeds, so prove the link works first:
/// one-time links and pages behind extra checks stay with the browser.
async fn add(mgr: &Arc<Manager>, m: Msg) -> Result<i64, String> {
    if let Some(page) = m.page.clone().filter(|p| link::parse(p).is_ok_and(|l| l.kind == Kind::Site)) {
        // Private posts fail here, and what the browser itself was playing is used instead.
        if formats(mgr, &page, Vec::new()).await.is_ok() {
            let add = Add { url: page, kind: Some(Kind::Site), ..Add::default() };
            return mgr.add(add).map_err(|e| e.to_string());
        }
    }
    if m.kind.is_some_and(|k| k != Kind::Http) {
        let add = Add { url: m.url, kind: m.kind, headers: clean(m.headers), name: m.name, format: m.format, ..Add::default() };
        return mgr.add(add).map_err(|e| e.to_string());
    }
    let mut req = http::Request::new(&m.url, "");
    req.headers = clean(m.headers);
    req.proxy = Some(mgr.settings().proxy).filter(|p| !p.is_empty());
    let c = http::clients(&req).map_err(|e| e.to_string())?;
    let p = tokio::time::timeout(Duration::from_secs(8), http::probe(&c[0], &m.url)).await;
    let p = p.map_err(|_| "timeout")?.map_err(|e| e.to_string())?;
    if let (Some(seen), Some(now)) = (m.size, p.remote.total)
        && seen != now
    {
        return Err(format!("size differs: browser {seen}, app {now}"));
    }
    if !m.html && p.mime.as_deref().is_some_and(|t| t.starts_with("text/html")) {
        return Err("server sent a web page instead of the file".into());
    }
    if m.media {
        for url in std::iter::once(&m.url).chain(&m.audio) {
            if http::is_fragment(&c[0], url).await.map_err(|e| e.to_string())? {
                return Err("this is only a piece of a video".into());
            }
        }
    }
    let name = m.name.map(|n| filename::sanitize(&n));
    mgr.add(Add { url: m.url, audio: m.audio, headers: req.headers, name, ..Add::default() }).map_err(|e| e.to_string())
}

pub async fn serve(app: tauri::AppHandle) {
    let Some(sid) = user_sid() else { return };
    let name = pipe_name(&sid);
    // This user and SYSTEM; nobody else, not even for reading.
    let sddl = wide(&format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)"));
    // Lives as long as the process; kept as an integer so the future stays Send.
    let sd = unsafe {
        let mut sd = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut sd, null_mut()) == 0 {
            return;
        }
        sd as usize
    };
    let make = |first: bool| -> io::Result<NamedPipeServer> {
        let mut sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd as _,
            bInheritHandle: 0,
        };
        unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(&name, &mut sa as *mut _ as _)
        }
    };
    let mut next = match make(true) {
        Ok(p) => p,
        Err(e) => return eprintln!("browser bridge unavailable: {e}"),
    };
    loop {
        if next.connect().await.is_err() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let mut pipe = match make(false) {
            Ok(p) => std::mem::replace(&mut next, p),
            Err(_) => {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        let app = app.clone();
        tokio::spawn(async move {
            let work = async {
                let n = pipe.read_u32_le().await? as usize;
                if n > MAX {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let mut buf = vec![0; n];
                pipe.read_exact(&mut buf).await?;
                let mut reply = handle(&app, &buf).await;
                reply.update = crate::update::known(&app);
                let out = serde_json::to_vec(&reply)?;
                pipe.write_u32_le(out.len() as u32).await?;
                pipe.write_all(&out).await?;
                // Wait for the client to hang up, otherwise it may lose the reply.
                let _ = pipe.read_u8().await;
                io::Result::Ok(())
            };
            let _ = tokio::time::timeout(Duration::from_secs(40), work).await;
        });
    }
}

// ---------------------------------------------------------------- host side

pub fn is_host(args: &[String]) -> bool {
    args.iter().any(|a| a.starts_with("chrome-extension://"))
}

pub fn run_host(args: &[String]) {
    let out = if args.iter().any(|a| a == EXTENSION) { relay() } else { Err(io::Error::other("unknown extension")) };
    let out = out.unwrap_or_else(|e| serde_json::to_vec(&json!({"ok": false, "error": e.to_string()})).unwrap());
    let mut so = io::stdout().lock();
    let _ = so.write_all(&(out.len() as u32).to_le_bytes()).and_then(|_| so.write_all(&out)).and_then(|_| so.flush());
}

fn read_frame(r: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut n = [0; 4];
    r.read_exact(&mut n)?;
    let n = u32::from_le_bytes(n) as usize;
    if n > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut b = vec![0; n];
    r.read_exact(&mut b)?;
    Ok(b)
}

fn relay() -> io::Result<Vec<u8>> {
    let msg = read_frame(&mut io::stdin().lock())?;
    serde_json::from_slice::<Value>(&msg)?;
    let name = pipe_name(&user_sid().ok_or_else(|| io::Error::other("no user SID"))?);
    let exe = std::env::current_exe()?;
    let started = Instant::now();
    let mut launched = false;
    let mut pipe = loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(&name) {
            Ok(p) => break p,
            Err(e) if started.elapsed() > Duration::from_secs(8) => return Err(e),
            Err(e) => {
                if e.kind() == io::ErrorKind::NotFound && !launched {
                    launched = true;
                    launch(&exe)?;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    };
    // The message carries cookies: make sure the other end is really our app.
    if !served_by(&pipe, &exe) {
        return Err(io::Error::other("pipe belongs to another program"));
    }
    pipe.write_all(&(msg.len() as u32).to_le_bytes())?;
    pipe.write_all(&msg)?;
    read_frame(&mut pipe)
}

fn launch(exe: &Path) -> io::Result<()> {
    const DETACHED: u32 = 0x8;
    const BREAKAWAY: u32 = 0x0100_0000;
    // The browser may kill everything in its job when this host exits.
    // The app outlives this host and must not keep the browser's pipes open. Null stdio alone is not
    // enough: child processes inherit every handle that is marked inheritable.
    for h in [io::stdin().as_raw_handle(), io::stdout().as_raw_handle(), io::stderr().as_raw_handle()] {
        unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0) };
    }
    let start = |flags| {
        let (i, o, e) = (Stdio::null(), Stdio::null(), Stdio::null());
        Command::new(exe).arg("--tray").stdin(i).stdout(o).stderr(e).creation_flags(flags).spawn()
    };
    start(DETACHED | BREAKAWAY).or_else(|_| start(DETACHED)).map(drop)
}

fn served_by(pipe: &std::fs::File, exe: &Path) -> bool {
    unsafe {
        let mut pid = 0;
        if GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) == 0 {
            return false;
        }
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return false;
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(p);
        if ok == 0 {
            return false;
        }
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        let canon = |p: &Path| std::fs::canonicalize(p).ok();
        canon(Path::new(&path)).is_some_and(|p| Some(p) == canon(exe))
    }
}

/// Per-user registration with every Chromium browser; no admin rights involved.
pub fn register(dir: &Path) -> io::Result<()> {
    let manifest = dir.join(format!("{HOST}.json"));
    let body = json!({
        "name": HOST,
        "description": "CapyLoad",
        "path": std::env::current_exe()?,
        "type": "stdio",
        "allowed_origins": [EXTENSION],
    });
    std::fs::write(&manifest, serde_json::to_vec_pretty(&body)?)?;
    let value = wide(&manifest.to_string_lossy());
    for vendor in [r"Google\Chrome", r"Microsoft\Edge", "Chromium", r"BraveSoftware\Brave-Browser", r"CocCoc\Browser"] {
        let key = wide(&format!(r"Software\{vendor}\NativeMessagingHosts\{HOST}"));
        let bytes = (value.len() * 2) as u32;
        let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), null(), REG_SZ, value.as_ptr() as _, bytes) };
        if r != 0 {
            return Err(io::Error::from_raw_os_error(r as i32));
        }
    }
    Ok(())
}
