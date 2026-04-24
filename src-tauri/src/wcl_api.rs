//! Warcraft Logs official API v2 client. Used when the user has pasted
//! their Client ID + Secret into settings; otherwise `wcl.rs` falls back
//! to HTML scraping. Advantages over scraping: stable schema, no
//! Cloudflare TLS fingerprinting, richer data (deaths / interrupts are
//! available for later additions).
//!
//! Auth is OAuth2 `client_credentials` — no user interaction needed. The
//! bearer token comes back with a 24h validity; we cache it in-memory
//! and refresh when it's near expiry.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use once_cell::sync::Lazy;
use rquest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::wcl::{
    realm_slug, DungeonRow, ParseData, ParseMode, RaidSummary,
    wcl_character_url,
};

const TOKEN_URL: &str = "https://www.warcraftlogs.com/oauth/token";
const GRAPHQL_URL: &str = "https://www.warcraftlogs.com/api/v2/client";
const MPLUS_ZONE: i32 = 47;
const RAID_ZONE: i32 = 46;

#[derive(Serialize)]
struct TokenReqForm<'a> {
    grant_type: &'a str,
}

#[derive(Deserialize)]
struct TokenResp {
    access_token: String,
    expires_in: i64,
}

struct CachedToken {
    token: String,
    expires_at: Instant,
    for_client_id: String,
}

static TOKEN_CACHE: Lazy<Mutex<Option<CachedToken>>> =
    Lazy::new(|| Mutex::new(None));

/// Obtain a bearer token for the given credentials. Returns the cached
/// token if it's still valid for the same client_id.
pub async fn get_token(
    client: &Client,
    client_id: &str,
    client_secret: &str,
) -> Result<String> {
    {
        let guard = TOKEN_CACHE.lock().unwrap();
        if let Some(c) = guard.as_ref() {
            if c.for_client_id == client_id
                && c.expires_at > Instant::now() + Duration::from_secs(60)
            {
                return Ok(c.token.clone());
            }
        }
    }

    // Docs accept both Basic auth + a form body with client_id/secret;
    // Basic is marginally cleaner and matches what curl snippets in
    // WCL's own docs use.
    let resp = client
        .post(TOKEN_URL)
        .basic_auth(client_id, Some(client_secret))
        .form(&TokenReqForm { grant_type: "client_credentials" })
        .send()
        .await
        .context("WCL token fetch failed")?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        bail!("WCL token exchange: HTTP {status} — {body}");
    }
    let tr: TokenResp = resp.json().await
        .context("WCL token response not JSON")?;

    let cached = CachedToken {
        token: tr.access_token.clone(),
        expires_at: Instant::now() + Duration::from_secs(tr.expires_in as u64),
        for_client_id: client_id.to_string(),
    };
    *TOKEN_CACHE.lock().unwrap() = Some(cached);
    Ok(tr.access_token)
}

