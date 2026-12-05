//! Segmented HTTP download.
//!
//! HTTP/1.1 only, on purpose: every range gets its own TCP connection and congestion window, where
//! HTTP/2 would squeeze all of them through one.
use crate::disk::Disk;
use crate::segment::{Intervals, Plan};
use crate::{Bottleneck, CancellationToken, Error, Limiter, Stats, filename, ftp, platform, sftp};
use bytes::{Bytes, BytesMut};
use reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

const HEADER_TIMEOUT: Duration = Duration::from_secs(30);
const STALL: Duration = Duration::from_secs(15);
const CHECKPOINT: Duration = Duration::from_secs(5);
/// Consecutive failures with no byte of progress in between before giving up.
const MAX_FAILS: u32 = 12;
/// The most one request asks of a server that serves only ranges with an end. Bilibili's Akamai copy refuses
/// any over about 60 MiB as well as an open one.
const STRETCH: u64 = 32 << 20;
pub const USER_AGENT: &str = concat!("CapyLoad/", env!("CARGO_PKG_VERSION"));

#[derive(Clone)]
pub struct Request {
    /// First one is probed; the rest are mirrors of the same file.
    pub urls: Vec<String>,
    pub headers: Vec<(String, String)>,
    pub dir: PathBuf,
    pub name: Option<String>,
    pub sha256: Option<String>,
    pub max_conns: usize,
    pub proxy: Option<String>,
    /// FTP/SFTP user and password.
    pub login: Option<(String, String)>,
    /// SSH host keys seen so far.
    pub known_hosts: PathBuf,
    /// Spread connections over these local addresses (several network cards).
    pub local_addrs: Vec<IpAddr>,
    /// Throw partial data away when the remote file changed.
    pub restart: bool,
    /// Put the file in a per-type subfolder, once its name is known.
    pub categorize: bool,
    pub limiter: Arc<Limiter>,
}

impl Request {
    pub fn new(url: impl Into<String>, dir: impl Into<PathBuf>) -> Self {
        Request {
            urls: vec![url.into()],
            headers: vec![],
            dir: dir.into(),
            name: None,
            sha256: None,
            max_conns: 128,
            proxy: None,
            login: None,
            known_hosts: std::env::temp_dir().join("capy_known_hosts"),
            local_addrs: vec![],
            restart: false,
            categorize: false,
            limiter: Arc::default(),
        }
    }
}

/// What the server told us about the file.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Remote {
    pub total: Option<u64>,
    pub ranges: bool,
    pub etag: Option<String>,
    pub modified: Option<String>,
}

impl Remote {
    /// Same content, as far as the server lets us tell.
    fn same_file(&self, o: &Remote) -> bool {
        let agree = |a: &Option<String>, b: &Option<String>| match (a, b) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        };
        self.total == o.total && agree(&self.etag, &o.etag) && agree(&self.modified, &o.modified)
    }
}

pub struct Probe {
    pub remote: Remote,
    pub name: String,
    pub final_url: String,
    pub mime: Option<String>,
    /// Refused a range without an end: every request names one, and none is long.
    pub closed: bool,
    resp: Option<Response>,
}

#[derive(Serialize, Deserialize)]
struct Journal {
    remote: Remote,
    done: Intervals,
}

impl Journal {
    fn load(path: &Path) -> Option<Journal> {
        let j: Journal = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        j.done.is_valid(j.remote.total?).then_some(j)
    }

