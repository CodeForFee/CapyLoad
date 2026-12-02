//! HLS: segments in parallel, written in order. Plain and AES-128 streams; DRM is refused.
use crate::http::{Request, clients};
use crate::tools::Tools;
use crate::{CancellationToken, Error, Stats, filename, platform};
use aes::cipher::block_padding::Pkcs7;
use aes::cipher::{BlockModeDecrypt, KeyIvInit};
use futures_util::stream::{self, FuturesUnordered, StreamExt};
use m3u8_rs::{AlternativeMediaType, KeyMethod, MediaPlaylist, Playlist};
use reqwest::{Client, header};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tokio::time::{sleep, timeout};
use url::Url;

const PARALLEL: usize = 16;
const MAX_PLAYLIST: usize = 32 << 20;
const MAX_SEGMENT: u64 = 1 << 30;

#[derive(Clone, Debug)]
struct Part {
    url: Url,
    range: Option<(u64, u64)>,
    key: Option<(Url, [u8; 16])>,
}

#[derive(Serialize, Deserialize, Default)]
struct Journal {
    parts: usize,
    bytes: u64,
    of: usize,
}

struct Net {
    client: Client,
    keys: Mutex<HashMap<Url, [u8; 16]>>,
    limiter: Arc<crate::Limiter>,
    st: Arc<Stats>,
    /// Running average time per finished segment, ms.
    typical: AtomicU64,
}

fn other(e: impl std::fmt::Display) -> Error {
    Error::Other(e.to_string())
}

impl Net {
    async fn fetch(&self, url: &Url, range: Option<(u64, u64)>, max: u64, count: bool) -> Result<(Url, Vec<u8>), Error> {
        let mut tries = 0;
        loop {
            let r = self.fetch_once(url, range, max, count).await;
            tries += 1;
            match &r {
                Err(Error::Net(_) | Error::Stalled | Error::Truncated | Error::Throttled { .. } | Error::Status(500..))
                    if tries < 6 =>
                {
                    sleep(Duration::from_millis(250 << tries)).await
                }
                _ => return r,
            }
        }
    }

    async fn fetch_once(&self, url: &Url, range: Option<(u64, u64)>, max: u64, count: bool) -> Result<(Url, Vec<u8>), Error> {
        let mut rq = self.client.get(url.clone());
        if let Some((s, e)) = range {
            rq = rq.header(header::RANGE, format!("bytes={s}-{}", e - 1));
        }
        let mut r = timeout(Duration::from_secs(30), rq.send()).await.map_err(|_| Error::Stalled)??;
        match r.status().as_u16() {
            status @ (429 | 503) => return Err(Error::Throttled { status, retry_after: None }),
            206 => {}
            200 if range.is_none() => {}
            200 => return Err(Error::BadRange),
            s => return Err(Error::Status(s)),
        }
        let want = r.content_length();
        let base = r.url().clone();
        let mut out = Vec::with_capacity(want.unwrap_or(0).min(max) as usize);
        while let Some(c) = timeout(Duration::from_secs(15), r.chunk()).await.map_err(|_| Error::Stalled)?? {
            if out.len() as u64 + c.len() as u64 > max {
                return Err(other("response too large"));
            }
            if count {
                self.limiter.take(c.len()).await;
                self.st.received.fetch_add(c.len() as u64, Relaxed);
            }
            out.extend_from_slice(&c);
        }
        if want.is_some_and(|w| w != out.len() as u64) {
            return Err(Error::Truncated);
        }
        Ok((base, out))
    }

    async fn part(&self, p: &Part) -> Result<Vec<u8>, Error> {
        self.st.conns.fetch_add(1, Relaxed);
        let r = self.hedged(p).await;
        self.st.conns.fetch_sub(1, Relaxed);
        let mut data = r?;
        let Some((key_url, iv)) = &p.key else { return Ok(data) };
        let key = {
            let mut keys = self.keys.lock().await;
            match keys.get(key_url) {
                Some(k) => *k,
                None => {
                    let k: [u8; 16] = self.fetch(key_url, None, 64, false).await?.1.try_into().map_err(|_| other("bad AES-128 key"))?;
                    keys.insert(key_url.clone(), k);
                    k
                }
            }
        };
        let n = cbc::Decryptor::<aes::Aes128>::new(&key.into(), &(*iv).into())
            .decrypt_padded::<Pkcs7>(&mut data)
            .map_err(|_| other("segment could not be decrypted"))?
            .len();
        data.truncate(n);
        Ok(data)
    }