/// GraphQL character fetch. Schema: `characterData.character(name, serverSlug,
/// serverRegion).zoneRankings(zoneID, partition)` returns a JSON blob whose
/// shape varies per zone (see the field-parsing below).
pub async fn fetch_via_api(
    client: &Client,
    client_id: &str,
    client_secret: &str,
    region: &str,
    realm: &str,
    name: &str,
    mode: ParseMode,
) -> Result<ParseData> {
    let token = get_token(client, client_id, client_secret).await?;

    let zone = match mode {
        ParseMode::Mplus => MPLUS_ZONE,
        ParseMode::Raid => RAID_ZONE,
    };

    // M+ has a single difficulty (10), so one dps + one hps alias covers
    // the character's role automatically. Raid has four (Mythic, Heroic,
    // Normal, LFR) and `zoneRankings` defaults to Mythic — a Heroic-only
    // character would come back all-null. To handle any progression in a
    // single round-trip we alias all four raid difficulties for both
    // metrics and let `pick_populated` downstream find the one with
    // actual kills.
    //
    // Partition is intentionally omitted — WCL ships a new partition per
    // patch (12.0 → 12.0.5 → …) and flips its per-zone default to
    // whichever one is currently live. Passing no partition argument
    // makes zoneRankings return that live partition for us; hardcoding
    // a specific number leaves raid stuck on the previous tier once WCL
    // publishes the next one.
    let query = match mode {
        ParseMode::Mplus => r#"
            query ($name: String!, $server: String!, $region: String!,
                   $zoneId: Int!) {
              characterData {
                character(name: $name, serverSlug: $server, serverRegion: $region) {
                  id
                  dps: zoneRankings(zoneID: $zoneId, metric: dps)
                  hps: zoneRankings(zoneID: $zoneId, metric: hps)
                }
              }
            }
        "#,
        ParseMode::Raid => r#"
            query ($name: String!, $server: String!, $region: String!,
                   $zoneId: Int!) {
              characterData {
                character(name: $name, serverSlug: $server, serverRegion: $region) {
                  id
                  m_dps: zoneRankings(zoneID: $zoneId, difficulty: 5, metric: dps)
                  m_hps: zoneRankings(zoneID: $zoneId, difficulty: 5, metric: hps)
                  h_dps: zoneRankings(zoneID: $zoneId, difficulty: 4, metric: dps)
                  h_hps: zoneRankings(zoneID: $zoneId, difficulty: 4, metric: hps)
                  n_dps: zoneRankings(zoneID: $zoneId, difficulty: 3, metric: dps)
                  n_hps: zoneRankings(zoneID: $zoneId, difficulty: 3, metric: hps)
                  l_dps: zoneRankings(zoneID: $zoneId, difficulty: 1, metric: dps)
                  l_hps: zoneRankings(zoneID: $zoneId, difficulty: 1, metric: hps)
                }
              }
            }
        "#,
    };
    let variables = json!({
        "name": name,
        "server": realm_slug(realm),
        "region": region.to_uppercase(),
        "zoneId": zone,
    });
    let body = json!({ "query": query, "variables": variables });

    let resp = client
        .post(GRAPHQL_URL)
        .bearer_auth(&token)
        .json(&body)
        .send()
        .await
        .context("WCL GraphQL request failed")?;
    let status = resp.status();
    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        bail!("WCL GraphQL: HTTP {status} — {err_body}");
    }
    let envelope: Value = resp.json().await.context("GraphQL JSON parse")?;
    if let Some(errors) = envelope.get("errors") {
        bail!("WCL GraphQL errors: {errors}");
    }

    let character = envelope
        .pointer("/data/characterData/character")
        .and_then(|v| v.is_object().then_some(v))
        .ok_or_else(|| anyhow!(
            "character {name}-{realm} ({region}) not found on WCL"
        ))?;

    let zone_rankings = match mode {
        ParseMode::Mplus => pick_mplus(character)
            .ok_or_else(|| anyhow!("GraphQL response has no populated M+ rankings"))?,
        ParseMode::Raid  => pick_raid(character)
            .ok_or_else(|| anyhow!("GraphQL response has no populated raid rankings"))?,
    };

    match mode {
        ParseMode::Mplus => build_mplus(character, zone_rankings, region, realm, name, zone),
        ParseMode::Raid  => build_raid (character, zone_rankings, region, realm, name, zone),
    }
}

/// M+: pick dps or hps, whichever has kills — a character logs
/// exclusively as one role within a season.
fn pick_mplus(character: &Value) -> Option<&Value> {
    let dps = character.get("dps");
    let hps = character.get("hps");
    if let Some(v) = dps { if has_kills(v) { return Some(v); } }
    if let Some(v) = hps { if has_kills(v) { return Some(v); } }
    dps.or(hps)
}

/// Raid: walk difficulties highest → LFR; within a difficulty, pick the
/// metric (dps / hps) with the higher `bestPerformanceAverage`. This is
/// the only way to tell a Holy paladin's Heroic HPS (55%) from their
/// coincidental Heroic DPS value (22%) — both have identical kill counts
/// so kill-count alone can't choose, and the website's "defaultmetric"
/// isn't exposed in the API response.
fn pick_raid(character: &Value) -> Option<&Value> {
    for diff in ["m", "h", "n", "l"] {
        let dps = character.get(format!("{diff}_dps"));
        let hps = character.get(format!("{diff}_hps"));
        let dps_ok = dps.filter(|v| has_kills(v));
        let hps_ok = hps.filter(|v| has_kills(v));
        match (dps_ok, hps_ok) {
            (Some(d), Some(h)) => {
                let db = d.get("bestPerformanceAverage")
                    .and_then(|v| v.as_f64()).unwrap_or(0.0);
                let hb = h.get("bestPerformanceAverage")
                    .and_then(|v| v.as_f64()).unwrap_or(0.0);
                return Some(if hb > db { h } else { d });
            }
            (Some(d), None) => return Some(d),
            (None, Some(h)) => return Some(h),
            (None, None) => continue,
        }
    }
    // No difficulty has kills — return a zero-kill Mythic blob so the UI
    // can still render "difficulty: Mythic, 0 kills" instead of an error.
    character.get("m_dps").or_else(|| character.get("m_hps"))
}