    fn save(&self, path: &Path) -> Result<(), Error> {
        // Write-then-rename: a crash leaves the old journal or the new one, never half of one.
        let tmp = path.with_extension("json.tmp");
        let f = std::fs::File::create(&tmp)?;
        serde_json::to_writer(&f, self).map_err(|e| Error::Io(e.into()))?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

pub fn clients(req: &Request) -> Result<Vec<Client>, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(header::USER_AGENT, HeaderValue::from_static(USER_AGENT));
    headers.insert(header::ACCEPT, HeaderValue::from_static("*/*"));
    for (k, v) in &req.headers {
        let k = HeaderName::try_from(k.as_str()).map_err(|_| Error::Other(format!("invalid header name: {k}")))?;
        let v = HeaderValue::try_from(v.as_str()).map_err(|_| Error::Other(format!("invalid value for header {k}")))?;
        headers.insert(k, v);
    }
    // ponytail: a server that compresses anyway is saved as sent, which is right for .tar.gz served
    // as Content-Encoding: gzip. Decode if plain files turn up compressed.
    headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    headers.remove(header::RANGE);
    let build = |addr: Option<IpAddr>| {
        let mut b = Client::builder()
            .http1_only()
            .default_headers(headers.clone())
            .dns_resolver(Arc::new(crate::dns::Resolver))
            .connect_timeout(Duration::from_secs(15))
            .tcp_nodelay(true)
            .tcp_keepalive(Duration::from_secs(30))
            .pool_max_idle_per_host(req.max_conns)
            .local_address(addr);
        if let Some(p) = &req.proxy {
            b = b.proxy(reqwest::Proxy::all(p)?);
        }
        b.build()
    };
    if req.local_addrs.is_empty() {
        return Ok(vec![build(None)?]);
    }
    Ok(req.local_addrs.iter().map(|a| build(Some(*a))).collect::<Result<_, _>>()?)
}

fn text(h: &HeaderMap, k: HeaderName) -> Option<String> {
    let v = h.get(k)?;
    // Servers put raw UTF-8 in Content-Disposition, which `to_str` rejects.
    Some(String::from_utf8_lossy(v.as_bytes()).into_owned())
}

/// `bytes 5-9/100` -> (5, 9, Some(100)); `bytes */100` -> (0, 0, Some(100)).
fn content_range(h: &HeaderMap) -> Option<(u64, u64, Option<u64>)> {
    let v = text(h, header::CONTENT_RANGE)?;
    let (range, total) = v.trim().strip_prefix("bytes")?.trim().split_once('/')?;
    let total = total.trim().parse().ok();
    if range.trim() == "*" {
        return Some((0, 0, total));
    }
    let (s, e) = range.split_once('-')?;
    Some((s.trim().parse().ok()?, e.trim().parse().ok()?, total))
}

fn retry_after(h: &HeaderMap) -> Option<Duration> {
    let v = text(h, header::RETRY_AFTER)?;
    let d = match v.trim().parse() {
        Ok(s) => Duration::from_secs(s),
        Err(_) => httpdate::parse_http_date(&v).ok()?.duration_since(std::time::SystemTime::now()).unwrap_or_default(),
    };
    Some(d.min(Duration::from_secs(120)))
}

fn check_status(r: &Response) -> Result<(), Error> {
    match r.status().as_u16() {
        status @ (429 | 503 | 509) => Err(Error::Throttled { status, retry_after: retry_after(r.headers()) }),
        s if r.status().is_success() || s == 416 => Ok(()),
        s => Err(Error::Status(s)),
    }
}

async fn get(client: &Client, url: &str, range: String) -> Result<Response, Error> {
    let r = client.get(url).header(header::RANGE, range).send();
    let r = timeout(HEADER_TIMEOUT, r).await.map_err(|_| Error::Stalled)??;
    check_status(&r)?;
    Ok(r)
}

/// A ranged GET rather than HEAD: servers lie to HEAD, and this body becomes the first connection.
pub async fn probe(client: &Client, url: &str) -> Result<Probe, Error> {
    let (r, open) = match get(client, url, "bytes=0-".into()).await {
        // Some servers refuse a range without an end but serve any with one (Bilibili's Akamai copy).
        // One byte tells the size; every connection then asks a closed range of its own.
        Err(Error::Status(403)) => (get(client, url, "bytes=0-0".into()).await?, false),
        r => (r?, true),
    };
    let h = r.headers();
    let range = content_range(h);
    let (total, ranges) = match (r.status(), range) {
        (StatusCode::PARTIAL_CONTENT, Some((0, e, Some(t)))) if e + 1 == t || !open => (Some(t), true),
        (StatusCode::PARTIAL_CONTENT, _) => return Err(Error::BadRange),
        (StatusCode::RANGE_NOT_SATISFIABLE, Some((_, _, Some(0)))) => (Some(0), true),
        (StatusCode::RANGE_NOT_SATISFIABLE, _) => return Err(Error::Status(416)),
        _ => (r.content_length(), false),
    };
    let final_url = r.url().to_string();
    let mime = text(h, header::CONTENT_TYPE);
    Ok(Probe {
        name: filename::choose(text(h, header::CONTENT_DISPOSITION).as_deref(), &final_url, mime.as_deref()),
        remote: Remote {
            total,
            ranges,
            // Weak validators do not promise byte equality.
            etag: text(h, header::ETAG).filter(|e| !e.starts_with("W/")),
            modified: text(h, header::LAST_MODIFIED),
        },
        final_url,
        mime,
        closed: !open,
        resp: open.then_some(r),
    })
}

/// True for a piece cut out of a fragmented MP4: without the header at its start nothing can play it.
pub async fn is_fragment(client: &Client, url: &str) -> Result<bool, Error> {
    let mut r = get(client, url, "bytes=0-15".into()).await?;
    let head = timeout(STALL, r.chunk()).await.map_err(|_| Error::Stalled)??.unwrap_or_default();
    Ok(matches!(head.get(4..8), Some(b"moof" | b"mdat" | b"sidx" | b"emsg" | b"styp")))
}

async fn probe_retry(client: &Client, url: &str, cancel: &CancellationToken) -> Result<Probe, Error> {
    let mut n = 0;
    loop {
        let r = tokio::select! {
            _ = cancel.cancelled() => return Err(Error::Paused),
            r = probe(client, url) => r,
        };
        let wait = match &r {
            Err(Error::Throttled { retry_after, .. }) => retry_after.unwrap_or(Duration::from_secs(3)),
            Err(Error::Net(e)) if !e.is_builder() => Duration::from_secs(1 << n),
            Err(Error::Stalled) => Duration::from_secs(1),
            Err(Error::Status(s)) if *s >= 500 => Duration::from_secs(1 << n),
            _ => return r,
        };
        n += 1;
        if n == 5 {
            return r;
        }
        tokio::select! { _ = cancel.cancelled() => return Err(Error::Paused), _ = sleep(wait) => {} }
    }
}

/// Part files owned by a running download, so the same link added twice never shares one.
/// ponytail: per process; the app is single-instance, only a parallel `capy` CLI could collide.
static ACTIVE: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);

