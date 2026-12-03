//! Updates from GitHub Releases. Nothing is installed unless its signature matches the key built into
//! this copy, and nothing happens without the user pressing the button.
use crate::{Mgr, Res, msg};
use serde::Serialize;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Default)]
pub struct Pending(Mutex<Option<(Update, Option<Vec<u8>>)>>);

#[derive(Serialize)]
pub struct Info {
    version: String,
    notes: String,
}

#[tauri::command]
pub async fn update_check(app: AppHandle, m: Mgr<'_>, p: State<'_, Pending>) -> Res<Option<Info>> {
    let mut b = app.updater_builder().timeout(Duration::from_secs(20));
    let proxy = m.settings().proxy;
    if !proxy.is_empty() {
        b = b.proxy(proxy.parse().map_err(msg)?);
    }
    let found = b.build().map_err(msg)?.check().await.map_err(msg)?;
    let info = found.as_ref().map(|u| Info { version: u.version.clone(), notes: u.body.clone().unwrap_or_default() });
    *p.0.lock().unwrap() = found.map(|u| (u, None));
    Ok(info)
}

/// Download and verify; the signature check is part of `download`.
#[tauri::command]
pub async fn update_download(app: AppHandle, p: State<'_, Pending>) -> Res<()> {
    let mut u = p.0.lock().unwrap().as_ref().map(|(u, _)| u.clone()).ok_or("no update")?;
    // The short limit was for the check; a 60 MB installer may take a while.
    u.timeout = None;
    let (mut got, mut last) = (0u64, Instant::now());
    let bytes = u
        .download(
            |n, total| {
                got += n as u64;
                if last.elapsed() > Duration::from_millis(100) || Some(got) == total {
                    last = Instant::now();
                    let _ = app.emit("update", (got, total.unwrap_or(0)));
                }
            },
            || {},
        )
        .await
        .map_err(msg)?;
    *p.0.lock().unwrap() = Some((u, Some(bytes)));
    Ok(())
}

/// Downloads stop cleanly first and continue after the restart. Does not return: the installer takes over.
#[tauri::command]
pub async fn update_install(m: Mgr<'_>, p: State<'_, Pending>) -> Res<()> {
    // A test or portable copy: the installer would replace the installed app and start it with this copy's settings.
    if std::env::var_os("CAPYLOAD_DATA").is_some() {
        return Err("a test or portable copy does not install updates".into());
    }
    let ready = p.0.lock().unwrap().take();
    let Some((u, Some(bytes))) = ready else { return Err("nothing downloaded".into()) };
    m.shutdown().await;
    u.install(bytes).map_err(msg)
}