fn has_kills(v: &Value) -> bool {
    v.get("rankings")
        .and_then(|r| r.as_array())
        .map(|arr| arr.iter().any(|r| {
            r.get("totalKills").and_then(|k| k.as_i64()).unwrap_or(0) > 0
        }))
        .unwrap_or(false)
}

/// Translate the GraphQL M+ zoneRankings JSON into our ParseData shape.
fn build_mplus(
    _character: &Value,
    zr: &Value,
    region: &str,
    realm: &str,
    name: &str,
    zone: i32,
) -> Result<ParseData> {
    let rankings = zr.get("rankings")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut rows = Vec::with_capacity(rankings.len());
    let mut score_sum = 0.0_f64;
    for r in rankings {
        let dname = r.pointer("/encounter/name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if dname.is_empty() { continue }
        // The keystone level lives under `bestRank.ilvl` in the current
        // zoneRankings schema — the field is named badly but holds key
        // levels (6, 9, 12, 14…), not item level. `encounterRankings`
        // uses `bracketData` for the same concept; keep both as fallbacks
        // in case a future schema rename moves things.
        let highest_key = r.pointer("/bestRank/ilvl").and_then(|v| v.as_i64())
            .or_else(|| r.pointer("/bestRank/bracketData").and_then(|v| v.as_i64()))
            .or_else(|| r.get("bestRunLevel").and_then(|v| v.as_i64()))
            .or_else(|| r.pointer("/bestRun/keystoneLevel").and_then(|v| v.as_i64()))
            .map(|n| n as i32);
        let best_percent = r.get("rankPercent").and_then(|v| v.as_f64())
            .map(|f| f.round() as i32);
        let runs = r.get("totalKills").and_then(|v| v.as_i64()).map(|n| n as i32);
        if let Some(s) = r.pointer("/bestRank/score").and_then(|v| v.as_f64()) {
            score_sum += s;
        }
        rows.push(DungeonRow {
            name: dname,
            highest_key,
            runs,
            best_percent,
            best_key: highest_key,
            boss_percent: None,
            raid_difficulty: None,
        });
    }

    // Sum of per-dungeon best-rank scores ≈ the overall M+ score WCL
    // prints at the top of the character page. `bestPerformanceAverage`
    // is just the mean rankPercent (a 0–100 value) — rendering it as
    // the score bands a ~3000-range number for colours was wrong.
    let mplus_score = if score_sum > 0.0 {
        Some(format!("{:.0}", score_sum))
    } else {
        None
    };
    let total_runs = rows.iter().filter_map(|r| r.runs).sum::<i32>();
    let total_runs = if total_runs > 0 { Some(total_runs.to_string()) } else { None };

    Ok(ParseData {
        name: name.to_string(),
        realm: realm.to_string(),
        region: region.to_string(),
        metric: zr.get("metric").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        mplus_score,
        total_runs,
        rows,
        page_url: wcl_character_url(region, realm, name, zone),
        raid: None,
        source: "api".to_string(),
    })
}

/// Translate the GraphQL raid response into ParseData + RaidSummary +
/// per-boss rows. The summary numbers come from `zr` (the difficulty
/// chosen by `pick_raid` for the headline metric); per-boss rows walk
/// every difficulty in the response and pick each boss's
/// highest-difficulty kill so a Heroic-most-bosses + Mythic-first-boss
/// roster shows H/H/H/.../M.
fn build_raid(
    character: &Value,
    zr: &Value,
    region: &str,
    realm: &str,
    name: &str,
    zone: i32,
) -> Result<ParseData> {
    let difficulty = zr.get("difficulty").and_then(|v| v.as_i64())
        .and_then(diff_label)
        .map(str::to_string);
    let best = zr.get("bestPerformanceAverage").and_then(|v| v.as_f64()).map(|f| f as f32);
    let median = zr.get("medianPerformanceAverage").and_then(|v| v.as_f64()).map(|f| f as f32);
    let kills = zr.get("rankings").and_then(|v| v.as_array())
        .map(|arr| arr.iter()
            .filter_map(|r| r.get("totalKills").and_then(|k| k.as_i64()))
            .sum::<i64>() as i32)
        .filter(|&k| k > 0);

    // Match the metric chosen by pick_raid (dps vs hps) — picking the
    // wrong one for a healer would give bizarre Heroic-DPS numbers.
    let metric = zr.get("metric").and_then(|v| v.as_str()).unwrap_or("dps");
    let suffix = if metric == "hps" { "hps" } else { "dps" };

    let rows = build_raid_rows(character, suffix);

    Ok(ParseData {
        name: name.to_string(),
        realm: realm.to_string(),
        region: region.to_string(),
        metric: metric.to_string(),
        mplus_score: None,
        total_runs: None,
        rows,
        page_url: wcl_character_url(region, realm, name, zone),
        raid: Some(RaidSummary {
            difficulty,
            best_perf_avg: best,
            median_perf_avg: median,
            kills_logged: kills,
        }),
        source: "api".to_string(),
    })
}

/// Walk all four difficulty aliases for the chosen metric. For each
/// boss, keep the row from the highest difficulty where they have a
/// kill (totalKills > 0). Boss order is taken from whichever alias the
/// character has the most data in, falling back to Mythic so empty
/// progressions still render the full boss list.
fn build_raid_rows(character: &Value, metric_suffix: &str) -> Vec<DungeonRow> {
    use std::collections::HashMap;
    // Highest → lowest so the first-seen kill per boss is the strongest.
    let diff_keys: &[(&str, i64)] = &[("m", 5), ("h", 4), ("n", 3), ("l", 1)];

    // Anchor the boss order by the alias with the most encounters listed.
    let order_source = diff_keys.iter()
        .filter_map(|(letter, _)| character.get(format!("{letter}_{metric_suffix}")))
        .max_by_key(|zr| zr.pointer("/rankings")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .unwrap_or(0));
    let Some(anchor) = order_source else { return Vec::new() };
    let boss_order: Vec<String> = anchor.pointer("/rankings")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter()
            .filter_map(|r| r.pointer("/encounter/name")
                .and_then(|v| v.as_str())
                .map(str::to_string))
            .collect())
        .unwrap_or_default();

    // Per-boss best (difficulty, rankPercent). Walk M→L; first hit wins.
    let mut chosen: HashMap<String, (i64, f64)> = HashMap::new();
    for (letter, diff_id) in diff_keys {
        let Some(zr) = character.get(format!("{letter}_{metric_suffix}")) else { continue };
        let Some(arr) = zr.pointer("/rankings").and_then(|v| v.as_array()) else { continue };
        for r in arr {
            let Some(boss) = r.pointer("/encounter/name").and_then(|v| v.as_str()) else { continue };
            if chosen.contains_key(boss) { continue }
            let kills = r.get("totalKills").and_then(|v| v.as_i64()).unwrap_or(0);
            if kills <= 0 { continue }
            let pct = r.get("rankPercent").and_then(|v| v.as_f64()).unwrap_or(0.0);
            chosen.insert(boss.to_string(), (*diff_id, pct));
        }
    }

    boss_order.into_iter().map(|name| {
        let (diff_letter, best_pct) = match chosen.get(&name) {
            Some(&(diff_id, pct)) => (
                diff_label(diff_id).map(|s| s.chars().next().unwrap().to_string()),
                Some(pct.round() as i32),
            ),
            None => (None, None),
        };
        DungeonRow {
            name,
            highest_key: None,
            runs: None,
            best_percent: best_pct,
            best_key: None,
            boss_percent: None,
            raid_difficulty: diff_letter,
        }
    }).collect()
}

/// WCL difficulty ID → human label. 5/4/3/1 are the only live ones.
fn diff_label(d: i64) -> Option<&'static str> {
    match d {
        5 => Some("Mythic"),
        4 => Some("Heroic"),
        3 => Some("Normal"),
        1 => Some("LFR"),
        _ => None,
    }
}