    /// Segments are written in order, so one crawling connection would hold up all the others. When
    /// one takes far longer than its peers, ask again on another connection and keep the first answer.
    /// Relative on purpose: on a slow line every segment is slow and nothing is fetched twice.
    async fn hedged(&self, p: &Part) -> Result<Vec<u8>, Error> {
        let t = Instant::now();
        let mut tries = FuturesUnordered::new();
        tries.push(self.fetch(&p.url, p.range, MAX_SEGMENT, true));
        let mut asked = 1;
        loop {
            tokio::select! {
                Some(r) = tries.next() => match r {
                    Ok((_, data)) => {
                        let ms = t.elapsed().as_millis() as u64;
                        let old = self.typical.load(Relaxed);
                        // A hedged time is an outlier, not what to expect.
                        if asked == 1 {
                            self.typical.store(if old == 0 { ms.max(1) } else { (old * 7 + ms) / 8 }, Relaxed);
                        }
                        return Ok(data);
                    }
                    Err(e) if tries.is_empty() => return Err(e),
                    Err(_) => {}
                },
                _ = sleep(Duration::from_millis(500)), if asked < 3 => {
                    let usual = self.typical.load(Relaxed);
                    if usual > 0 && t.elapsed() > Duration::from_millis((usual * 4).max(3000) * asked) {
                        asked += 1;
                        tries.push(self.fetch(&p.url, p.range, MAX_SEGMENT, true));
                    }
                }
            }
        }
    }

    async fn media(&self, url: &Url) -> Result<(Url, MediaPlaylist), Error> {
        let (base, text) = self.fetch(url, None, MAX_PLAYLIST as u64, false).await?;
        match m3u8_rs::parse_playlist_res(&normalize(&text)) {
            Ok(Playlist::MediaPlaylist(m)) => Ok((base, m)),
            _ => Err(other("not a media playlist")),
        }
    }
}

/// m3u8-rs 6.0.1 drops `#EXT-X-KEY:METHOD=NONE` unless it carries an IV (its check is inverted),
/// which would make us "decrypt" plain segments into garbage.
fn normalize(playlist: &[u8]) -> Vec<u8> {
    String::from_utf8_lossy(playlist).replace("#EXT-X-KEY:METHOD=NONE", "#EXT-X-KEY:METHOD=NONE,IV=0x0").into_bytes()
}

fn join(base: &Url, uri: &str) -> Result<Url, Error> {
    let u = base.join(uri).map_err(other)?;
    if matches!(u.scheme(), "http" | "https") { Ok(u) } else { Err(other("playlist points outside the web")) }
}

/// Flatten a media playlist: `(sequence number, part)`, init sections repeated only when they change.
fn parts(base: &Url, m: &MediaPlaylist, after: Option<u64>) -> Result<(Vec<(u64, Part)>, bool), Error> {
    let mut out = Vec::new();
    let (mut key, mut map, mut emitted) = (None, None, None::<String>);
    let mut next_off: HashMap<Url, u64> = HashMap::new();
    for (i, s) in m.segments.iter().enumerate() {
        let seq = m.media_sequence + i as u64;
        // Both stay in force until the next tag.
        if s.key.is_some() {
            key = s.key.clone();
        }
        if s.map.is_some() {
            map = s.map.clone();
        }
        let crypt = match &key {
            None => None,
            Some(k) => match k.method {
                KeyMethod::None => None,
                KeyMethod::AES128 if k.keyformat.as_deref().is_none_or(|f| f == "identity") => {
                    let uri = k.uri.as_deref().ok_or_else(|| other("key without address"))?;
                    let iv = match &k.iv {
                        Some(h) => {
                            let h = h.trim_start_matches("0x").trim_start_matches("0X");
                            u128::from_str_radix(h, 16).map_err(other)?
                        }
                        None => seq as u128,
                    };
                    Some((join(base, uri)?, iv.to_be_bytes()))
                }
                _ => return Err(other("this stream is DRM protected")),
            },
        };
        let url = join(base, &s.uri)?;
        let range = s.byte_range.as_ref().map(|r| {
            let start = r.offset.unwrap_or_else(|| next_off.get(&url).copied().unwrap_or(0));
            next_off.insert(url.clone(), start.saturating_add(r.length));
            (start, start.saturating_add(r.length))
        });
        if after.is_some_and(|a| seq <= a) {
            // Already written, and so was its init section.
            emitted = map.as_ref().map(|m| m.uri.clone());
            continue;
        }
        if let Some(mp) = &map
            && emitted.as_ref() != Some(&mp.uri)
        {
            let range = mp.byte_range.as_ref().map(|r| (r.offset.unwrap_or(0), r.offset.unwrap_or(0).saturating_add(r.length)));
            out.push((seq, Part { url: join(base, &mp.uri)?, range, key: None }));
            emitted = Some(mp.uri.clone());
        }
        out.push((seq, Part { url, range, key: crypt }));
    }
    Ok((out, map.is_some()))
}

