//! Misbehaving range server for tests and benchmarks.
//! `cargo run --example testserver -- size=1073741824 latency=100 rate=2000000`
//! Every option can also be a query parameter: `/f.bin?drop=200000`.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Contents at `off`: differs at every 8-byte word, so a misplaced block can never go unnoticed.
pub fn fill(off: u64, out: &mut [u8]) {
    let word = |i: u64| (i.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15)).to_le_bytes();
    let mut i = 0;
    while i < out.len() {
        let at = off + i as u64;
        let w = word(at / 8);
        let skip = (at % 8) as usize;
        let n = (8 - skip).min(out.len() - i);
        out[i..i + n].copy_from_slice(&w[skip..skip + n]);
        i += n;
    }
}

#[derive(Default)]
pub struct State {
    pub requests: AtomicUsize,
    pub open: AtomicUsize,
    pub peak: AtomicUsize,
    pub sent: AtomicU64,
    /// Targets already served, for one-time links.
    pub served: Mutex<std::collections::HashSet<String>>,
    /// Who connected.
    pub peers: Mutex<std::collections::HashSet<std::net::IpAddr>>,
    /// Token bucket for `rps`.
    pub bucket: Mutex<Option<(Instant, f64)>>,
    /// Fixed answers by path.
    pub files: Mutex<HashMap<String, Vec<u8>>>,
    /// Overrides for the next requests, changeable while a test runs.
    pub opts: Mutex<HashMap<String, String>>,
}

pub async fn start(port: u16, opts: HashMap<String, String>) -> (u16, Arc<State>) {
    let l = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    let port = l.local_addr().unwrap().port();
    let st = Arc::new(State { opts: Mutex::new(opts), ..Default::default() });
    let st2 = st.clone();
    tokio::spawn(async move {
        while let Ok((s, from)) = l.accept().await {
            let st = st2.clone();
            st.peers.lock().unwrap().insert(from.ip());
            tokio::spawn(async move {
                let _ = serve(s, &st).await;
            });
        }
    });
    (port, st)
}

struct Open<'a>(&'a State);
impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, SeqCst);
    }
}

