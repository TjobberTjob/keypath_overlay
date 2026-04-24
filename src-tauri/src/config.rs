//! Persistent settings. Schema stays 1:1 with the Python version so an
//! existing install's `wcl_checker_settings.json` drops straight in. Unknown
//! keys are preserved via `extra` so older JSON from future versions doesn't
//! get silently stripped on resave.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    // Window placement ------------------------------------------------------
    pub anchor: Option<String>,            // "TL" | "TR" | "BL" | "BR"
    pub anchor_pos: Option<[i32; 2]>,
    pub geometry: Option<String>,          // legacy "+X+Y" format

    // Runtime ---------------------------------------------------------------
    pub mode: Option<String>,              // "clipboard" | "qr"
    pub qr_poll_seconds: Option<f32>,
    /// Legacy tray/taskbar toggle — retained as a tolerated field so
    /// existing settings files don't fail to deserialize when the flag
    /// was set before it was removed. Value is never read; minimize
    /// always goes to taskbar and ✕ always hides to tray.
    pub taskbar_mode: Option<String>,
    pub roster_order: Option<String>,      // "rating" | "parse"
    pub target_key: Option<i32>,

    // Filters ---------------------------------------------------------------
    pub filter_bloodlust: Option<bool>,
    pub filter_battleres: Option<bool>,
    pub armor_filter: Option<Vec<String>>, // subset of ARMOR_TYPES
    pub class_filter: Option<Vec<String>>, // subset of WOW_CLASSES

    /// Dungeon-cell layout: "wide" (key + pct side-by-side, default) or
    /// "compact" (stacked two-line for space saving).
    pub layout_mode: Option<String>,

    /// Max number of applicant rows shown before the roster becomes
    /// scrollable. Default 12.
    pub scroll_rows: Option<u32>,

    /// Which parse feed to use: "mplus" (default) or "raid". Raid mode
    /// pulls from WCL's current-tier raid rankings instead of M+.
    pub parse_source: Option<String>,

    /// User's own role in the LFG group ("TANK" / "HEALER" / "DAMAGER").
    /// Drives the title-bar slot indicator — the addon broadcasts only
    /// applicant rows, so the leader's role has to be declared manually.
    pub my_role: Option<String>,

    /// Optional WCL GraphQL API v2 credentials. When both are set, the
    /// fetcher switches from HTML scraping to the official API — richer
    /// data (deaths, interrupts, specs), stable schema, no Cloudflare
    /// fingerprint gymnastics. Stored locally in %APPDATA%; never sent
    /// anywhere but warcraftlogs.com.
    pub wcl_client_id: Option<String>,
    pub wcl_client_secret: Option<String>,

    /// Unknown keys survive round-trips so a future settings field written
    /// by a newer build isn't silently dropped when this build resaves.
    #[serde(flatten)]
    pub extra: std::collections::HashMap<String, Value>,
}

impl Settings {
    pub fn anchor_pos_or_default(&self) -> (i32, i32) {
        if let Some([x, y]) = self.anchor_pos {
            return (x, y);
        }
        // Back-compat: parse legacy "+X+Y" geometry.
        if let Some(g) = &self.geometry {
            if let Some((sx, sy)) = g.strip_prefix('+').and_then(|s| s.split_once('+')) {
                if let (Ok(x), Ok(y)) = (sx.parse::<i32>(), sy.parse::<i32>()) {
                    return (x, y);
                }
            }
        }
        (1350, 0)
    }

    pub fn anchor_corner(&self) -> &str {
        self.anchor.as_deref().unwrap_or("TL")
    }
}

pub fn settings_dir() -> Result<PathBuf> {
    let base = dirs::config_dir()
        .or_else(dirs::home_dir)
        .context("no config/home dir available")?;
    let dir = base.join("WCLHover");
    fs::create_dir_all(&dir).with_context(|| format!("creating {dir:?}"))?;
    Ok(dir)
}

pub fn settings_path() -> Result<PathBuf> {
    Ok(settings_dir()?.join("wcl_checker_settings.json"))
}

pub fn load() -> Result<Settings> {
    let path = settings_path()?;
    let mut s: Settings = match fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str(&s)
            .with_context(|| format!("parsing {path:?}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(e).with_context(|| format!("reading {path:?}")),
    };
    // Scrub Win32's hidden/minimized sentinel — a prior build persisted
    // (-32000, -32000) when the window was hidden, which would put the
    // overlay off every monitor on next launch. Drop the field; the
    // default positioning kicks in until the user drags it somewhere.
    if let Some([x, y]) = s.anchor_pos {
        if x < -20000 || y < -20000 || x > 20000 || y > 20000 {
            s.anchor_pos = None;
        }
    }
    Ok(s)
}

pub fn save(settings: &Settings) -> Result<()> {
    let path = settings_path()?;
    // serde_json's default encoder is compact; matches the Python version
    // which also produced compact JSON.
    let s = serde_json::to_string(settings)?;
    fs::write(&path, s).with_context(|| format!("writing {path:?}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_preserves_unknown_keys() {
        let src = r#"{
            "anchor": "TR",
            "anchor_pos": [1332, 475],
            "mode": "qr",
            "new_field_from_future_build": 42
        }"#;
        let s: Settings = serde_json::from_str(src).unwrap();
        assert_eq!(s.anchor.as_deref(), Some("TR"));
        assert_eq!(s.anchor_pos, Some([1332, 475]));
        assert_eq!(s.mode.as_deref(), Some("qr"));
        let reserialised = serde_json::to_string(&s).unwrap();
        assert!(reserialised.contains("new_field_from_future_build"));
        assert!(reserialised.contains("42"));
    }

    #[test]
    fn legacy_geometry_fallback() {
        let src = r#"{"geometry": "+1200+100"}"#;
        let s: Settings = serde_json::from_str(src).unwrap();
        assert_eq!(s.anchor_pos_or_default(), (1200, 100));
    }
}