fn wanted_height(format: &str) -> u64 {
    format.parse().unwrap_or(u64::MAX)
}

/// Fetch one media playlist into `file`. Returns the extension that fits the stream.
async fn track(
    net: &Net,
    url: &Url,
    file: &Path,
    cancel: &CancellationToken,
) -> Result<&'static str, Error> {
    let (base, first) = net.media(url).await?;
    let journal_path = filename::journal_path(file);
    let (mut todo, fmp4) = parts(&base, &first, None)?;
    let live = !first.end_list;
    let of = todo.len();
    let mut j: Journal = std::fs::read(&journal_path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(file)?;
    if live || j.of != of || j.parts > of || f.metadata()?.len() < j.bytes {
        j = Journal { of, ..Journal::default() };
    }
    f.set_len(j.bytes)?;
    f.seek(SeekFrom::End(0))?;
    todo.drain(..j.parts);
    let mut last = None;
    let mut written = 0;
    loop {
        last = todo.last().map(|(s, _)| *s).or(last);
        let mut s = stream::iter(std::mem::take(&mut todo).into_iter().map(|(_, p)| async move { net.part(&p).await })).buffered(PARALLEL);
        loop {
            let data = tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    f.sync_data()?;
                    std::fs::write(&journal_path, serde_json::to_vec(&j).map_err(other)?)?;
                    // Stopping a live recording means keeping what was recorded.
                    return if live { Ok(if fmp4 { "mp4" } else { "ts" }) } else { Err(Error::Paused) };
                }
                d = s.next() => match d { None => break, Some(d) => d? },
            };
            // ponytail: sequential writes on the async thread; move to spawn_blocking if slow disks show up.
            f.write_all(&data)?;
            j.parts += 1;
            j.bytes += data.len() as u64;
            written += data.len() as u64;
            net.st.done.fetch_add(data.len() as u64, Relaxed);
            if !live {
                // Sizes are not announced; extrapolate from what we have.
                net.st.total.store(j.bytes / j.parts as u64 * of as u64, Relaxed);
            }
            if written > 32 << 20 {
                written = 0;
                f.sync_data()?;
                std::fs::write(&journal_path, serde_json::to_vec(&j).map_err(other)?)?;
            }
        }
        if !live {
            break;
        }
        let wait = Duration::from_secs(first.target_duration.clamp(1, 10));
        tokio::select! { _ = cancel.cancelled() => {}, _ = sleep(wait) => {} }
        if cancel.is_cancelled() {
            break;
        }
        let (base, m) = net.media(url).await?;
        todo = parts(&base, &m, last)?.0;
        if m.end_list && todo.is_empty() {
            break;
        }
    }
    f.sync_data()?;
    Ok(if fmp4 { "mp4" } else { "ts" })
}

