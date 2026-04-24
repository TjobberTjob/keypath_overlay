//! Shared app state: settings mutex, runtime flags, and the backend→UI
//! event channel. The channel is unbounded so sync scanner threads can
//! emit without awaiting; the Tauri layer drains it on a tokio task.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use serde::Serialize;
use tokio::sync::mpsc;

use crate::config::Settings;
use crate::wcl::ParseData;

/// Snapshot of everything the frontend needs to reconstruct its overlay
/// state on cold start — lets React recover from missing the scanner's
/// and fetcher's initial events if its listeners hadn't bound yet.
#[derive(Debug, Clone, Serialize, Default)]
pub struct InitialState {
    /// Last raw `WCL:…` payload body (without the "WCL:" prefix) decoded
    /// from the screen grid. Frontend replays it through its qr-list
    /// handler to seed the roster.
    pub qr_payload: Option<String>,
    /// Completed per-applicant fetches keyed by "region|name|realm".
    /// `data` is Some on success, `err` is Some on failure.
    pub parses: HashMap<String, CachedParse>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CachedParse {
    pub region: String,
    pub name: String,
    pub realm: String,
    pub data: Option<ParseData>,
    pub err: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "kebab-case", tag = "kind", content = "payload")]
pub enum BackendEvent {
    /// Scanner decoded a new payload. Caller parses into roster entries.
    QrList(String),
    /// Scanner saw the locator; payload unchanged. Keepalive for the Tk
    /// auto-hide equivalent — in Tauri the overlay stays open regardless,
    /// so the UI can use this as "scanner healthy".
    QrSeen,
    /// Scanner hasn't found the locator for a few consecutive frames.
    QrGone,
    /// Single-character clipboard path: fetch landed.
    Char(ParseData),
    /// Single-character clipboard path: instant skeleton before parses land.
    Loading {
        region: String,
        realm: String,
        name: String,
        page_url: String,
    },
    /// Error from anywhere in the backend worth surfacing.
    Error(String),
    /// Informational status line (e.g. idle text).
    Status(String),
    /// Per-applicant fetch result. `data` None on error.
    QrRow {
        region: String,
        name: String,
        realm: String,
        data: Option<ParseData>,
        err: Option<String>,
    },
}

pub struct AppState {
    pub settings: Mutex<Settings>,
    pub events: mpsc::UnboundedSender<BackendEvent>,

    pub monitoring_enabled: AtomicBool,
    /// "clipboard" or "qr".
    pub mode: Mutex<String>,
    pub qr_poll_seconds: Mutex<f32>,
    /// Target keystone level (from `C_MythicPlus.GetOwnedKeystoneLevel`),
    /// pushed by the addon in payload field #7. `None` → UI uses +13 as
    /// the implicit colour reference.
    pub target_key: Mutex<Option<i32>>,

    /// Replay cache — any event the frontend might miss during its own
    /// startup gets captured here so `get_initial_state` can hand it
    /// back when React's listeners come online.
    pub initial: Mutex<InitialState>,

    /// Applicant-keys already dispatched to the fetcher pool in the
    /// current session. Lives here (not inside fetcher.rs) so the pump
    /// can clear it on qr-gone — otherwise a brief occlusion of the
    /// screen grid leaves applicants stuck at "loading" because fetcher
    /// thinks they're already handled. Also cleared by the UI's
    /// "re-analyze" button.
    pub fetcher_seen: Mutex<HashSet<String>>,
}

impl AppState {
    pub fn from_settings(
        settings: Settings,
        events: mpsc::UnboundedSender<BackendEvent>,
    ) -> Self {
        let mode = settings.mode.clone().unwrap_or_else(|| "clipboard".into());
        let poll = settings.qr_poll_seconds.unwrap_or(0.5);
        let target = settings.target_key;
        Self {
            settings: Mutex::new(settings),
            events,
            monitoring_enabled: AtomicBool::new(true),
            mode: Mutex::new(mode),
            qr_poll_seconds: Mutex::new(poll),
            target_key: Mutex::new(target),
            initial: Mutex::new(InitialState::default()),
            fetcher_seen: Mutex::new(HashSet::new()),
        }
    }

    pub fn emit(&self, event: BackendEvent) {
        // Ignore channel-closed errors: shutdown ordering isn't critical
        // and the sender survives longer than any crash we'd want to debug.
        let _ = self.events.send(event);
    }

    pub fn is_qr_mode(&self) -> bool {
        *self.mode.lock().unwrap() == "qr"
    }
    pub fn is_clipboard_mode(&self) -> bool {
        *self.mode.lock().unwrap() == "clipboard"
    }
}
