#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod system;
mod update;

use capy_engine::queue::{Add, Event, Item, Live, Manager, Settings};
use capy_engine::link::{self, Kind};
use capy_engine::{http, peek, site, torrent};
use serde::Serialize;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager as _, RunEvent, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;

type Mgr<'a> = State<'a, Arc<Manager>>;
type Res<T> = Result<T, String>;

fn msg(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Serialize)]
struct Boot {
    items: Vec<Item>,
    settings: Settings,
    version: &'static str,
}

#[tauri::command]
fn boot(m: Mgr) -> Boot {
    Boot { items: m.items(), settings: m.settings(), version: env!("CARGO_PKG_VERSION") }
}

#[derive(Serialize, Default)]
struct ProbeInfo {
    kind: Kind,
    name: String,
    total: Option<u64>,
    ranges: bool,
    html: bool,
    files: Option<Vec<torrent::Entry>>,
}

fn request(url: &str, m: &Manager) -> Res<(http::Request, Kind)> {
    let l = link::parse(url).map_err(msg)?;
    let mut req = http::Request::new(l.url, "");
    req.proxy = Some(m.settings().proxy).filter(|p| !p.is_empty());
    req.known_hosts = m.known_hosts().into();
    match (l.kind, l.login) {
        (Kind::Ftp | Kind::Sftp, login) => req.login = login,
        (_, Some(login)) => req.headers.push(("authorization".into(), link::basic(&login))),
        _ => {}
    }
    Ok((req, l.kind))
}

#[tauri::command]
async fn probe(url: String, m: Mgr<'_>) -> Res<ProbeInfo> {
    let (req, kind) = request(&url, &m)?;
    match kind {
        Kind::Torrent => {
            let (name, files) = m.torrents.list(&req.urls[0]).await.map_err(msg)?;
            let total = Some(files.iter().map(|f| f.size).sum());
            Ok(ProbeInfo { kind, name, total, ranges: true, html: false, files: Some(files) })
        }
        Kind::Site | Kind::Hls | Kind::Metalink => Ok(ProbeInfo { kind, ..ProbeInfo::default() }),
        _ => {
            let p = tokio::time::timeout(Duration::from_secs(30), http::probe_any(&req)).await;
            let p = p.map_err(msg)?.map_err(msg)?;
            let mime = p.mime.as_deref().unwrap_or("");
            let kind = if mime.to_ascii_lowercase().contains("mpegurl") { Kind::Hls } else { kind };
            let html = mime.starts_with("text/html");
            Ok(ProbeInfo { kind, name: p.name, total: p.remote.total, ranges: p.remote.ranges, html, files: None })
        }
    }
}

#[tauri::command]
async fn site_list(url: String, m: Mgr<'_>) -> Res<Vec<site::Entry>> {
    site::list(&m.tools, &request(&url, &m)?.0).await.map_err(msg)
}

#[tauri::command]
async fn scan_page(url: String, m: Mgr<'_>) -> Res<Vec<String>> {
    peek::page(&request(&url, &m)?.0).await.map_err(msg)
}

#[tauri::command]
async fn zip_list(id: i64, m: Mgr<'_>) -> Res<Vec<peek::Entry>> {
    let item = m.item(id).ok_or("not found")?;
    let (mut req, _) = request(&item.url, &m)?;
    req.headers.extend(item.headers.into_iter().filter(|(k, _)| !k.starts_with("x-capy")));
    peek::zip(&req).await.map_err(msg)
}

#[tauri::command]
async fn net_check() -> Option<String> {
    tauri::async_runtime::spawn_blocking(system::autotuning_problem).await.ok()?
}

#[tauri::command]
fn net_fix() -> Res<()> {
    system::fix_autotuning().map_err(msg)
}

#[tauri::command]
fn add(req: Add, m: Mgr) -> Res<i64> {
    m.add(req).map_err(msg)
}

#[tauri::command]
fn pause(ids: Vec<i64>, m: Mgr) {
    ids.into_iter().for_each(|id| m.pause(id));
}

#[tauri::command]
fn resume(ids: Vec<i64>, restart: bool, m: Mgr) {
    ids.into_iter().for_each(|id| m.resume(id, restart));
}

