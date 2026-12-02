//! yt-dlp, ffmpeg and a JS runtime: fetched only when first needed, with the user's consent.
use crate::{CancellationToken, Error, Stats, http};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tokio::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub struct Tools {
    pub dir: PathBuf,
}

#[derive(Serialize)]
pub struct ToolStatus {
    pub name: &'static str,
    pub installed: bool,
    /// Where it would come from; shown in the consent dialog.
    pub source: &'static str,
    pub approx_mb: u32,
}

const YTDLP: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/";
const FFMPEG: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
const QUICKJS: &str = "https://api.github.com/repos/quickjs-ng/quickjs/releases/latest";

/// Whatever `where` would find, without starting a process.
fn in_path(exe: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(exe)).find(|p| p.is_absolute() && p.is_file())
}

pub fn command(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.stdin(Stdio::null()).kill_on_drop(true).creation_flags(CREATE_NO_WINDOW);
    c
}

impl Tools {
    fn find(&self, exe: &str) -> Option<PathBuf> {
        Some(self.dir.join(exe)).filter(|p| p.is_file()).or_else(|| in_path(exe))
    }

    pub fn ytdlp(&self) -> Result<PathBuf, Error> {
        self.find("yt-dlp.exe").ok_or(Error::NeedTool("yt-dlp"))
    }

    pub fn ffmpeg(&self) -> Result<PathBuf, Error> {
        self.find("ffmpeg.exe").ok_or(Error::NeedTool("ffmpeg"))
    }

    /// `name:path` for yt-dlp's --js-runtimes.
    pub fn js(&self) -> Option<String> {
        if let Some(p) = in_path("node.exe") {
            return Some(format!("node:{}", p.display()));
        }
        if let Some(p) = in_path("deno.exe") {
            return Some(format!("deno:{}", p.display()));
        }
        let q = self.dir.join("qjs.exe");
        q.is_file().then(|| format!("quickjs:{}", q.display()))
    }

    pub fn status(&self) -> Vec<ToolStatus> {
        vec![
            ToolStatus { name: "yt-dlp", installed: self.ytdlp().is_ok(), source: "github.com/yt-dlp/yt-dlp", approx_mb: 24 },
            ToolStatus { name: "ffmpeg", installed: self.ffmpeg().is_ok(), source: "gyan.dev/ffmpeg", approx_mb: 120 },
            ToolStatus { name: "quickjs", installed: self.js().is_some(), source: "github.com/quickjs-ng/quickjs", approx_mb: 2 },
        ]
    }

    /// Download one tool, check its published SHA-256, put it in place.
    pub async fn install(&self, name: &str, st: &Arc<Stats>) -> Result<(), Error> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("tmp");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
        let r = self.install_into(name, &tmp, st).await;
        let _ = std::fs::remove_dir_all(&tmp);
        r
    }

    async fn install_into(&self, name: &str, tmp: &Path, st: &Arc<Stats>) -> Result<(), Error> {
        let get = async |url: &str, sha: String| {
            let mut req = http::Request::new(url, tmp);
            req.name = Some("download.bin".into());
            req.sha256 = Some(sha);
            http::download(&req, st, &CancellationToken::new()).await
        };
        match name {
            "yt-dlp" => {
                let exe = if cfg!(target_arch = "aarch64") { "yt-dlp_arm64.exe" } else { "yt-dlp.exe" };
                let sums = text(&format!("{YTDLP}SHA2-256SUMS")).await?;
                let sha = sums
                    .lines()
                    .filter_map(|l| l.split_once(char::is_whitespace))
                    .find(|(_, f)| f.trim() == exe)
                    .map(|(h, _)| h.to_string())
                    .ok_or_else(|| Error::Other("yt-dlp published no checksum".into()))?;
                let f = get(&format!("{YTDLP}{exe}"), sha).await?;
                place(&f, &self.dir.join("yt-dlp.exe"))
            }
            "ffmpeg" => {
                let sha = text(&format!("{FFMPEG}.sha256")).await?;
                let zip = get(FFMPEG, sha.trim().to_string()).await?;
                // Windows ships bsdtar, which reads zip. Absolute path: never a tar.exe from the current folder.
                let root = std::env::var_os("SystemRoot").ok_or_else(|| Error::Other("no SystemRoot".into()))?;
                let tar = Path::new(&root).join(r"System32\tar.exe");
                let mut c = command(&tar);
                c.arg("-xf").arg(&zip).arg("-C").arg(tmp).args(["--strip-components=2", "*/bin/ffmpeg.exe"]);
                if !c.status().await?.success() {
                    return Err(Error::Other("ffmpeg archive could not be unpacked".into()));
                }
                place(&tmp.join("ffmpeg.exe"), &self.dir.join("ffmpeg.exe"))
            }
            "quickjs" => {
                #[derive(Deserialize)]
                struct Release {
                    assets: Vec<Asset>,
                }
                #[derive(Deserialize)]
                struct Asset {
                    name: String,
                    digest: Option<String>,
                    browser_download_url: String,
                }
                let r: Release = serde_json::from_str(&text(QUICKJS).await?).map_err(|e| Error::Other(e.to_string()))?;
                let a = r.assets.into_iter().find(|a| a.name == "qjs-windows-x86_64.exe");
                let a = a.ok_or_else(|| Error::Other("QuickJS has no Windows build".into()))?;
                let sha = a.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).map(String::from);
                let sha = sha.ok_or_else(|| Error::Other("QuickJS published no checksum".into()))?;
                let f = get(&a.browser_download_url, sha).await?;
                place(&f, &self.dir.join("qjs.exe"))
            }
            _ => Err(Error::Other(format!("unknown tool: {name}"))),
        }
    }

    /// Join tracks without re-encoding.
    pub async fn mux(&self, inputs: &[PathBuf], out: &Path) -> Result<(), Error> {
        // ffmpeg picks the container from the extension, so the temporary name keeps it.
        let tmp = out.with_extension(format!("part.{}", out.extension().unwrap_or_default().to_string_lossy()));
        let mut c = command(&self.ffmpeg()?);
        c.args(["-hide_banner", "-loglevel", "error", "-y"]);
        for i in inputs {
            // file: keeps a name like "concat:..." from being read as a protocol.
            c.arg("-protocol_whitelist").arg("file").arg("-i").arg(format!("file:{}", i.display()));
        }
        for i in 0..inputs.len() {
            c.args(["-map", &i.to_string()]);
        }
        c.args(["-c", "copy"]).arg(format!("file:{}", tmp.display()));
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
    let r = c.get(url).timeout(std::time::Duration::from_secs(30)).send().await?;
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
    // It passed its checksum and runs as a background helper: no SmartScreen prompt.
    let mut ads = to.as_os_str().to_owned();
    ads.push(":Zone.Identifier");
    let _ = std::fs::remove_file(ads);
    Ok(())
}

pub fn sha256_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
}
