//! Video pages and DASH through yt-dlp: it finds the addresses, our engine fetches plain files,
//! and only formats we cannot fetch ourselves are left to yt-dlp.
use crate::http::{self, Request};
use crate::tools::{Tools, command};
use crate::{CancellationToken, Error, Stats, filename, platform};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::OnceCell;
use tokio::time::sleep;

#[derive(Deserialize)]
#[serde(default)]
struct Info {
    title: String,
    ext: String,
    requested_formats: Vec<Format>,
    #[serde(flatten)]
    one: Format,
}

impl Default for Info {
    fn default() -> Self {
        Info { title: "video".into(), ext: "mp4".into(), requested_formats: vec![], one: Format::default() }
    }
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct Format {
    url: Option<String>,
    protocol: Option<String>,
    format_id: Option<String>,
    #[serde(rename = "ext")]
    kind: Option<String>,
    http_headers: BTreeMap<String, String>,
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

fn ytdlp(tools: &Tools, req: &Request) -> Result<Command, Error> {
    let mut c = command(&tools.ytdlp()?);
    // No config files: a user's global yt-dlp options must not change what we run.
    c.args(["--ignore-config", "--no-warnings", "--no-progress", "--no-colors", "--socket-timeout", "20"]);
    // Only ours: yt-dlp would otherwise pick up whatever is installed.
    c.args(["--no-js-runtimes", "--js-runtimes", &tools.js()?]);
    c.arg("--ffmpeg-location").arg(tools.ffmpeg()?);
    // Same picture size: take what every Windows player understands.
    c.args(["-S", "res,fps,vcodec:h264,acodec:aac"]);
    if let Some(p) = &req.proxy {
        c.args(["--proxy", p]);
    }
    for (k, v) in &req.headers {
        if k.eq_ignore_ascii_case("referer") {
            c.args(["--referer", v]);
        }
    }
    Ok(c)
}

/// yt-dlp's last ERROR line is written for humans.
fn failure(stderr: &[u8]) -> Error {
    let s = String::from_utf8_lossy(stderr);
    let line = s.lines().rev().find(|l| l.starts_with("ERROR")).or_else(|| s.lines().last()).unwrap_or("failed");
    Error::Other(line.trim_start_matches("ERROR: ").chars().take(300).collect())
}

async fn run_json(mut c: Command, url: &str, cancel: &CancellationToken) -> Result<Vec<u8>, Error> {
    // "--": a link can never be read as an option.
    c.arg("--").arg(url);
    output(c, cancel).await
}

async fn output(mut c: Command, cancel: &CancellationToken) -> Result<Vec<u8>, Error> {
    let run = c.stdout(Stdio::piped()).stderr(Stdio::piped()).output();
    let out = tokio::select! {
        _ = cancel.cancelled() => return Err(Error::Paused),
        r = tokio::time::timeout(Duration::from_secs(120), run) => r.map_err(|_| Error::Stalled)??,
    };
    if !out.status.success() {
        return Err(failure(&out.stderr));
    }
    Ok(out.stdout)
}

/// Run yt-dlp; when it fails, the site has probably changed: refresh yt-dlp and try once more.
async fn extract(tools: &Tools, req: &Request, args: &[&str], cancel: &CancellationToken) -> Result<Vec<u8>, Error> {
    let once = async || {
        let mut c = ytdlp(tools, req)?;
        c.args(args);
        run_json(c, &req.urls[0], cancel).await
    };
    match once().await {
        Err(e @ Error::Other(_)) if !e.to_string().contains("DRM") => match tools.refresh_ytdlp().await {
            Ok(true) => once().await,
            _ => Err(e),
        },
        r => r,
    }
}

/// Titles and links behind a page; a single video yields one entry.
pub async fn list(tools: &Tools, req: &Request) -> Result<Vec<Entry>, Error> {
    let out = extract(tools, req, &["-J", "--flat-playlist"], &CancellationToken::new()).await?;
    let v: serde_json::Value = serde_json::from_slice(&out).map_err(|e| Error::Other(e.to_string()))?;
    let entry = |v: &serde_json::Value| {
        let url = v["webpage_url"].as_str().or(v["url"].as_str())?;
        let title = v["title"].as_str().unwrap_or(url);
        (url.starts_with("http://") || url.starts_with("https://")).then(|| Entry { url: url.into(), title: title.into() })
    };
    Ok(match v["entries"].as_array() {
        Some(a) => a.iter().filter_map(entry).collect(),
        None => entry(&v).into_iter().collect(),
    })
}

/// What a page's video can be downloaded as. `format` is what to pass back.
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Choices {
    pub title: String,
    pub formats: Vec<Choice>,
    pub audio: Vec<Sound>,
    pub subs: Vec<Sub>,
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
}

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Sound {
    pub format: &'static str,
    pub ext: String,
    pub kbps: u64,
    pub size: u64,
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
    let out = cell.get_or_try_init(async || extract(tools, req, &["-J", "--no-playlist"], &CancellationToken::new()).await).await?;
    let v: serde_json::Value = serde_json::from_slice(out).map_err(|e| Error::Other(e.to_string()))?;
    offered(&v).ok_or_else(|| Error::Other("no video on this page".into()))
}

type Page = (String, Instant, Arc<OnceCell<Vec<u8>>>);
/// Pages read a moment ago. Addresses inside live for hours, so a few minutes is safe.
static RECENT: Mutex<Vec<Page>> = Mutex::new(Vec::new());

fn key(req: &Request) -> String {
    format!("{} {}", req.proxy.as_deref().unwrap_or(""), req.urls[0])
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

/// The page as already read, or being read now; used once, so a retry always reads it afresh.
async fn known(tools: &Tools, req: &Request, format: &str, cancel: &CancellationToken) -> Option<Vec<u8>> {
    let cell = {
        let mut all = RECENT.lock().unwrap();
        let at = all.iter().position(|p| p.0 == key(req) && p.1.elapsed() < Duration::from_secs(600))?;
        all.remove(at).2
    };
    let json = tokio::select! {
        _ = cancel.cancelled() => return None,
        j = cell.get_or_try_init(async || extract(tools, req, &["-J", "--no-playlist"], cancel).await) => j.ok()?,
    };
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let file = std::env::temp_dir().join(format!("capyload-{}-{}.json", std::process::id(), N.fetch_add(1, Relaxed)));
    tokio::fs::write(&file, json).await.ok()?;
    let mut c = ytdlp(tools, req).ok()?;
    c.args(["-J", "--no-playlist", "-f", &selector(format), "--load-info-json"]).arg(&file);
    let out = output(c, cancel).await.ok();
    let _ = tokio::fs::remove_file(&file).await;
    out
}

fn offered(v: &serde_json::Value) -> Option<Choices> {
    let all = v["formats"].as_array().filter(|a| !a.is_empty())?;
    let seconds = v["duration"].as_f64().unwrap_or(0.0);
    let size = |f: &serde_json::Value| {
        let guess = || f["tbr"].as_f64().map(|kbps| kbps * 125.0 * seconds);
        f["filesize"].as_f64().or(f["filesize_approx"].as_f64()).or_else(guess).unwrap_or(0.0) as u64
    };
    let ext = |f: &serde_json::Value| f["ext"].as_str().unwrap_or("mp4").to_string();
    // Sorted by yt-dlp, worst first, with the same rules as the download.
    let sound = all.iter().rev().find(|f| f["vcodec"] == "none" && f["acodec"].as_str().is_some_and(|a| a != "none"));
    let mut by: BTreeMap<u64, (u64, &serde_json::Value)> = BTreeMap::new();
    for f in all.iter().filter(|f| f["vcodec"] != "none") {
        if let Some(h) = f["height"].as_u64() {
            let label = f["width"].as_u64().map_or(h, |w| w.min(h));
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
        }
    }).collect();
    if formats.is_empty() {
        let named = |f: &&serde_json::Value| f["vcodec"] != "none" && f["acodec"] != "none" && f["format_id"].as_str().is_some_and(is_id);
        formats.extend(all.iter().rev().filter(named).take(6).map(|f| {
            let id = f["format_id"].as_str().unwrap_or_default();
            Choice { format: format!("id:{id}"), name: Some(id.to_uppercase()), label: 0, fps: 0, ext: ext(f), size: size(f) }
        }));
    }
    let mut audio = Vec::new();
    if let Some(s) = sound {
        let kbps = s["abr"].as_f64().or(s["tbr"].as_f64()).unwrap_or(0.0).round() as u64;
        audio.push(Sound { format: "audio", ext: ext(s), kbps, size: size(s) });
    }
    if sound.is_some() || all.iter().any(|f| f["acodec"] != "none") {
        audio.push(Sound { format: "mp3", ext: "mp3".into(), kbps: 0, size: 0 });
    }
    let list = |k: &str| v[k].as_object().cloned().unwrap_or_default();
    let (made, auto) = (list("subtitles"), list("automatic_captions"));
    let one = |(lang, tracks): (&String, &serde_json::Value), auto: bool| {
        let name = tracks[0]["name"].as_str().unwrap_or(lang).to_string();
        is_lang(lang).then(|| Sub { format: format!("sub:{lang}"), name, auto })
    };
    let mut subs: Vec<Sub> = made.iter().filter(|(l, _)| *l != "live_chat").filter_map(|e| one(e, false)).take(30).collect();
    subs.extend(auto.iter().filter(|(l, _)| ["vi", "en"].contains(&l.as_str()) && !made.contains_key(*l)).filter_map(|e| one(e, true)));
    Some(Choices { title: v["title"].as_str().unwrap_or("").into(), formats, audio, subs })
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
    let lang = format.strip_prefix("sub:");
    if lang.is_some_and(|l| !is_lang(l)) {
        return Err(Error::Other("unknown subtitle language".into()));
    }
    let out = match known(tools, req, format, cancel).await {
        Some(out) => out,
        None => extract(tools, req, &["-J", "--no-playlist", "-f", &selector(format)], cancel).await?,
    };
    let info: Info = serde_json::from_slice(&out).map_err(|e| Error::Other(format!("yt-dlp: {e}")))?;

    let mut dir = req.dir.clone();
    if req.categorize {
        dir.push(if matches!(format, "audio" | "mp3") { "Music" } else { "Video" });
    }
    std::fs::create_dir_all(&dir)?;
    let dir = std::path::absolute(dir)?;
    // A name ending in our own extension comes from an earlier run of this same item.
    let stem = match &req.name {
        Some(n) => Path::new(n).file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        None => filename::sanitize(&info.title),
    };
    let stem = short(&stem);
    let formats = if info.requested_formats.is_empty() { vec![info.one.clone()] } else { info.requested_formats.clone() };
    let ext = |f: &Format| f.kind.clone().unwrap_or_else(|| info.ext.clone());
    let exts: Vec<String> = formats.iter().map(&ext).collect();
    let container = container(&exts.iter().map(String::as_str).collect::<Vec<_>>());
    let target = dir.join(filename::sanitize(&format!("{stem}.{container}")));
    *st.path.lock().unwrap() = Some(target.clone());
    let _awake = platform::KeepAwake::new();
    if let Some(lang) = lang {
        // An earlier download of the same language names it already.
        let stem = stem.strip_suffix(&format!(".{lang}")).unwrap_or(&stem);
        let fin = dir.join(format!("{stem}.{lang}.srt"));
        *st.path.lock().unwrap() = Some(fin.clone());
        let mut c = ytdlp(tools, req)?;
        c.args(["--skip-download", "--write-subs", "--write-auto-subs", "--sub-langs", lang, "--convert-subs", "srt", "--no-playlist", "-o"]);
        c.arg(output_template(&dir.join(stem)));
        run_json(c, &req.urls[0], cancel).await?;
        if !fin.is_file() {
            return Err(Error::Other("no subtitles in this language".into()));
        }
        finish(&fin, &req.urls[0], st)?;
        return Ok(fin);
    }
    if formats.len() > 1 || format == "mp3" {
        tools.ffmpeg()?; // before spending any bandwidth
    }

    let plain = formats.iter().all(|f| matches!(f.protocol.as_deref(), Some("http" | "https")) && f.url.is_some());
    let mut fin = if plain {
        let mut jobs = Vec::new();
        for f in &formats {
            let mut r = Request::new(f.url.clone().unwrap(), &dir);
            r.headers = f.http_headers.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            r.proxy = req.proxy.clone();
            r.limiter = req.limiter.clone();
            r.max_conns = req.max_conns;
            let id = f.format_id.as_deref().unwrap_or("0");
            r.name = Some(filename::sanitize(&format!("{stem}.f{id}.{}", ext(f))));
            jobs.push((r, Arc::new(Stats::default())));
        }
        fetch(jobs, &target, tools, st, cancel).await?
    } else {
        delegate(req, format, tools, &filename::unique(&target), st, cancel).await?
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
        let _ = run_json(c, &req.urls[0], cancel).await;
    }
    finish(&fin, &req.urls[0], st)?;
    Ok(fin)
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

async fn sum_into(st: &Stats, jobs: &[(Request, Arc<Stats>)]) {
    loop {
        let sum = |f: fn(&Stats) -> u64| jobs.iter().map(|j| f(&j.1)).sum::<u64>();
        st.total.store(sum(|s| s.total.load(Relaxed)), Relaxed);
        st.done.store(sum(|s| s.done.load(Relaxed)), Relaxed);
        st.received.store(sum(|s| s.received.load(Relaxed)), Relaxed);
        st.conns.store(sum(|s| s.conns.load(Relaxed) as u64) as u32, Relaxed);
        st.resumable.store(true, Relaxed);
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

    #[test]
    fn parses_yt_dlp_output() {
        let i: Info = serde_json::from_str(
            r#"{"title":"T","ext":"mkv","requested_formats":[{"url":"https://a","protocol":"https","format_id":"137","ext":"mp4","http_headers":{"User-Agent":"x"}},{"url":"https://b","protocol":"https","format_id":"140","ext":"m4a"}]}"#,
        )
        .unwrap();
        assert_eq!(i.requested_formats[0].kind.as_deref(), Some("mp4"));
        let i: Info = serde_json::from_str(r#"{"title":"T","ext":"mp4","url":"https://a","protocol":"m3u8_native"}"#).unwrap();
        assert!(i.requested_formats.is_empty() && i.one.url.is_some());
        let v = serde_json::json!({"title":"T","formats":[
            {"vcodec":"none","acodec":"mp4a","ext":"m4a","abr":128.4,"filesize":100}, {"format_id":"hd"},
            {"vcodec":"h264","acodec":"none","ext":"mp4","width":360,"height":640,"filesize":900},
            {"vcodec":"h264","acodec":"none","ext":"mp4","width":360,"height":636,"filesize":1000},
            {"vcodec":"vp9","acodec":"none","ext":"webm","width":1080,"height":1920,"fps":59.94}],
            "subtitles":{"en":[{"name":"English"}],"live_chat":[{}]}, "automatic_captions":{"vi":[{"name":"Vietnamese"}],"en":[{}],"fr":[{}]}});
        let c = offered(&v).unwrap();
        let big = Choice { format: "1920".into(), name: None, label: 1080, fps: 60, ext: "mkv".into(), size: 0 };
        let small = Choice { format: "640".into(), name: None, label: 360, fps: 0, ext: "mp4".into(), size: 1100 };
        assert_eq!(c.formats, [big, small]);
        assert_eq!(c.audio.iter().map(|a| (a.format, a.kbps)).collect::<Vec<_>>(), [("audio", 128), ("mp3", 0)]);
        assert_eq!(c.subs.iter().map(|s| (s.format.as_str(), s.auto)).collect::<Vec<_>>(), [("sub:en", false), ("sub:vi", true)]);
        assert_eq!(offered(&serde_json::json!({"entries":[]})), None);
        let c = offered(&serde_json::json!({"formats":[{"format_id":"sd"},{"format_id":"hd"},{"format_id":"x]/all"}]})).unwrap();
        assert_eq!(c.formats.iter().map(|f| (f.format.as_str(), f.name.as_deref())).collect::<Vec<_>>(), [("id:hd", Some("HD")), ("id:sd", Some("SD"))]);
        assert_eq!((selector("id:hd"), selector("id:a]/b")), ("b*[format_id=hd]/b".into(), "bv*+ba/b".into()));
        // A silent video offers no sound.
        assert!(offered(&serde_json::json!({"formats":[{"vcodec":"h264","acodec":"none","height":9}]})).unwrap().audio.is_empty());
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
