//! Video pages and DASH through yt-dlp: it finds the addresses, our engine fetches plain files,
//! and only formats we cannot fetch ourselves are left to yt-dlp.
use crate::http::{self, Request};
use crate::tools::{Tools, command};
use crate::{CancellationToken, Error, Stats, facebook, filename, platform};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::OnceCell;
use tokio::time::sleep;

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct Format {
    url: Option<String>,
    protocol: Option<String>,
    format_id: Option<String>,
    #[serde(rename = "ext")]
    kind: Option<String>,
    http_headers: BTreeMap<String, String>,
    cookies: Option<String>,
}

impl Format {
    fn headers(&self) -> Vec<(String, String)> {
        let mut h: Vec<_> = self.http_headers.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        if let Some(c) = cookies_for(self.cookies.as_deref().unwrap_or(""), self.url.as_deref().unwrap_or("")) {
            h.push(("Cookie".into(), c));
        }
        h
    }
}

/// yt-dlp lists cookies as `name=value; Domain=.x; Path=/; ...; name=value; ...`. Only those meant for this host.
fn cookies_for(list: &str, url: &str) -> Option<String> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_string();
    let mut all: Vec<(String, String)> = Vec::new();
    for part in list.split("; ") {
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        match k.to_ascii_lowercase().as_str() {
            "domain" => all.last_mut()?.1 = v.trim_start_matches('.').into(),
            "path" | "expires" | "max-age" | "secure" | "httponly" | "samesite" | "version" | "" => {}
            // Quoted values are yt-dlp's way of writing them down.
            _ => all.push((format!("{k}={}", v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v)), String::new())),
        }
    }
    let ours = |d: &str| !d.is_empty() && (host == d || host.ends_with(&format!(".{d}")));
    let c: Vec<_> = all.into_iter().filter(|(_, d)| ours(d)).map(|(c, _)| c).collect();
    (!c.is_empty()).then(|| c.join("; "))
}

/// One entry of a playlist page.
#[derive(serde::Serialize)]
pub struct Entry {
    pub url: String,
    pub title: String,
}

fn selector(format: &str) -> String {
    match format {
        "audio" | "mp3" => "ba/b".into(),
        id if id.strip_prefix("id:").is_some_and(is_id) => format!("b*[format_id={}]/b", &id[3..]),
        h if h.parse::<u32>().is_ok() => format!("bv*[height<={h}]+ba/b[height<={h}]/b"),
        _ => "bv*+ba/b".into(),
    }
}

/// yt-dlp, and the cookie file it reads, deleted when this goes.
struct Ytdlp(Command, Option<PathBuf>);

impl Deref for Ytdlp {
    type Target = Command;
    fn deref(&self) -> &Command {
        &self.0
    }
}

impl DerefMut for Ytdlp {
    fn deref_mut(&mut self) -> &mut Command {
        &mut self.0
    }
}

