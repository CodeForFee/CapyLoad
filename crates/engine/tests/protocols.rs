//! HLS, FTP, SFTP, Metalink and BitTorrent against servers running inside the test.
#[path = "../examples/testserver.rs"]
#[allow(dead_code)]
mod server;

use aes::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
use capy_engine::queue::{Add, Item, Manager, Status};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::AtomicUsize, atomic::Ordering::SeqCst};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

struct Env {
    dir: PathBuf,
    m: Arc<Manager>,
}

impl Env {
    fn new(n: &str) -> Env {
        let dir = std::env::temp_dir().join(format!("capy-proto-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("dl")).unwrap();
        let m = Manager::open(&dir.join("capy.db"), |_| {}).unwrap();
        let mut s = m.settings();
        (s.dir, s.categorize) = (dir.join("dl"), false);
        m.set_settings(s).unwrap();
        Env { dir, m }
    }

    async fn finish(&self, id: i64) -> Item {
        for _ in 0..3600 {
            let i = self.m.item(id).unwrap();
            if matches!(i.status, Status::Done | Status::Error) {
                return i;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("timed out: {:?}", self.m.item(id));
    }

    async fn get(&self, url: String) -> Item {
        let id = self.m.add(Add { url, ..Add::default() }).unwrap();
        self.finish(id).await
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn data(n: usize) -> Vec<u8> {
    let mut v = vec![0; n];
    server::fill(0, &mut v);
    v
}

fn same(p: &Path, want: &[u8]) {
    let got = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    assert_eq!(got.len(), want.len(), "{}", p.display());
    assert!(got == want, "content differs at {:?}", got.iter().zip(want).position(|(a, b)| a != b));
}

#[tokio::test(flavor = "multi_thread")]
async fn hls_master_aes_and_resume() {
    let e = Env::new("hls");
    let (port, st) = server::start(0, HashMap::new()).await;
    let put = |p: &str, b: Vec<u8>| st.files.lock().unwrap().insert(p.into(), b);
    let plain = data(3_000_000);
    let key = [7u8; 16];
    put("/k/key", key.to_vec());
    let mut list = String::from("#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXT-X-MEDIA-SEQUENCE:100\n#EXT-X-KEY:METHOD=AES-128,URI=\"/k/key\"\n");
    for (i, c) in plain.chunks(100_000).enumerate() {
        let iv = (100 + i as u128).to_be_bytes();
        let enc = cbc::Encryptor::<aes::Aes128>::new(&key.into(), &iv.into()).encrypt_padded_vec::<Pkcs7>(c);
        put(&format!("/hi/s{i}.ts"), enc);
        list += &format!("#EXTINF:4,\ns{i}.ts\n");
    }
    put("/hi/p.m3u8", (list + "#EXT-X-ENDLIST\n").into_bytes());
    put("/lo/p.m3u8", b"#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXTINF:4,\ns.ts\n#EXT-X-ENDLIST\n".to_vec());
    put("/lo/s.ts", data(5000));
    put(
        "/film.m3u8",
        b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=640x360\nlo/p.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=9,RESOLUTION=1920x1080\nhi/p.m3u8\n".to_vec(),
    );
    let base = format!("http://127.0.0.1:{port}");
    let i = e.get(format!("{base}/film.m3u8")).await;
    assert_eq!(i.status, Status::Done, "{i:?}");
    same(&i.path().unwrap(), &plain);
    assert_eq!(i.name.as_deref(), Some("film.ts"));

    // Quality choice.
    let id = e.m.add(Add { url: format!("{base}/film.m3u8"), format: "480".into(), ..Add::default() }).unwrap();
    let i = e.finish(id).await;
    same(&i.path().unwrap(), &data(5000));
    assert_eq!(i.name.as_deref(), Some("film (1).ts"));

    // Interrupted in the middle: the second run only fetches the rest.
    st.opts.lock().unwrap().insert("latency".into(), "400".into());
    let id = e.m.add(Add { url: format!("{base}/hi/p.m3u8"), ..Add::default() }).unwrap();
    for _ in 0..200 {
        if e.m.live().iter().any(|l| l.done >= 1_000_000) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    e.m.pause(id);
    for _ in 0..100 {
        if e.m.item(id).unwrap().status == Status::Paused {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(e.m.item(id).unwrap().status, Status::Paused);
    st.opts.lock().unwrap().remove("latency");
    let before = st.requests.load(SeqCst);
    e.m.resume(id, false);
    let i = e.finish(id).await;
    same(&i.path().unwrap(), &plain);
    let again = st.requests.load(SeqCst) - before;
    assert!(again < 30, "nothing was resumed: {again} requests");
    let left: Vec<_> = std::fs::read_dir(e.dir.join("dl")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.len(), 3, "{left:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn hls_crawling_segment_does_not_hold_up_the_rest() {
    let e = Env::new("hedge");
    let (port, st) = server::start(0, HashMap::new()).await;
    let mut list = String::from("#EXTM3U\n#EXT-X-TARGETDURATION:4\n");
    for i in 0..40 {
        let slow = if i % 10 == 5 { "&slowfirst=1" } else { "" };
        list += &format!("#EXTINF:4,\n/s?size=300000&i={i}{slow}\n");
    }
    st.files.lock().unwrap().insert("/v.m3u8".into(), (list + "#EXT-X-ENDLIST\n").into_bytes());
    let t = std::time::Instant::now();
    // At 5 kB/s one crawling segment alone would need a minute.
    let i = e.get(format!("http://127.0.0.1:{port}/v.m3u8")).await;
    assert_eq!(i.status, Status::Done, "{i:?}");
    same(&i.path().unwrap(), &data(300_000).repeat(40));
    assert!(t.elapsed() < Duration::from_secs(20), "{:?}", t.elapsed());
    assert!(st.requests.load(SeqCst) < 60, "fetched too much twice: {}", st.requests.load(SeqCst));
}

/// Just enough FTP: USER PASS TYPE SIZE MDTM EPSV PASV REST RETR.
async fn ftp_server(body: Vec<u8>, peak: Arc<AtomicUsize>) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let body = Arc::new(body);
    let open = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let (body, open, peak) = (body.clone(), open.clone(), peak.clone());
            tokio::spawn(async move {
                let n = open.fetch_add(1, SeqCst) + 1;
                peak.fetch_max(n, SeqCst);
                let (r, mut w) = s.into_split();
                let mut r = BufReader::new(r).lines();
                let (mut data, mut rest, mut user) = (None::<TcpListener>, 0usize, String::new());
                let mut reply = "220 hi\r\n".to_string();
                while w.write_all(reply.as_bytes()).await.is_ok() {
                    let Ok(Some(line)) = r.next_line().await else { break };
                    let (cmd, arg) = line.split_once(' ').unwrap_or((&line, ""));
                    reply = match cmd.to_uppercase().as_str() {
                        "USER" => {
                            user = arg.into();
                            "331 pw\r\n".into()
                        }
                        "PASS" if user == "me" && arg == "p@ss" => "230 ok\r\n".into(),
                        "PASS" => "530 no\r\n".into(),
                        "SIZE" => format!("213 {}\r\n", body.len()),
                        "MDTM" => "213 20260102030405\r\n".into(),
                        "REST" => {
                            rest = arg.parse().unwrap();
                            "350 ok\r\n".into()
                        }
                        "PASV" => {
                            let d = TcpListener::bind("127.0.0.1:0").await.unwrap();
                            let p = d.local_addr().unwrap().port();
                            data = Some(d);
                            format!("227 ok (127,0,0,1,{},{})\r\n", p >> 8, p & 255)
                        }
                        "RETR" => {
                            let _ = w.write_all(b"150 go\r\n").await;
                            let (mut d, _) = data.take().unwrap().accept().await.unwrap();
                            for c in body[rest..].chunks(16 << 10) {
                                if d.write_all(c).await.is_err() {
                                    break;
                                }
                                tokio::time::sleep(Duration::from_millis(4)).await;
                            }
                            drop(d);
                            rest = 0;
                            "226 done\r\n".into()
                        }
                        _ => "200 ok\r\n".into(),
                    };
                }
                open.fetch_sub(1, SeqCst);
            });
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn ftp_segmented() {
    let e = Env::new("ftp");
    let (body, peak) = (data(12_000_000), Arc::new(AtomicUsize::new(0)));
    let port = ftp_server(body.clone(), peak.clone()).await;
    let i = e.get(format!("ftp://me:p%40ss@127.0.0.1:{port}/dir/a%20b.bin")).await;
    assert_eq!(i.status, Status::Done, "{i:?}");
    assert_eq!(i.name.as_deref(), Some("a b.bin"));
    same(&i.path().unwrap(), &body);
    assert!(!i.url.contains("p%40ss"), "password kept in the link");
    assert!(peak.load(SeqCst) >= 4, "only {} connections", peak.load(SeqCst));
    let i = e.get(format!("ftp://me:wrong@127.0.0.1:{port}/x")).await;
    assert_eq!(i.status, Status::Error);
}

struct Ssh(HashMap<russh::ChannelId, russh::Channel<russh::server::Msg>>, Arc<Vec<u8>>);
impl russh::server::Handler for Ssh {
    type Error = russh::Error;
    async fn auth_password(&mut self, user: &str, pass: &str) -> Result<russh::server::Auth, russh::Error> {
        Ok(if (user, pass) == ("me", "p@ss") { russh::server::Auth::Accept } else { russh::server::Auth::reject() })
    }
    async fn channel_open_session(
        &mut self,
        c: russh::Channel<russh::server::Msg>,
        reply: russh::server::ChannelOpenHandle,
        _: &mut russh::server::Session,
    ) -> Result<(), russh::Error> {
        self.0.insert(c.id(), c);
        reply.accept().await;
        Ok(())
    }
    async fn subsystem_request(
        &mut self,
        id: russh::ChannelId,
        _: &str,
        s: &mut russh::server::Session,
    ) -> Result<(), russh::Error> {
        s.channel_success(id)?;
        let c = self.0.remove(&id).unwrap();
        russh_sftp::server::run(c.into_stream(), Sftp(self.1.clone())).await;
        Ok(())
    }
}

struct Sftp(Arc<Vec<u8>>);
impl Sftp {
    fn attrs(&self, id: u32) -> russh_sftp::protocol::Attrs {
        let mut attrs = russh_sftp::protocol::FileAttributes::empty();
        (attrs.size, attrs.mtime, attrs.atime) = (Some(self.0.len() as u64), Some(1_700_000_000), Some(1_700_000_000));
        russh_sftp::protocol::Attrs { id, attrs }
    }
}
impl russh_sftp::server::Handler for Sftp {
    type Error = russh_sftp::protocol::StatusCode;
    fn unimplemented(&self) -> Self::Error {
        russh_sftp::protocol::StatusCode::OpUnsupported
    }
    async fn open(
        &mut self,
        id: u32,
        path: russh_sftp::protocol::SftpString,
        _: russh_sftp::protocol::OpenFlags,
        _: russh_sftp::protocol::FileAttributes,
    ) -> Result<russh_sftp::protocol::Handle, Self::Error> {
        Ok(russh_sftp::protocol::Handle { id, handle: path.into() })
    }
    async fn close(
        &mut self,
        id: u32,
        _: russh_sftp::protocol::SftpHandle,
    ) -> Result<russh_sftp::protocol::Status, Self::Error> {
        Ok(russh_sftp::protocol::Status {
            id,
            status_code: russh_sftp::protocol::StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        })
    }
    async fn read(
        &mut self,
        id: u32,
        _: russh_sftp::protocol::SftpHandle,
        off: u64,
        len: u32,
    ) -> Result<russh_sftp::protocol::Data, Self::Error> {
        let off = off as usize;
        if off >= self.0.len() {
            return Err(russh_sftp::protocol::StatusCode::Eof);
        }
        let end = (off + len as usize).min(self.0.len());
        Ok(russh_sftp::protocol::Data { id, data: self.0[off..end].to_vec() })
    }
    async fn stat(
        &mut self,
        id: u32,
        _: russh_sftp::protocol::SftpString,
    ) -> Result<russh_sftp::protocol::Attrs, Self::Error> {
        Ok(self.attrs(id))
    }
    async fn fstat(
        &mut self,
        id: u32,
        _: russh_sftp::protocol::SftpHandle,
    ) -> Result<russh_sftp::protocol::Attrs, Self::Error> {
        Ok(self.attrs(id))
    }
}

async fn ssh_server(port: u16, body: Arc<Vec<u8>>) -> (u16, tokio::task::JoinHandle<()>) {
    let key = russh::keys::PrivateKey::random(&mut rand::rng(), russh::keys::Algorithm::Ed25519).unwrap();
    let cfg = Arc::new(russh::server::Config {
        keys: vec![key],
        auth_rejection_time: Duration::from_millis(10),
        ..Default::default()
    });
    let l = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    let port = l.local_addr().unwrap().port();
    let h = tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let (cfg, body) = (cfg.clone(), body.clone());
            tokio::spawn(async move {
                if let Ok(r) = russh::server::run_stream(cfg, s, Ssh(HashMap::new(), body)).await {
                    let _ = r.await;
                }
            });
        }
    });
    (port, h)
}

#[tokio::test(flavor = "multi_thread")]
async fn sftp_segmented_and_host_key_pinned() {
    let e = Env::new("sftp");
    let body = Arc::new(data(8_000_000));
    let (port, h) = ssh_server(0, body.clone()).await;
    let url = format!("sftp://me:p%40ss@127.0.0.1:{port}/a.bin");
    let i = e.get(url.clone()).await;
    assert_eq!(i.status, Status::Done, "{i:?}");
    same(&i.path().unwrap(), &body);
    let i = e.get(format!("sftp://me:bad@127.0.0.1:{port}/b.bin")).await;
    assert_eq!(i.status, Status::Error);
    // Same address, different key: refuse, do not send the password.
    h.abort();
    let _ = h.await;
    let (_, _h) = ssh_server(port, body).await;
    let i = e.get(url).await;
    assert!(i.error.as_deref().unwrap_or("").contains("host key"), "{i:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn metalink_expands_and_verifies() {
    let e = Env::new("meta");
    let (port, st) = server::start(0, HashMap::from([("size".into(), "3000000".into())])).await;
    let sha = capy_engine::tools::sha256_hex(&data(3_000_000));
    let u = |p: &str| format!("http://127.0.0.1:{port}/{p}");
    let xml = format!(
        r#"<metalink xmlns="urn:ietf:params:xml:ns:metalink"><file name="one.bin"><hash type="sha-256">{sha}</hash><url>{}</url><url>{}</url></file>
        <file name="two.bin"><hash type="sha-256">{}</hash><url>{}</url></file></metalink>"#,
        u("m1"), u("m2"), "0".repeat(64), u("m3"),
    );
    st.files.lock().unwrap().insert("/x.meta4".into(), xml.into_bytes());
    let i = e.get(u("x.meta4")).await;
    assert_eq!(i.status, Status::Done, "{i:?}");
    same(&e.dir.join("dl/one.bin"), &data(3_000_000));
    let two = e.m.items().into_iter().find(|i| i.url.ends_with("/m3")).unwrap().id;
    let two = e.finish(two).await;
    assert!(two.error.as_deref().unwrap_or("").contains("checksum"), "{two:?}");
    assert!(!e.dir.join("dl/two.bin").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn torrent_from_a_local_seeder() {
    use librqbit::{AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, Session, SessionOptions};
    let e = Env::new("bt");
    let src = e.dir.join("seed/pack");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("a.bin"), data(6_000_000)).unwrap();
    std::fs::write(src.join("b.bin"), data(500_000)).unwrap();
    let opts = SessionOptions {
        dht: None,
        listen: Some(ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
        disable_local_service_discovery: true,
        ..Default::default()
    };
    let seeder = Session::new_with_opts(e.dir.join("seed"), opts).await.unwrap();
    let (port, st) = server::start(0, HashMap::new()).await;
    // A tracker that always answers with our seeder.
    let sp = seeder.listen_addr().unwrap().port();
    let mut answer = b"d8:intervali5e5:peers6:\x7f\x00\x00\x01".to_vec();
    answer.extend([(sp >> 8) as u8, sp as u8, b'e']);
    st.files.lock().unwrap().insert("/announce".into(), answer);
    let t = librqbit::create_torrent(
        &src,
        CreateTorrentOptions { trackers: vec![format!("http://127.0.0.1:{port}/announce")], piece_length: Some(65536), ..Default::default() },
        &librqbit::spawn_utils::BlockingSpawner::new(4),
    )
    .await
    .unwrap();
    let bytes = t.as_bytes().unwrap();
    st.files.lock().unwrap().insert("/pack.torrent".into(), bytes.to_vec());
    let o = AddTorrentOptions { overwrite: true, output_folder: Some(src.to_string_lossy().into_owned()), ..Default::default() };
    seeder.add_torrent(AddTorrent::from_bytes(bytes), Some(o)).await.unwrap();

    let url = format!("http://127.0.0.1:{port}/pack.torrent");
    let (name, files) = e.m.torrents.list(&url).await.unwrap();
    assert_eq!((name.as_str(), files.len()), ("pack", 2));
    let a = files.iter().find(|f| f.name.ends_with("a.bin")).unwrap().index;
    let id = e.m.add(Add { url, files: Some(vec![a]), ..Add::default() }).unwrap();
    let i = e.finish(id).await;
    assert_eq!(i.status, Status::Done, "{i:?}");
    same(&e.dir.join("dl/pack/a.bin"), &data(6_000_000));
    assert!(std::fs::metadata(e.dir.join("dl/pack/b.bin")).map_or(0, |m| m.len()) < 500_000 || !e.dir.join("dl/pack/b.bin").exists()
        || std::fs::read(e.dir.join("dl/pack/b.bin")).unwrap() != data(500_000), "unselected file was downloaded");
}

/// A damaged installation says what is missing instead of failing oddly.
#[tokio::test(flavor = "multi_thread")]
async fn missing_tools_are_named() {
    let e = Env::new("tools");
    if std::env::var_os("CAPYLOAD_TOOLS").is_some() {
        return;
    }
    let i = e.get("https://www.youtube.com/watch?v=x".into()).await;
    assert!(i.error.as_deref().unwrap_or("").contains("yt-dlp is missing"), "{i:?}");
    let (port, st) = server::start(0, HashMap::new()).await;
    st.files.lock().unwrap().insert(
        "/v.m3u8".into(),
        b"#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"x\",DEFAULT=YES,URI=\"a.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"a\"\nv2.m3u8\n".to_vec(),
    );
    let i = e.get(format!("http://127.0.0.1:{port}/v.m3u8")).await;
    assert!(i.error.as_deref().unwrap_or("").contains("ffmpeg is missing"), "{i:?}");
}

/// Real network, real tools. `CAPYLOAD_TOOLS=src-tauri/tools CAPY_LIVE=dir cargo test --test protocols live -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads helpers and public test streams"]
async fn live() {
    let dir = PathBuf::from(std::env::var_os("CAPY_LIVE").expect("CAPY_LIVE"));
    std::fs::create_dir_all(&dir).unwrap();
    let m = Manager::open(&dir.join("capy.db"), |_| {}).unwrap();
    let mut s = m.settings();
    (s.dir, s.categorize) = (dir.join("dl"), false);
    m.set_settings(s).unwrap();
    let env = Env { dir: std::env::temp_dir().join("capy-live-unused"), m };
    for (url, format) in [
        ("https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8", "360"),
        ("https://devstreaming-cdn.apple.com/videos/streaming/examples/img_bipbop_adv_example_fmp4/master.m3u8", "360"),
        ("https://dash.akamaized.net/akamai/bbb_30fps/bbb_30fps.mpd", "240"),
        ("https://www.youtube.com/watch?v=aqz-KE-bpKQ", "360"),
        ("https://commons.wikimedia.org/wiki/File:Big_Buck_Bunny_Trailer_400p.ogv", "360"),
    ] {
        let kind = (!url.ends_with("m3u8")).then_some(capy_engine::link::Kind::Site);
        let id = env.m.add(Add { url: url.into(), format: format.into(), kind, ..Add::default() }).unwrap();
        let t = std::time::Instant::now();
        let i = loop {
            let i = env.m.item(id).unwrap();
            if matches!(i.status, Status::Done | Status::Error) || t.elapsed() > Duration::from_secs(240) {
                break i;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        println!("{:?} {:?} {} MB in {:.1}s {:?}", i.status, i.name, i.done >> 20, t.elapsed().as_secs_f64(), i.error);
    }
}

/// Public demo server with a trusted certificate: FTP, FTPS and SFTP against software we did not write.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "uses test.rebex.net"]
async fn rebex() {
    let e = Env::new("rebex");
    for u in ["ftp", "ftps", "sftp"] {
        let i = e.get(format!("{u}://demo:password@test.rebex.net/readme.txt")).await;
        println!("{u}: {:?} {:?} {} bytes {:?}", i.status, i.name, i.done, i.error);
        assert_eq!(i.status, Status::Done);
    }
    let i = e.get("ftps://demo:password@194.108.117.16/readme.txt".into()).await;
    println!("certificate for another name: {:?} {:?}", i.status, i.error);
    assert_eq!(i.status, Status::Error, "the certificate must match the host");
}

/// A real swarm, found through DHT alone. Stops after 30 MB.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "joins a public torrent"]
async fn magnet() {
    let e = Env::new("magnet");
    let url = std::env::var("CAPY_TORRENT").expect("CAPY_TORRENT");
    let dir = e.dir.clone();
    let mut req = capy_engine::http::Request::new(url, &dir);
    req.name = Some("t.torrent".into());
    let f = capy_engine::http::download(&req, &Arc::default(), &capy_engine::CancellationToken::new()).await.unwrap();
    let bytes = std::fs::read(f).unwrap();
    let hash = librqbit::torrent_from_bytes(&bytes).unwrap().info_hash.as_string();
    let link = format!("magnet:?xt=urn:btih:{hash}");
    let t = std::time::Instant::now();
    let (name, files) = e.m.torrents.list(&link).await.unwrap();
    println!("metadata in {:.1}s: {name}, {} file(s)", t.elapsed().as_secs_f64(), files.len());
    let id = e.m.add(Add { url: link, ..Add::default() }).unwrap();
    let t = std::time::Instant::now();
    let mut best = 0;
    while t.elapsed() < Duration::from_secs(120) {
        if let Some(l) = e.m.live().into_iter().find(|l| l.id == id) {
            best = best.max(l.conns);
            if l.done > 30 << 20 {
                println!("{} MB in {:.1}s, up to {best} peers", l.done >> 20, t.elapsed().as_secs_f64());
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    e.m.pause(id);
    for _ in 0..50 {
        if e.m.item(id).unwrap().status == Status::Paused {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let i = e.m.item(id).unwrap();
    assert!(i.status == Status::Paused && i.done > 30 << 20, "{i:?}");
}

/// Picture and sound from two addresses become one playable file. `CAPYLOAD_TOOLS=src-tauri/tools`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs ffmpeg with encoders"]
async fn picture_and_sound_are_joined() {
    let e = Env::new("pair");
    let ff = PathBuf::from(std::env::var_os("CAPYLOAD_TOOLS").expect("CAPYLOAD_TOOLS")).join("ffmpeg.exe");
    let run = |args: &[&str]| {
        let o = std::process::Command::new(&ff).args(["-hide_banner", "-v", "error", "-y"]).args(args).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    let (v, a) = (e.dir.join("v.mp4"), e.dir.join("a.mp4"));
    run(&["-f", "lavfi", "-i", "testsrc=d=3:s=320x240", "-pix_fmt", "yuv420p", v.to_str().unwrap()]);
    run(&["-f", "lavfi", "-i", "sine=d=3", a.to_str().unwrap()]);
    let (port, st) = server::start(0, HashMap::new()).await;
    st.files.lock().unwrap().insert("/v.mp4".into(), std::fs::read(&v).unwrap());
    st.files.lock().unwrap().insert("/a.mp4".into(), std::fs::read(&a).unwrap());
    let u = |p: &str| format!("http://127.0.0.1:{port}/{p}");
    let add = Add { url: u("v.mp4"), audio: Some(u("a.mp4")), name: Some("Facebook 123.mp4".into()), ..Add::default() };
    let i = e.finish(e.m.add(add).unwrap()).await;
    assert_eq!((i.status, i.name.as_deref()), (Status::Done, Some("Facebook 123.mp4")), "{i:?}");
    let o = std::process::Command::new(&ff).args(["-hide_banner", "-i"]).arg(i.path().unwrap()).output().unwrap();
    let info = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(info.contains("Video:") && info.contains("Audio:"), "{info}");
    let left: Vec<_> = std::fs::read_dir(e.dir.join("dl")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(e.m.add(Add { url: u("v.mp4"), audio: Some("file:///c:/x".into()), ..Add::default() }).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn pieces_of_a_video_are_recognised() {
    let (port, st) = server::start(0, HashMap::new()).await;
    let boxed = |kind: &[u8]| [&[0, 0, 0, 24][..], kind, &[0u8; 64]].concat();
    for (p, k) in [("/whole", &b"ftyp"[..]), ("/piece", b"moof"), ("/index", b"sidx"), ("/seg", b"styp"), ("/webm", b"\x9fB\x86\x81")] {
        st.files.lock().unwrap().insert(p.into(), boxed(k));
    }
    let c = capy_engine::http::clients(&capy_engine::http::Request::new("", "")).unwrap().remove(0);
    for (p, want) in [("whole", false), ("piece", true), ("index", true), ("seg", true), ("webm", false)] {
        let got = capy_engine::http::is_fragment(&c, &format!("http://127.0.0.1:{port}/{p}")).await.unwrap();
        assert_eq!(got, want, "{p}");
    }
}

/// What the bar on a video offers is what gets downloaded: smallest picture with sound, MP3, subtitles.
/// `CAPYLOAD_TOOLS=... CAPY_PAGES="url url" cargo test --test protocols qualities -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "public video pages"]
async fn qualities() {
    let e = Env::new("qualities");
    for url in std::env::var("CAPY_PAGES").expect("CAPY_PAGES").split(' ') {
        let t = std::time::Instant::now();
        let c = capy_engine::site::choices(&e.m.tools, &capy_engine::http::Request::new(url, "")).await.unwrap();
        let read = t.elapsed();
        capy_engine::site::choices(&e.m.tools, &capy_engine::http::Request::new(url, "")).await.unwrap();
        println!("read {read:?}, again {:?}", t.elapsed() - read);
        assert!(t.elapsed() - read < read / 4, "asked twice, read twice");
        println!("{url}: {:#?}", c);
        let mut formats = vec![c.formats.last().map(|f| f.format.clone()).unwrap_or_default()];
        formats.extend(c.audio.iter().map(|a| a.format.to_string()));
        formats.extend(c.subs.iter().take(1).map(|s| s.format.clone()));
        for format in formats {
            let id = e.m.add(Add { url: url.into(), kind: Some(capy_engine::link::Kind::Site), format: format.clone(), ..Add::default() }).unwrap();
            let t = std::time::Instant::now();
            let i = e.finish(id).await;
            println!("  {:?} [{format}] {:?} {:?} {} bytes {:?}", t.elapsed(), i.status, i.name, i.done, i.error);
            assert_eq!(i.status, Status::Done);
            if !c.audio.is_empty() && !format.starts_with("sub:") {
                let f = e.m.tools.ffmpeg().unwrap();
                let out = std::process::Command::new(f).arg("-i").arg(e.dir.join("dl").join(i.name.unwrap())).output().unwrap();
                assert!(String::from_utf8_lossy(&out.stderr).contains("Audio:"), "silent");
            }
        }
    }
}