struct Reserved(PathBuf);
impl Drop for Reserved {
    fn drop(&mut self) {
        ACTIVE.lock().unwrap().remove(&self.0);
    }
}

/// Connection counts that worked best, per host, for the lifetime of the app.
static BEST: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(Default::default);
/// Hosts that limit how often they may be asked: every request there costs, so ask few, for whole stretches.
static FRUGAL: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// Pick the target path and whatever an earlier run left for it.
fn reserve(req: &Request, p: &Probe) -> Result<(Reserved, Intervals), Error> {
    let name = req.name.as_deref().map(filename::sanitize).unwrap_or_else(|| p.name.clone());
    let mut dir = req.dir.clone();
    if req.categorize {
        dir.push(filename::category(&name));
    }
    std::fs::create_dir_all(&dir)?;
    let wanted = std::path::absolute(dir.join(name))?;
    let mut active = ACTIVE.lock().unwrap();
    if !active.contains(&wanted)
        && !wanted.exists()
        && filename::part_path(&wanted).exists()
        && let Some(j) = Journal::load(&filename::journal_path(&wanted))
    {
        if p.remote.ranges && j.remote.same_file(&p.remote) {
            active.insert(wanted.clone());
            return Ok((Reserved(wanted), j.done));
        }
        if !req.restart {
            return Err(Error::RemoteChanged);
        }
        active.insert(wanted.clone());
        return Ok((Reserved(wanted), Intervals::default()));
    }
    let mut path = filename::unique(&wanted);
    while active.contains(&path) {
        // Reserved but not created yet: create our claim on disk so `unique` moves on.
        std::fs::File::create(filename::part_path(&path))?;
        path = filename::unique(&wanted);
    }
    active.insert(path.clone());
    Ok((Reserved(path), Intervals::default()))
}

/// Where ranges come from.
enum Source {
    Http { urls: Vec<String>, final_url: String, clients: Vec<Client> },
    Ftp(ftp::Server),
    Sftp(sftp::Server),
}

enum Body {
    Http(Response),
    Read(Pin<Box<dyn AsyncRead + Send>>),
}

impl Body {
    async fn chunk(&mut self) -> Result<Option<Bytes>, Error> {
        match self {
            Body::Http(r) => Ok(r.chunk().await?),
            Body::Read(r) => {
                let mut b = BytesMut::with_capacity(64 << 10);
                let n = r.read_buf(&mut b).await.map_err(|e| Error::Remote(e.to_string()))?;
                Ok((n > 0).then(|| b.freeze()))
            }
        }
    }
}

/// A reader together with the session that must outlive it.
pub(crate) struct Hold<H>(pub Pin<Box<dyn AsyncRead + Send>>, #[allow(dead_code)] pub H);
// `H` is only kept alive, never pinned or touched.
impl<H> Unpin for Hold<H> {}
impl<H> AsyncRead for Hold<H> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, b: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        self.0.as_mut().poll_read(cx, b)
    }
}

/// Size and date of something that is not HTTP, with the same retries HTTP gets.
async fn stat<F: Future<Output = Result<(u64, Option<String>), Error>>>(
    f: impl Fn() -> F,
    url: &url::Url,
    cancel: &CancellationToken,
) -> Result<Probe, Error> {
    let mut n = 0;
    let (total, modified) = loop {
        let r = tokio::select! { _ = cancel.cancelled() => return Err(Error::Paused), r = f() => r };
        n += 1;
        match r {
            Err(Error::Remote(_) | Error::Stalled | Error::Throttled { .. }) if n < 4 => {
                sleep(Duration::from_secs(1 << n)).await
            }
            r => break r?,
        }
    };
    Ok(Probe {
        remote: Remote { total: Some(total), ranges: true, etag: None, modified },
        name: filename::choose(None, url.as_str(), None),
        final_url: url.to_string(),
        mime: None,
        closed: false,
        resp: None,
    })
}

/// Probe any link for the "add" dialog.
pub async fn probe_any(req: &Request) -> Result<Probe, Error> {
    let url = url::Url::parse(&req.urls[0]).map_err(|e| Error::Other(e.to_string()))?;
    let c = CancellationToken::new();
    match url.scheme() {
        "ftp" | "ftps" => {
            let s = ftp::Server::new(&url, &req.login)?;
            stat(|| s.stat(), &url, &c).await
        }
        "sftp" => {
            let s = sftp::Server::new(&url, &req.login, req.known_hosts.clone())?;
            stat(|| s.stat(), &url, &c).await
        }
        _ => probe(&clients(req)?[0], url.as_str()).await,
    }
}

