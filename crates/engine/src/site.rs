//! Video pages and DASH through yt-dlp: it finds the addresses, our engine fetches plain files,
//! and only formats we cannot fetch ourselves are left to yt-dlp.
use crate::http::{self, Request};
use crate::tools::{Tools, command};
use crate::{CancellationToken, Error, Stats, filename, platform};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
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
        "audio" => "ba/b".into(),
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
    let run = c.arg("--").arg(url).stdout(Stdio::piped()).stderr(Stdio::piped()).output();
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

pub async fn download(
    req: &Request,
    format: &str,
    subs: bool,
    tools: &Tools,
    st: &Arc<Stats>,
    cancel: &CancellationToken,
) -> Result<PathBuf, Error> {
    let out = extract(tools, req, &["-J", "--no-playlist", "-f", &selector(format)], cancel).await?;
    let info: Info = serde_json::from_slice(&out).map_err(|e| Error::Other(format!("yt-dlp: {e}")))?;

    let mut dir = req.dir.clone();
    if req.categorize {
        dir.push(if format == "audio" { "Music" } else { "Video" });
    }
    std::fs::create_dir_all(&dir)?;
    let dir = std::path::absolute(dir)?;
    // A name ending in our own extension comes from an earlier run of this same item.
    let stem = match &req.name {
        Some(n) => Path::new(n).file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        None => filename::sanitize(&info.title),
    };
    let formats = if info.requested_formats.is_empty() { vec![info.one.clone()] } else { info.requested_formats.clone() };
    let ext = |f: &Format| f.kind.clone().unwrap_or_else(|| info.ext.clone());
    let container = match formats.iter().map(&ext).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [one] => one.to_string(),
        ["mp4", "m4a"] => "mp4".into(),
        ["webm", "webm"] => "webm".into(),
        _ => "mkv".into(),
    };
    let target = dir.join(filename::sanitize(&format!("{stem}.{container}")));
    *st.path.lock().unwrap() = Some(target.clone());
    let _awake = platform::KeepAwake::new();
    if formats.len() > 1 {
        tools.ffmpeg()?; // before spending any bandwidth
    }

    let plain = formats.iter().all(|f| matches!(f.protocol.as_deref(), Some("http" | "https")) && f.url.is_some());
    let fin = if plain {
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
        let total = sum_into(st, &jobs);
        let work = async {
            let (a, b) = tokio::join!(
                http::download(&jobs[0].0, &jobs[0].1, cancel),
                async { match jobs.get(1) { Some(j) => http::download(&j.0, &j.1, cancel).await.map(Some), None => Ok(None) } },
            );
            Ok::<_, Error>((a?, b?))
        };
        let parts = tokio::select! { r = work => r?, _ = total => unreachable!("never ends") };
        let files: Vec<PathBuf> = std::iter::once(parts.0).chain(parts.1).collect();
        let fin = filename::unique(&target);
        if files.len() > 1 {
            tools.mux(&files, &fin).await?;
            for f in &files {
                let _ = std::fs::remove_file(f);
            }
        } else {
            std::fs::rename(&files[0], &fin)?;
        }
        fin
    } else {
        delegate(req, format, tools, &filename::unique(&target), st, cancel).await?
    };
    if subs {
        // Missing subtitles must not fail a finished video.
        let mut c = ytdlp(tools, req)?;
        c.args(["--skip-download", "--write-subs", "--write-auto-subs", "--sub-langs", "vi,en", "--no-playlist", "-o"]);
        c.arg(output_template(&fin.with_extension("")));
        let _ = run_json(c, &req.urls[0], cancel).await;
    }
    let _ = platform::mark_of_the_web(&fin, &req.urls[0]);
    let size = fin.metadata()?.len();
    st.done.store(size, Relaxed);
    st.total.store(size, Relaxed);
    *st.path.lock().unwrap() = Some(fin.clone());
    Ok(fin)
}

/// '%' starts a field in yt-dlp's output template.
fn output_template(stem: &Path) -> String {
    format!("{}.%(ext)s", stem.display().to_string().replace('%', "%%"))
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
        assert_eq!(selector("720"), "bv*[height<=720]+ba/b[height<=720]/b");
        assert_eq!(selector("720; rm"), "bv*+ba/b");
        assert_eq!(output_template(Path::new("100%")), "100%%.%(ext)s");
    }
}
