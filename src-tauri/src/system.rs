//! Windows integration around the engine: start with Windows, clipboard, power.
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Power::SetSuspendState;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};
use windows_sys::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetMessageW, HWND_MESSAGE, MSG, RegisterClassW, WM_CLIPBOARDUPDATE,
    WNDCLASSW,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// HKCU Run entry; no admin rights, visible in Task Manager's startup list.
pub fn set_autostart(on: bool) -> io::Result<()> {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = wide("CapyLoad");
    let r = if on {
        let v = wide(&format!("\"{}\" --tray", std::env::current_exe()?.display()));
        let n = (v.len() * 2) as u32;
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, v.as_ptr() as _, n) }
    } else {
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
            2 => 0, // was not there
            r => r,
        }
    };
    if r == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(r as i32)) }
}

fn system32(exe: &str) -> Option<std::path::PathBuf> {
    Some(std::path::Path::new(&std::env::var_os("SystemRoot")?).join("System32").join(exe))
}

/// Windows can be told to keep TCP receive windows small, which caps every single connection.
/// Returns the level when it is anything but normal.
pub fn autotuning_problem() -> Option<String> {
    use std::os::windows::process::CommandExt;
    let exe = system32(r"WindowsPowerShell\v1.0\powershell.exe")?;
    let out = std::process::Command::new(exe)
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg("(Get-NetTCPSetting -SettingName Internet -ErrorAction Stop).AutoTuningLevelLocal")
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    let level = String::from_utf8_lossy(&out.stdout).trim().to_string();
    ["Disabled", "HighlyRestricted", "Restricted"].contains(&level.as_str()).then_some(level)
}

/// Put it back to the Windows default. Windows itself asks for administrator rights first.
pub fn fix_autotuning() -> io::Result<()> {
    let exe = system32("netsh.exe").ok_or_else(|| io::Error::other("no SystemRoot"))?;
    let (verb, file) = (wide("runas"), wide(&exe.to_string_lossy()));
    let args = wide("interface tcp set global autotuninglevel=normal");
    let r = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), args.as_ptr(), null(), 0) };
    if r as usize > 32 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// How much a new window would disturb right now.
#[derive(Clone, Copy, PartialEq)]
pub enum Screen {
    Free,
    /// Something covers the whole screen, a video for example.
    Full,
    /// A game or a presentation: show nothing at all.
    Private,
}

pub fn screen() -> Screen {
    let mut s = 0;
    match unsafe { SHQueryUserNotificationState(&mut s) } {
        0 if s == QUNS_BUSY => Screen::Full,
        0 if s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE => Screen::Private,
        _ => Screen::Free,
    }
}

/// Asked of Windows: with the page inside it focused, a window counts as unfocused to Tauri.
pub fn in_front(w: HWND) -> bool {
    unsafe { GetForegroundWindow() == w }
}

pub fn power(action: &str) {
    match action {
        // A minute to change one's mind: `shutdown /a`.
        "shutdown" => {
            if let Some(root) = std::env::var_os("SystemRoot") {
                let exe = std::path::Path::new(&root).join(r"System32\shutdown.exe");
                let _ = std::process::Command::new(exe).args(["/s", "/t", "60", "/c", "CapyLoad: downloads finished"]).spawn();
            }
        }
        "sleep" => unsafe {
            SetSuspendState(false, false, false);
        },
        _ => {}
    }
}

static mut ON_CLIP: Option<Box<dyn Fn(String)>> = None;

/// Event-driven: costs nothing while the clipboard does not change.
pub fn watch_clipboard(f: impl Fn(String) + Send + 'static) {
    std::thread::spawn(move || unsafe {
        // Only this thread ever touches it: the window procedure runs inside the loop below.
        ON_CLIP = Some(Box::new(f));
        let class = wide("CapyLoadClipboard");
        let wc = WNDCLASSW { lpfnWndProc: Some(on_message), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let w = CreateWindowExW(0, class.as_ptr(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), null_mut(), null());
        if w.is_null() || AddClipboardFormatListener(w) == 0 {
            return;
        }
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    });
}

unsafe extern "system" fn on_message(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_CLIPBOARDUPDATE {
            return DefWindowProcW(w, msg, wp, lp);
        }
        if let Some(t) = read_text(w) {
            #[allow(static_mut_refs)]
            if let Some(f) = &ON_CLIP {
                f(t);
            }
        }
        0
    }
}

unsafe fn read_text(w: HWND) -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT as u32) == 0 || OpenClipboard(w) == 0 {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT as u32) as HGLOBAL;
        let p = if h.is_null() { null_mut() } else { GlobalLock(h) as *const u16 as *mut u16 };
        let out = (!p.is_null()).then(|| {
            let max = GlobalSize(h) / 2;
            let s = std::slice::from_raw_parts(p, max);
            let n = s.iter().position(|&c| c == 0).unwrap_or(max);
            // Nobody copies a 64K-character link.
            String::from_utf16_lossy(&s[..n.min(65536)])
        });
        if !p.is_null() {
            GlobalUnlock(h);
        }
        CloseClipboard();
        out
    }
}