pub async fn download(
    req: &Request,
    format: &str,
    tools: &Tools,
    st: &Arc<Stats>,
    cancel: &CancellationToken,
) -> Result<PathBuf, Error> {
    let client = clients(req)?.remove(0);
    let net = Net { client, keys: Mutex::default(), limiter: req.limiter.clone(), st: st.clone(), typical: AtomicU64::new(0) };
    let start = Url::parse(&req.urls[0]).map_err(other)?;
    let (base, text) = net.fetch(&start, None, MAX_PLAYLIST as u64, false).await?;
    let (mut video, mut audio) = (base.clone(), None);
    match m3u8_rs::parse_playlist_res(&normalize(&text)) {
        Ok(Playlist::MediaPlaylist(_)) => {}
        Ok(Playlist::MasterPlaylist(m)) => {
            let max = wanted_height(format);
            let height = |v: &m3u8_rs::VariantStream| v.resolution.map(|r| r.height).unwrap_or(0);
            let all = || m.variants.iter().filter(|v| !v.is_i_frame);
            let v = all()
                .filter(|v| height(v) <= max)
                .max_by_key(|v| (height(v), v.bandwidth))
                .or_else(|| all().min_by_key(|v| height(v)))
                .ok_or_else(|| other("empty playlist"))?;
            video = join(&base, &v.uri)?;
            let group = v.audio.as_ref();
            audio = m
                .alternatives
                .iter()
                .filter(|a| a.media_type == AlternativeMediaType::Audio && Some(&a.group_id) == group)
                .filter(|a| a.uri.is_some())
                .max_by_key(|a| a.default)
                .and_then(|a| a.uri.as_deref())
                .map(|u| join(&base, u))
                .transpose()?;
            if format == "audio"
                && let Some(a) = audio.take()
            {
                video = a;
            }
        }
        Err(_) => return Err(other("not an HLS playlist")),
    }
    if audio.is_some() {
        tools.ffmpeg()?; // before spending any bandwidth
    }

    let name = req.name.clone().unwrap_or_else(|| {
        let n = filename::from_url(start.as_str()).unwrap_or_default();
        filename::sanitize(n.trim_end_matches(".m3u8"))
    });
    let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(name);
    let mut dir = req.dir.clone();
    if req.categorize {
        dir.push("Video");
    }
    std::fs::create_dir_all(&dir)?;
    let dir = std::path::absolute(dir)?;
    // The stem is what makes a later run find its own partial files.
    let target = dir.join(format!("{stem}.mp4"));
    *st.path.lock().unwrap() = Some(target.clone());
    st.resumable.store(true, Relaxed);
    let _awake = platform::KeepAwake::new();

    let (pv, pa) = (filename::part_path(&target), dir.join(format!("{stem}.audio.capy")));
    st.done.store([&pv, &pa].iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum(), Relaxed);
    let ext = match &audio {
        None => track(&net, &video, &pv, cancel).await?,
        Some(a) => {
            let (v, a) = tokio::join!(track(&net, &video, &pv, cancel), track(&net, a, &pa, cancel));
            let (v, _) = (v?, a?);
            v
        }
    };
    let fin = if audio.is_some() {
        let out = filename::unique(&dir.join(format!("{stem}.mkv")));
        tools.mux(&[pv.clone(), pa.clone()], &out).await?;
        let _ = std::fs::remove_file(&pv);
        let _ = std::fs::remove_file(&pa);
        out
    } else {
        let mut out = dir.join(format!("{stem}.{ext}"));
        let mut i = 1;
        while out.exists() {
            out = dir.join(format!("{stem} ({i}).{ext}"));
            i += 1;
        }
        std::fs::rename(&pv, &out)?;
        out
    };
    for p in [&pv, &pa] {
        let _ = std::fs::remove_file(filename::journal_path(p));
    }
    let _ = platform::mark_of_the_web(&fin, start.as_str());
    let size = fin.metadata()?.len();
    st.done.store(size, Relaxed);
    st.total.store(size, Relaxed);
    *st.path.lock().unwrap() = Some(fin.clone());
    Ok(fin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(s: &str) -> MediaPlaylist {
        m3u8_rs::parse_media_playlist_res(&normalize(s.as_bytes())).unwrap()
    }

    #[test]
    fn keys_maps_and_byte_ranges_carry_over() {
        let base = Url::parse("https://h/a/p.m3u8").unwrap();
        let m = media(
            "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXT-X-MEDIA-SEQUENCE:7\n#EXT-X-MAP:URI=\"init.mp4\"\n\
             #EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXTINF:4,\n#EXT-X-BYTERANGE:10@5\ns.m4s\n#EXTINF:4,\n#EXT-X-BYTERANGE:20\ns.m4s\n\
             #EXT-X-KEY:METHOD=NONE\n#EXTINF:4,\nt.m4s\n#EXT-X-ENDLIST\n",
        );
        let (p, fmp4) = parts(&base, &m, None).unwrap();
        assert!(fmp4);
        assert_eq!(p.len(), 4, "one init section plus three segments");
        assert_eq!(p[0].1.url.as_str(), "https://h/a/init.mp4");
        assert_eq!(p[1].1.range, Some((5, 15)));
        assert_eq!(p[2].1.range, Some((15, 35)));
        assert_eq!(p[2].1.key.as_ref().unwrap().1, 8u128.to_be_bytes(), "IV defaults to the sequence number");
        assert!(p[3].1.key.is_none());
        // Live refresh: nothing twice, not even the init section.
        let (p, _) = parts(&base, &m, Some(8)).unwrap();
        assert_eq!(p.iter().map(|x| x.0).collect::<Vec<_>>(), [9]);
        assert_eq!(p.len(), 1);
    }

    #[test]
    fn drm_and_local_files_are_refused() {
        let base = Url::parse("https://h/p.m3u8").unwrap();
        let head = "#EXTM3U\n#EXT-X-TARGETDURATION:4\n";
        let drm = media(&format!("{head}#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\"\n#EXTINF:4,\na.ts\n"));
        assert!(parts(&base, &drm, None).unwrap_err().to_string().contains("DRM"));
        let local = media(&format!("{head}#EXTINF:4,\nfile:///c:/windows/win.ini\n"));
        assert!(parts(&base, &local, None).is_err());
    }
}
