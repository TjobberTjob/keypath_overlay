//! Tauri entry. Boots the shared AppState, spawns scanner + clipboard
//! workers, drains backend events onto Tauri's frontend bus, and exposes
//! the command surface the React side calls.

pub mod addon;
pub mod clipboard;
pub mod config;
pub mod fetcher;
pub mod grid;
pub mod keystrokes;
pub mod scoring;
pub mod state;
pub mod wcl;
pub mod wcl_api;
pub mod zorder;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc;

use config::Settings;
use state::{AppState, BackendEvent, CachedParse, InitialState};
use wcl::{fetch_parses, ParseData, ParseMode, DEFAULT_ZONE};

#[derive(Serialize)]
struct Health {
    ok: bool,
    settings_path: String,
}

#[tauri::command]
fn health() -> Result<Health, String> {
    let path = config::settings_path()
        .map_err(|e| e.to_string())?
        .display()
        .to_string();
    Ok(Health {
        ok: true,
        settings_path: path,
    })
}

#[tauri::command]
fn get_settings(state: tauri::State<Arc<AppState>>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: tauri::State<Arc<AppState>>,
    settings: Settings,
) -> Result<(), String> {
    let mut settings = settings;
    // Reject Win32's "hidden/minimized" sentinel and anything wildly
    // off-screen — same validation that save_overlay_position does.
    // The frontend persists anchor_pos via the generic save_settings
    // path (not save_overlay_position), so the validation has to live
    // here too or a stale minimize-time capture re-poisons the JSON.
    if let Some([x, y]) = settings.anchor_pos {
        if x < -20000 || y < -20000 || x > 20000 || y > 20000 {
            // Preserve whatever was previously valid rather than
            // writing None — keeps the user's actual drag target when
            // they move the window back out of a minimized state.
            settings.anchor_pos = state.settings.lock().unwrap().anchor_pos;
        }
    }
    *state.settings.lock().unwrap() = settings.clone();
    config::save(&settings).map_err(|e| e.to_string())?;
    let _ = app.emit("settings-changed", &settings);
    Ok(())
}

#[tauri::command]
fn set_monitoring(
    app: AppHandle,
    state: tauri::State<Arc<AppState>>,
    enabled: bool,
) {
    state.monitoring_enabled.store(enabled, Ordering::Relaxed);
    // Pausing should feel instant — hide the parse overlay right away
    // instead of waiting for the next QrGone to fire (which wouldn't
    // even happen, since the scanner has stopped emitting).
    if !enabled {
        if let Some(w) = app.get_webview_window("overlay") {
            let _ = w.hide();
        }
    }
}

/// Replay snapshot for late-bound frontends. On cold start React's event
/// listeners bind a few ms after the scanner + fetcher have already
/// emitted their first qr-list / qr-row bursts. Calling this command
/// right after listener setup lets the frontend backfill the roster +
/// per-applicant parses it would otherwise have missed.
#[tauri::command]
fn get_initial_state(state: tauri::State<Arc<AppState>>) -> InitialState {
    state.initial.lock().unwrap().clone()
}

#[tauri::command]
fn get_addon_status() -> addon::AddonStatus {
    addon::status()
}

#[tauri::command]
async fn install_addon(addons_dir: String) -> Result<String, String> {
    addon::install(std::path::PathBuf::from(addons_dir))
        .await
        .map_err(|e| format!("{e:#}"))
}

/// Attempt a client_credentials OAuth token exchange to verify the
/// user's WCL API creds. Returns Ok(true) if the token came back — we
/// don't need to keep the token here; a successful exchange is proof
/// the credentials work. Surfaced errors are raw HTTP/OAuth messages
/// so the user can tell "typo" from "WCL down" from "wrong app type".
#[tauri::command]
async fn test_wcl_credentials(
    client_id: String,
    client_secret: String,
) -> Result<bool, String> {
    let id = client_id.trim();
    let secret = client_secret.trim();
    if id.is_empty() || secret.is_empty() {
        return Err("Client ID or Secret is empty".into());
    }
    let client = wcl::build_client().map_err(|e| e.to_string())?;
    wcl_api::get_token(&client, id, secret)
        .await
        .map(|_| true)
        .map_err(|e| format!("{e:#}"))
}