async fn serve(mut s: TcpStream, st: &State) -> std::io::Result<()> {
    s.set_nodelay(true)?;
    let mut head = Vec::new();
    loop {
        head.clear();
        while !head.ends_with(b"\r\n\r\n") {
            let mut b = [0];
            if s.read(&mut b).await? == 0 {
                return Ok(());
            }
            head.push(b[0]);
        }
        let text = String::from_utf8_lossy(&head).into_owned();
        let target = text.split(' ').nth(1).unwrap_or("/").to_string();
        let (path, query) = target.split_once('?').unwrap_or((&target, ""));
        let mut o = st.opts.lock().unwrap().clone();
        for kv in query.split('&') {
            if let Some((k, v)) = kv.split_once('=') {
                o.insert(k.into(), v.into());
            }
        }
        let num = |k: &str| o.get(k).and_then(|v| v.parse::<u64>().ok());
        let size = num("size").unwrap_or(8 << 20);
        let nth = st.requests.fetch_add(1, SeqCst) as u64;
        let now = st.open.fetch_add(1, SeqCst) + 1;
        let _open = Open(st);
        st.peak.fetch_max(now, SeqCst);
        if let Some(ms) = num("latency") {
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
        let file = st.files.lock().unwrap().get(path).cloned();
        if let Some(b) = file {
            s.write_all(format!("HTTP/1.1 200 OK
Content-Length: {}

", b.len()).as_bytes()).await?;
            s.write_all(&b).await?;
            continue;
        }
        // `flaky=3`: every third request fails with a 500.
        let flaky = num("flaky").is_some_and(|n| nth % n == n - 1);
        // `maxconn=4`: a fifth concurrent request gets 429.
        let busy = num("maxconn").is_some_and(|n| now as u64 > n);
        if let Some(loc) = o.get("redirect") {
            let r = format!("HTTP/1.1 302 Found\r\nLocation: {loc}\r\nContent-Length: 0\r\n\r\n");
            s.write_all(r.as_bytes()).await?;
            continue;
        }
        // `rps=2`: more than two requests a second (burst of four) get 429 without Retry-After.
        // `every=10`: one request per ten seconds (burst of four), refused with `Retry-After: 10`.
        let every = num("every");
        if let Some(per_sec) = num("rps").map(|r| r as f64).or(every.map(|e| 1.0 / e as f64)) {
            let ok = {
                let mut b = st.bucket.lock().unwrap();
                let (at, left) = b.unwrap_or((Instant::now(), 4.0));
                let left = (left + at.elapsed().as_secs_f64() * per_sec).min(4.0);
                *b = Some((Instant::now(), if left >= 1.0 { left - 1.0 } else { left }));
                left >= 1.0
            };
            if !ok {
                let wait = every.map(|e| format!("Retry-After: {e}\r\n")).unwrap_or_default();
                s.write_all(format!("HTTP/1.1 429 Too Many Requests\r\n{wait}Content-Length: 0\r\n\r\n").as_bytes()).await?;
                continue;
            }
        }
        // `once=1`: the link works a single time.
        if o.contains_key("once") && !st.served.lock().unwrap().insert(target.clone()) {
            s.write_all(b"HTTP/1.1 403 Forbidden
Content-Length: 0

").await?;
            continue;
        }
        if flaky || busy {
            let code = if busy { "429 Too Many Requests\r\nRetry-After: 1" } else { "500 Oops" };
            s.write_all(format!("HTTP/1.1 {code}\r\nContent-Length: 0\r\n\r\n").as_bytes()).await?;
            continue;
        }
        let range = text.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("range").then(|| v.trim().strip_prefix("bytes=")?.split_once('-'))?
                .map(|(a, b)| (a.parse::<u64>().unwrap(), b.parse::<u64>().unwrap_or(u64::MAX)))
        });
        // `closed=1`: a range without an end, or none, is refused; `longest=N`: so is one over N bytes
        // (Bilibili's Akamai copy, about 60 MiB).
        let long = |(a, b): (u64, u64)| b == u64::MAX || num("longest").is_some_and(|l| b - a + 1 > l);
        if o.contains_key("closed") && range.is_none_or(long) {
            s.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").await?;
            continue;
        }
        let mut extra = format!("ETag:\"{}\"\r\n", o.get("etag").map(String::as_str).unwrap_or("v1"));
        if let Some(d) = o.get("disposition") {
            extra += &format!("Content-Disposition: {d}\r\n");
        }
        let (mut at, end) = match range {
            Some(_) if o.contains_key("norange") => (0, size),
            Some((a, _)) if a >= size => {
                let r = format!("HTTP/1.1 416 No\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\n\r\n");
                s.write_all(r.as_bytes()).await?;
                continue;
            }
            Some((a, b)) => (a, b.saturating_add(1).min(size)),
            None => (0, size),
        };
        let partial = range.is_some() && !o.contains_key("norange");
        let chunked = o.contains_key("chunked");
        let mut h = String::from(if partial { "HTTP/1.1 206 Partial Content\r\n" } else { "HTTP/1.1 200 OK\r\n" });
        if partial {
            // `lie=1`: claim a range other than the one requested, except for the probe.
            let shift = if o.contains_key("lie") && at > 0 { 1 } else { 0 };
            h += &format!("Content-Range: bytes {}-{}/{size}\r\n", at - shift, end - 1);
        }
        h += &if chunked { "Transfer-Encoding: chunked\r\n".into() } else { format!("Content-Length: {}\r\n", end - at) };
        s.write_all(format!("{h}{extra}Content-Type: application/octet-stream\r\n\r\n").as_bytes()).await?;
        if path == "/head" {
            continue;
        }
        let mut sent = 0u64;
        let t0 = Instant::now();
        // `slowfirst=1`: the first request for a target crawls, later ones are normal.
        let crawl = o.contains_key("slowfirst") && st.served.lock().unwrap().insert(target.clone());
        let rate = if crawl { Some(5_000) } else { num("rate") };
        // Windows timers tick every 15.6 ms: small pieces would cap the rate far below what was asked for.
        let mut buf = vec![0; rate.map_or(256 << 10, |r| (r / 20).clamp(1 << 10, 256 << 10) as usize)];
        while at < end {
            // `drop=N`: cut the connection after N bytes. `stall=N`: go silent instead.
            if num("drop").is_some_and(|n| sent >= n) {
                return Ok(());
            }
            if num("stall").is_some_and(|n| sent >= n) && nth == 0 {
                tokio::time::sleep(Duration::from_secs(600)).await;
            }
            let n = (buf.len() as u64).min(end - at) as usize;
            if !o.contains_key("zero") {
                fill(at, &mut buf[..n]);
            }
            if chunked {
                s.write_all(format!("{n:x}\r\n").as_bytes()).await?;
            }
            s.write_all(&buf[..n]).await?;
            if chunked {
                s.write_all(b"\r\n").await?;
            }
            (at, sent) = (at + n as u64, sent + n as u64);
            st.sent.fetch_add(n as u64, SeqCst);
            if let Some(r) = rate {
                let due = Duration::from_secs_f64(sent as f64 / r as f64);
                tokio::time::sleep(due.saturating_sub(t0.elapsed())).await;
            }
        }
        if chunked {
            s.write_all(b"0\r\n\r\n").await?;
        }
    }
}

#[allow(dead_code)]
#[tokio::main]
async fn main() {
    let opts: HashMap<_, _> =
        std::env::args().skip(1).filter_map(|a| a.split_once('=').map(|(k, v)| (k.into(), v.into()))).collect();
    let port = opts.get("port").and_then(|p: &String| p.parse().ok()).unwrap_or(8099);
    let (port, st) = start(port, opts).await;
    println!("http://127.0.0.1:{port}/f.bin");
    tokio::signal::ctrl_c().await.unwrap();
    println!("requests {} peak {}", st.requests.load(SeqCst), st.peak.load(SeqCst));
}
