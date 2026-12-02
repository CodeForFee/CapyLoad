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
    st.opts.lock().unwrap().remove("rate");
    let stats = Arc::new(Stats::default());
    let p = http::download(&http::Request::new(&url, &d.0), &stats, &CancellationToken::new()).await.unwrap();
    check(&p, 32 * MB);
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