/// Clear the fetcher's per-applicant dedup set and re-emit the cached
/// qr-list payload so every currently-known applicant gets re-enqueued.
/// Called after the user flips parse_source (M+ ↔ raid) — the parse
/// cache is keyed per-mode, so the new mode starts cold and needs a
/// fresh fetch pass to populate.
#[tauri::command]
fn refetch_all(state: tauri::State<Arc<AppState>>) {
    state.fetcher_seen.lock().unwrap().clear();
    let payload = state.initial.lock().unwrap().qr_payload.clone();
    if let Some(p) = payload {
        // Replay through the same BackendEvent path the scanner uses:
        // pump_events forks QrList into the fetcher's mpsc channel and
        // forwards the event to the frontend (idempotent there since
        // the payload is identical to what the roster already shows).
        state.emit(BackendEvent::QrList(p));
    }
}

#[tauri::command]
fn set_mode(
    app: AppHandle,
    state: tauri::State<Arc<AppState>>,
    mode: String,
) -> Result<(), String> {
    if mode != "clipboard" && mode != "qr" {
        return Err(format!("invalid mode: {mode}"));
    }
    *state.mode.lock().unwrap() = mode.clone();
    let mut settings = state.settings.lock().unwrap();
    settings.mode = Some(mode);
    config::save(&settings).map_err(|e| e.to_string())?;
    let _ = app.emit("settings-changed", &*settings);
    Ok(())
}

#[tauri::command]
fn set_poll_interval(
    app: AppHandle,
    state: tauri::State<Arc<AppState>>,
    secs: f32,
) -> Result<(), String> {
    let secs = secs.clamp(0.1, 2.0);
    *state.qr_poll_seconds.lock().unwrap() = secs;
    let mut settings = state.settings.lock().unwrap();
    settings.qr_poll_seconds = Some(secs);
    config::save(&settings).map_err(|e| e.to_string())?;
    let _ = app.emit("settings-changed", &*settings);
    Ok(())
}