impl Drop for Ytdlp {
    fn drop(&mut self) {
        if let Some(p) = &self.1 {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// The browser's cookies as a file yt-dlp reads, for every host of the site: a Cookie header would reach only the page's,
/// and Bilibili hands out the better qualities from api.bilibili.com.
fn jar(cookie: &str) -> Result<PathBuf, Error> {
    static N: AtomicU32 = AtomicU32::new(0);
    let path = std::env::temp_dir().join(format!("capyload-{}-{}.txt", std::process::id(), N.fetch_add(1, Relaxed)));
    std::fs::write(&path, netscape(cookie, ".bilibili.com"))?;
    Ok(path)
}

fn netscape(cookie: &str, domain: &str) -> String {
    let mut s = String::from("# Netscape HTTP Cookie File\n");
    for (k, v) in cookie.split(';').filter_map(|p| p.trim().split_once('=')) {
        // One cookie a line, its fields split by tabs.
        if !k.is_empty() && ![k, v].iter().any(|x| x.contains(['\t', '\r', '\n'])) {
            s += &format!("{domain}\tTRUE\t/\tFALSE\t0\t{k}\t{v}\n");
        }
    }
    s
}

fn ytdlp(tools: &Tools, req: &Request) -> Result<Ytdlp, Error> {
    let bili = is_bilibili(&req.urls[0]);
    let mut c = command(&tools.ytdlp()?);
    // No config files: a user's global yt-dlp options must not change what we run.
    c.args(["--ignore-config", "--no-warnings", "--no-progress", "--no-colors", "--socket-timeout", "20"]);
    // Not the console's code page: titles in any script, in messages and in the path it prints.
    c.args(["--encoding", "utf-8"]);
    // Only ours: yt-dlp would otherwise pick up whatever is installed.
    c.args(["--no-js-runtimes", "--js-runtimes", &tools.js()?]);
    c.arg("--ffmpeg-location").arg(tools.ffmpeg()?);
    // Same picture size: take what every Windows player understands. Bilibili's frame rates differ by a hair
    // between codecs (14.925 against 15.009), so there the codec counts first.
    // ponytail: an HEVC-only 60fps size there loses to H.264 at 30; compare rounded rates if that matters.
    c.args(["-S", if bili { "res,vcodec:h264,fps,acodec:aac" } else { "res,fps,vcodec:h264,acodec:aac" }]);
    if let Some(p) = &req.proxy {
        c.args(["--proxy", p]);
    }
    for (k, v) in &req.headers {
        // Bilibili refuses its API to any page but its own, and yt-dlp names that one by itself.
        if k.eq_ignore_ascii_case("referer") && !bili {
            c.args(["--referer", v]);
        }
    }
    if bili {
        c.args(["--http-chunk-size", "10M"]);
    }
    // ponytail: only Bilibili gets the browser's sign-in; give other sites theirs when one keeps sizes for accounts.
    let cookie = req.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("cookie")).filter(|_| bili);
    let jar = cookie.map(|(_, v)| jar(v)).transpose()?;
    if let Some(j) = &jar {
        c.arg("--cookies").arg(j);
    }
    Ok(Ytdlp(c, jar))
}

/// yt-dlp's last ERROR line is written for humans.
fn failure(stderr: &[u8]) -> Error {
    let s = String::from_utf8_lossy(stderr);
    let line = s.lines().rev().find(|l| l.starts_with("ERROR")).or_else(|| s.lines().last()).unwrap_or("failed");
    Error::Other(line.trim_start_matches("ERROR: ").chars().take(300).collect())
}

async fn run(mut c: Ytdlp, url: &str, cancel: &CancellationToken) -> Result<Output, Error> {
    // "--": a link can never be read as an option.
    let run = c.arg("--").arg(url).stdout(Stdio::piped()).stderr(Stdio::piped()).output();
    let out = tokio::select! {
        _ = cancel.cancelled() => return Err(Error::Paused),
        r = tokio::time::timeout(Duration::from_secs(120), run) => r.map_err(|_| Error::Stalled)??,
    };
    if !out.status.success() {
        return Err(failure(&out.stderr));
    }
    Ok(out)
}

/// Run yt-dlp; when it fails, the site has probably changed: refresh yt-dlp and try once more.
async fn extract(tools: &Tools, req: &Request, args: &[&str], cancel: &CancellationToken) -> Result<Output, Error> {
    let once = async || {
        let mut c = ytdlp(tools, req)?;
        c.args(args);
        run(c, &req.urls[0], cancel).await
    };
    match once().await {
        Err(e @ Error::Other(_)) if !e.to_string().contains("DRM") => match tools.refresh_ytdlp().await {
            Ok(true) => once().await,
            _ => Err(e),
        },
        r => r,
    }
}

fn on(url: &str, sites: &[&str]) -> bool {
    let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    sites.iter().any(|s| host == *s || host.ends_with(&format!(".{s}")))
}

fn is_youtube(url: &str) -> bool {
    on(url, &["youtube.com", "youtu.be"])
}

fn is_bilibili(url: &str) -> bool {
    on(url, &["bilibili.com", "b23.tv"])
}

/// What yt-dlp says Bilibili kept back: `Format(s) 4K 超高清, 1080P 60帧 are missing; you have to become a premium member ...`.
fn need(stderr: &str) -> Option<Need> {
    let line = stderr.lines().find(|l| l.contains(" are missing; you have to "))?;
    let (names, why) = line.split_once("Format(s) ")?.1.split_once(" are missing; you have to ")?;
    let why = why.split(" to download").next().unwrap_or(why);
    Some(Need { names: names.trim().chars().take(200).collect(), premium: !why.contains("login") })
}

/// bilibili.tv drops connections that are not a browser's, before any page or API answer.
fn shut_out(url: &str, e: Error) -> Error {
    match e {
        Error::Other(m) if on(url, &["bilibili.tv"]) && ["forcibly closed", "Connection aborted", "Precondition Failed"].iter().any(|s| m.contains(s)) => {
            Error::Other("bilibili.tv lets only a browser in: open the video there and download it with the CapyLoad bar on it".into())
        }
        e => e,
    }
}

/// Everything about one video. `careful` skips the short cuts, for when what they gave did not work.
async fn read(tools: &Tools, req: &Request, careful: bool, cancel: &CancellationToken) -> Result<Vec<u8>, Error> {
    let url = &req.urls[0];
    if !careful && facebook::is_ours(url) {
        let page = tokio::select! {
            _ = cancel.cancelled() => return Err(Error::Paused),
            r = facebook::read(req) => r,
        };
        if let Ok(v) = page {
            return serde_json::to_vec(&v).map_err(|e| Error::Other(e.to_string()));
        }
    }
    if !careful && is_youtube(url) {
        // This client's addresses need no JavaScript, which is most of the waiting.
        let mut c = ytdlp(tools, req)?;
        c.args(["--extractor-args", "youtube:player_client=visionos", "-J", "--no-playlist"]);
        match run(c, url, cancel).await {
            Ok(out) if serde_json::from_slice::<Value>(&out.stdout).is_ok_and(|v| usable(&v).iter().any(|f| f["height"].is_u64())) => return Ok(out.stdout),
            Err(Error::Paused) => return Err(Error::Paused),
            _ => {}
        }
    }
    if !is_bilibili(url) {
        return Ok(extract(tools, req, &["-J", "--no-playlist"], cancel).await.map_err(|e| shut_out(url, e))?.stdout);
    }
    // Only a talkative run says which qualities need an account.
    let out = extract(tools, req, &["-J", "--no-playlist", "-v"], cancel).await?;
    let mut v = parse_info(&out.stdout)?;
    v["capy_need"] = serde_json::to_value(need(&String::from_utf8_lossy(&out.stderr))).unwrap_or_default();
    serde_json::to_vec(&v).map_err(|e| Error::Other(e.to_string()))
}

/// Formats worth offering, worst first. A copy with the site's mark burnt in is not.
fn usable(v: &Value) -> Vec<&Value> {
    let all = || v["formats"].as_array().into_iter().flatten().filter(|f| f["vcodec"] != "none" || f["acodec"] != "none");
    let clean: Vec<_> = all().filter(|f| !f["format_note"].as_str().is_some_and(|n| n.contains("watermark"))).collect();
    if clean.is_empty() { all().collect() } else { clean }
}

fn has(f: &Value, codec: &str) -> bool {
    f[codec] != "none"
}

/// TikTok's separate sound is the song's, not the video's.
fn own_sound(v: &Value) -> bool {
    v["extractor_key"] == "TikTok"
}

fn label(f: &Value) -> u64 {
    let n = |k: &str| f[k].as_u64();
    n("height").map_or(0, |h| n("width").map_or(h, |w| w.min(h)))
}

/// What yt-dlp would choose for `selector(format)`, without starting it again.
fn pick(v: &Value, format: &str) -> Option<Vec<Format>> {
    let all = usable(v);
    // Worst first, so the best is the last.
    let last = |ok: &dyn Fn(&Value) -> bool| all.iter().rev().copied().find(|f| ok(f));
    let both = |f: &Value| has(f, "vcodec") && has(f, "acodec");
    let sound = last(&|f| !has(f, "vcodec") && has(f, "acodec"));
    let chosen: Vec<&Value> = if let Some(id) = format.strip_prefix("id:") {
        vec![last(&|f| f["format_id"] == id)?]
    } else if matches!(format, "audio" | "mp3") {
        vec![sound.filter(|_| !own_sound(v)).or_else(|| last(&both))?]
    } else {
        let limit = format.parse::<u64>().ok();
        let fits = |f: &Value| has(f, "vcodec") && limit.is_none_or(|l| f["height"].as_u64().is_some_and(|h| h <= l));
        let best = last(&fits).or_else(|| last(&both))?;
        // The same picture as a plain file is the faster download.
        let plain = |f: &Value| matches!(f["protocol"].as_str(), Some("http" | "https"));
        let same = |f: &Value| fits(f) && plain(f) && label(f) == label(best) && f["fps"] == best["fps"];
        let best = last(&same).unwrap_or(best);
        if has(best, "acodec") { vec![best] } else { std::iter::once(best).chain(sound).collect() }
    };
    chosen.into_iter().map(|f| Format::deserialize(f).ok()).collect()
}

/// Titles and links behind a page; a single video yields one entry.
pub async fn list(tools: &Tools, req: &Request) -> Result<Vec<Entry>, Error> {
    let mut req = req.clone();
    req.urls[0] = whole(&req.urls[0]);
    let out = extract(tools, &req, &["-J", "--flat-playlist"], &CancellationToken::new()).await?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| Error::Other(e.to_string()))?;
    Ok(entries(&v))
}

/// A Bilibili video in parts: the link to one part (`?p=2`) lists only that part.
fn whole(url: &str) -> String {
    let Ok(mut u) = url::Url::parse(url) else { return url.into() };
    if !is_bilibili(url) || !u.query_pairs().any(|(k, _)| k == "p") {
        return url.into();
    }
    let keep: Vec<(String, String)> = u.query_pairs().filter(|(k, _)| k != "p").map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    u.set_query(None);
    if !keep.is_empty() {
        u.query_pairs_mut().extend_pairs(keep);
    }
    u.into()
}

fn entries(v: &Value) -> Vec<Entry> {
    // Parts listed without their names (Bilibili's) are called after the whole.
    let whole = v["title"].as_str().filter(|t| !t.is_empty());
    let entry = |(i, v): (usize, &Value)| {
        let url = v["webpage_url"].as_str().or(v["url"].as_str())?;
        let title = v["title"].as_str().map(String::from).or_else(|| whole.map(|w| format!("{w} · {}", i + 1))).unwrap_or(url.into());
        (url.starts_with("http://") || url.starts_with("https://")).then(|| Entry { url: url.into(), title })
    };
    match v["entries"].as_array() {
        Some(a) => a.iter().enumerate().filter_map(entry).collect(),
        None => entry((0, v)).into_iter().collect(),
    }
}

/// What a page's video can be downloaded as. `format` is what to pass back.
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Choices {
    pub title: String,
    pub formats: Vec<Choice>,
    pub audio: Vec<Sound>,
    pub subs: Vec<Sub>,
    /// Sizes the site keeps for accounts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub need: Option<Need>,
}

/// `names` as the site writes them; `premium`: a paid account, not only a signed-in one.
#[derive(serde::Serialize, Deserialize, Debug, PartialEq)]
pub struct Need {
    pub names: String,
    pub premium: bool,
}

/// `label` is the size as people say it: a tall video's short side.
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Choice {
    pub format: String,
    /// Sites that only say "HD" or "SD".
    pub name: Option<String>,
    pub label: u64,
    pub fps: u64,
    pub ext: String,
    pub size: u64,
    /// The size is worked out from the bit rate, not told by the site.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub approx: bool,
}

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Sound {
    pub format: &'static str,
    pub ext: String,
    pub kbps: u64,
    pub size: u64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub approx: bool,
}

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Sub {
    pub format: String,
    pub name: String,
    pub auto: bool,
}

pub async fn choices(tools: &Tools, req: &Request) -> Result<Choices, Error> {
    let cell = recent(req);
    // Asked twice (pointing at the button, then pressing it): the second waits for the first.
    let out = cell.get_or_try_init(async || read(tools, req, false, &CancellationToken::new()).await).await?;
    let v: Value = serde_json::from_slice(out).map_err(|e| Error::Other(e.to_string()))?;
    offered(&v).ok_or_else(|| Error::Other("no video on this page".into()))
}

type Page = (String, Instant, Arc<OnceCell<Vec<u8>>>);
/// Pages read a moment ago. Addresses inside live for hours, so a few minutes is safe.
static RECENT: Mutex<Vec<Page>> = Mutex::new(Vec::new());

/// Signed in or not, a page offers other sizes.
fn key(req: &Request) -> String {
    let cookie = req.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("cookie")).map_or("", |h| h.1.as_str());
    format!("{} {cookie} {}", req.proxy.as_deref().unwrap_or(""), req.urls[0])
}