pub async fn download(req: &Request, st: &Arc<Stats>, cancel: &CancellationToken) -> Result<PathBuf, Error> {
    let url = req.urls.first().ok_or_else(|| Error::Other("no URL".into()))?;
    let parsed = url::Url::parse(url).map_err(|e| Error::Other(e.to_string()))?;
    // Servers of these kinds rarely allow more sessions than this.
    let few = req.max_conns.clamp(1, 8);
    let (source, mut p, max) = match parsed.scheme() {
        "ftp" | "ftps" => {
            let s = ftp::Server::new(&parsed, &req.login)?;
            let p = stat(|| s.stat(), &parsed, cancel).await?;
            (Source::Ftp(s), p, few)
        }
        "sftp" => {
            let s = sftp::Server::new(&parsed, &req.login, req.known_hosts.clone())?;
            let p = stat(|| s.stat(), &parsed, cancel).await?;
            (Source::Sftp(s), p, few)
        }
        _ => {
            let clients = clients(req)?;
            let p = probe_retry(&clients[0], url, cancel).await?;
            (Source::Http { urls: req.urls.clone(), final_url: p.final_url.clone(), clients }, p, req.max_conns.max(1))
        }
    };
    let (target, done) = reserve(req, &p)?;
    let path = target.0.clone();
    st.total.store(p.remote.total.unwrap_or(0), Relaxed);
    st.resumable.store(p.remote.ranges, Relaxed);
    *st.path.lock().unwrap() = Some(path.clone());
    if let (Some(total), Some(free)) = (p.remote.total, platform::free_space(path.parent().unwrap())) {
        let needed = total.saturating_sub(done.total());
        if needed > free {
            return Err(Error::DiskFull { needed, free });
        }
    }
    let _awake = platform::KeepAwake::new();
    let part = filename::part_path(&path);
    let resp = p.resp.take();
    match (p.remote.total, source) {
        (Some(total), source) if p.remote.ranges => {
            ranged(req, source, max, &p, resp, &path, total, done, st, cancel).await?
        }
        (_, Source::Http { clients, .. }) => single(req, &clients[0], &p, resp, &part, st, cancel).await?,
        _ => unreachable!("FTP and SFTP always report ranges"),
    }
    let hash_ok = match &req.sha256 {
        Some(want) => verify(&part, want).await,
        None => Ok(()),
    };
    if hash_ok.is_err() {
        // Bad bytes must not be resumed into a "valid" file.
        let _ = std::fs::remove_file(filename::journal_path(&path));
        hash_ok?;
    }
    // Something may have taken the name while we were downloading.
    let fin = if path.exists() {
        let dir = path.parent().unwrap();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        (1..).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|c| !c.exists()).unwrap()
    } else {
        path.clone()
    };
    std::fs::rename(&part, &fin)?;
    let _ = std::fs::remove_file(filename::journal_path(&path));
    // FAT/exFAT have no alternate streams; the download itself is still fine.
    let _ = platform::mark_of_the_web(&fin, url);
    *st.path.lock().unwrap() = Some(fin.clone());
    Ok(fin)
}

async fn verify(part: &Path, want: &str) -> Result<(), Error> {
    let part = part.to_owned();
    let actual = tokio::task::spawn_blocking(move || -> Result<String, Error> {
        let mut f = std::fs::File::open(part)?;
        let (mut h, mut buf) = (Sha256::new(), vec![0; 1 << 20]);
        loop {
            match std::io::Read::read(&mut f, &mut buf)? {
                0 => break,
                n => h.update(&buf[..n]),
            }
        }
        Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
    })
    .await
    .map_err(|e| Error::Other(e.to_string()))??;
    if actual.eq_ignore_ascii_case(want.trim()) {
        return Ok(());
    }
    Err(Error::Checksum { expected: want.trim().to_lowercase(), actual })
}

/// Collects received bytes into write buffers for one contiguous stretch of the file.
struct Sink<'a> {
    disk: &'a Disk,
    buf: Option<crate::disk::Buf>,
    waited: &'a AtomicU64,
}

impl Sink<'_> {
    async fn push(&mut self, mut off: u64, mut data: &[u8]) {
        while !data.is_empty() {
            if self.buf.is_none() {
                let t = Instant::now();
                self.buf = Some(self.disk.buffer(off).await);
                self.waited.fetch_add(t.elapsed().as_micros() as u64, Relaxed);
            }
            let b = self.buf.as_mut().unwrap();
            let n = data.len().min(self.disk.buf_size - b.data.len());
            b.data.extend_from_slice(&data[..n]);
            (off, data) = (off + n as u64, &data[n..]);
            if b.data.len() == self.disk.buf_size || b.born.elapsed() > Duration::from_secs(2) {
                self.flush();
            }
        }
    }

    fn flush(&mut self) {
        if let Some(b) = self.buf.take() {
            self.disk.submit(b);
        }
    }
}

// Whatever ends a connection, bytes already counted in the plan must reach the disk.
impl Drop for Sink<'_> {
    fn drop(&mut self) {
        self.flush();
    }
}

async fn next_chunk(r: &mut Body, cancel: &CancellationToken) -> Result<Option<Bytes>, Error> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(Error::Paused),
        c = timeout(STALL, r.chunk()) => Ok(c.map_err(|_| Error::Stalled)??),
    }
}