/// Smoke-test command — frontend can invoke to confirm the scraper is
/// reachable before wiring the QR flow. Creates a throwaway client.
#[tauri::command]
async fn fetch_character(
    region: String,
    realm: String,
    name: String,
) -> Result<ParseData, String> {
    let client = wcl::build_client().map_err(|e| e.to_string())?;
    fetch_parses(
        &client, &region, &realm, &name,
        DEFAULT_ZONE, ParseMode::Mplus, None,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn invite_applicant(applicant_id: String) -> Result<(), String> {
    keystrokes::enqueue(format!("/wcl accept {applicant_id}"))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn decline_applicant(applicant_id: String) -> Result<(), String> {
    keystrokes::enqueue(format!("/wcl decline {applicant_id}"))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn decline_all(applicant_ids: Vec<String>) -> Result<(), String> {
    for id in applicant_ids {
        keystrokes::enqueue(format!("/wcl decline {id}"))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Drain the backend-event channel onto Tauri's frontend bus. Each variant
/// becomes a distinct event name so the React side can listen selectively.
/// QrList payloads are also forked to the fetcher dispatcher so new
/// applicants get parse-fetched right after their placeholder row renders.
///
/// Also drives overlay visibility: the window starts hidden and only
/// appears when there's something to show (grid detected, clipboard URL
/// fetched). Lets the user work without the overlay hovering when idle.
async fn pump_events(
    app: AppHandle,
    state: Arc<AppState>,
    mut rx: mpsc::UnboundedReceiver<BackendEvent>,
    qr_list_to_fetcher: mpsc::UnboundedSender<String>,
) {
    while let Some(event) = rx.recv().await {
        // Show the parse overlay window when parse data arrives; hide
        // it when the grid disappears. The main dashboard window is
        // independent — the user controls that one via the taskbar.
        match &event {
            BackendEvent::QrList(_)
            | BackendEvent::Char(_)
            | BackendEvent::Loading { .. } => {
                if let Some(w) = app.get_webview_window("overlay") {
                    let _ = w.show();
                }
            }
            BackendEvent::QrGone => {
                if let Some(w) = app.get_webview_window("overlay") {
                    let _ = w.hide();
                }
            }
            _ => {}
        }

        // Mirror payload-bearing events into the replay cache so a late-
        // bound frontend can backfill via `get_initial_state`.
        match &event {
            BackendEvent::QrList(s) => {
                let mut init = state.initial.lock().unwrap();
                // Strip the previous parse cache when roster members are
                // no longer present in the new payload. Keeps the cache
                // tight and prevents stale results for left applicants.
                let current: std::collections::HashSet<String> = s.split(';')
                    .filter_map(|e| {
                        let parts: Vec<&str> = e.split('|').collect();
                        if parts.len() < 3 { return None; }
                        Some(format!("{}|{}|{}",
                                     parts[0], parts[1], parts[2]))
                    })
                    .collect();
                init.parses.retain(|k, _| current.contains(k));
                init.qr_payload = Some(s.clone());
            }
            BackendEvent::QrGone => {
                let mut init = state.initial.lock().unwrap();
                init.qr_payload = None;
                init.parses.clear();
                // Clear the fetcher's dedup set so when the grid
                // reappears (occluded by a tooltip for a moment, user
                // alt-tabs out and back, etc) each applicant gets
                // re-enqueued. Parses lookups will hit the parse-cache
                // TTL first, so this is cheap when nothing changed.
                state.fetcher_seen.lock().unwrap().clear();
            }
            BackendEvent::QrRow { region, name, realm, data, err } => {
                let mut init = state.initial.lock().unwrap();
                let key = format!("{region}|{name}|{realm}");
                init.parses.insert(key, CachedParse {
                    region: region.clone(),
                    name: name.clone(),
                    realm: realm.clone(),
                    data: data.clone(),
                    err: err.clone(),
                });
            }
            _ => {}
        }

        let (name, value) = match event {
            BackendEvent::QrList(s)   => {
                let _ = qr_list_to_fetcher.send(s.clone());
                ("qr-list",  serde_json::json!(s))
            }
            BackendEvent::QrSeen      => ("qr-seen",  serde_json::Value::Null),
            BackendEvent::QrGone      => ("qr-gone",  serde_json::Value::Null),
            BackendEvent::Char(d)     => ("char",     serde_json::to_value(d).unwrap()),
            BackendEvent::Loading { region, realm, name, page_url } => (
                "loading",
                serde_json::json!({ "region": region, "realm": realm,
                                    "name": name, "page_url": page_url }),
            ),
            BackendEvent::Error(m)    => ("error",    serde_json::json!(m)),
            BackendEvent::Status(s)   => ("status",   serde_json::json!(s)),
            BackendEvent::QrRow { region, name, realm, data, err } => (
                "qr-row",
                serde_json::json!({ "region": region, "name": name,
                                    "realm": realm, "data": data, "err": err }),
            ),
        };
        if let Err(e) = app.emit(name, value) {
            tracing::debug!("emit {name}: {e}");
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .compact()
        .try_init()
        .ok();

    let settings = config::load().unwrap_or_default();
    let (tx, rx) = mpsc::unbounded_channel::<BackendEvent>();
    let app_state = Arc::new(AppState::from_settings(settings, tx));

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state.clone())
        .setup(move |app| {
            let handle = app.handle().clone();

            // Fetcher gets its own channel off the pump. We fork QrList
            // strings to it so the scanner only needs to emit once.
            let (qr_list_tx, qr_list_rx) = mpsc::unbounded_channel::<String>();
            tauri::async_runtime::spawn(pump_events(
                handle.clone(), app_state.clone(), rx, qr_list_tx,
            ));
            fetcher::spawn(app_state.clone(), qr_list_rx);

            // Scanner + clipboard workers run on dedicated OS threads so
            // their blocking calls (screen capture, clipboard open) can't
            // stall the tokio runtime.
            grid::spawn(app_state.clone());
            clipboard::spawn(app_state.clone());

            setup_tray(app.handle(), app_state.clone())?;
            zorder::spawn(app.handle().clone());

            // Restore last-saved overlay position if present (applies
            // to the transparent parse overlay, not the main dashboard).
            if let Some(overlay) = app.get_webview_window("overlay") {
                let settings = app_state.settings.lock().unwrap();
                let pos = settings.anchor_pos_or_default();
                let _ = overlay.set_position(tauri::PhysicalPosition {
                    x: pos.0, y: pos.1,
                });
            }

            // Intercept the native ✕ on the dashboard — hide instead of
            // destroy, so the tray icon can bring it back afterwards.
            // Without this, closing is one-way: Tauri drops the window
            // and `get_webview_window("main")` returns None, leaving
            // "Quit from tray" as the only way to exit.
            if let Some(main_w) = app.get_webview_window("main") {
                let main_w2 = main_w.clone();
                main_w.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = main_w2.hide();
                    }
                });
            }

            // Center the dashboard window on the primary monitor. Done
            // on a deferred task because the window's outer_size() isn't
            // populated until after the webview finishes its initial
            // layout — centering synchronously here often reads 0×0 and
            // lands the window in a corner.
            if let Some(main_w) = app.get_webview_window("main") {
                let w2 = main_w.clone();
                tauri::async_runtime::spawn(async move {
                    // Two passes: once quickly, once after webview layout.
                    // The first handles the common case where Tauri has
                    // already sized the window; the second catches slow
                    // WebView2 starts on some hardware.
                    let _ = w2.center();
                    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                    if let Ok(Some(mon)) = w2.primary_monitor() {
                        let ms = mon.size();
                        let mp = mon.position();
                        let win = w2.outer_size()
                            .unwrap_or(tauri::PhysicalSize { width: 360, height: 440 });
                        if win.width > 0 && win.height > 0 {
                            let x = mp.x + ((ms.width as i32 - win.width as i32) / 2);
                            let y = mp.y + ((ms.height as i32 - win.height as i32) / 2);
                            let _ = w2.set_position(tauri::PhysicalPosition { x, y });
                        }
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            health,
            get_settings,
            save_settings,
            set_monitoring,
            set_mode,
            set_poll_interval,
            fetch_character,
            invite_applicant,
            decline_applicant,
            decline_all,
            save_overlay_position,
            hide_overlay,
            show_overlay,
            get_initial_state,
            get_addon_status,
            install_addon,
            test_wcl_credentials,
            refetch_all,
            show_main_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Tray icon with a right-click menu (Show / Pause / Quit). Left-click
/// toggles the overlay visibility.
fn setup_tray(
    app: &AppHandle,
    state: Arc<AppState>,
) -> Result<(), Box<dyn std::error::Error>> {
    let show_i = MenuItem::with_id(app, "show", "Show overlay", true, None::<&str>)?;
    let pause_i = MenuItem::with_id(app, "pause", "Pause / resume", true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_i, &pause_i, &quit_i])?;
    let state_for_menu = state.clone();

    let _tray = TrayIconBuilder::new()
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("KeyPath Companion")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| {
            match event.id().as_ref() {
                "show" => {
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.unminimize();
                        let _ = w.show();
                        let _ = w.set_focus();
                    }
                }
                "pause" => {
                    let prev = state_for_menu
                        .monitoring_enabled
                        .load(Ordering::Relaxed);
                    state_for_menu
                        .monitoring_enabled
                        .store(!prev, Ordering::Relaxed);
                }
                "quit" => {
                    app.exit(0);
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(w) = app.get_webview_window("main") {
                    let visible = w.is_visible().unwrap_or(false);
                    if visible {
                        let _ = w.hide();
                    } else {
                        let _ = w.unminimize();
                        let _ = w.show();
                        let _ = w.set_focus();
                    }
                }
            }
        })
        .build(app)?;
    Ok(())
}

#[tauri::command]
fn save_overlay_position(
    app: AppHandle,
    state: tauri::State<Arc<AppState>>,
    x: i32,
    y: i32,
    anchor: String,
) -> Result<(), String> {
    // Reject Win32's "hidden/minimized" sentinel and anything else wildly
    // off-screen. `ShowWindow(SW_HIDE)` + `ShowWindow(SW_MINIMIZE)` both
    // park the window at (-32000, -32000); if the persist handler fires
    // while the window is in that state we'd poison anchor_pos with a
    // position that lands off every monitor on the next launch. Threshold
    // sits well past any plausible multi-monitor layout.
    if x < -20000 || y < -20000 || x > 20000 || y > 20000 {
        return Ok(());
    }
    let mut settings = state.settings.lock().unwrap();
    settings.anchor_pos = Some([x, y]);
    settings.anchor = Some(anchor);
    settings.geometry = None; // invalidate legacy field
    config::save(&settings).map_err(|e| e.to_string())?;
    let _ = app.emit("settings-changed", &*settings);
    Ok(())
}

#[tauri::command]
fn hide_overlay(window: tauri::Window) {
    let _ = window.hide();
}

#[tauri::command]
fn show_overlay(app: AppHandle) {
    if let Some(w) = app.get_webview_window("overlay") {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Bring the main dashboard window into view. Called by the overlay's
/// ✕ button so "hide overlay" always leaves the user a visible
/// control surface — earlier the overlay was the *only* visible
/// window for most users, so hiding it stranded them.
#[tauri::command]
fn show_main_window(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}
