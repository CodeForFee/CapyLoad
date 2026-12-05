//! CapyLoad download engine. Knows nothing about the UI.
pub mod disk;
pub mod dns;
pub mod facebook;
pub mod filename;
pub mod ftp;
pub mod hls;
pub mod http;
pub mod link;
pub mod metalink;
pub mod peek;
pub mod platform;
pub mod queue;
pub mod segment;
pub mod sftp;
pub mod site;
pub mod store;
pub mod tools;
pub mod torrent;

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

pub use tokio_util::sync::CancellationToken;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("paused")]
    Paused,
    #[error("the file on the server changed; restart to download the new version")]
    RemoteChanged,
    #[error("server answered HTTP {0}")]
    Status(u16),
    #[error("server is rate limiting (HTTP {status})")]
    Throttled { status: u16, retry_after: Option<Duration> },
    #[error("server sent an invalid range response")]
    BadRange,
    #[error("connection closed early")]
    Truncated,
    #[error("connection stalled")]
    Stalled,
    #[error("connection much slower than its peers")]
    Slow,
    #[error("not enough disk space: {needed} bytes needed, {free} free")]
    DiskFull { needed: u64, free: u64 },
    #[error("checksum mismatch: expected {expected}, got {actual}")]
    Checksum { expected: String, actual: String },
    #[error("network: {}", chain(.0))]
    Net(#[from] reqwest::Error),
    #[error("disk: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0} is missing; please reinstall CapyLoad")]
    NeedTool(&'static str),
    /// Connection trouble outside HTTP; worth retrying.
    #[error("network: {0}")]
    Remote(String),
    #[error("{0}")]
    Other(String),
}

/// reqwest hides the useful part ("connection refused") in the source chain. URLs can hold secrets: drop them.
fn chain(e: &reqwest::Error) -> String {
    let mut src: &dyn std::error::Error = e;
    while let Some(next) = src.source() {
        src = next;
    }
    src.to_string()
}

/// Live numbers, written by the engine and polled by whoever shows them.
#[derive(Default)]
pub struct Stats {
    /// 0 = unknown.
    pub total: AtomicU64,
    /// Bytes safely handed to the file, including earlier runs.
    pub done: AtomicU64,
    /// Bytes taken from the network in this run.
    pub received: AtomicU64,
    pub conns: AtomicU32,
    pub target: AtomicU32,
    pub resumable: std::sync::atomic::AtomicBool,
    pub bottleneck: Mutex<Bottleneck>,
    pub active: Mutex<Vec<(u64, u64)>>,
    /// Where each connection is writing right now.
    pub heads: Mutex<Vec<u64>>,
    pub path: Mutex<Option<PathBuf>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Bottleneck {
    #[default]
    Unknown,
    Network,
    Server,
    Disk,
}

/// Token bucket shared by every download. Rate 0 (the default) is free-running and costs one atomic load.
#[derive(Default)]
pub struct Limiter {
    rate: AtomicU64,
    next: Mutex<Option<Instant>>,
}

impl Limiter {
    pub fn set(&self, bytes_per_sec: u64) {
        self.rate.store(bytes_per_sec, Relaxed);
    }

    pub async fn take(&self, n: usize) {
        let rate = self.rate.load(Relaxed);
        if rate == 0 {
            return;
        }
        let at = {
            let mut next = self.next.lock().unwrap();
            let now = Instant::now();
            let at = next.unwrap_or(now).max(now);
            *next = Some(at + Duration::from_secs_f64(n as f64 / rate as f64));
            at
        };
        tokio::time::sleep_until(at.into()).await;
    }
}