#[tauri::command]
async fn remove(ids: Vec<i64>, delete_file: bool, m: Mgr<'_>) -> Res<()> {
    for id in ids {
        m.remove(id, delete_file).await.map_err(msg)?;
    }
    Ok(())
}

#[tauri::command]
fn set_url(id: i64, url: String, m: Mgr) -> Res<()> {
    m.set_url(id, &url).map_err(msg)
}

#[tauri::command]
fn set_settings(settings: Settings, m: Mgr) -> Res<()> {
    if settings.autostart != m.settings().autostart {
        system::set_autostart(settings.autostart).map_err(msg)?;
    }
    m.set_settings(settings).map_err(msg)
}

/// Takes an id, never a path: the page cannot make the app launch arbitrary files.
#[tauri::command]
fn open_item(id: i64, reveal: bool, m: Mgr) -> Res<()> {
    let item = m.item(id).ok_or("not found")?;
    let path = item.path().unwrap_or(item.dir.clone());
    if reveal || !item.status.is_done() {
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(if path.exists() { &path } else { &item.dir });
        // explorer.exe returns 1 even on success.
        Command::new("explorer.exe").arg(arg).spawn().map_err(msg)?;
        return Ok(());
    }
    if !path.is_file() {
        return Err("missing".into());
    }
    Command::new("explorer.exe").arg(path).spawn().map_err(msg)?;
    Ok(())
}

/// The folder to load into the browser once; every update of the app brings the extension along.
#[tauri::command]
fn open_extension(app: AppHandle) -> Res<()> {
    let dir = app.path().resource_dir().map_err(msg)?.join("extension");
    if !dir.join("manifest.json").is_file() {
        return Err("missing".into());
    }
    Command::new("explorer.exe").arg(dunce(&dir)).spawn().map_err(msg)?;
    Ok(())
}

/// Explorer does not understand `\\?\` paths.
fn dunce(p: &std::path::Path) -> PathBuf {
    let s = p.to_string_lossy();
    PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
}