fn recent(req: &Request) -> Arc<OnceCell<Vec<u8>>> {
    let (mut all, key) = (RECENT.lock().unwrap(), key(req));
    all.retain(|p| p.1.elapsed() < Duration::from_secs(600));
    if let Some(p) = all.iter().find(|p| p.0 == key) {
        return p.2.clone();
    }
    // Up to a megabyte each.
    if all.len() >= 8 {
        all.remove(0);
    }
    all.push((key, Instant::now(), Arc::default()));
    all[all.len() - 1].2.clone()
}

/// The page as already read, or being read now. Kept after the download, so the list offered next time is the
/// same one; a download that failed forgets it, and its retry reads the page afresh.
async fn known(tools: &Tools, req: &Request, cancel: &CancellationToken) -> Result<Vec<u8>, Error> {
    let cell = recent(req);
    tokio::select! {
        _ = cancel.cancelled() => Err(Error::Paused),
        j = cell.get_or_try_init(async || read(tools, req, false, cancel).await) => j.cloned(),
    }
}

fn offered(v: &Value) -> Option<Choices> {
    let all = usable(v);
    if all.is_empty() {
        return None;
    }
    let seconds = v["duration"].as_f64().unwrap_or(0.0);
    let size = |f: &Value| {
        let guess = || f["tbr"].as_f64().map(|kbps| kbps * 125.0 * seconds);
        f["filesize"].as_f64().or(f["filesize_approx"].as_f64()).or_else(guess).unwrap_or(0.0) as u64
    };
    let ext = |f: &Value| f["ext"].as_str().unwrap_or("mp4").to_string();
    let exact = |f: &Value| f["filesize"].is_number();
    // Sorted by yt-dlp, worst first, with the same rules as the download.
    let sound = all.iter().copied().rev().find(|f| f["vcodec"] == "none" && f["acodec"].as_str().is_some_and(|a| a != "none"));
    let mut by: BTreeMap<u64, (u64, &Value)> = BTreeMap::new();
    for f in all.iter().copied().filter(|f| f["vcodec"] != "none") {
        if let Some(h) = f["height"].as_u64() {
            let label = label(f);
            let limit = by.get(&label).map_or(h, |b| b.0.max(h));
            by.insert(label, (limit, f));
        }
    }
    let mut formats: Vec<Choice> = by.into_iter().rev().map(|(label, (limit, f))| {
        let join = sound.filter(|_| f["acodec"] == "none");
        let total = size(f) + join.map_or(0, &size);
        Choice {
            format: limit.to_string(),
            name: None,
            label,
            fps: f["fps"].as_f64().unwrap_or(0.0).round() as u64,
            ext: join.map_or(ext(f), |s| container(&[&ext(f), &ext(s)])),
            // Half a size would mislead.
            size: if size(f) == 0 { 0 } else { total },
            approx: size(f) > 0 && !(exact(f) && join.is_none_or(exact)),
        }
    }).collect();
    if formats.is_empty() {
        let named = |f: &Value| f["vcodec"] != "none" && f["acodec"] != "none" && f["format_id"].as_str().is_some_and(is_id);
        formats.extend(all.iter().rev().filter(|f| named(f)).take(6).map(|f| {
            let id = f["format_id"].as_str().unwrap_or_default();
            Choice { format: format!("id:{id}"), name: Some(id.to_uppercase()), label: 0, fps: 0, ext: ext(f), size: size(f), approx: size(f) > 0 && !exact(f) }
        }));
    }
    let mut audio = Vec::new();
    if let Some(s) = sound.filter(|_| !own_sound(v)) {
        let kbps = s["abr"].as_f64().or(s["tbr"].as_f64()).unwrap_or(0.0).round() as u64;
        audio.push(Sound { format: "audio", ext: ext(s), kbps, size: size(s), approx: size(s) > 0 && !exact(s) });
    }
    if sound.is_some() || all.iter().any(|f| f["acodec"] != "none") {
        audio.push(Sound { format: "mp3", ext: "mp3".into(), kbps: 0, size: 0, approx: false });
    }
    let list = |k: &str| v[k].as_object().cloned().unwrap_or_default();
    let (made, auto) = (list("subtitles"), list("automatic_captions"));
    let one = |(lang, tracks): (&String, &Value), auto: bool| {
        let name = tracks[0]["name"].as_str().unwrap_or(lang).to_string();
        is_lang(lang).then(|| Sub { format: format!("sub:{lang}"), name, auto })
    };
    let mut subs: Vec<Sub> = made.iter().filter(|(l, _)| *l != "live_chat").filter_map(|e| one(e, false)).take(30).collect();
    subs.extend(auto.iter().filter(|(l, _)| ["vi", "en"].contains(&l.as_str()) && !made.contains_key(*l)).filter_map(|e| one(e, true)));
    let need = Need::deserialize(&v["capy_need"]).ok();
    Some(Choices { title: v["title"].as_str().unwrap_or("").into(), formats, audio, subs, need })
}

