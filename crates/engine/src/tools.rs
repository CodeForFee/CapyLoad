//! yt-dlp, ffmpeg and QuickJS ship inside the installer. Only yt-dlp is ever refreshed, by itself:
//! video sites change every few weeks and an old copy stops working.
use crate::{CancellationToken, Error, Stats, http};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const YTDLP: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/";
/// Not more often than this, however many videos fail.
const CHECK_EVERY: Duration = Duration::from_secs(12 * 3600);

#[derive(Clone)]
pub struct Tools {
    /// Refreshed copies; wins over the shipped one.
    pub dir: PathBuf,
    /// Shipped next to the program.
    pub bundled: PathBuf,
}

pub fn command(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.stdin(Stdio::null()).kill_on_drop(true).creation_flags(CREATE_NO_WINDOW);
    c
}

impl Tools {
    pub fn new(dir: PathBuf) -> Tools {
        // CAPYLOAD_TOOLS: tests and development, where nothing lies next to the program.
        let bundled = std::env::var_os("CAPYLOAD_TOOLS").map(PathBuf::from).unwrap_or_else(|| {
            std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("tools"))).unwrap_or_default()
        });
        Tools { dir, bundled }
    }

    /// Never PATH: whatever happens to be there is not what we tested.
    fn shipped(&self, exe: &str, name: &'static str) -> Result<PathBuf, Error> {
        Some(self.bundled.join(exe)).filter(|p| p.is_file()).ok_or(Error::NeedTool(name))
    }

    pub fn ytdlp(&self) -> Result<PathBuf, Error> {
        let fresh = self.dir.join("yt-dlp.exe");
        if fresh.is_file() { Ok(fresh) } else { self.shipped("yt-dlp.exe", "yt-dlp") }
    }

    pub fn ffmpeg(&self) -> Result<PathBuf, Error> {
        self.shipped("ffmpeg.exe", "ffmpeg")
    }

    /// `name:path` for yt-dlp's --js-runtimes.
    pub fn js(&self) -> Result<String, Error> {
        Ok(format!("quickjs:{}", self.shipped("qjs.exe", "QuickJS")?.display()))
    }

    /// Fetch a newer yt-dlp if there is one. True when the copy in use changed.
    pub async fn refresh_ytdlp(&self) -> Result<bool, Error> {
        static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _one = ONE.lock().await;
        let stamp = self.dir.join("yt-dlp.checked");
        let recent = stamp.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if recent.is_some_and(|age| age < CHECK_EVERY) {
            return Ok(false);
        }
        std::fs::create_dir_all(&self.dir)?;
        std::fs::write(&stamp, "")?;
        let exe = if cfg!(target_arch = "aarch64") { "yt-dlp_arm64.exe" } else { "yt-dlp.exe" };
        let sums = text(&format!("{YTDLP}SHA2-256SUMS")).await?;
        let want = sums
            .lines()
            .filter_map(|l| l.split_once(char::is_whitespace))
            .find(|(_, f)| f.trim() == exe)
            .map(|(h, _)| h.to_lowercase())
            .ok_or_else(|| Error::Other("yt-dlp published no checksum".into()))?;
        if let Ok(have) = self.ytdlp()
            && sha256_hex(&std::fs::read(have)?) == want
        {
            return Ok(false);
        }
        let tmp = self.dir.join("tmp");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
        let mut req = http::Request::new(format!("{YTDLP}{exe}"), &tmp);
        req.name = Some("download.bin".into());
        req.sha256 = Some(want);
        let r = http::download(&req, &Arc::<Stats>::default(), &CancellationToken::new()).await;
        let r = r.and_then(|f| place(&f, &self.dir.join("yt-dlp.exe")));
        let _ = std::fs::remove_dir_all(&tmp);
        r.map(|()| true)
    }

    /// Join tracks without re-encoding.
    pub async fn mux(&self, inputs: &[PathBuf], out: &Path) -> Result<(), Error> {
        let mut args = Vec::new();
        for i in 0..inputs.len() {
            args.extend(["-map".to_string(), i.to_string()]);
        }
        args.extend(["-c".into(), "copy".into()]);
        self.run(inputs, &args, out).await
    }

    /// The sound of a file as MP3.
    pub async fn mp3(&self, input: &PathBuf, out: &Path) -> Result<(), Error> {
        let args = ["-vn", "-c:a", "libmp3lame", "-q:a", "2"].map(String::from);
        self.run(std::slice::from_ref(input), &args, out).await
    }

    async fn run(&self, inputs: &[PathBuf], args: &[String], out: &Path) -> Result<(), Error> {
        // ffmpeg picks the container from the extension, so the temporary name keeps it.
        let tmp = out.with_extension(format!("part.{}", out.extension().unwrap_or_default().to_string_lossy()));
        let mut c = command(&self.ffmpeg()?);
        c.args(["-hide_banner", "-loglevel", "error", "-y"]);
        for i in inputs {
            // file: keeps a name like "concat:..." from being read as a protocol.
            c.arg("-protocol_whitelist").arg("file").arg("-i").arg(format!("file:{}", i.display()));
        }
        c.args(args).arg(format!("file:{}", tmp.display()));
        let r = c.stderr(Stdio::piped()).output().await?;
        if !r.status.success() {
            let _ = std::fs::remove_file(&tmp);
            let e = String::from_utf8_lossy(&r.stderr);
            return Err(Error::Other(format!("ffmpeg: {}", e.lines().last().unwrap_or("failed"))));
        }
        std::fs::rename(&tmp, out)?;
        Ok(())
    }
}

async fn text(url: &str) -> Result<String, Error> {
    let c = http::clients(&http::Request::new(url, ""))?.remove(0);
    let r = c.get(url).timeout(Duration::from_secs(30)).send().await?;
    if !r.status().is_success() {
        return Err(Error::Status(r.status().as_u16()));
    }
    Ok(r.text().await?)
}

/// A running old version cannot be overwritten on Windows, but it can be renamed away.
fn place(from: &Path, to: &Path) -> Result<(), Error> {
    if to.exists() {
        let old = to.with_extension("old");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(to, &old)?;
    }
    std::fs::rename(from, to)?;
    let _ = std::fs::remove_file(to.with_extension("old"));
    Ok(())
}

pub fn sha256_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
}