/// No range support: one stream, and a failure means starting over.
async fn single(
    req: &Request,
    client: &Client,
    p: &Probe,
    mut resp: Option<Response>,
    part: &Path,
    st: &Stats,
    cancel: &CancellationToken,
) -> Result<(), Error> {
    let waited = AtomicU64::new(0);
    st.active.lock().unwrap().clear();
    st.heads.lock().unwrap().clear();
    let mut tries = 0;
    loop {
        let run = async {
            let mut r = match resp.take() {
                Some(r) => Body::Http(r),
                None => {
                    let r = timeout(HEADER_TIMEOUT, client.get(&req.urls[0]).send()).await.map_err(|_| Error::Stalled)??;
                    check_status(&r)?;
                    Body::Http(r)
                }
            };
            let disk = Disk::open(part, None, Intervals::default(), 4)?;
            st.conns.store(1, Relaxed);
            st.done.store(0, Relaxed);
            let mut off = 0;
            let res = async {
                let mut sink = Sink { disk: &disk, buf: None, waited: &waited };
                while let Some(c) = next_chunk(&mut r, cancel).await? {
                    if disk.failed() {
                        break;
                    }
                    req.limiter.take(c.len()).await;
                    sink.push(off, &c).await;
                    off += c.len() as u64;
                    st.received.fetch_add(c.len() as u64, Relaxed);
                    st.done.store(disk.written(), Relaxed);
                }
                Ok::<_, Error>(())
            }
            .await;
            let done = tokio::task::block_in_place(|| disk.close())?;
            res?;
            st.done.store(done.total(), Relaxed);
            match p.remote.total {
                Some(t) if t != off => Err(Error::Truncated),
                _ => Ok(()),
            }
        };
        let res = run.await;
        st.conns.store(0, Relaxed);
        tries += 1;
        match res {
            Err(Error::Net(_) | Error::Stalled | Error::Truncated | Error::Throttled { .. }) if tries < 5 => {
                tokio::select! {
                    _ = cancel.cancelled() => return Err(Error::Paused),
                    _ = sleep(Duration::from_secs(1 << tries)) => {}
                }
            }
            res => {
                if res.is_err() {
                    // Not resumable, so the partial file is worthless.
                    let _ = std::fs::remove_file(part);
                }
                return res;
            }
        }
    }
}

struct Ctx {
    source: Source,
    remote: Remote,
    total: u64,
    plan: Mutex<Plan>,
    disk: Disk,
    st: Arc<Stats>,
    limiter: Arc<Limiter>,
    cancel: CancellationToken,
    target: AtomicUsize,
    conns: AtomicUsize,
    /// Average bytes/s per connection, for spotting laggards.
    avg: AtomicU64,
    slow_budget: AtomicU32,
    fails: AtomicU32,
    throttled: Mutex<Option<Instant>>,
    /// No new connections before this moment.
    not_before: Mutex<Instant>,
    /// Connections that really deliver data.
    streaming: AtomicUsize,
    waited: AtomicU64,
    fatal: Mutex<Option<Error>>,
    stop: AtomicBool,
    host: String,
    /// The server turned requests away: no more splitting, and each new request asks for everything after its start.
    frugal: AtomicBool,
    /// Longest range one request may ask for.
    stretch: Option<u64>,
}

