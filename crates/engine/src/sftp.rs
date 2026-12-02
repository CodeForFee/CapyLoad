//! SFTP. Host keys are trusted on first use and pinned; a changed key is refused.
use crate::Error;
use crate::http::Hold;
use russh::client;
use russh::keys::known_hosts::{check_known_hosts_path, learn_known_hosts_path};
use russh::keys::{PrivateKeyWithHashAlg, PublicKeyOrCertificate, load_secret_key};
use russh_sftp::client::SftpSession;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncSeekExt};
use tokio::time::timeout;

#[derive(Clone)]
pub struct Server {
    host: String,
    port: u16,
    path: String,
    user: String,
    pass: Option<String>,
    known_hosts: PathBuf,
}

struct Keys {
    host: String,
    port: u16,
    file: PathBuf,
    refused: Arc<Mutex<Option<String>>>,
}

/// Parallel first connections must not write the file at the same time.
static LEARN: Mutex<()> = Mutex::new(());

impl client::Handler for Keys {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, russh::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else { return Ok(false) };
        let _one = LEARN.lock().unwrap();
        let ok = if !self.file.exists() { Ok(false) } else { check_known_hosts_path(&self.host, self.port, key, &self.file) };
        let refused = match ok {
            Ok(true) => return Ok(true),
            Ok(false) => match learn_known_hosts_path(&self.host, self.port, key, &self.file) {
                Ok(()) => return Ok(true),
                Err(e) => e.to_string(),
            },
            Err(_) => format!("the host key of {} changed; this can mean someone is intercepting the connection", self.host),
        };
        *self.refused.lock().unwrap() = Some(refused);
        Ok(false)
    }
}

fn ssh(e: impl std::fmt::Display) -> Error {
    Error::Other(format!("SFTP: {e}"))
}

impl Server {
    pub fn new(url: &url::Url, login: &Option<(String, String)>, known_hosts: PathBuf) -> Result<Server, Error> {
        let (user, pass) = match login {
            Some((u, p)) => (u.clone(), Some(p.clone()).filter(|p| !p.is_empty())),
            None => (std::env::var("USERNAME").unwrap_or_default(), None),
        };
        Ok(Server {
            host: url.host_str().ok_or_else(|| Error::Other("no host".into()))?.into(),
            port: url.port().unwrap_or(22),
            path: percent_encoding::percent_decode_str(url.path()).decode_utf8_lossy().into_owned(),
            user,
            pass,
            known_hosts,
        })
    }

    async fn connect(&self) -> Result<(client::Handle<Keys>, SftpSession), Error> {
        let run = async {
            let refused = Arc::new(Mutex::new(None));
            let keys = Keys { host: self.host.clone(), port: self.port, file: self.known_hosts.clone(), refused: refused.clone() };
            let cfg = client::Config {
                // The default window is far too small for fast, distant servers.
                window_size: 16 << 20,
                nodelay: true,
                keepalive_interval: Some(Duration::from_secs(15)),
                ..Default::default()
            };
            let mut h = match client::connect(Arc::new(cfg), (self.host.as_str(), self.port), keys).await {
                Ok(h) => h,
                Err(e) => return Err(refused.lock().unwrap().take().map(Error::Other).unwrap_or_else(|| Error::Remote(e.to_string()))),
            };
            let mut ok = false;
            if let Some(p) = &self.pass {
                ok = h.authenticate_password(&self.user, p).await.map_err(ssh)?.success();
            }
            if !ok && let Some(home) = std::env::var_os("USERPROFILE") {
                for name in ["id_ed25519", "id_ecdsa", "id_rsa"] {
                    // Passphrase-protected keys fail to load here and are skipped.
                    let Ok(k) = load_secret_key(PathBuf::from(&home).join(".ssh").join(name), None) else { continue };
                    let alg = h.best_supported_rsa_hash().await.map_err(ssh)?.flatten();
                    let k = PrivateKeyWithHashAlg::new(Arc::new(k), alg);
                    if h.authenticate_publickey(&self.user, k).await.map_err(ssh)?.success() {
                        ok = true;
                        break;
                    }
                }
            }
            if !ok {
                return Err(ssh("login failed"));
            }
            let ch = h.channel_open_session().await.map_err(ssh)?;
            ch.request_subsystem(true, "sftp").await.map_err(ssh)?;
            let s = SftpSession::new(ch.into_stream()).await.map_err(ssh)?;
            Ok((h, s))
        };
        timeout(Duration::from_secs(20), run).await.map_err(|_| Error::Stalled)?
    }

    pub async fn stat(&self) -> Result<(u64, Option<String>), Error> {
        let (_h, s) = self.connect().await?;
        let m = s.metadata(&self.path).await.map_err(ssh)?;
        let size = m.size.ok_or_else(|| ssh("server did not report a size"))?;
        Ok((size, m.mtime.map(|t| t.to_string())))
    }

    pub async fn open(&self, pos: u64) -> Result<Pin<Box<dyn AsyncRead + Send>>, Error> {
        let (h, s) = self.connect().await?;
        let mut f = s.open(&self.path).await.map_err(ssh)?;
        f.seek(std::io::SeekFrom::Start(pos)).await.map_err(|e| Error::Remote(e.to_string()))?;
        Ok(Box::pin(Hold(Box::pin(f), (h, s))))
    }
}
