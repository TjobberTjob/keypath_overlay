//! WoW addon installer + install-status detection for the companion's
//! landing page. Locates the retail AddOns directory from a handful of
//! common install locations, pulls the latest `main` zip from GitHub,
//! and unpacks it into `Interface\AddOns\WCLHover\` (the folder name
//! the addon's .toc expects).

use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};
use serde::Serialize;

/// GitHub zip archive of the main branch. Works without auth.
const ADDON_ZIP_URL: &str =
    "https://github.com/TjobberTjob/keypath_group_finder/archive/refs/heads/main.zip";

/// Must match the .toc filename inside the repo (`WCLHover.toc`). WoW
/// loads addons by matching folder name → `<folder>/<folder>.toc`.
const ADDON_FOLDER: &str = "WCLHover";

#[derive(Debug, Serialize, Clone, Default)]
pub struct AddonStatus {
    pub installed: bool,
    /// Absolute path of the detected AddOns dir, if we found one.
    pub addons_dir: Option<String>,
}

/// Candidate AddOns directories for retail WoW across common install
/// paths. Most users have Blizzard's default, but "Games" subfolders on
/// secondary drives are also routine. First existing match wins.
fn candidate_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for drive in ["C", "D", "E", "F", "G", "H"] {
        for base in [
            r"Program Files (x86)\World of Warcraft",
            r"Program Files\World of Warcraft",
            r"World of Warcraft",
            r"Games\World of Warcraft",
            r"Blizzard\World of Warcraft",
        ] {
            out.push(PathBuf::from(format!(
                r"{drive}:\{base}\_retail_\Interface\AddOns"
            )));
        }
    }
    out
}

pub fn find_addons_dir() -> Option<PathBuf> {
    candidate_dirs().into_iter().find(|p| p.is_dir())
}

pub fn status() -> AddonStatus {
    let dir = find_addons_dir();
    let installed = dir.as_ref()
        .map(|d| d.join(ADDON_FOLDER).is_dir())
        .unwrap_or(false);
    AddonStatus {
        installed,
        addons_dir: dir.map(|p| p.display().to_string()),
    }
}

/// Downloads the addon archive and unpacks it into `<addons>/WCLHover/`.
/// `addons` is the user's `_retail_\Interface\AddOns` directory — the
/// frontend auto-detects when it can and falls back to a folder picker
/// if WoW lives somewhere non-standard.
pub async fn install(addons: PathBuf) -> Result<String> {
    if !addons.is_dir() {
        return Err(anyhow!("AddOns folder does not exist: {}", addons.display()));
    }
    let target = addons.join(ADDON_FOLDER);

    // Use rquest's Chrome-fingerprinted client so we don't trip GitHub's
    // abuse heuristics and to reuse the HTTP stack we already link against.
    // GitHub archive URLs 302 → codeload.github.com; follow redirects
    // explicitly since the impersonate preset defaults to "no follow".
    let client = rquest::Client::builder()
        .impersonate(rquest::Impersonate::Chrome131)
        .redirect(rquest::redirect::Policy::limited(5))
        .build()
        .map_err(|e| anyhow!("http client build: {e}"))?;
    let resp = client.get(ADDON_ZIP_URL).send().await
        .context("fetching addon zip from GitHub")?;
    if !resp.status().is_success() {
        return Err(anyhow!(
            "GitHub download failed: HTTP {}", resp.status()
        ));
    }
    let bytes = resp.bytes().await.context("reading addon zip bytes")?;

    // Zip extraction is sync; run it on a blocking thread so it doesn't
    // stall the tokio executor.
    let target_path = target.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        let cursor = Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(cursor)
            .context("parsing addon zip")?;

        // Clean reinstall — nuke any previous version first so stale
        // files from old releases don't linger.
        if target_path.exists() {
            fs::remove_dir_all(&target_path)
                .with_context(|| format!("removing old {target_path:?}"))?;
        }
        fs::create_dir_all(&target_path)
            .with_context(|| format!("creating {target_path:?}"))?;

        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            // GitHub zips prefix entries with `{repo}-{branch}/`. Strip
            // that single component so we land files directly in the
            // target addon folder.
            let raw = match entry.enclosed_name() {
                Some(p) => p.to_path_buf(),
                None => continue,
            };
            let stripped: PathBuf = raw.components().skip(1).collect();
            if stripped.as_os_str().is_empty() {
                continue;
            }
            let out_path = target_path.join(&stripped);
            if entry.is_dir() {
                fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut outfile = fs::File::create(&out_path)?;
                std::io::copy(&mut entry, &mut outfile)?;
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| anyhow!("zip extract task: {e}"))??;

    Ok(target.display().to_string())
}
