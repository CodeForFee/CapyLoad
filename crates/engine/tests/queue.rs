#[path = "../examples/testserver.rs"]
#[allow(dead_code)]
mod server;

use capy_engine::queue::{Add, Event, Manager, Status};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, atomic::Ordering::SeqCst};
use std::time::Duration;

async fn until(m: &Arc<Manager>, what: &str, f: impl Fn(&Arc<Manager>) -> bool) {
    for _ in 0..300 {
        if f(m) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out: {what}; {:?}", m.items());
}

#[tokio::test(flavor = "multi_thread")]
async fn queue_lifecycle() {
    let dir = std::env::temp_dir().join(format!("capy-queue-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("capy.db");
    let opts = HashMap::from([("size".to_string(), "4194304".to_string()), ("rate".into(), "100000".into())]);
    let (port, st) = server::start(0, opts).await;
    let url = |n: &str| format!("http://127.0.0.1:{port}/{n}");
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev = events.clone();
    let m = Manager::open(&db, move |e| ev.lock().unwrap().push(e)).unwrap();
    let mut s = m.settings();
    (s.dir, s.max_parallel) = (dir.clone(), 2);
    m.set_settings(s).unwrap();

    let add = |n: &str| Add { url: url(n), headers: vec![("Cookie".into(), "session=q7XkV2".into())], ..Add::default() };
    let ids: Vec<i64> = ["a.zip", "b.mp4", "c.bin"].iter().map(|n| m.add(add(n)).unwrap()).collect();
    assert!(m.add(Add { url: "file:///c:/windows/win.ini".into(), ..Add::default() }).is_err());
    // UI commands arrive on plain threads without a runtime.
    let m2 = m.clone();
    std::thread::spawn(move || m2.pump()).join().unwrap();
    // The name is on record while the download still runs, not only afterwards.
    until(&m, "name recorded", |m| m.items().iter().any(|i| i.name.as_deref() == Some("a.zip") && i.status == Status::Running)).await;
    let status = |m: &Arc<Manager>, k: usize| m.item(ids[k]).unwrap().status;
    until(&m, "two start", |m| m.live().iter().filter(|l| l.received > 0).count() == 2).await;
    assert_eq!(status(&m, 2), Status::Queued, "max_parallel ignored");

    // Pausing frees the slot for the waiting one.
    m.pause(ids[0]);
    until(&m, "c takes the slot", |m| status(m, 0) == Status::Paused && status(m, 2) == Status::Running).await;
    let raw = std::fs::read(&db).unwrap();
    let wal = std::fs::read(dir.join("capy.db-wal")).unwrap_or_default();
    for b in [raw, wal] {
        assert!(!b.windows(6).any(|w| w == b"q7XkV2"), "cookies must not be stored in clear");
    }

    // Exit and start again: running ones resume by themselves, paused ones stay paused.
    m.shutdown().await;
    drop(m);
    st.opts.lock().unwrap().remove("rate");
    let ev = events.clone();
    let m = Manager::open(&db, move |e| ev.lock().unwrap().push(e)).unwrap();
    assert_eq!(m.item(ids[0]).unwrap().headers.len(), 1, "cookies survive a restart");
    m.pump();
    until(&m, "b and c finish", |m| status(m, 1) == Status::Done && status(m, 2) == Status::Done).await;
    assert_eq!(status(&m, 0), Status::Paused);
    m.resume(ids[0], false);
    until(&m, "a finishes", |m| status(m, 0) == Status::Done).await;
    for p in ["Archives/a.zip", "Video/b.mp4", "Other/c.bin"] {
        assert_eq!(std::fs::metadata(dir.join(p)).unwrap().len(), 4 << 20, "{p}");
    }
    assert!(m.item(ids[0]).unwrap().headers.is_empty(), "cookies are dropped when done");

    // Removing a running download takes its partial files with it.
    st.opts.lock().unwrap().insert("rate".into(), "100000".into());
    let id = m.add(add("d.bin")).unwrap();
    until(&m, "d runs", |m| m.live().iter().any(|l| l.received > 0)).await;
    m.remove(id, false).await.unwrap();
    let left: Vec<_> = std::fs::read_dir(dir.join("Other")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["c.bin"]);
    // Removing a finished one keeps the file unless asked.
    m.remove(ids[2], false).await.unwrap();
    m.remove(ids[1], true).await.unwrap();
    assert!(dir.join("Other/c.bin").exists() && !dir.join("Video/b.mp4").exists());

    let finished = events.lock().unwrap().iter().filter(|e| matches!(e, Event::Finished { .. })).count();
    assert_eq!(finished, 3);
    assert!(st.requests.load(SeqCst) > 0);
    drop(m);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Paused means paused, whatever else the list is doing; and the end of the list is announced once.
#[tokio::test(flavor = "multi_thread")]
async fn paused_items_never_start_on_their_own() {
    let dir = std::env::temp_dir().join(format!("capy-paused-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let opts = HashMap::from([("size".to_string(), "3000000".to_string()), ("rate".into(), "300000".into())]);
    let (port, st) = server::start(0, opts).await;
    let url = |n: &str| format!("http://127.0.0.1:{port}/{n}");
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev = events.clone();
    let m = Manager::open(&dir.join("capy.db"), move |e| ev.lock().unwrap().push(e)).unwrap();
    let mut s = m.settings();
    (s.dir, s.when_done) = (dir.clone(), "nothing-real".into());
    m.set_settings(s.clone()).unwrap();
    let paused: Vec<i64> =
        (0..40).map(|i| m.add(Add { url: url(&format!("p{i}.zip")), paused: true, ..Add::default() }).unwrap()).collect();
    let run = m.add(Add { url: url("run.zip"), ..Add::default() }).unwrap();
    for _ in 0..60 {
        m.tick();
        m.pump();
        m.set_settings(m.settings()).unwrap();
        assert!(paused.iter().all(|&id| m.item(id).unwrap().status == Status::Paused));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    until(&m, "run.zip finishes", |m| m.item(run).unwrap().status == Status::Done).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let idle = |events: &Mutex<Vec<Event>>| {
        events.lock().unwrap().iter().filter(|e| matches!(e, Event::Idle { action } if action == "nothing-real")).count()
    };
    assert_eq!(idle(&events), 1);
    assert!(m.settings().when_done.is_empty(), "it must apply only once");

    // Pausing while the schedule stops everything still means paused.
    st.opts.lock().unwrap().insert("rate".into(), "20000".into());
    let id = m.add(Add { url: url("sched.zip"), ..Add::default() }).unwrap();
    until(&m, "sched.zip runs", |m| m.live().iter().any(|l| l.received > 0)).await;
    m.pause(id);
    let now = capy_engine::platform::minute_of_day();
    let hm = |x: u32| format!("{:02}:{:02}", x % 1440 / 60, x % 60);
    let mut s = m.settings();
    (s.schedule, s.start_at, s.stop_at) = (true, hm(now + 120), hm(now + 180));
    m.set_settings(s.clone()).unwrap();
    until(&m, "it stops", |m| m.item(id).unwrap().status != Status::Running).await;
    s.schedule = false;
    m.set_settings(s).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(m.item(id).unwrap().status, Status::Paused);
    m.shutdown().await;
    drop(m);
    let _ = std::fs::remove_dir_all(&dir);
}
