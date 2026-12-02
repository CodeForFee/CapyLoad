//! FTP and FTPS (explicit TLS). One control connection per range, like one socket per range in HTTP.
use crate::Error;
use crate::http::Hold;
use rustls_platform_verifier::ConfigVerifierExt;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use suppaftp::tokio::{AsyncRustlsConnector, AsyncRustlsFtpStream};
use suppaftp::tokio_rustls::TlsConnector;
use suppaftp::types::FileType;
use tokio::io::AsyncRead;
use tokio::time::timeout;

pub struct Server {
    host: String,
    port: u16,
    path: String,
    user: String,
    pass: String,
    tls: bool,
}

fn err(e: suppaftp::FtpError) -> Error {
    match e {
        suppaftp::FtpError::ConnectionError(e) => Error::Remote(e.to_string()),
        suppaftp::FtpError::UnexpectedResponse(r) => {
            // 421: too many connections. 425/426: data connection refused or dropped.
            let code = r.status.code();
            match code {
                421 | 425 | 426 => Error::Throttled { status: code as u16, retry_after: None },
                _ => Error::Other(format!("FTP: {}", r)),
            }
        }
        e => Error::Other(format!("FTP: {e}")),
    }
}

impl Server {
    pub fn new(url: &url::Url, login: &Option<(String, String)>) -> Result<Server, Error> {
        let (user, pass) = login.clone().unwrap_or(("anonymous".into(), "anonymous@".into()));
        let path = percent_encoding::percent_decode_str(url.path()).decode_utf8_lossy().into_owned();
        // A line break would let a link inject FTP commands.
        if [&path, &user, &pass].iter().any(|s| s.contains(['\r', '\n', '\0'])) {
            return Err(Error::Other("invalid characters in FTP link".into()));
        }
        Ok(Server {
            host: url.host_str().ok_or_else(|| Error::Other("no host".into()))?.into(),
            port: url.port().unwrap_or(21),
            path,
            user,
            pass,
            tls: url.scheme() == "ftps",
        })
    }

    async fn connect(&self) -> Result<AsyncRustlsFtpStream, Error> {
        let run = async {
            let addr = format!("{}:{}", self.host, self.port);
            let mut s = AsyncRustlsFtpStream::connect(addr).await.map_err(err)?;
            if self.tls {
                let cfg = rustls::ClientConfig::with_platform_verifier().map_err(|e| Error::Other(e.to_string()))?;
                let c = AsyncRustlsConnector::from(TlsConnector::from(Arc::new(cfg)));
                s = s.into_secure(c, &self.host).await.map_err(err)?;
            }
            // Servers behind NAT announce private addresses for the data connection.
            s.set_passive_nat_workaround(true);
            s.login(self.user.as_str(), self.pass.as_str()).await.map_err(err)?;
            s.transfer_type(FileType::Binary).await.map_err(err)?;
            Ok(s)
        };
        timeout(Duration::from_secs(20), run).await.map_err(|_| Error::Stalled)?
    }

    /// Size and modification time.
    pub async fn stat(&self) -> Result<(u64, Option<String>), Error> {
        let mut s = self.connect().await?;
        let size = s.size(&self.path).await.map_err(err)? as u64;
        let time = s.mdtm(&self.path).await.ok().map(|t| t.to_string());
        let _ = timeout(Duration::from_secs(2), s.quit()).await;
        Ok((size, time))
    }

    pub async fn open(&self, pos: u64) -> Result<Pin<Box<dyn AsyncRead + Send>>, Error> {
        let mut s = self.connect().await?;
        if pos > 0 {
            s.resume_transfer(pos as usize).await.map_err(err)?;
        }
        let r = s.retr_as_stream(&self.path).await.map_err(err)?;
        Ok(Box::pin(Hold(Box::pin(r), s)))
    }
}