#[allow(clippy::too_many_arguments)]
async fn ranged(
    req: &Request,
    source: Source,
    max: usize,
    p: &Probe,
    resp: Option<Response>,
    path: &Path,
    total: u64,
    done: Intervals,
    st: &Arc<Stats>,
    cancel: &CancellationToken,
) -> Result<(), Error> {
    let journal = filename::journal_path(path);
    let save = {
        let remote = p.remote.clone();
        move |done: Intervals| Journal { remote: remote.clone(), done }.save(&journal)
    };
    let missing = done.missing(total);
    let host = host_of(&p.final_url);
    let disk = Disk::open(&filename::part_path(path), Some(total), done.clone(), max)?;
    save(done.clone())?;
    let ctx = Arc::new(Ctx {
        source,
        remote: p.remote.clone(),
        total,
        plan: Mutex::new(Plan::new(&missing)),
        disk,
        st: st.clone(),
        limiter: req.limiter.clone(),
        cancel: cancel.clone(),
        // One stream until more prove faster: a near server often fills the line with one, and some count every request.
        target: AtomicUsize::new(BEST.lock().unwrap().get(&host).copied().unwrap_or(1).clamp(1, max)),
        conns: AtomicUsize::new(0),
        avg: AtomicU64::new(0),
        slow_budget: AtomicU32::new(64),
        fails: AtomicU32::new(0),
        throttled: Mutex::new(None),
        not_before: Mutex::new(Instant::now()),
        streaming: AtomicUsize::new(0),
        waited: AtomicU64::new(0),
        fatal: Mutex::new(None),
        stop: AtomicBool::new(false),
        frugal: AtomicBool::new(FRUGAL.lock().unwrap().contains(&host)),
        stretch: p.closed.then_some(STRETCH),
        host,
    });

    *st.active.lock().unwrap() = missing.clone();
    let started = Instant::now();
    let mut workers = JoinSet::new();
    // The probe's body already streams from byte 0; use it if that byte is still needed.
    if let (Some(r), Some(&(0, _))) = (resp, missing.first()) {
        let seg = ctx.plan.lock().unwrap().claim(true).unwrap();
        ctx.conns.fetch_add(1, Relaxed);
        workers.spawn(worker(ctx.clone(), 0, seg, Some(r)));
    }
    let mut spawned = 1;
    let mut tune = Tuner::default();
    let mut saved = Instant::now();
    let mut saving: Option<tokio::task::JoinHandle<_>> = None;
    loop {
        if !cancel.is_cancelled() && !ctx.stop.load(Relaxed) {
            let open = Instant::now() >= *ctx.not_before.lock().unwrap();
            while open && ctx.conns.load(Relaxed) < ctx.target.load(Relaxed) {
                let Some(seg) = ctx.claim() else { break };
                ctx.conns.fetch_add(1, Relaxed);
                workers.spawn(worker(ctx.clone(), spawned, seg, None));
                spawned += 1;
            }
        }
        // No workers is also what a pause between attempts looks like.
        let over = cancel.is_cancelled() || ctx.stop.load(Relaxed) || ctx.plan.lock().unwrap().finished();
        if workers.is_empty() && over {
            break;
        }
        tokio::select! {
            Some(r) = workers.join_next() => if let Err(e) = r {
                ctx.fail(Error::Other(e.to_string()));
            },
            _ = sleep(Duration::from_millis(100)) => {}
        }
        if ctx.disk.failed() {
            ctx.stop.store(true, Relaxed);
        }
        tune.tick(&ctx, max);
        st.conns.store(ctx.conns.load(Relaxed) as u32, Relaxed);
        st.done.store(ctx.disk.written(), Relaxed);
        {
            let plan = ctx.plan.lock().unwrap();
            *st.active.lock().unwrap() = plan.pending();
            *st.heads.lock().unwrap() = plan.heads();
        }
        if saved.elapsed() > CHECKPOINT && saving.as_ref().is_none_or(|h| h.is_finished()) {
            saved = Instant::now();
            let (cp, save) = (ctx.disk.checkpointer(), save.clone());
            // A failed checkpoint only costs resume granularity; real disk errors surface in `close`.
            saving = Some(tokio::task::spawn_blocking(move || cp.flush().and_then(save)));
        }
    }
    if let Some(h) = saving {
        // A late checkpoint must not overwrite the final journal.
        let _ = h.await;
    }
    st.conns.store(0, Relaxed);
    let best = ctx.target.load(Relaxed);
    if started.elapsed() > Duration::from_secs(5) {
        BEST.lock().unwrap().insert(ctx.host.clone(), best);
    }
    let ctx = Arc::into_inner(ctx).expect("all workers joined");
    let done = tokio::task::block_in_place(|| ctx.disk.close())?;
    st.done.store(done.total(), Relaxed);
    // Between two attempts the picture stays what is really on disk.
    *st.active.lock().unwrap() = done.missing(total);
    st.heads.lock().unwrap().clear();
    if done.0 == [(0, total)] || total == 0 {
        return Ok(());
    }
    save(done)?;
    if let Some(e) = ctx.fatal.into_inner().unwrap() {
        return Err(e);
    }
    Err(if cancel.is_cancelled() { Error::Paused } else { Error::Truncated })
}

/// What is remembered per server: a name with its port, since two services can share a name.
fn host_of(u: &str) -> String {
    url::Url::parse(u)
        .ok()
        .and_then(|u| Some(format!("{}:{}", u.host_str()?, u.port_or_known_default().unwrap_or(0))))
        .unwrap_or_default()
}

impl Ctx {
    fn claim(&self) -> Option<usize> {
        self.plan.lock().unwrap().claim(!self.frugal.load(Relaxed))
    }

    fn fail(&self, e: Error) {
        self.fatal.lock().unwrap().get_or_insert(e);
        self.stop.store(true, Relaxed);
    }

    /// Open the range `pos..end`; `n` rotates mirrors, network cards and the redirect target.
    async fn open(&self, n: usize, pos: u64, end: u64) -> Result<Body, Error> {
        let (urls, final_url, clients) = match &self.source {
            Source::Ftp(s) => return Ok(Body::Read(s.open(pos).await?)),
            Source::Sftp(s) => return Ok(Body::Read(s.open(pos).await?)),
            Source::Http { urls, final_url, clients } => (urls, final_url, clients),
        };
        let i = n % urls.len();
        // Skip the redirect hop, but fall back to the original link in case the target expired.
        let url = if i == 0 && (n / urls.len()).is_multiple_of(2) { final_url } else { &urls[i] };
        let r = get(&clients[n % clients.len()], url, format!("bytes={pos}-{}", end - 1)).await?;
        match (r.status(), content_range(r.headers())) {
            (StatusCode::PARTIAL_CONTENT, Some((s, _, Some(t)))) => {
                if t != self.total {
                    return Err(if i == 0 { Error::RemoteChanged } else { Error::BadRange });
                }
                if s != pos {
                    return Err(Error::BadRange);
                }
            }
            _ => return Err(Error::BadRange),
        }
        // Mirrors have their own validators; only compare like with like.
        if i == 0 {
            let etag = text(r.headers(), header::ETAG).filter(|e| !e.starts_with("W/"));
            let modified = text(r.headers(), header::LAST_MODIFIED);
            let now = Remote { total: Some(self.total), ranges: true, etag, modified };
            if !self.remote.same_file(&now) {
                return Err(Error::RemoteChanged);
            }
        }
        Ok(Body::Http(r))
    }

