//! `capy <url> [mirror-url...] [-o dir] [-n max-conns] [--name f] [--sha256 hex] [--proxy url] [-H "k: v"] [--restart]`
use capy_engine::{CancellationToken, Stats, http};
use std::io::Write;
use std::sync::{Arc, atomic::Ordering::Relaxed};
use std::time::{Duration, Instant};

const USAGE: &str = r#"capy <url> [mirror...] [-o dir] [-n max-conns] [--name file] [--sha256 hex] [--proxy url] [-H "k: v"] [--restart]"#;

fn parse() -> Option<http::Request> {
    let mut req = http::Request::new("", ".");
    req.urls.clear();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-o" => req.dir = args.next()?.into(),
            "-n" => req.max_conns = args.next()?.parse().ok()?,
            "--name" => req.name = Some(args.next()?),
            "--sha256" => req.sha256 = Some(args.next()?),
            "--proxy" => req.proxy = Some(args.next()?),
            "-H" => {
                let h = args.next()?;
                let (k, v) = h.split_once(':')?;
                req.headers.push((k.trim().into(), v.trim().into()));
            }
            "--restart" => req.restart = true,
            _ if a.starts_with('-') => return None,
            _ => req.urls.push(a),
        }
    }
    (!req.urls.is_empty()).then_some(req)
}

#[tokio::main]
async fn main() {
    let Some(req) = parse() else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    let (st, cancel) = (Arc::new(Stats::default()), CancellationToken::new());
    let (st2, cancel2) = (st.clone(), cancel.clone());
    let t0 = Instant::now();
    let mut job = tokio::spawn(async move { http::download(&req, &st2, &cancel2).await });
    let mut last = 0;
    let res = loop {
        tokio::select! {
            r = &mut job => break r.expect("download task panicked"),
            _ = tokio::signal::ctrl_c() => cancel.cancel(),
            _ = tokio::time::sleep(Duration::from_millis(500)) => {
                let (got, total) = (st.received.load(Relaxed), st.total.load(Relaxed));
                eprint!("\r{:>6.1}% {:>8.1} MB/s {:>3} conns {:?}        ",
                    st.done.load(Relaxed) as f64 * 100.0 / total.max(1) as f64,
                    (got - last) as f64 / 5e5, st.conns.load(Relaxed), *st.bottleneck.lock().unwrap());
                let _ = std::io::stderr().flush();
                last = got;
            }
        }
    };
    let secs = t0.elapsed().as_secs_f64();
    match res {
        Ok(p) => println!("\n{}  {:.2}s  {:.1} MB/s", p.display(), secs, st.received.load(Relaxed) as f64 / 1e6 / secs),
        Err(e) => {
            eprintln!("\n{e}");
            std::process::exit(1);
        }
    }
}
