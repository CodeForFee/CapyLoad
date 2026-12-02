//! BitTorrent through librqbit. The session starts with the first torrent, not with the app.
use crate::{Bottleneck, CancellationToken, Error, Stats, platform};
use librqbit::{AddTorrent, DhtSessionConfig, AddTorrentOptions, AddTorrentResponse, ListenerOptions, Session, SessionOptions};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;
use tokio::sync::OnceCell;
use tokio::time::{sleep, timeout};

#[derive(Default)]
pub struct Torrents(OnceCell<Arc<Session>>);

#[derive(Serialize)]
pub struct Entry {
    pub index: usize,
    pub name: String,
    pub size: u64,
}

fn bt(e: impl std::fmt::Display) -> Error {
    Error::Other(format!("torrent: {e}"))
}

impl Torrents {
    async fn session(&self) -> Result<&Arc<Session>, Error> {
        let start = async {
            let opts = SessionOptions {
                // The default shares one port and state file with every other rqbit on the machine and
                // fails if they are taken.
                // ponytail: bootstraps from scratch each start; keep our own state file if that feels slow.
                dht: Some(DhtSessionConfig { persistence: None, ..Default::default() }),
                listen: Some(ListenerOptions { enable_upnp_port_forwarding: true, ..Default::default() }),
                client_name_and_version: Some(crate::http::USER_AGENT.replace('/', " ")),
                ..Default::default()
            };
            // Every torrent names its own folder; this default is never written to.
            Session::new_with_opts(std::env::temp_dir(), opts).await.map_err(bt)
        };
        self.0.get_or_try_init(|| start).await
    }

    /// Files inside, without downloading them.
    pub async fn list(&self, link: &str) -> Result<(String, Vec<Entry>), Error> {
        let s = self.session().await?;
        let opts = AddTorrentOptions { list_only: true, ..Default::default() };
        let add = s.add_torrent(AddTorrent::from_url(link), Some(opts));
        let r = timeout(Duration::from_secs(60), add).await.map_err(|_| bt("no peer answered"))?.map_err(bt)?;
        let AddTorrentResponse::ListOnly(l) = r else { return Err(bt("already running")) };
        let name = l.info.name().map(|n| n.to_string()).unwrap_or_else(|| l.info_hash.as_string());
        let files = l
            .info
            .iter_file_details()
            .enumerate()
            .map(|(index, f)| Entry { index, name: f.filename.to_string(), size: f.len })
            .collect();
        Ok((name, files))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn download(
        &self,
        link: &str,
        dir: &Path,
        only: &Option<Vec<usize>>,
        ratio: f64,
        st: &Arc<Stats>,
        cancel: &CancellationToken,
    ) -> Result<PathBuf, Error> {
        let s = self.session().await?.clone();
        let _awake = platform::KeepAwake::new();
        let dir = std::path::absolute(dir)?;
        std::fs::create_dir_all(&dir)?;
        // Look inside first: multi-file torrents get their own folder.
        let peek = AddTorrentOptions { list_only: true, ..Default::default() };
        let peek = tokio::select! {
            _ = cancel.cancelled() => return Err(Error::Paused),
            r = s.add_torrent(AddTorrent::from_url(link), Some(peek)) => r.map_err(bt)?,
        };
        let AddTorrentResponse::ListOnly(l) = peek else { return Err(bt("already running")) };
        let name = l.info.name().map(|n| n.to_string()).unwrap_or_else(|| l.info_hash.as_string());
        let name = crate::filename::sanitize(&name);
        let many = l.info.iter_file_details().count() > 1;
        let target = dir.join(&name);
        let opts = AddTorrentOptions {
            only_files: only.clone(),
            // Resuming means checking what is already there.
            overwrite: true,
            output_folder: Some(if many { &target } else { &dir }.to_string_lossy().into_owned()),
            initial_peers: Some(l.seen_peers),
            ..Default::default()
        };
        let r = s.add_torrent(AddTorrent::from_bytes(l.torrent_bytes), Some(opts)).await.map_err(bt)?;
        let h = match r {
            AddTorrentResponse::Added(_, h) => h,
            // Still seeding from an earlier run of the same torrent.
            AddTorrentResponse::AlreadyManaged(_, h) => {
                if h.is_paused() {
                    s.unpause(&h).await.map_err(bt)?;
                }
                h
            }
            AddTorrentResponse::ListOnly(_) => unreachable!("list_only was off"),
        };
        *st.path.lock().unwrap() = Some(target.clone());
        st.resumable.store(true, Relaxed);
        let first = h.stats().live.map(|l| l.snapshot.fetched_bytes).unwrap_or(0);
        loop {
            let x = h.stats();
            st.total.store(x.total_bytes, Relaxed);
            st.done.store(x.progress_bytes, Relaxed);
            if let Some(l) = &x.live {
                st.received.store(l.snapshot.fetched_bytes.saturating_sub(first), Relaxed);
                st.conns.store(l.snapshot.peer_stats.live as u32, Relaxed);
                // Peers decide how fast this goes.
                *st.bottleneck.lock().unwrap() = Bottleneck::Server;
            }
            if let Some(e) = x.error {
                let _ = s.delete(h.id().into(), false).await;
                return Err(bt(e));
            }
            if x.finished {
                break;
            }
            tokio::select! {
                _ = cancel.cancelled() => {
                    s.delete(h.id().into(), false).await.map_err(bt)?;
                    return Err(Error::Paused);
                }
                _ = sleep(Duration::from_millis(250)) => {}
            }
        }
        st.conns.store(0, Relaxed);
        let goal = (st.total.load(Relaxed) as f64 * ratio) as u64;
        tokio::spawn(async move {
            while h.stats().uploaded_bytes < goal {
                sleep(Duration::from_secs(5)).await;
            }
            let _ = s.delete(h.id().into(), false).await;
        });
        Ok(target)
    }
}