    /// The server refused a connection: wait before the next one, give up only if none works at all.
    fn back_off(&self, e: Error) {
        let now = Instant::now();
        let mut gate = self.not_before.lock().unwrap();
        // One burst of refusals counts once.
        let mut n = self.fails.load(Relaxed);
        if now >= *gate && self.streaming.load(Relaxed) == 0 {
            n = self.fails.fetch_add(1, Relaxed) + 1;
        }
        if matches!(e, Error::Throttled { .. }) && !self.frugal.swap(true, Relaxed) {
            FRUGAL.lock().unwrap().insert(self.host.clone());
        }
        let wait = match &e {
            Error::Throttled { retry_after: Some(d), .. } => *d,
            Error::Throttled { .. } => Duration::from_secs(1 << n.min(3)),
            _ => Duration::from_secs(1),
        };
        *gate = (*gate).max(now + wait);
        *self.throttled.lock().unwrap() = Some(*gate);
        drop(gate);
        if n >= MAX_FAILS {
            self.fail(e);
        }
    }

    fn halted(&self) -> bool {
        self.stop.load(Relaxed) || self.cancel.is_cancelled()
    }
}

/// Grow the connection count while that still buys throughput, back off when the server objects.
struct Tuner {
    at: Instant,
    bytes: u64,
    waited: u64,
    base: f64,
    prev: usize,
    hold: Instant,
    /// Looks without a gain in a row; new connections need a few round trips to show up.
    flat: u32,
    settled: bool,
    /// The server objected before: from now on grow one at a time, after longer and longer pauses.
    pause: u64,
    /// The rate at the previous look.
    last: f64,
    /// Each stream is held to a speed of its own by the server.
    capped: bool,
}

impl Default for Tuner {
    fn default() -> Self {
        let now = Instant::now();
        Tuner { at: now, bytes: 0, waited: 0, base: 0.0, prev: 0, hold: now, flat: 0, settled: false, pause: 0, last: 0.0, capped: false }
    }
}

impl Tuner {
    fn tick(&mut self, ctx: &Ctx, max: usize) {
        let dt = self.at.elapsed().as_secs_f64();
        // Ramp up quickly, then look rarely.
        if dt < if self.settled { 1.0 } else { 0.4 } {
            return;
        }
        let bytes = ctx.st.received.load(Relaxed);
        let rate = (bytes - self.bytes) as f64 / dt;
        let waited = ctx.waited.load(Relaxed);
        let conns = ctx.conns.load(Relaxed).max(1);
        let blocked = (waited - self.waited) as f64 / 1e6 / dt / conns as f64;
        (self.at, self.bytes, self.waited) = (Instant::now(), bytes, waited);
        ctx.avg.store((rate / conns as f64) as u64, Relaxed);
        // A new connection speeds up for seconds on a long path (TCP slow start). Judged while it climbs, that looks
        // like the gain of more connections, and splitting its work only starts more climbs: wait for the level.
        let climbing = rate > self.last * 1.25;
        self.last = rate;
        // A test costs a split and a fresh climb; with little left it cannot pay that back.
        let left = ctx.total.saturating_sub(ctx.disk.written()) as f64 / rate.max(1.0);

        let mut target = ctx.target.load(Relaxed);
        let throttled = ctx.throttled.lock().unwrap().take();
        let mut limit = *ctx.st.bottleneck.lock().unwrap();
        if let Some(until) = throttled {
            // What already works, works: keep those connections instead of closing them too.
            target = ctx.streaming.load(Relaxed).max(1);
            self.pause = (self.pause * 2).clamp(5, 60);
            self.hold = until.max(Instant::now() + Duration::from_secs(self.pause));
            // Replacing a slow connection would need a request the server may refuse.
            ctx.slow_budget.store(0, Relaxed);
            (self.base, self.prev) = (rate, target);
            (self.flat, self.settled) = (0, true);
            limit = Bottleneck::Server;
        } else if blocked > 0.3 {
            limit = Bottleneck::Disk; // more connections would only queue up behind it
        } else if Instant::now() >= self.hold && conns >= target && (self.capped || !climbing) && left > 2.0 {
            if rate > self.base * 1.05 {
                // A doubling that almost doubled the rate: the server caps each stream, new ones reach that cap at
                // once, and there is no climb to wait for any more.
                self.capped |= self.base > 0.0 && rate > self.base * 1.7;
                (self.base, self.prev) = (rate, target);
                (self.flat, self.settled) = (0, false);
                target = match target {
                    t if self.pause > 0 => t + 1,
                    t if t < 64 => t * 2,
                    t => t * 3 / 2,
                }
                .min(max);
                // Still scaling at the cap: the server limits each connection.
                limit = if target == max { Bottleneck::Server } else { Bottleneck::Unknown };
            } else if !self.settled && self.flat < 2 {
                self.flat += 1;
            } else {
                (self.flat, self.settled) = (0, true);
                // The last step bought nothing: undo it, look again later in case the network changed.
                target = self.prev.max(1);
                self.base = rate * 0.9;
                self.hold = Instant::now() + Duration::from_secs(15);
                limit = Bottleneck::Network;
            }
        }
        ctx.target.store(target, Relaxed);
        ctx.st.target.store(target as u32, Relaxed);
        *ctx.st.bottleneck.lock().unwrap() = limit;
    }
}

