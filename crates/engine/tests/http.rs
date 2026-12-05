#[path = "../examples/testserver.rs"]
#[allow(dead_code)]
mod server;

use capy_engine::{CancellationToken, Error, Stats, http};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::Ordering::*};
use std::time::Duration;

const MB: u64 = 1 << 20;

struct Dir(PathBuf);
impl Dir {
    fn new(n: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("capy-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn files(&self) -> Vec<String> {
        let mut v: Vec<_> =
            std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn opts(kv: &[(&str, &str)]) -> HashMap<String, String> {
    kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

async fn run(url: &str, dir: &Dir) -> Result<PathBuf, Error> {
    http::download(&http::Request::new(url, &dir.0), &Arc::default(), &CancellationToken::new()).await
}

fn check(p: &Path, size: u64) {
    let got = std::fs::read(p).unwrap();
    assert_eq!(got.len() as u64, size);
    let mut want = vec![0; got.len()];
    server::fill(0, &mut want);
    assert!(got == want, "content differs at byte {:?}", got.iter().zip(&want).position(|(a, b)| a != b));
}

#[tokio::test(flavor = "multi_thread")]
async fn good_servers() {
    for (i, (kv, size)) in [
        (vec![], 40 * MB),
        (vec![("flaky", "4")], 40 * MB),
        (vec![("closed", "1"), ("longest", "62914560")], 100 * MB),
        (vec![("drop", "300000")], 8 * MB),
        (vec![("norange", "1")], 5 * MB),
        (vec![("norange", "1"), ("chunked", "1")], 5 * MB),
        (vec![("chunked", "1")], 5 * MB),
        (vec![], 1),
        (vec![], 0),
    ]
    .into_iter()
    .enumerate()
    {
        let d = Dir::new(&format!("good{i}"));
        let mut o = opts(&kv);
        o.insert("size".into(), size.to_string());
        let (port, _) = server::start(0, o).await;
        let p = run(&format!("http://127.0.0.1:{port}/f.bin"), &d).await.unwrap_or_else(|e| panic!("{kv:?}: {e}"));
        check(&p, size);
        assert_eq!(d.files(), ["f.bin"], "{kv:?}: leftovers");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn rate_limited_server_still_completes_with_fewer_connections() {
    let d = Dir::new("429");
    let (port, st) = server::start(0, opts(&[("size", "12582912"), ("maxconn", "3"), ("rate", "3000000")])).await;
    check(&run(&format!("http://127.0.0.1:{port}/f.bin"), &d).await.unwrap(), 12 * MB);
    assert!(st.requests.load(SeqCst) < 120, "hammered the server: {}", st.requests.load(SeqCst));
}

/// A request-rate limit without Retry-After (seen on a real mirror): never slower than one plain stream.
#[tokio::test(flavor = "multi_thread")]
async fn request_rate_limit_is_not_slower_than_one_stream() {
    let d = Dir::new("rps");
    let (port, st) = server::start(0, opts(&[("size", "20971520"), ("rps", "1"), ("rate", "2000000")])).await;
    let t = std::time::Instant::now();
    check(&run(&format!("http://127.0.0.1:{port}/f.bin"), &d).await.unwrap(), 20 * MB);
    assert!(t.elapsed() < Duration::from_secs(11), "{:?}", t.elapsed());
    assert!(st.requests.load(SeqCst) < 60, "hammered the server: {}", st.requests.load(SeqCst));
}

/// Like proof.ovh.net: a few requests, then one per ten seconds. Asking again and again stalls for minutes;
/// the streams that were let in carry the rest.
#[tokio::test(flavor = "multi_thread")]
async fn slow_request_budget_is_spent_on_long_streams() {
    let d = Dir::new("every");
    let (port, st) = server::start(0, opts(&[("size", "20971520"), ("every", "10"), ("rate", "2000000")])).await;
    let t = std::time::Instant::now();
    check(&run(&format!("http://127.0.0.1:{port}/f.bin"), &d).await.unwrap(), 20 * MB);
    // One stream alone takes 10 s here.
    assert!(t.elapsed() < Duration::from_secs(7), "{:?}", t.elapsed());
    assert!(st.requests.load(SeqCst) < 16, "{} requests", st.requests.load(SeqCst));
}

#[tokio::test(flavor = "multi_thread")]
async fn grows_connections_when_each_one_is_capped() {
    let d = Dir::new("grow");
    let (port, st) = server::start(0, opts(&[("size", "62914560"), ("rate", "500000")])).await;
    check(&run(&format!("http://127.0.0.1:{port}/f.bin"), &d).await.unwrap(), 60 * MB);
    assert!(st.peak.load(SeqCst) >= 32, "peak {}", st.peak.load(SeqCst));
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_and_resume_does_not_refetch() {
    let d = Dir::new("resume");
    let (port, st) = server::start(0, opts(&[("size", "33554432"), ("rate", "150000")])).await;
    let url = format!("http://127.0.0.1:{port}/f.bin");
    let (stats, cancel) = (Arc::new(Stats::default()), CancellationToken::new());
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(2000)).await;
        c2.cancel();
    });
    let r = http::download(&http::Request::new(&url, &d.0), &stats, &cancel).await;
    assert!(matches!(r, Err(Error::Paused)), "{r:?}");
    assert_eq!(d.files(), ["f.bin.capy", "f.bin.capy.json"]);
    let kept = stats.done.load(SeqCst);
    assert_eq!(kept, stats.received.load(SeqCst), "pausing must keep everything received");
    // What the segment picture shows between two attempts is exactly what is missing on disk.
    let gaps = |s: &Stats| s.active.lock().unwrap().iter().map(|(p, e)| e - p).sum::<u64>();
    assert_eq!(gaps(&stats), 32 * MB - kept);
    assert!(stats.active.lock().unwrap().len() > 1, "scattered pieces");
    st.opts.lock().unwrap().remove("rate");
    let stats = Arc::new(Stats::default());
    let p = http::download(&http::Request::new(&url, &d.0), &stats, &CancellationToken::new()).await.unwrap();
    check(&p, 32 * MB);
    assert_eq!(gaps(&stats), 0);
    assert_eq!(stats.received.load(SeqCst), 32 * MB - kept);
    assert_eq!(d.files(), ["f.bin"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn changed_file_is_never_spliced() {
    let d = Dir::new("changed");
    let (port, st) = server::start(0, opts(&[("size", "16777216"), ("rate", "20000")])).await;
    let mut req = http::Request::new(format!("http://127.0.0.1:{port}/f.bin"), &d.0);
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        c2.cancel();
    });
    assert!(matches!(http::download(&req, &Arc::default(), &cancel).await, Err(Error::Paused)));
    // Between runs.
    st.opts.lock().unwrap().extend(opts(&[("etag", "v2")]));
    let r = http::download(&req, &Arc::default(), &CancellationToken::new()).await;
    assert!(matches!(r, Err(Error::RemoteChanged)), "{r:?}");
    // In the middle of a run.
    // Short-lived connections, so the engine keeps asking and must notice.
    (req.restart, req.max_conns) = (true, 4);
    st.opts.lock().unwrap().extend(opts(&[("rate", "300000"), ("drop", "100000")]));
    let st2 = st.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        st2.opts.lock().unwrap().extend(opts(&[("etag", "v3")]));
    });
    let r = http::download(&req, &Arc::default(), &CancellationToken::new()).await;
    assert!(matches!(r, Err(Error::RemoteChanged)), "{r:?}");
    // Explicit restart gets a clean copy.
    st.opts.lock().unwrap().retain(|k, _| k == "size");
    st.opts.lock().unwrap().extend(opts(&[("etag", "v4")]));
    check(&http::download(&req, &Arc::default(), &CancellationToken::new()).await.unwrap(), 16 * MB);
}

#[tokio::test(flavor = "multi_thread")]
async fn lying_ranges_fail_instead_of_corrupting() {
    let d = Dir::new("lie");
    // The probe connection dies early, so every other byte depends on the lying ranges.
    let (port, _) = server::start(0, opts(&[("size", "8388608"), ("lie", "1"), ("drop", "300000")])).await;
    let r = run(&format!("http://127.0.0.1:{port}/f.bin"), &d).await;
    assert!(matches!(r, Err(Error::BadRange)), "{r:?}");
    assert!(!d.files().contains(&"f.bin".to_string()));
}

#[tokio::test(flavor = "multi_thread")]
async fn stalled_connection_is_replaced() {
    let d = Dir::new("stall");
    let (port, _) = server::start(0, opts(&[("size", "8388608"), ("stall", "100000")])).await;
    let t = std::time::Instant::now();
    check(&run(&format!("http://127.0.0.1:{port}/f.bin"), &d).await.unwrap(), 8 * MB);
    assert!(t.elapsed() < Duration::from_secs(25));
}

#[tokio::test(flavor = "multi_thread")]
async fn same_link_twice_gets_two_files() {
    let d = Dir::new("twice");
    let (port, _) = server::start(0, opts(&[("size", "4194304"), ("rate", "1000000")])).await;
    let url = format!("http://127.0.0.1:{port}/f.bin");
    let (a, b, c) = tokio::join!(run(&url, &d), run(&url, &d), run(&url, &d));
    for p in [&a, &b, &c] {
        check(p.as_ref().unwrap(), 4 * MB);
    }
    assert_eq!(d.files(), ["f (1).bin", "f (2).bin", "f.bin"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn mirrors_redirects_names_and_errors() {
    let d = Dir::new("misc");
    let (a, sa) = server::start(0, opts(&[("size", "20971520"), ("rate", "2000000")])).await;
    let (b, sb) = server::start(0, opts(&[("size", "20971520"), ("rate", "2000000"), ("etag", "other")])).await;
    let mut req = http::Request::new(format!("http://127.0.0.1:{a}/f.bin"), &d.0);
    req.urls.push(format!("http://127.0.0.1:{b}/f.bin"));
    check(&http::download(&req, &Arc::default(), &CancellationToken::new()).await.unwrap(), 20 * MB);
    assert!(sa.sent.load(SeqCst) > MB && sb.sent.load(SeqCst) > MB, "both mirrors must be used");

    let (r, _) = server::start(0, opts(&[("redirect", &format!("http://127.0.0.1:{a}/real.bin?rate=90000000"))])).await;
    let p = run(&format!("http://127.0.0.1:{r}/go"), &d).await.unwrap();
    assert_eq!(p.file_name().unwrap(), "real.bin");

    let (e, _) = server::start(0, opts(&[("disposition", "attachment; filename=\"..\\..\\evil.exe\""), ("size", "10")])).await;
    let p = run(&format!("http://127.0.0.1:{e}/x"), &d).await.unwrap();
    assert_eq!(p.parent().unwrap(), std::path::absolute(&d.0).unwrap());

    let mut req = http::Request::new(format!("http://127.0.0.1:{e}/sum"), &d.0);
    req.name = Some("sum.bin".into());
    req.sha256 = Some("00".repeat(32));
    let r = http::download(&req, &Arc::default(), &CancellationToken::new()).await;
    assert!(matches!(r, Err(Error::Checksum { .. })), "{r:?}");
    assert!(!d.0.join("sum.bin").exists());

    let r = run("http://127.0.0.1:1/x", &d).await;
    assert!(matches!(r, Err(Error::Net(_))), "{r:?}");
}

/// Hard kill in the middle, then resume: what the journal claims must really be on disk.
#[test]
fn survives_hard_kill() {
    let d = Dir::new("kill");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (port, st) = rt.block_on(server::start(0, opts(&[("size", "100663296"), ("rate", "80000")])));
    let url = format!("http://127.0.0.1:{port}/f.bin");
    let exe = env!("CARGO_BIN_EXE_capy");
    let mut child = std::process::Command::new(exe).args([&url, "-o"]).arg(&d.0).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(7000));
    child.kill().unwrap();
    child.wait().unwrap();
    let sent = st.sent.swap(0, SeqCst);
    assert_eq!(d.files()[..2], ["f.bin.capy", "f.bin.capy.json"]);
    st.opts.lock().unwrap().remove("rate");
    assert!(std::process::Command::new(exe).args([&url, "-o"]).arg(&d.0).status().unwrap().success());
    check(&d.0.join("f.bin"), 96 * MB);
    let again = st.sent.load(SeqCst);
    assert!(again < 96 * MB, "nothing was resumed: {sent} before, {again} after");
}

async fn socks5(hits: Arc<std::sync::atomic::AtomicUsize>) -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            hits.fetch_add(1, SeqCst);
            tokio::spawn(async move {
                let mut h = [0; 2];
                s.read_exact(&mut h).await?;
                let mut skip = vec![0; h[1] as usize];
                s.read_exact(&mut skip).await?;
                s.write_all(&[5, 0]).await?;
                // CONNECT to an IPv4 address.
                let mut r = [0; 10];
                s.read_exact(&mut r).await?;
                assert_eq!(r[..4], [5, 1, 0, 1]);
                let to = (std::net::Ipv4Addr::new(r[4], r[5], r[6], r[7]), u16::from_be_bytes([r[8], r[9]]));
                let mut up = tokio::net::TcpStream::connect(to).await?;
                s.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
                tokio::io::copy_bidirectional(&mut s, &mut up).await
            });
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn proxies_and_several_network_cards() {
    let d = Dir::new("proxy");
    let (port, st) = server::start(0, opts(&[("size", "4194304"), ("rate", "1000000")])).await;
    let get = async |req: http::Request| http::download(&req, &Arc::default(), &CancellationToken::new()).await;
    // A host that does not exist: only the proxy can answer for it.
    let mut req = http::Request::new("http://no-such-host.invalid/via-http.bin", &d.0);
    req.proxy = Some(format!("http://127.0.0.1:{port}"));
    check(&get(req).await.unwrap(), 4 * MB);

    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut req = http::Request::new(format!("http://127.0.0.1:{port}/via-socks.bin"), &d.0);
    req.proxy = Some(format!("socks5://127.0.0.1:{}", socks5(hits.clone()).await));
    check(&get(req).await.unwrap(), 4 * MB);
    // Not only the first: the ones added later go through it too.
    assert!(hits.load(SeqCst) >= 2, "only {} connections through the proxy", hits.load(SeqCst));

    // A dead proxy must fail, never fall back to a direct connection.
    let mut req = http::Request::new(format!("http://127.0.0.1:{port}/dead.bin"), &d.0);
    req.proxy = Some("http://127.0.0.1:1".into());
    let before = st.requests.load(SeqCst);
    assert!(get(req).await.is_err());
    assert_eq!(st.requests.load(SeqCst), before);

    st.peers.lock().unwrap().clear();
    let mut req = http::Request::new(format!("http://127.0.0.1:{port}/nics.bin"), &d.0);
    req.local_addrs = vec!["127.0.0.2".parse().unwrap(), "127.0.0.3".parse().unwrap()];
    check(&get(req).await.unwrap(), 4 * MB);
    let peers: Vec<String> = st.peers.lock().unwrap().iter().map(|p| p.to_string()).collect();
    assert!(peers.len() == 2 && peers.iter().all(|p| p == "127.0.0.2" || p == "127.0.0.3"), "{peers:?}");
}

/// Encrypted lookup really answers, and a download works through it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "uses 1.1.1.1 and example.com"]
async fn doh() {
    let d = Dir::new("doh");
    let ips = capy_engine::dns::doh("example.com").await.expect("no answer");
    println!("{ips:?}");
    assert!(!ips.is_empty());
    capy_engine::dns::DOH.store(true, SeqCst);
    let p = run("https://example.com/", &d).await;
    capy_engine::dns::DOH.store(false, SeqCst);
    println!("{p:?}");
    assert!(p.unwrap().metadata().unwrap().len() > 0);
}
