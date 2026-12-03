//! Updates from GitHub Releases. Nothing is installed unless its signature matches the key built into
//! this copy, and nothing happens without the user pressing the button.
use crate::{Res, msg};
use capy_engine::queue::Manager;
use serde::Serialize;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager as _};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Default)]
pub struct Pending {
    found: Mutex<Option<(Update, Option<Vec<u8>>)>>,
    busy: AtomicBool,
}

#[derive(Serialize, Clone)]
pub struct Info {
    version: String,
    notes: String,
}

async fn check(app: &AppHandle) -> Res<Option<Info>> {
    let mut b = app.updater_builder().timeout(Duration::from_secs(20));
    let proxy = app.state::<Arc<Manager>>().settings().proxy;
    if !proxy.is_empty() {
        b = b.proxy(proxy.parse().map_err(msg)?);
    }
    let found = b.build().map_err(msg)?.check().await.map_err(msg)?;
    let info = found.as_ref().map(|u| Info { version: u.version.clone(), notes: u.body.clone().unwrap_or_default() });
    let p = app.state::<Pending>();
    let mut now = p.found.lock().unwrap();
    // What is downloaded already stays.
    if now.as_ref().map(|(u, _)| &u.version) != found.as_ref().map(|u| &u.version) {
        *now = found.map(|u| (u, None));
    }
    Ok(info)
}

/// Download and verify; the signature check is part of `download`.
async fn download(app: &AppHandle) -> Res<()> {
    let p = app.state::<Pending>();
    let Some((mut u, have)) = p.found.lock().unwrap().as_ref().map(|(u, b)| (u.clone(), b.is_some())) else {
        return Err("no update".into());
    };
    if have {
        return Ok(());
    }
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
    *p.found.lock().unwrap() = Some((u, Some(bytes)));
    Ok(())
}

/// Downloads stop cleanly first and continue after the restart. Does not return: the installer takes over.
async fn install(app: &AppHandle) -> Res<()> {
    // A test or portable copy: the installer would replace the installed app and start it with this copy's settings.
    if std::env::var_os("CAPYLOAD_DATA").is_some() {
        return Err("a test or portable copy does not install updates".into());
    }
    let ready = app.state::<Pending>().found.lock().unwrap().take();
    let Some((u, Some(bytes))) = ready else { return Err("nothing downloaded".into()) };
    app.state::<Arc<Manager>>().shutdown().await;
    u.install(bytes).map_err(msg)
}

/// The newer version, if the last look found one.
pub fn known(app: &AppHandle) -> Option<String> {
    app.state::<Pending>().found.lock().unwrap().as_ref().map(|(u, _)| u.version.clone())
}

/// Looks by itself, in the tray too, and says so once per version. Installing stays the user's choice.
pub async fn watch(app: AppHandle) {
    let mut told = String::new();
    tokio::time::sleep(Duration::from_secs(15)).await;
    loop {
        let found = check(&app).await;
        let wait = if found.is_ok() { 3600 } else { 900 };
        if let Ok(Some(u)) = found
            && u.version != told
        {
            told = u.version.clone();
            let s = app.state::<Arc<Manager>>().settings();
            if s.notify {
                let text = match s.lang.as_str() {
                    "en" => format!("CapyLoad {} is ready. Open CapyLoad to update.", u.version),
                    _ => format!("Đã có CapyLoad {}. Mở CapyLoad để cập nhật.", u.version),
                };
                let _ = app.notification().builder().title("CapyLoad").body(text).show();
            }
            let _ = app.emit("update-found", u);
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
}

/// All of it, after the user pressed the button in the extension.
pub async fn run(app: &AppHandle) -> Res<()> {
    let p = app.state::<Pending>();
    if p.found.lock().unwrap().is_none() && check(app).await?.is_none() {
        return Err("no update".into());
    }
    if std::env::var_os("CAPYLOAD_DATA").is_some() {
        return Err("a test or portable copy does not install updates".into());
    }
    if p.busy.swap(true, SeqCst) {
        return Ok(());
    }
    let app = app.clone();
    // The answer goes out first: the installer ends this program.
    tauri::async_runtime::spawn(async move {
        let r = match download(&app).await {
            Ok(()) => install(&app).await,
            e => e,
        };
        app.state::<Pending>().busy.store(false, SeqCst);
        if let Err(e) = r {
            eprintln!("update failed: {e}");
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Res<Option<Info>> {
    check(&app).await
}

#[tauri::command]
pub async fn update_download(app: AppHandle) -> Res<()> {
    download(&app).await
}

#[tauri::command]
pub async fn update_install(app: AppHandle) -> Res<()> {
    install(&app).await
}
