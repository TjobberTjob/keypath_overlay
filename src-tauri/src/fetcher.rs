//! Fetch worker pool. Subscribes to the scanner's QrList payloads, parses
//! the pipe-delimited roster, and issues one parse-fetch per applicant
//! using a pool of rquest clients (each worker owns its own client so
//! cookies + per-conn state stay threaded).

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;

use crate::state::{AppState, BackendEvent};
use crate::wcl::{self, ParseMode, DEFAULT_ZONE};

// 6 concurrent fetch workers: scales batch-fill with API creds (one
// GraphQL request per applicant) without hammering WCL's scraping
// endpoints too hard on the fallback path. The GraphQL side bounces
// through a shared OAuth token so more workers → more parallel queries
// against the same token.
const WORKERS: usize = 6;

#[derive(Debug, Clone)]
pub struct FetchTask {
    pub region: String,
    pub realm: String,
    pub name: String,
}

/// Spawn the pool + the payload-parsing dispatcher that feeds it.
pub fn spawn(
    state: Arc<AppState>,
    mut qr_list_rx: mpsc::UnboundedReceiver<String>,
) {
    let (task_tx, task_rx) = mpsc::unbounded_channel::<FetchTask>();
    let task_rx = Arc::new(tokio::sync::Mutex::new(task_rx));

    // N workers, each owning a client.
    for _ in 0..WORKERS {
        let state = state.clone();
        let rx = task_rx.clone();
        tauri::async_runtime::spawn(async move {
            let client = match wcl::build_client() {
                Ok(c) => c,
                Err(e) => {
                    state.emit(BackendEvent::Error(format!("fetcher client: {e}")));
                    return;
                }
            };
            loop {
                let task = { rx.lock().await.recv().await };
                let Some(task) = task else { return };
                // Re-read mode + API creds per task so toggling M+/Raid
                // or pasting creds affects in-flight fetches immediately.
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
                let result = wcl::fetch_parses(
                    &client, &task.region, &task.realm, &task.name,
                    DEFAULT_ZONE, mode, api_creds,
                ).await;
                let (data, err) = match result {
                    Ok(d) => (Some(d), None),
                    Err(e) => (None, Some(format!("{e:#}"))),
                };
                state.emit(BackendEvent::QrRow {
                    region: task.region,
                    name: task.name,
                    realm: task.realm,
                    data, err,
                });
            }
        });
    }

    // Dispatcher: parse each QrList payload into applicants + enqueue.
    let state2 = state.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(payload) = qr_list_rx.recv().await {
            let new_tasks = parse_and_dedupe(&payload, &state2);
            for t in new_tasks {
                let _ = task_tx.send(t);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
}

fn parse_and_dedupe(payload: &str, state: &AppState) -> Vec<FetchTask> {
    let mut out = Vec::new();
    let mut guard = state.fetcher_seen.lock().unwrap();
    let mut current: HashSet<String> = HashSet::new();
    for entry in payload.split(';') {
        let parts: Vec<&str> = entry.split('|').collect();
        if parts.len() < 3 {
            continue;
        }
        let region = parts[0].trim().to_string();
        let name   = parts[1].trim().to_string();
        let realm  = parts[2].trim().to_string();
        if region.is_empty() || name.is_empty() || realm.is_empty() {
            continue;
        }
        let key = format!(
            "{}|{}|{}",
            region.to_lowercase(), realm.to_lowercase(), name.to_lowercase(),
        );
        current.insert(key.clone());
        if !guard.contains(&key) {
            out.push(FetchTask { region, realm, name });
        }
    }
    // Drop applicants no longer in the payload so if they re-appear the
    // fetcher refreshes them (parse-cache TTL also caps staleness).
    guard.retain(|k| current.contains(k));
    // Mark the ones we're about to fetch as seen.
    for t in &out {
        let key = format!(
            "{}|{}|{}",
            t.region.to_lowercase(),
            t.realm.to_lowercase(),
            t.name.to_lowercase(),
        );
        guard.insert(key);
    }
    out
}