/// Live ticks exist only while there is a window to show them.
fn spawn_ticker(app: AppHandle) {
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(true, SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut quiet = false;
        while app.get_webview_window("main").is_some() {
            let live: Vec<Live> = app.state::<Arc<Manager>>().live();
            if !(live.is_empty() && quiet) {
                quiet = live.is_empty();
                let _ = app.emit("live", live);
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        ON.store(false, SeqCst);
    });
}

/// Repeated whenever the window opens: an uninstaller or cleanup tool may have removed the entry.
fn register(app: &AppHandle) {
    // A test or portable copy must not take the browsers away from the installed one.
    if std::env::var_os("CAPYLOAD_DATA").is_some() {
        return;
    }
    let r = app.path().app_local_data_dir().map_err(msg).and_then(|d| bridge::register(&d).map_err(msg));
    if let Err(e) = r {
        eprintln!("browser registration failed: {e}");
    }
}

fn show(app: &AppHandle) {
    register(app);
    let app = app.clone();
    // Creating a webview inside an event handler deadlocks on Windows.
    std::thread::spawn(move || {
        let w = match app.get_webview_window("main") {
            Some(w) => w,
            None => {
                let b = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
                    .title("CapyLoad")
                    .inner_size(1060.0, 680.0)
                    .min_inner_size(760.0, 460.0)
                    // The page draws its own title bar; Windows still provides shadow, edges and snapping.
                    .decorations(false)
                    .shadow(true)
                    .disable_drag_drop_handler()
                    // Software rendering in the browser process: 90 MB instead of 256 MB for this window.
                    // The --disable-features list is wry's default, which setting any argument replaces.
                    .additional_browser_args(
                        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-gpu --in-process-gpu",
                    )
                    .background_color(tauri::window::Color(251, 251, 250, 255));
                match b.build() {
                    Ok(w) => w,
                    Err(e) => return eprintln!("{e}"),
                }
            }
        };
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        spawn_ticker(app);
    });
}

/// Links that are clearly downloads; copying an ordinary page address must not pop up a window.
fn clip_worthy(s: &str) -> bool {
    use capy_engine::filename;
    match link::parse(s) {
        Ok(l) if l.kind != Kind::Http => l.kind != Kind::Site,
        Ok(l) => filename::from_url(&l.url).is_some_and(|n| filename::category(&n) != "Other"),
        Err(_) => false,
    }
}

fn add_args(app: &AppHandle, args: &[String]) {
    let m = app.state::<Arc<Manager>>();
    for a in args.iter().filter(|a| link::parse(a).is_ok()) {
        let _ = m.add(Add { url: a.clone(), ..Add::default() });
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if bridge::is_host(&args) {
        return bridge::run_host(&args);
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            add_args(app, &args);
            show(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::Pending::default())
        .invoke_handler(tauri::generate_handler![
            boot,
            probe,
            site_list,
            scan_page,
            zip_list,
            net_check,
            net_fix,
            update::update_check,
            update::update_download,
            update::update_install,
            add,
            pause,
            resume,
            remove,
            set_url,
            set_settings,
            open_item,
            open_extension
        ])
        .setup(move |app| {
            let h = app.handle().clone();
            // CAPYLOAD_DATA: portable installs and tests.
            let dir = match std::env::var_os("CAPYLOAD_DATA") {
                Some(d) => PathBuf::from(d),
                None => app.path().app_local_data_dir()?,
            };
            std::fs::create_dir_all(&dir)?;
            let ev = h.clone();
            let _rt = tauri::async_runtime::handle().inner().enter();
            let m = Manager::open(&dir.join("capy.db"), move |e| {
                if let Event::Finished { item } = &e
                    && ev.state::<Arc<Manager>>().settings().notify
                {
                    let body = item.name.clone().unwrap_or_default();
                    let _ = ev.notification().builder().title("CapyLoad").body(body).show();
                }
                if let Event::Idle { action } = &e {
                    system::power(action);
                }
                if ev.get_webview_window("main").is_some() {
                    let _ = ev.emit("item", e);
                }
            })?;
            app.manage(m.clone());

            let vi = m.settings().lang == "vi";
            let t = |v: &'static str, e: &'static str| if vi { v } else { e };
            let item = |id: &str, text: &str| MenuItem::with_id(&h, id, text, true, None::<&str>);
            let menu = Menu::with_items(
                &h,
                &[
                    &item("open", t("Mở CapyLoad", "Open CapyLoad"))?,
                    &item("resume", t("Tiếp tục tất cả", "Resume all"))?,
                    &item("pause", t("Tạm dừng tất cả", "Pause all"))?,
                    &item("quit", t("Thoát", "Quit"))?,
                ],
            )?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("CapyLoad")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| {
                    let m = app.state::<Arc<Manager>>().inner().clone();
                    match e.id.as_ref() {
                        "open" => show(app),
                        "pause" => m.items().iter().for_each(|i| m.pause(i.id)),
                        "resume" => {
                            m.items().iter().for_each(|i| m.resume(i.id, false));
                        }
                        "quit" => {
                            let app = app.clone();
                            tauri::async_runtime::spawn(async move {
                                m.shutdown().await;
                                app.exit(0);
                            });
                        }
                        _ => {}
                    }
                })
                .on_tray_icon_event(|t, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        show(t.app_handle());
                    }
                })
                .build(app)?;

            register(&h);
            tauri::async_runtime::spawn(bridge::serve(h.clone()));
            if std::env::var_os("CAPYLOAD_DATA").is_none() {
                tauri::async_runtime::spawn(update::watch(h.clone()));
            }
            m.tick();
            let clock = m.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    if clock.settings().schedule {
                        clock.tick();
                    }
                }
            });
            let clip = h.clone();
            system::watch_clipboard(move |text| {
                let on = clip.state::<Arc<Manager>>().settings().clipboard;
                let one = text.trim();
                if !on || one.contains(char::is_whitespace) || !clip_worthy(one) {
                    return;
                }
                let had_window = clip.get_webview_window("main").is_some();
                show(&clip);
                let (app, url) = (clip.clone(), one.to_string());
                tauri::async_runtime::spawn(async move {
                    // A fresh window needs a moment before it listens.
                    tokio::time::sleep(Duration::from_millis(if had_window { 50 } else { 1500 })).await;
                    let _ = app.emit("clip", url);
                });
            });
            add_args(&h, &args);
            if !args.iter().any(|a| a == "--tray") {
                show(&h);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("CapyLoad could not start");

    app.run(|_, e| {
        // Closing the window destroys the webview; downloads go on in the tray.
        if let RunEvent::ExitRequested { api, code: None, .. } = e {
            api.prevent_exit();
        }
    });
}