struct Live<'a>(&'a AtomicUsize);
impl Drop for Live<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

async fn worker(ctx: Arc<Ctx>, id: usize, mut seg: usize, mut resp: Option<Response>) {
    let mut attempt = 0;
    loop {
        let r = fetch(&ctx, id + attempt, seg, resp.take()).await;
        ctx.plan.lock().unwrap().release(seg);
        let wait = match r {
            Ok(()) => Duration::ZERO,
            Err(Error::Paused) => break,
            Err(Error::Slow) => {
                attempt += 1;
                Duration::ZERO
            }
            Err(Error::RemoteChanged) => {
                ctx.fail(Error::RemoteChanged);
                break;
            }
            Err(e) => {
                let refused = match &e {
                    Error::Throttled { .. } | Error::BadRange | Error::Remote(_) => true,
                    Error::Net(n) => n.is_connect(),
                    _ => false,
                };
                if refused {
                    // Too many of us. Leave; the controller opens a replacement when it makes sense.
                    ctx.back_off(e);
                    break;
                }
                attempt += 1;
                let fails = ctx.fails.fetch_add(1, Relaxed) + 1;
                let max = if matches!(e, Error::Status(400..500)) { 6 } else { MAX_FAILS };
                if fails >= max + ctx.conns.load(Relaxed) as u32 {
                    ctx.fail(e);
                    break;
                }
                Duration::from_millis(200 << fails.min(6))
            }
        };
        if ctx.halted() || ctx.conns.load(Relaxed) > ctx.target.load(Relaxed) {
            break;
        }
        if !wait.is_zero() {
            tokio::select! { _ = ctx.cancel.cancelled() => break, _ = sleep(wait) => {} }
            if ctx.halted() {
                break;
            }
        }
        // A server that asked for a pause gets it; the controller opens a connection again when it ends.
        if Instant::now() < *ctx.not_before.lock().unwrap() {
            break;
        }
        match ctx.claim() {
            Some(s) => seg = s,
            None => break,
        }
    }
    ctx.conns.fetch_sub(1, Relaxed);
}

async fn fetch(ctx: &Ctx, n: usize, seg: usize, resp: Option<Response>) -> Result<(), Error> {
    let (pos, end) = ctx.plan.lock().unwrap().range(seg);
    if pos >= end {
        return Ok(());
    }
    let fresh = resp.is_none();
    // Asking up to the end of the file lets this one response run on through every free piece after it.
    let ask = if ctx.frugal.load(Relaxed) { ctx.total } else { end };
    let ask = ctx.stretch.map_or(ask, |s| ask.min(pos + s));
    let mut r = match resp {
        Some(r) => Body::Http(r),
        None => tokio::select! {
            _ = ctx.cancel.cancelled() => return Err(Error::Paused),
            r = ctx.open(n, pos, ask) => r?,
        },
    };
    let bounded = fresh && matches!(ctx.source, Source::Http { .. });
    ctx.plan.lock().unwrap().grant(seg, if bounded { ask } else { ctx.total });
    ctx.streaming.fetch_add(1, Relaxed);
    let _live = Live(&ctx.streaming);
    let mut sink = Sink { disk: &ctx.disk, buf: None, waited: &ctx.waited };
    let (mut t0, mut got) = (Instant::now(), 0u64);
    loop {
        let Some(c) = next_chunk(&mut r, &ctx.cancel).await? else {
            // A stretch delivered in full: the worker asks for the next one.
            let whole = bounded && ctx.plan.lock().unwrap().range(seg).0 >= ask;
            return if whole { Ok(()) } else { Err(Error::Truncated) };
        };
        ctx.limiter.take(c.len()).await;
        let (off, n, left) = {
            let mut plan = ctx.plan.lock().unwrap();
            let (off, n) = plan.take(seg, c.len() as u64);
            let (pos, end) = plan.range(seg);
            (off, n, end - pos)
        };
        sink.push(off, &c[..n as usize]).await;
        ctx.st.received.fetch_add(n, Relaxed);
        ctx.fails.store(0, Relaxed);
        got += n;
        if left == 0 {
            return Ok(());
        }
        if ctx.halted() {
            return Err(Error::Paused);
        }
        let dt = t0.elapsed().as_secs_f64();
        if dt > 5.0 {
            let slow = (got as f64 / dt) * 8.0 < ctx.avg.load(Relaxed) as f64;
            let budget = |b: u32| b.checked_sub(1);
            if slow && left > 2 << 20 && ctx.slow_budget.fetch_update(Relaxed, Relaxed, budget).is_ok() {
                return Err(Error::Slow);
            }
            (t0, got) = (Instant::now(), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_forms() {
        let parse = |s: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::CONTENT_RANGE, s.parse().unwrap());
            content_range(&h)
        };
        assert_eq!(parse("bytes 5-9/100"), Some((5, 9, Some(100))));
        assert_eq!(parse("bytes 0-9/*"), Some((0, 9, None)));
        assert_eq!(parse("bytes */0"), Some((0, 0, Some(0))));
        assert_eq!(parse("items 0-1/2"), None);
        assert_eq!(parse("bytes x-1/2"), None);
    }
}
