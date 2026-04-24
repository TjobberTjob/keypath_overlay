//! Clipboard monitor. Watches for Warcraft Logs character URLs and kicks
//! off a parse fetch. Mirrors the Python loop: 2s poll, dedupe by
//! last-seen, clear the clipboard after a successful fetch so a repeated
//! Ctrl+C on the same URL re-triggers the overlay.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use arboard::Clipboard;
use once_cell::sync::Lazy;
use percent_encoding::percent_decode_str;
use regex::Regex;

use crate::state::{AppState, BackendEvent};
use crate::wcl::{self, build_client, ParseMode, DEFAULT_ZONE};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const TARGET_FRAGMENT: &str = "warcraftlogs.com/character";

static URL_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(https?://www\.warcraftlogs\.com/character/([^/]+)/([^/]+)/([^/\s?]+))",
    )
    .unwrap()
});

pub fn spawn(state: Arc<AppState>) {
    thread::Builder::new()
        .name("wcl-clipboard".into())
        .spawn(move || clipboard_loop(state))
        .expect("spawn clipboard thread");
}

fn clipboard_loop(state: Arc<AppState>) {
    // A private tokio runtime keeps the scraper calls off any shared
    // Tauri runtime — simpler ownership, and we can block freely.
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            state.emit(BackendEvent::Error(format!("clipboard tokio init: {e}")));
            return;
        }
    };

    let mut clip = match Clipboard::new() {
        Ok(c) => c,
        Err(e) => {
            state.emit(BackendEvent::Error(format!("clipboard open: {e}")));
            return;
        }
    };

    let client = match build_client() {
        Ok(c) => c,
        Err(e) => {
            state.emit(BackendEvent::Error(format!("http client build: {e}")));
            return;
        }
    };

    let mut last_seen = String::new();

    loop {
        if !state.monitoring_enabled.load(Ordering::Relaxed)
            || !state.is_clipboard_mode()
        {
            thread::sleep(POLL_INTERVAL);
            continue;
        }

        let current = match clip.get_text() {
            Ok(s) => s.trim().to_string(),
            Err(_) => {
                thread::sleep(POLL_INTERVAL);
                continue;
            }
        };

        if current == last_seen || !current.contains(TARGET_FRAGMENT) {
            last_seen = current;
            thread::sleep(POLL_INTERVAL);
            continue;
        }
        last_seen = current.clone();

        let decoded = percent_decode_str(&current).decode_utf8_lossy();
        let Some(caps) = URL_RE.captures(&decoded) else {
            thread::sleep(POLL_INTERVAL);
            continue;
        };
        let region = caps[2].to_string();
        let realm = caps[3].to_string();
        let name = caps[4].to_string();

        state.emit(BackendEvent::Loading {
            region: region.clone(),
            realm: realm.clone(),
            name: name.clone(),
            page_url: wcl::wcl_character_url(&region, &realm, &name, DEFAULT_ZONE),
        });

        let (mode, api_creds) = {
            let s = state.settings.lock().unwrap();
            let creds = match (
                s.wcl_client_id.as_deref(),
                s.wcl_client_secret.as_deref(),
            ) {
                (Some(id), Some(sec))
                    if !id.is_empty() && !sec.is_empty() =>
                        Some((id.to_string(), sec.to_string())),
                _ => None,
            };
            (ParseMode::from_str_opt(s.parse_source.as_deref()), creds)
        };
        let result = rt.block_on(async {
            wcl::fetch_parses(
                &client, &region, &realm, &name, DEFAULT_ZONE, mode, api_creds,
            ).await
        });
        match result {
            Ok(data) => state.emit(BackendEvent::Char(data)),
            Err(e) => state.emit(BackendEvent::Error(format!("{e:#}"))),
        }

        // Clear the clipboard so hitting Ctrl+C on the same URL again re-
        // fires the overlay (matches the Python behaviour).
        let _ = clip.set_text("");
        last_seen.clear();

        thread::sleep(POLL_INTERVAL);
    }
}