/// Goes into a yt-dlp format expression.
fn is_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Goes into a yt-dlp option that reads regular expressions.
fn is_lang(l: &str) -> bool {
    (1..=24).contains(&l.len()) && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn container(exts: &[&str]) -> String {
    match exts {
        [one] => (*one).into(),
        ["mp4", "m4a"] => "mp4".into(),
        ["webm", "webm"] => "webm".into(),
        _ => "mkv".into(),
    }
}

pub async fn download(
    req: &Request,
    format: &str,
    subs: bool,
    tools: &Tools,
    st: &Arc<Stats>,
    cancel: &CancellationToken,
) -> Result<PathBuf, Error> {
    let r = download_once(req, format, subs, tools, st, cancel).await;
    if r.as_ref().is_err_and(|e| !matches!(e, Error::Paused)) {
        RECENT.lock().unwrap().retain(|p| p.0 != key(req));
    }
    r
}

async fn download_once(
    req: &Request,
    format: &str,
    subs: bool,
    tools: &Tools,
    st: &Arc<Stats>,
    cancel: &CancellationToken,
) -> Result<PathBuf, Error> {
    let lang = format.strip_prefix("sub:");
    if lang.is_some_and(|l| !is_lang(l)) {
        return Err(Error::Other("unknown subtitle language".into()));
    }
    let mut v = parse_info(&known(tools, req, cancel).await?)?;

    let mut dir = req.dir.clone();
    if req.categorize {
        dir.push(if matches!(format, "audio" | "mp3") { "Music" } else { "Video" });
    }
    std::fs::create_dir_all(&dir)?;
    let dir = std::path::absolute(dir)?;
    // A name ending in our own extension comes from an earlier run of this same item.
    let stem = match &req.name {
        Some(n) => Path::new(n).file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        None => filename::sanitize(v["title"].as_str().unwrap_or("video")),
    };
    let stem = short(&stem);
    if let Some(lang) = lang {
        // An earlier download of the same language names it already.
        let stem = stem.strip_suffix(&format!(".{lang}")).unwrap_or(&stem);
        let fin = dir.join(format!("{stem}.{lang}.srt"));
        *st.path.lock().unwrap() = Some(fin.clone());
        let mut c = ytdlp(tools, req)?;
        c.args(["--skip-download", "--write-subs", "--write-auto-subs", "--sub-langs", lang, "--convert-subs", "srt", "--no-playlist", "-o"]);
        c.arg(output_template(&dir.join(stem)));
        run(c, &req.urls[0], cancel).await?;
        if !fin.is_file() {
            return Err(Error::Other("no subtitles in this language".into()));
        }
        finish(&fin, &req.urls[0], st)?;
        return Ok(fin);
    }
    let _awake = platform::KeepAwake::new();
    let mut careful = false;
    let mut fin = loop {
        let formats = pick(&v, format).ok_or_else(|| Error::Other("no video on this page".into()))?;
        let ext = |f: &Format| f.kind.clone().unwrap_or_else(|| "mp4".into());
        let exts: Vec<String> = formats.iter().map(&ext).collect();
        let container = container(&exts.iter().map(String::as_str).collect::<Vec<_>>());
        let target = dir.join(filename::sanitize(&format!("{stem}.{container}")));
        *st.path.lock().unwrap() = Some(target.clone());
        if formats.len() > 1 || format == "mp3" {
            tools.ffmpeg()?; // before spending any bandwidth
        }
        if !formats.iter().all(|f| matches!(f.protocol.as_deref(), Some("http" | "https")) && f.url.is_some()) {
            break delegate(req, format, tools, &filename::unique(&target), st, cancel).await?;
        }
        let mut jobs = Vec::new();
        for f in &formats {
            let mut r = Request::new(f.url.clone().unwrap(), &dir);
            r.headers = f.headers();
            r.proxy = req.proxy.clone();
            r.limiter = req.limiter.clone();
            r.max_conns = req.max_conns;
            let id = f.format_id.as_deref().unwrap_or("0");
            r.name = Some(filename::sanitize(&format!("{stem}.f{id}.{}", ext(f))));
            jobs.push((r, Arc::new(Stats::default())));
        }
        match fetch(jobs, &target, tools, st, cancel).await {
            // The quick way gave an address the site does not honour: once more, the long way.
            Err(Error::Status(400..=499)) if !careful => {
                careful = true;
                v = parse_info(&read(tools, req, true, cancel).await?)?;
            }
            r => break r?,
        }
    };
    if format == "mp3" {
        let out = filename::unique(&dir.join(format!("{stem}.mp3")));
        tools.mp3(&fin, &out).await?;
        let _ = std::fs::remove_file(&fin);
        fin = out;
    }
    if subs {
        // Missing subtitles must not fail a finished video.
        let mut c = ytdlp(tools, req)?;
        c.args(["--skip-download", "--write-subs", "--write-auto-subs", "--sub-langs", "vi,en", "--no-playlist", "-o"]);
        c.arg(output_template(&fin.with_extension("")));
        let _ = run(c, &req.urls[0], cancel).await;
    }
    finish(&fin, &req.urls[0], st)?;
    Ok(fin)
}

fn parse_info(out: &[u8]) -> Result<Value, Error> {
    serde_json::from_slice(out).map_err(|e| Error::Other(format!("yt-dlp: {e}")))
}

/// Room for `.f137.mp4`: cut later, both tracks of a long title would get the same name.
fn short(stem: &str) -> String {
    let mut units = 0;
    let fits = |c: &char| {
        units += c.len_utf16();
        units <= 150
    };
    let s: String = stem.chars().take_while(fits).collect();
    s.trim_end_matches(['.', ' ']).into()
}

/// '%' starts a field in yt-dlp's output template.
fn output_template(stem: &Path) -> String {
    format!("{}.%(ext)s", stem.display().to_string().replace('%', "%%"))
}

/// Fetch one or two tracks at full speed and, if there are two, join them.
async fn fetch(
    jobs: Vec<(Request, Arc<Stats>)>,
    target: &Path,
    tools: &Tools,
    st: &Arc<Stats>,
    cancel: &CancellationToken,
) -> Result<PathBuf, Error> {
    let total = sum_into(st, &jobs);
    let work = async {
        let second = async {
            match jobs.get(1) {
                Some(j) => http::download(&j.0, &j.1, cancel).await.map(Some),
                None => Ok(None),
            }
        };
        let (a, b) = tokio::join!(http::download(&jobs[0].0, &jobs[0].1, cancel), second);
        Ok::<_, Error>((a?, b?))
    };
    let parts = tokio::select! { r = work => r?, _ = total => unreachable!("never ends") };
    let files: Vec<PathBuf> = std::iter::once(parts.0).chain(parts.1).collect();
    // Everything has arrived; the last look may have been a moment earlier.
    st.active.lock().unwrap().clear();
    st.heads.lock().unwrap().clear();
    st.done.store(st.total.load(Relaxed), Relaxed);
    let mut fin = filename::unique(target);
    if files.len() == 1 {
        std::fs::rename(&files[0], &fin)?;
        return Ok(fin);
    }
    if tools.mux(&files, &fin).await.is_err() {
        // Not every codec fits every container; Matroska takes them all.
        fin = filename::unique(&target.with_extension("mkv"));
        tools.mux(&files, &fin).await?;
    }
    for f in &files {
        let _ = std::fs::remove_file(f);
    }
    Ok(fin)
}

/// Picture and sound from two addresses (how social sites deliver video), joined into one file.
pub async fn pair(
    req: &Request,
    audio: &str,
    tools: &Tools,
    st: &Arc<Stats>,
    cancel: &CancellationToken,
) -> Result<PathBuf, Error> {
    tools.ffmpeg()?; // before spending any bandwidth
    let mut dir = req.dir.clone();
    if req.categorize {
        dir.push("Video");
    }
    std::fs::create_dir_all(&dir)?;
    let dir = std::path::absolute(dir)?;
    let name = req.name.clone().or_else(|| filename::from_url(&req.urls[0])).unwrap_or_default();
    let stem = Path::new(&filename::sanitize(&name)).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let stem = short(&stem);
    let target = dir.join(format!("{stem}.mp4"));
    *st.path.lock().unwrap() = Some(target.clone());
    let _awake = platform::KeepAwake::new();
    let job = |url: &str, part: &str| {
        let mut r = req.clone();
        (r.urls, r.dir, r.name) = (vec![url.into()], dir.clone(), Some(format!("{stem}.{part}.mp4")));
        (r.sha256, r.categorize) = (None, false);
        (r, Arc::new(Stats::default()))
    };
    let fin = fetch(vec![job(&req.urls[0], "f0"), job(audio, "f1")], &target, tools, st, cancel).await?;
    finish(&fin, &req.urls[0], st)?;
    Ok(fin)
}

fn finish(fin: &Path, url: &str, st: &Stats) -> Result<(), Error> {
    let _ = platform::mark_of_the_web(fin, url);
    let size = fin.metadata()?.len();
    st.done.store(size, Relaxed);
    st.total.store(size, Relaxed);
    *st.path.lock().unwrap() = Some(fin.into());
    Ok(())
}

/// One file's `(total, done, unfinished ranges)`.
type Progress = (u64, u64, Vec<(u64, u64)>);

/// Unfinished ranges of several files, as if they lay one after the other.
fn chained(files: &[Progress]) -> Vec<(u64, u64)> {
    let (mut at, mut out) = (0, Vec::new());
    for (total, done, active) in files {
        if !active.is_empty() {
            out.extend(active.iter().map(|(p, e)| (at + p, at + e)));
        } else if done < total {
            out.push((at + done, at + total));
        }
        at += total;
    }
    out
}

async fn sum_into(st: &Stats, jobs: &[(Request, Arc<Stats>)]) {
    loop {
        let sum = |f: fn(&Stats) -> u64| jobs.iter().map(|j| f(&j.1)).sum::<u64>();
        st.total.store(sum(|s| s.total.load(Relaxed)), Relaxed);
        st.done.store(sum(|s| s.done.load(Relaxed)), Relaxed);
        st.received.store(sum(|s| s.received.load(Relaxed)), Relaxed);
        st.conns.store(sum(|s| s.conns.load(Relaxed) as u64) as u32, Relaxed);
        st.resumable.store(true, Relaxed);
        let files: Vec<_> = jobs.iter().map(|(_, s)| (s.total.load(Relaxed), s.done.load(Relaxed), s.active.lock().unwrap().clone())).collect();
        *st.active.lock().unwrap() = chained(&files);
        // The same offsets: the second file lies after the first.
        let starts = jobs.iter().scan(0, |at, (_, s)| Some(std::mem::replace(at, *at + s.total.load(Relaxed))));
        *st.heads.lock().unwrap() =
            starts.zip(jobs).flat_map(|(at, (_, s))| s.heads.lock().unwrap().iter().map(|h| at + h).collect::<Vec<_>>()).collect();
        *st.bottleneck.lock().unwrap() = *jobs[0].1.bottleneck.lock().unwrap();
        sleep(Duration::from_millis(200)).await;
    }
}

/// Fragmented formats: yt-dlp fetches 16 fragments at a time and keeps its own resume data.
async fn delegate(
    req: &Request,
    format: &str,
    tools: &Tools,
    target: &Path,
    st: &Stats,
    cancel: &CancellationToken,
) -> Result<PathBuf, Error> {
    let mut c = ytdlp(tools, req)?;
    c.args(["--no-playlist", "-N", "16", "--newline", "--progress", "-f", &selector(format)]);
    c.args(["--progress-template", "download:CAPY %(progress.downloaded_bytes)s %(progress.total_bytes,progress.total_bytes_estimate)s"]);
    c.args(["--no-simulate", "--print", "after_move:FILE %(filepath)s", "-o"]);
    c.arg(output_template(&target.with_extension("")));
    c.arg("--").arg(&req.urls[0]).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut p = c.spawn()?;
    let mut lines = BufReader::new(p.stdout.take().unwrap()).lines();
    let mut err = p.stderr.take().unwrap();
    // Drained alongside stdout, or a chatty stderr would fill its pipe and block yt-dlp.
    let err = tokio::spawn(async move {
        let mut b = Vec::new();
        let _ = tokio::io::AsyncReadExt::read_to_end(&mut err, &mut b).await;
        b
    });
    let (mut file, mut last) = (None, 0u64);
    loop {
        let line = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = p.kill().await;
                return Err(Error::Paused);
            }
            l = lines.next_line() => l?,
        };
        let Some(line) = line else { break };
        if let Some(f) = line.strip_prefix("FILE ") {
            file = Some(PathBuf::from(f.trim()));
        } else if let Some(v) = line.strip_prefix("CAPY ") {
            let mut it = v.split(' ').map(|n| n.parse::<f64>().unwrap_or(0.0) as u64);
            let (done, total) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
            // Starts over for every track.
            st.received.fetch_add(done.saturating_sub(last), Relaxed);
            last = done;
            st.done.store(done, Relaxed);
            st.total.store(total.max(done), Relaxed);
            st.conns.store(16, Relaxed);
        }
    }
    let ok = p.wait().await?.success();
    st.conns.store(0, Relaxed);
    if !ok {
        return Err(failure(&err.await.unwrap_or_default()));
    }
    file.filter(|f| f.is_file()).ok_or_else(|| Error::Other("yt-dlp did not report the file".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picture_and_sound_lie_one_after_the_other() {
        assert_eq!(chained(&[(100, 40, vec![(10, 50), (80, 100)]), (30, 5, vec![])]), [(10, 50), (80, 100), (105, 130)]);
        assert_eq!(chained(&[(100, 100, vec![]), (30, 10, vec![(10, 30)])]), [(110, 130)]);
        assert!(chained(&[(100, 100, vec![]), (30, 30, vec![])]).is_empty());
    }

    #[test]
    fn bilibili() {
        let line = "[BiliBili] Format(s) 4K 超高清, 1080P 60帧 are missing; you have to become a premium member to download them. Use --cookies for the authentication.";
        assert_eq!(need(&format!("[debug] x
{line}
")), Some(Need { names: "4K 超高清, 1080P 60帧".into(), premium: true }));
        assert_eq!(need("Format(s) 720P 60帧 are missing; you have to login or become a premium member to download them.").map(|n| n.premium), Some(false));
        assert_eq!(need("[debug] nothing kept back"), None);
        let c = offered(&json!({"formats":[{"vcodec":"avc1","acodec":"none","height":1080}], "capy_need": {"names": "4K", "premium": true}})).unwrap();
        assert_eq!(c.need.map(|n| n.names), Some("4K".into()));
        // No file size from the site: worked out from the bit rate, and said so.
        let c = offered(&json!({"duration": 10.0, "formats":[{"vcodec":"none","acodec":"mp4a","tbr":80.0}, {"vcodec":"avc1","acodec":"none","height":720,"tbr":800.0}]})).unwrap();
        assert_eq!((c.formats[0].size, c.formats[0].approx, c.audio[0].approx), (1_100_000, true, true));
        assert_eq!(netscape("SESSDATA=a%2Cb; bad=x	y; buvid3=c=d", ".bilibili.com"), "# Netscape HTTP Cookie File
.bilibili.com	TRUE	/	FALSE	0	SESSDATA	a%2Cb
.bilibili.com	TRUE	/	FALSE	0	buvid3	c=d
");
        assert_eq!(whole("https://www.bilibili.com/video/BV1x?p=2&vd_source=z"), "https://www.bilibili.com/video/BV1x?vd_source=z");
        assert_eq!(whole("https://www.bilibili.com/video/BV1x?p=2"), "https://www.bilibili.com/video/BV1x");
        assert_eq!(whole("https://www.youtube.com/watch?v=1&p=2"), "https://www.youtube.com/watch?v=1&p=2");
        let l = entries(&json!({"title": "Course", "entries": [{"url": "https://www.bilibili.com/video/BV1x?p=1"}, {"url": "https://h/b", "title": "Own"}, {"url": "file:///c"}]}));
        assert_eq!(l.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Course · 1", "Own"]);
        let refused = Error::Other("[BiliIntl] 1: Unable to download webpage: ('Connection aborted.', ConnectionResetError(10054, 'An existing connection was forcibly closed'".into());
        assert!(shut_out("https://www.bilibili.tv/en/play/1/2", refused).to_string().contains("CapyLoad bar"));
        assert!(shut_out("https://www.youtube.com/watch?v=1", Error::Other("forcibly closed".into())).to_string().contains("forcibly"));
        assert!(is_bilibili("https://b23.tv/x") && is_bilibili("https://m.bilibili.com/video/BV1") && !is_bilibili("https://notbilibili.com/"));
    }

    #[test]
    fn parses_yt_dlp_output() {
        let f = |id: &str, v: &str, a: &str, h: u64, p: &str| json!({"format_id": id, "vcodec": v, "acodec": a, "height": h, "protocol": p, "ext": "mp4", "url": "https://a"});
        let v = json!({"formats": [
            f("board", "none", "none", 90, "mhtml"), f("s1", "none", "opus", 0, "https"), f("s2", "none", "mp4a", 0, "https"),
            f("360", "h264", "none", 360, "https"), f("b360", "h264", "mp4a", 360, "https"), f("1080", "h264", "none", 1080, "https"), f("1080m", "h264", "none", 1080, "m3u8_native"),
        ]});
        let ids = |v: &Value, s: &str| pick(v, s).map(|l| l.into_iter().map(|f| f.format_id.unwrap()).collect::<Vec<_>>().join("+"));
        for (s, want) in [("", "1080+s2"), ("1080", "1080+s2"), ("720", "b360"), ("audio", "s2"), ("mp3", "s2"), ("id:360", "360"), ("90", "b360")] {
            assert_eq!(ids(&v, s).as_deref(), Some(want), "{s}");
        }
        // TikTok: never the marked copy, and the video's own sound.
        let mut t = json!({"extractor_key": "TikTok", "formats": [f("music", "none", "aac", 0, "https"), f("h", "h264", "aac", 1024, "https"), f("download", "h264", "aac", 2000, "https")]});
        t["formats"][2]["format_note"] = "watermarked".into();
        assert_eq!((ids(&t, ""), ids(&t, "mp3")), (Some("h".into()), Some("h".into())));
        assert_eq!(offered(&t).unwrap().audio.iter().map(|a| a.format).collect::<Vec<_>>(), ["mp3"]);
        let jar = r#"a=1; Domain=.tiktok.com; Path=/; Secure; Expires=9; tok="x=="; Domain=.tiktok.com; Path=/; b=2; Domain=.other.com; Path=/"#;
        assert_eq!(cookies_for(jar, "https://v19.tiktok.com/x").as_deref(), Some("a=1; tok=x=="));
        assert_eq!(cookies_for(jar, "https://nottiktok.com/x"), None);
        let v = json!({"title":"T","formats":[
            {"vcodec":"none","acodec":"mp4a","ext":"m4a","abr":128.4,"filesize":100}, {"format_id":"hd"},
            {"vcodec":"h264","acodec":"none","ext":"mp4","width":360,"height":640,"filesize":900},
            {"vcodec":"h264","acodec":"none","ext":"mp4","width":360,"height":636,"filesize":1000},
            {"vcodec":"vp9","acodec":"none","ext":"webm","width":1080,"height":1920,"fps":59.94}],
            "subtitles":{"en":[{"name":"English"}],"live_chat":[{}]}, "automatic_captions":{"vi":[{"name":"Vietnamese"}],"en":[{}],"fr":[{}]}});
        let c = offered(&v).unwrap();
        let big = Choice { format: "1920".into(), name: None, label: 1080, fps: 60, ext: "mkv".into(), size: 0, approx: false };
        let small = Choice { format: "640".into(), name: None, label: 360, fps: 0, ext: "mp4".into(), size: 1100, approx: false };
        assert_eq!(c.formats, [big, small]);
        assert_eq!(c.audio.iter().map(|a| (a.format, a.kbps)).collect::<Vec<_>>(), [("audio", 128), ("mp3", 0)]);
        assert_eq!(c.subs.iter().map(|s| (s.format.as_str(), s.auto)).collect::<Vec<_>>(), [("sub:en", false), ("sub:vi", true)]);
        assert_eq!(offered(&json!({"entries":[]})), None);
        let c = offered(&json!({"formats":[{"format_id":"sd"},{"format_id":"hd"},{"format_id":"x]/all"}]})).unwrap();
        assert_eq!(c.formats.iter().map(|f| (f.format.as_str(), f.name.as_deref())).collect::<Vec<_>>(), [("id:hd", Some("HD")), ("id:sd", Some("SD"))]);
        assert_eq!((selector("id:hd"), selector("id:a]/b")), ("b*[format_id=hd]/b".into(), "bv*+ba/b".into()));
        // A silent video offers no sound.
        assert!(offered(&json!({"formats":[{"vcodec":"h264","acodec":"none","height":9}]})).unwrap().audio.is_empty());
        assert!(is_lang("zh-Hans") && !is_lang("all,.*") && !is_lang(""));
        assert_eq!(short("a.b"), "a.b");
        let long = short(&"\u{1f600}".repeat(120));
        assert_eq!(long.encode_utf16().count(), 150);
        let part = |id: &str| filename::sanitize(&format!("{long}.f{id}.mp4"));
        assert_ne!(part("1812780089805581v"), part("4135720036687778a"));
        assert_eq!(selector("720"), "bv*[height<=720]+ba/b[height<=720]/b");
        assert_eq!(selector("720; rm"), "bv*+ba/b");
        assert_eq!(output_template(Path::new("100%")), "100%%.%(ext)s");
    }
}
