//! Positioned writes on dedicated threads, with memory-bounded back-pressure.
use crate::{Error, platform, segment::Intervals};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub struct Buf {
    pub off: u64,
    pub data: Vec<u8>,
    pub born: std::time::Instant,
    _permit: OwnedSemaphorePermit,
}

struct Inner {
    path: PathBuf,
    done: Mutex<Intervals>,
    written: AtomicU64,
    error: Mutex<Option<io::Error>>,
    failed: AtomicBool,
    pool: Mutex<Vec<Vec<u8>>>,
}

pub struct Disk {
    inner: Arc<Inner>,
    tx: Option<mpsc::Sender<Buf>>,
    threads: Vec<JoinHandle<()>>,
    sem: Arc<Semaphore>,
    pub buf_size: usize,
}

impl Disk {
    /// `done` is what an earlier run already wrote; an empty set starts the file over.
    pub fn open(path: &Path, len: Option<u64>, done: Intervals, max_conns: usize) -> Result<Disk, Error> {
        let f = OpenOptions::new().write(true).create(true).truncate(done.0.is_empty()).open(path)?;
        platform::set_sparse(&f, true);
        if let Some(len) = len {
            f.set_len(len)?;
        }
        let dir = path.parent().unwrap_or(Path::new("."));
        let hdd = platform::is_hdd(dir);
        let budget = platform::buffer_budget();
        // Twice as many buffers as connections, so a slow connection cannot starve the others.
        let buf_size = (budget / (2 * max_conns.max(1))).clamp(64 << 10, if hdd { 4 << 20 } else { 1 << 20 });
        let inner = Arc::new(Inner {
            path: path.into(),
            written: AtomicU64::new(done.total()),
            done: Mutex::new(done),
            error: Mutex::new(None),
            failed: AtomicBool::new(false),
            pool: Mutex::new(Vec::new()),
        });
        let (tx, rx) = mpsc::channel::<Buf>();
        let rx = Arc::new(Mutex::new(rx));
        let mut threads = Vec::new();
        // One file handle per thread: Windows serialises calls on a shared synchronous handle.
        for _ in 0..if hdd { 1 } else { 3 } {
            let f = OpenOptions::new().write(true).open(path)?;
            let (inner, rx) = (inner.clone(), rx.clone());
            threads.push(std::thread::Builder::new().name("capy-disk".into()).spawn(move || writer(&inner, &rx, &f))?);
        }
        Ok(Disk { inner, tx: Some(tx), threads, sem: Arc::new(Semaphore::new((budget / buf_size).max(8))), buf_size })
    }

    /// Waits here are what slows the network down when the disk cannot keep up.
    pub async fn buffer(&self, off: u64) -> Buf {
        let permit = self.sem.clone().acquire_owned().await.expect("semaphore never closes");
        let mut data = self.inner.pool.lock().unwrap().pop().unwrap_or_default();
        data.reserve_exact(self.buf_size);
        Buf { off, data, born: std::time::Instant::now(), _permit: permit }
    }

    pub fn submit(&self, buf: Buf) {
        if !buf.data.is_empty() {
            // The receiver outlives `tx`: writers only exit once it is dropped.
            let _ = self.tx.as_ref().unwrap().send(buf);
        }
    }

    pub fn failed(&self) -> bool {
        self.inner.failed.load(Relaxed)
    }

    pub fn written(&self) -> u64 {
        self.inner.written.load(Relaxed)
    }

    pub fn checkpointer(&self) -> Checkpointer {
        Checkpointer(self.inner.clone())
    }

    /// Drain every pending write, then report what is really on disk.
    pub fn close(mut self) -> Result<Intervals, Error> {
        drop(self.tx.take());
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        if let Some(e) = self.inner.error.lock().unwrap().take() {
            return Err(e.into());
        }
        Checkpointer(self.inner.clone()).flush()
    }
}

#[derive(Clone)]
pub struct Checkpointer(Arc<Inner>);

impl Checkpointer {
    /// Snapshot first, flush second: everything in the result has reached the disk.
    pub fn flush(&self) -> Result<Intervals, Error> {
        let snap = self.0.done.lock().unwrap().clone();
        OpenOptions::new().write(true).open(&self.0.path)?.sync_data()?;
        Ok(snap)
    }
}

fn writer(inner: &Inner, rx: &Mutex<mpsc::Receiver<Buf>>, f: &File) {
    loop {
        let job = rx.lock().unwrap().recv();
        let Ok(mut job) = job else { return };
        if !inner.failed.load(Relaxed) {
            match write_all_at(f, &job.data, job.off) {
                Ok(()) => {
                    let n = job.data.len() as u64;
                    inner.done.lock().unwrap().insert(job.off, job.off + n);
                    inner.written.fetch_add(n, Relaxed);
                }
                Err(e) => {
                    *inner.error.lock().unwrap() = Some(e);
                    inner.failed.store(true, Relaxed);
                }
            }
        }
        job.data.clear();
        inner.pool.lock().unwrap().push(std::mem::take(&mut job.data));
    }
}

fn write_all_at(f: &File, mut b: &[u8], mut off: u64) -> io::Result<()> {
    while !b.is_empty() {
        match f.seek_write(b, off) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => {
                b = &b[n..];
                off += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
