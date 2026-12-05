//! The download list: what runs, what waits, what happens when one ends.
use crate::store::Store;
use crate::link::{self, Kind};
use crate::tools::Tools;
use crate::torrent::Torrents;
use crate::{Bottleneck, CancellationToken, Error, Limiter, Stats, filename, hls, http, metalink, site};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const AUTO_RETRIES: u32 = 10;
/// Automatic number of downloads at once: always this many, more while the line has room to spare.
const AUTO_BASE: usize = 3;
const AUTO_MAX: usize = 8;
/// Pseudo header: user and password from the link, stored with the same encryption as cookies.
const LOGIN: &str = "x-capy-login";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Queued,
    Running,
    Paused,
    Done,
    Error,
}

impl Status {
    pub fn is_done(self) -> bool {
        self == Status::Done
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: i64,
    pub url: String,
    pub kind: Kind,
    /// "", "audio", "mp3", "sub:<language>", "id:<format>" or a maximum height.
    pub format: String,
    pub subs: bool,
    /// Torrent: chosen file indices.
    pub files: Option<Vec<usize>>,
    /// The sound belongs to another address; joined after the download.
    pub audio: Option<String>,
    pub mirrors: Vec<String>,
    pub dir: PathBuf,
    pub name: Option<String>,
    pub sha256: Option<String>,
    pub status: Status,
    pub total: u64,
    pub done: u64,
    pub error: Option<String>,
    /// The remote file changed: only an explicit restart may throw the partial data away.
    pub changed: bool,
    pub restart: bool,
    pub categorize: bool,
    pub created: u64,
    pub finished: u64,
    #[serde(skip)]
    pub headers: Vec<(String, String)>,
}

impl Item {
    pub fn path(&self) -> Option<PathBuf> {
        Some(self.dir.join(self.name.as_ref()?))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub dir: PathBuf,
    pub categorize: bool,
    /// 0 = automatic.
    pub max_parallel: usize,
    pub max_conns: usize,
    /// Bytes per second, 0 = unlimited.
    pub limit: u64,
    pub proxy: String,
    /// Upload this many times the download size, then stop seeding.
    pub seed_ratio: f64,
    pub lang: String,
    pub theme: String,
    pub notify: bool,
    pub doh: bool,
    /// Local addresses to spread connections over, comma separated.
    pub local_addrs: String,
    pub autostart: bool,
    pub clipboard: bool,
    /// Only download between these local times ("HH:MM").
    pub schedule: bool,
    pub start_at: String,
    pub stop_at: String,
    /// "", "sleep" or "shutdown" once the list is empty. Applies once.
    pub when_done: String,
    /// A download arrived from the browser: "both", "pop" (small window), "open" (the app) or "none".
    pub on_new: String,
}

/// How many may run now. `running`: what holds back each download that is running.
fn slots(s: &Settings, running: &[Bottleneck]) -> usize {
    match (s.max_parallel, running.len()) {
        (0, n) if n < AUTO_BASE => AUTO_BASE,
        // Servers are the limit everywhere, so one more costs the others nothing.
        (0, n) if s.limit == 0 && running.iter().all(|b| *b == Bottleneck::Server) => (n + 1).min(AUTO_MAX),
        (0, _) => AUTO_BASE,
        (n, _) => n,
    }
}

/// Minute of day from "HH:MM".
fn clock(s: &str) -> Option<u32> {
    let (h, m) = s.split_once(':')?;
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Windows may wrap around midnight; equal times mean all day.
fn in_window(now: u32, start: u32, stop: u32) -> bool {
    if start <= stop { start == stop || (start..stop).contains(&now) } else { now >= start || now < stop }
}

impl Settings {
    fn open_now(&self) -> bool {
        match (self.schedule, clock(&self.start_at), clock(&self.stop_at)) {
            (true, Some(a), Some(b)) => in_window(crate::platform::minute_of_day(), a, b),
            _ => true,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        Settings {
            dir: home.join("Downloads"),
            categorize: true,
            max_parallel: 0,
            max_conns: 128,
            limit: 0,
            proxy: String::new(),
            seed_ratio: 1.0,
            lang: "vi".into(),
            theme: "system".into(),
            notify: true,
            doh: false,
            local_addrs: String::new(),
            autostart: false,
            clipboard: false,
            schedule: false,
            start_at: "01:00".into(),
            stop_at: "06:00".into(),
            when_done: String::new(),
            on_new: "both".into(),
        }
    }
}

/// What the caller may choose when adding a link.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Add {
    pub url: String,
    /// Overrides what the link looks like.
    pub kind: Option<Kind>,
    pub format: String,
    pub subs: bool,
    pub files: Option<Vec<usize>>,
    pub audio: Option<String>,
    pub mirrors: Vec<String>,
    pub dir: Option<PathBuf>,
    pub name: Option<String>,
    pub sha256: Option<String>,
    pub headers: Vec<(String, String)>,
    pub paused: bool,
}

/// Live numbers of one running download.
#[derive(Clone, Serialize)]
pub struct Live {
    pub id: i64,
    pub total: u64,
    pub done: u64,
    pub received: u64,
    pub conns: u32,
    pub target: u32,
    pub resumable: bool,
    pub bottleneck: Bottleneck,
    pub active: Vec<(u64, u64)>,
    pub heads: Vec<u64>,
    pub name: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event {
    Changed { item: Box<Item> },
    Finished { item: Box<Item> },
    Removed { id: i64 },
    /// The last download ended and the user asked for this.
    Idle { action: String },
}

struct Run {
    stats: Arc<Stats>,
    cancel: CancellationToken,
    /// Stopped by the user, as opposed to the schedule or the app closing.
    paused: bool,
}

struct State {
    items: Vec<Item>,
    running: HashMap<i64, Run>,
    settings: Settings,
    next_id: i64,
    closing: bool,
    /// Outside the schedule: running ones were stopped and stay queued.
    halted: bool,
}

pub struct Manager {
    st: Mutex<State>,
    store: Store,
    limiter: Arc<Limiter>,
    notify: Box<dyn Fn(Event) + Send + Sync>,
    idle: tokio::sync::Notify,
    /// Callers include UI threads, which have no runtime of their own.
    rt: tokio::runtime::Handle,
    pub torrents: Torrents,
    pub tools: Tools,
    known_hosts: PathBuf,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Manager {
    /// Must be called inside a tokio runtime; everything else may be called from any thread.
    pub fn open(db: &Path, notify: impl Fn(Event) + Send + Sync + 'static) -> Result<Arc<Manager>, Error> {
        let store = Store::open(db)?;
        let mut settings = store.settings()?;
        // The default before this became automatic.
        if settings.max_parallel == 4 {
            settings.max_parallel = 0;
        }
        let mut items = store.items()?;
        for i in &mut items {
            // Interrupted by a crash or exit: pick up where it stopped.
            if i.status == Status::Running {
                i.status = Status::Queued;
            }
        }
        let limiter = Arc::new(Limiter::default());
        limiter.set(settings.limit);
        crate::dns::DOH.store(settings.doh, Relaxed);
        let next_id = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        Ok(Arc::new(Manager {
            st: Mutex::new(State { items, running: HashMap::new(), settings, next_id, closing: false, halted: false }),
            store,
            limiter,
            notify: Box::new(notify),
            idle: tokio::sync::Notify::new(),
            rt: tokio::runtime::Handle::current(),
            torrents: Torrents::default(),
            tools: Tools::new(db.with_file_name("tools")),
            known_hosts: db.with_file_name("known_hosts"),
        }))
    }

    pub fn items(&self) -> Vec<Item> {
        self.st.lock().unwrap().items.clone()
    }

    pub fn item(&self, id: i64) -> Option<Item> {
        self.st.lock().unwrap().items.iter().find(|i| i.id == id).cloned()
    }

    pub fn known_hosts(&self) -> &Path {
        &self.known_hosts
    }

    pub fn settings(&self) -> Settings {
        self.st.lock().unwrap().settings.clone()
    }

    pub fn set_settings(self: &Arc<Self>, mut s: Settings) -> Result<(), Error> {
        s.max_parallel = s.max_parallel.min(64);
        s.max_conns = s.max_conns.clamp(1, 256);
        self.store.save_settings(&s)?;
        self.limiter.set(s.limit);
        crate::dns::DOH.store(s.doh, Relaxed);
        self.st.lock().unwrap().settings = s;
        self.tick();
        Ok(())
    }

    pub fn live(&self) -> Vec<Live> {
        let st = self.st.lock().unwrap();
        st.running
            .iter()
            .map(|(&id, r)| {
                let s = &r.stats;
                Live {
                    id,
                    total: s.total.load(Relaxed),
                    done: s.done.load(Relaxed),
                    received: s.received.load(Relaxed),
                    conns: s.conns.load(Relaxed),
                    target: s.target.load(Relaxed),
                    resumable: s.resumable.load(Relaxed),
                    bottleneck: *s.bottleneck.lock().unwrap(),
                    active: s.active.lock().unwrap().clone(),
                    heads: s.heads.lock().unwrap().clone(),
                    name: file_name(&s.path.lock().unwrap()),
                }
            })
            .collect()
    }

    pub fn add(self: &Arc<Self>, a: Add) -> Result<i64, Error> {
        let l = link::parse(&a.url)?;
        let mut mirrors = Vec::new();
        for m in &a.mirrors {
            match link::parse(m)? {
                m if m.kind == Kind::Http => mirrors.push(m.url),
                _ => return Err(Error::Other("mirrors must be web links".into())),
            }
        }
        let audio = match &a.audio {
            Some(u) => match link::parse(u)? {
                l if l.kind == Kind::Http => Some(l.url),
                _ => return Err(Error::Other("the sound must be a web link".into())),
            },
            None => None,
        };
        // The choice is only between ways to read a web address.
        let web = l.url.starts_with("http");
        let kind = a.kind.filter(|k| web && !matches!(k, Kind::Ftp | Kind::Sftp)).unwrap_or(l.kind);
        let mut headers = a.headers;
        headers.retain(|(k, _)| k != LOGIN);
        if let Some((u, p)) = &l.login {
            headers.push((LOGIN.into(), format!("{u}\n{p}")));
        }
        let item = {
            let mut st = self.st.lock().unwrap();
            let item = Item {
                id: st.next_id,
                url: l.url,
                kind,
                format: a.format,
                subs: a.subs,
                files: a.files,
                audio,
                mirrors,
                categorize: st.settings.categorize && a.dir.is_none(),
                dir: a.dir.unwrap_or_else(|| st.settings.dir.clone()),
                name: a.name.map(|n| filename::sanitize(&n)),
                sha256: a.sha256.filter(|s| !s.is_empty()),
                status: if a.paused { Status::Paused } else { Status::Queued },
                created: now(),
                headers,
                ..Item::default()
            };
            self.store.save(&item)?;
            st.next_id += 1;
            st.items.push(item.clone());
            item
        };
        let id = item.id;
        (self.notify)(Event::Changed { item: Box::new(item) });
        self.pump();
        Ok(id)
    }

    /// Apply `f`, persist, tell the UI.
    fn edit(&self, id: i64, f: impl FnOnce(&mut Item)) -> Option<Item> {
        let item = {
            let mut st = self.st.lock().unwrap();
            let i = st.items.iter_mut().find(|i| i.id == id)?;
            f(i);
            i.clone()
        };
        // The list in memory stays right even if the disk is full; say so instead of hiding it.
        if let Err(e) = self.store.save(&item) {
            eprintln!("{e}");
        }
        (self.notify)(Event::Changed { item: Box::new(item.clone()) });
        Some(item)
    }

    pub fn pause(self: &Arc<Self>, id: i64) {
        let running = {
            let mut st = self.st.lock().unwrap();
            match st.running.get_mut(&id) {
                Some(r) => {
                    r.paused = true;
                    r.cancel.cancel();
                    true
                }
                None => false,
            }
        };
        if !running {
            self.edit(id, |i| {
                if i.status == Status::Queued {
                    i.status = Status::Paused
                }
            });
        }
    }

    pub fn resume(self: &Arc<Self>, id: i64, restart: bool) {
        self.edit(id, |i| {
            if matches!(i.status, Status::Paused | Status::Error) {
                i.status = Status::Queued;
                i.error = None;
                i.restart = restart;
                i.changed = false;
            }
        });
        self.pump();
    }

    /// New address for the same file (expired link); keeps what is already on disk.
    pub fn set_url(self: &Arc<Self>, id: i64, url: &str) -> Result<(), Error> {
        let l = link::parse(url)?;
        self.edit(id, |i| {
            // A chosen reading (video page, HLS) survives; a different protocol does not.
            if l.kind != Kind::Http || matches!(i.kind, Kind::Ftp | Kind::Sftp) {
                i.kind = l.kind;
            }
            i.url = l.url;
            if let Some((u, p)) = l.login {
                i.headers.retain(|(k, _)| k != LOGIN);
                i.headers.push((LOGIN.into(), format!("{u}\n{p}")));
            }
        });
        self.resume(id, false);
        Ok(())
    }

    pub async fn remove(self: &Arc<Self>, id: i64, delete_file: bool) -> Result<(), Error> {
        // Take it out of the list first, so nothing restarts it; then wait for the writers to let go.
        let item = {
            let mut st = self.st.lock().unwrap();
            let Some(k) = st.items.iter().position(|i| i.id == id) else { return Ok(()) };
            if let Some(r) = st.running.get(&id) {
                r.cancel.cancel();
            }
            st.items.remove(k)
        };
        let mut item = item;
        loop {
            let wait = self.idle.notified();
            let path = {
                let st = self.st.lock().unwrap();
                st.running.get(&id).map(|r| r.stats.path.lock().unwrap().clone())
            };
            match path {
                Some(p) => {
                    if let Some(p) = p {
                        item.dir = p.parent().unwrap_or(Path::new("")).into();
                        item.name = file_name(&Some(p));
                    }
                    let _ = tokio::time::timeout(Duration::from_millis(200), wait).await;
                }
                None => break,
            }
        }
        self.store.delete(id)?;
        (self.notify)(Event::Removed { id });
        if let Some(p) = item.path() {
            if !item.status.is_done() {
                // Only this item's own partial data.
                let _ = std::fs::remove_file(filename::part_path(&p));
                let _ = std::fs::remove_file(filename::journal_path(&p));
                if matches!(item.kind, Kind::Hls | Kind::Site) || item.audio.is_some() {
                    remove_tracks(&p);
                }
                // Torrent data stays: the folder may hold files that are not ours.
            } else if delete_file && p.exists() {
                tokio::task::spawn_blocking(move || crate::platform::recycle(&p)).await.map_err(|e| Error::Other(e.to_string()))??;
            }
        }
        Ok(())
    }

    /// Apply the schedule and start what has room; call every few seconds (and whenever settings change).
    pub fn tick(self: &Arc<Self>) {
        {
            let mut st = self.st.lock().unwrap();
            st.halted = !st.settings.open_now();
            if st.halted {
                st.running.values().for_each(|r| r.cancel.cancel());
            }
        }
        self.pump();
    }

    /// Start whatever the limits allow.
    pub fn pump(self: &Arc<Self>) {
        loop {
            let (item, stats, cancel) = {
                let mut st = self.st.lock().unwrap();
                let held: Vec<Bottleneck> = st.running.values().map(|r| *r.stats.bottleneck.lock().unwrap()).collect();
                if st.closing || st.halted || held.len() >= slots(&st.settings, &held) {
                    return;
                }
                let Some(i) = st.items.iter_mut().find(|i| i.status == Status::Queued) else { return };
                i.status = Status::Running;
                let item = i.clone();
                let run = Run { stats: Arc::default(), cancel: CancellationToken::new(), paused: false };
                run.stats.total.store(item.total, Relaxed);
                run.stats.done.store(item.done, Relaxed);
                let out = (item, run.stats.clone(), run.cancel.clone());
                st.running.insert(out.0.id, run);
                out
            };
            self.edit(item.id, |_| {});
            let me = self.clone();
            self.rt.spawn(async move { me.run(item, stats, cancel).await });
        }
    }

    async fn run(self: Arc<Self>, item: Item, stats: Arc<Stats>, cancel: CancellationToken) {
        let s = self.settings();
        let mut req = http::Request::new(&item.url, &item.dir);
        req.urls.extend(item.mirrors.iter().cloned());
        req.headers = item.headers.clone();
        req.known_hosts = self.known_hosts.clone();
        if let Some(k) = req.headers.iter().position(|(k, _)| k == LOGIN) {
            let (_, v) = req.headers.remove(k);
            let (u, p) = v.split_once('\n').unwrap_or((&v, ""));
            let login = (u.to_string(), p.to_string());
            if matches!(item.kind, Kind::Ftp | Kind::Sftp) {
                req.login = Some(login);
            } else {
                req.headers.push(("authorization".into(), link::basic(&login)));
            }
        }
        req.name = item.name.clone();
        req.sha256 = item.sha256.clone();
        req.restart = item.restart;
        req.categorize = item.categorize;
        req.max_conns = s.max_conns;
        req.proxy = Some(s.proxy).filter(|p| !p.is_empty());
        req.limiter = self.limiter.clone();
        req.local_addrs = s.local_addrs.split(',').filter_map(|a| a.trim().parse().ok()).collect();

        let mut tries = 0;
        let res = loop {
            let before = stats.received.load(Relaxed);
            // Its own task, so a panic is one failed download rather than a stuck queue slot.
            let (r2, s2, c2) = (req.clone(), stats.clone(), cancel.clone());
            let (me, i2) = (self.clone(), item.clone());
            let mut job = tokio::spawn(async move { me.transfer(&i2, &r2, &s2, &c2).await });
            // Remember the chosen name at once: after a crash it is the only way back to the partial file.
            let mut known = false;
            let r = loop {
                tokio::select! {
                    r = &mut job => break r,
                    _ = tokio::time::sleep(Duration::from_millis(100)), if !known => {
                        known = stats.path.lock().unwrap().is_some();
                        if known {
                            self.pin(&item, &stats, &mut req);
                        }
                    }
                }
            };
            let r = r.unwrap_or_else(|e| Err(Error::Other(e.to_string())));
            self.pin(&item, &stats, &mut req);
            let transient = matches!(
                r,
                Err(Error::Net(_) | Error::Remote(_) | Error::Stalled | Error::Truncated | Error::Throttled { .. } | Error::Status(500..))
            );
            if stats.received.load(Relaxed) > before {
                tries = 0;
            }
            if !transient || cancel.is_cancelled() || tries == AUTO_RETRIES {
                break r;
            }
            tries += 1;
            let wait = Duration::from_secs((3 << tries.min(4)).min(60));
            if tokio::time::timeout(wait, cancel.cancelled()).await.is_ok() {
                break Err(Error::Paused);
            }
        };
        let run = self.st.lock().unwrap().running.remove(&item.id);
        let by_user = run.is_some_and(|r| r.paused);
        self.idle.notify_waiters();
        let closing = {
            let st = self.st.lock().unwrap();
            st.closing || st.halted
        };
        let done = self.edit(item.id, |i| {
            i.total = stats.total.load(Relaxed);
            i.done = stats.done.load(Relaxed);
            match res {
                Ok(p) => {
                    i.status = Status::Done;
                    i.finished = now();
                    i.total = i.done;
                    i.restart = false;
                    i.headers.clear();
                    i.dir = p.parent().unwrap_or(Path::new("")).into();
                    i.name = file_name(&Some(p));
                }
                // Exiting the app is not the user pausing: resume on the next start.
                Err(Error::Paused) => i.status = if closing && !by_user { Status::Queued } else { Status::Paused },
                Err(e) => {
                    i.status = Status::Error;
                    i.changed = matches!(e, Error::RemoteChanged);
                    i.error = Some(e.to_string());
                }
            }
        });
        if let Some(item) = done.filter(|i| i.status.is_done()) {
            (self.notify)(Event::Finished { item: Box::new(item) });
            let action = {
                let mut st = self.st.lock().unwrap();
                let busy = st.items.iter().any(|i| matches!(i.status, Status::Running | Status::Queued));
                if busy || st.closing { String::new() } else { std::mem::take(&mut st.settings.when_done) }
            };
            if !action.is_empty() {
                let _ = self.store.save_settings(&self.settings());
                (self.notify)(Event::Idle { action });
            }
        }
        self.pump();
    }

    async fn transfer(
        self: &Arc<Self>,
        item: &Item,
        req: &http::Request,
        st: &Arc<Stats>,
        cancel: &CancellationToken,
    ) -> Result<PathBuf, Error> {
        match item.kind {
            Kind::Http if item.audio.is_some() => {
                site::pair(req, item.audio.as_deref().unwrap_or_default(), &self.tools, st, cancel).await
            }
            Kind::Http | Kind::Ftp | Kind::Sftp => http::download(req, st, cancel).await,
            Kind::Hls => hls::download(req, &item.format, &self.tools, st, cancel).await,
            Kind::Site => site::download(req, &item.format, item.subs, &self.tools, st, cancel).await,
            Kind::Torrent => {
                let ratio = self.settings().seed_ratio;
                self.torrents.download(&item.url, &req.dir, &item.files, ratio, st, cancel).await
            }
            Kind::Metalink => {
                let mut files = metalink::fetch(req).await?.into_iter();
                let f = files.next().ok_or_else(|| Error::Other("empty metalink".into()))?;
                let mut r = req.clone();
                (r.urls, r.sha256) = (f.urls, f.sha256.or(r.sha256));
                r.name = r.name.or(Some(f.name));
                // The rest become entries of their own, once.
                if item.name.is_none() && st.path.lock().unwrap().is_none() {
                    for f in files {
                        let mut urls = f.urls.into_iter();
                        let _ = self.add(Add {
                            url: urls.next().unwrap_or_default(),
                            kind: Some(Kind::Http),
                            mirrors: urls.collect(),
                            name: Some(f.name),
                            sha256: f.sha256,
                            ..Add::default()
                        });
                    }
                }
                http::download(&r, st, cancel).await
            }
        }
    }

    /// Once the target path is known it is fixed, so every later attempt resumes the same file.
    fn pin(&self, item: &Item, stats: &Stats, req: &mut http::Request) {
        let Some(p) = stats.path.lock().unwrap().clone() else { return };
        let (dir, name) = (p.parent().unwrap_or(Path::new("")).to_path_buf(), file_name(&Some(p.clone())));
        (req.dir, req.name, req.categorize, req.restart) = (dir.clone(), name.clone(), false, false);
        self.edit(item.id, |i| {
            (i.dir, i.name, i.categorize, i.restart) = (dir, name, false, false);
            i.total = stats.total.load(Relaxed);
            i.done = stats.done.load(Relaxed);
        });
    }

    /// Stop everything cleanly; anything unfinished is queued for the next start.
    pub async fn shutdown(&self) {
        {
            let mut st = self.st.lock().unwrap();
            st.closing = true;
            st.running.values().for_each(|r| r.cancel.cancel());
        }
        for _ in 0..100 {
            if self.st.lock().unwrap().running.is_empty() {
                return;
            }
            let _ = tokio::time::timeout(Duration::from_millis(100), self.idle.notified()).await;
        }
    }
}

/// Partial tracks of one video: `stem.audio.capy`, `stem.f137.mp4.capy` and their journals.
fn remove_tracks(p: &Path) {
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    for e in p.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if is_track(&name, &stem) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn is_track(name: &str, stem: &str) -> bool {
    let Some(rest) = name.strip_prefix(stem).and_then(|r| r.strip_prefix('.')) else { return false };
    let Some(rest) = rest.strip_suffix(".capy").or_else(|| rest.strip_suffix(".capy.json")) else { return false };
    rest == "audio" || (rest.starts_with('f') && rest.matches('.').count() == 1 && rest[1..].starts_with(|c: char| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_slots() {
        use Bottleneck::{Network, Server, Unknown};
        let mut s = Settings::default();
        assert_eq!(slots(&s, &[]), 3);
        assert_eq!(slots(&s, &[Server; 3]), 4);
        assert_eq!(slots(&s, &[Server; 8]), 8);
        assert_eq!(slots(&s, &[Server, Server, Network]), 3, "the line is full");
        assert_eq!(slots(&s, &[Server, Server, Server, Unknown]), 3, "a new one is still finding its speed");
        s.limit = 1;
        assert_eq!(slots(&s, &[Server; 3]), 3, "the user's own limit is the bottleneck");
        s.max_parallel = 1;
        assert_eq!(slots(&s, &[]), 1);
    }

    #[tokio::test]
    async fn old_default_becomes_automatic() {
        let dir = std::env::temp_dir().join(format!("capy-auto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("capy.db");
        for (stored, opened) in [(4, 0), (2, 2)] {
            Store::open(&db).unwrap().save_settings(&Settings { max_parallel: stored, ..Settings::default() }).unwrap();
            assert_eq!(Manager::open(&db, |_| {}).unwrap().settings().max_parallel, opened);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn schedule_window() {
        assert!(in_window(60, 60, 360) && !in_window(360, 60, 360) && !in_window(0, 60, 360));
        assert!(in_window(1430, 1380, 300) && in_window(10, 1380, 300) && !in_window(600, 1380, 300));
        assert!(in_window(5, 0, 0));
        assert!(is_track("v.f137.mp4.capy", "v") && is_track("v.audio.capy.json", "v"));
        assert!(!is_track("v.film.mp4.capy", "v") && !is_track("v2.f1.mp4.capy", "v") && !is_track("v.f1.mp4", "v"));
        assert_eq!((clock("01:30"), clock("24:00"), clock("x")), (Some(90), None, None));
    }
}

fn file_name(p: &Option<PathBuf>) -> Option<String> {
    Some(p.as_ref()?.file_name()?.to_string_lossy().into_owned())
}
