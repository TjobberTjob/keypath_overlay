//! Warcraft Logs scraper. Uses `rquest` to pin a Chrome TLS fingerprint —
//! plain `reqwest` gets JA3-blocked by Cloudflare. Mirrors the Python
//! `fetch_parses` pipeline: GET the character page to extract
//! (characterID, metric, zone signature, CSRF token), then POST the
//! rankings-zone XHR with the CSRF. A second POST to `bossdps` lands the
//! boss-only parse column.
//!
//! Caches:
//!   • `_char_cache`   — (char_id, metric, zone_sig, csrf) per character,
//!                       busted on 419 / network error.
//!   • `_parse_cache`  — full parsed result, 5 min TTL.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use once_cell::sync::Lazy;
use regex::Regex;
use rquest::{Client, Impersonate};
use serde::Serialize;

pub const DEFAULT_ZONE: i32 = 47;
const PARSE_CACHE_TTL: Duration = Duration::from_secs(300);

// --- URL helpers -------------------------------------------------------------

/// WCL realm slug: strip spaces / hyphens / apostrophes, lowercase. Unicode
/// preserved (Cyrillic / Chinese realm names slug correctly).
pub fn realm_slug(realm: &str) -> String {
    realm
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '\''))
        .flat_map(char::to_lowercase)
        .collect()
}

fn pct_encode(s: &str) -> String {
    use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
    utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

pub fn wcl_character_url(region: &str, realm: &str, name: &str, zone: i32) -> String {
    format!(
        "https://www.warcraftlogs.com/character/{}/{}/{}?zone={}",
        pct_encode(&region.to_lowercase()),
        pct_encode(&realm_slug(realm)),
        pct_encode(&name.to_lowercase()),
        zone,
    )
}

// --- Types shared with the frontend -----------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct DungeonRow {
    pub name: String,
    pub highest_key: Option<i32>,
    pub runs: Option<i32>,
    pub best_percent: Option<i32>,
    pub best_key: Option<i32>,
    pub boss_percent: Option<i32>,
    /// Per-row difficulty letter for raid bosses: "M" / "H" / "N" / "L".
    /// Each boss may have been killed at a different difficulty (e.g. all
    /// Heroic except the last Mythic), so this is per-row rather than on
    /// the parent ParseData. None for M+ rows.
    pub raid_difficulty: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParseData {
    pub name: String,
    pub realm: String,
    pub region: String,
    pub metric: String,
    pub mplus_score: Option<String>,
    pub total_runs: Option<String>,
    pub rows: Vec<DungeonRow>,
    pub page_url: String,
    /// Raid rankings summary — populated only when parse_source = "raid".
    pub raid: Option<RaidSummary>,
    /// "api" when populated via the GraphQL client, "scraper" when via
    /// the HTML scraper fallback. Surfaced in the UI so the user can
    /// tell at a glance which path served a fetch.
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RaidSummary {
    /// Raw difficulty label from WCL ("Mythic" / "Heroic" / "Normal"
    /// / "LFR"). Frontend compresses to a single letter.
    pub difficulty: Option<String>,
    /// Best-performance average percentile across logged bosses (e.g. 55.8).
    pub best_perf_avg: Option<f32>,
    pub median_perf_avg: Option<f32>,
    pub kills_logged: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseMode {
    Mplus,
    Raid,
}

impl ParseMode {
    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s { Some("raid") => Self::Raid, _ => Self::Mplus }
    }
}

// --- Caches ------------------------------------------------------------------

#[derive(Clone)]
struct CharMeta {
    char_id: String,
    metric: String,
    zone_sig: String,
    csrf: String,
    /// `defaultPartition[<zone>] = N` from the character page's inline JS.
    /// None if the page didn't declare one; callers fall back to 1.
    /// Load-bearing for raid: WCL ships new partitions (e.g. 12.0.5)
    /// ahead of retail and the website's default tracks whichever one
    /// has current-patch data. Hardcoding /1/ froze us on the old
    /// partition once a new one was published.
    default_partition: Option<i32>,
}

type CacheKey = (String, String, String); // (region, realm_slug, name)

static CHAR_CACHE: Lazy<Mutex<HashMap<CacheKey, CharMeta>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

static PARSE_CACHE: Lazy<Mutex<HashMap<CacheKey, (Instant, ParseData)>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

// --- Client factory ---------------------------------------------------------

/// Build an rquest client with a Chrome TLS fingerprint and a cookie jar.
/// The cookie jar is load-bearing: WCL's CSRF flow only accepts the POST
/// with the session cookies the character page set, so a jar-less client
/// gets HTTP 419 on every request. Each worker owns its own client.
pub fn build_client() -> Result<Client> {
    Client::builder()
        .impersonate(Impersonate::Chrome131)
        .timeout(Duration::from_secs(20))
        .cookie_store(true)
        .build()
        .map_err(|e| anyhow!("rquest client build: {e}"))
}

// --- Regexes (compiled once) ------------------------------------------------

static RE_CHAR_ID: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"var\s+characterID\s*=\s*(\d+)").unwrap());
static RE_CSRF: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"<meta\s+name=["']csrf-token["']\s+content=["']([^"']+)"#).unwrap()
});
static RE_ZONE_SIG: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"signature=['"]?\s*\+\s*['"]([a-f0-9]{40,})"#).unwrap());
// `defaultPartition[46] = 2;` — WCL's per-zone default partition number.
// Appended once per zone the page knows about, in an inline JS block.
static RE_DEFAULT_PARTITION: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"defaultPartition\[(\d+)\]\s*=\s*(-?\d+)").unwrap()
});
static RE_MPLUS_SCORE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?s)Mythic\+\s*Score\s*</div>\s*<div>\s*<b[^>]*>\s*([0-9,]+)\s*<")
        .unwrap()
});
static RE_TOTAL_RUNS: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?s)<td>\s*Runs:\s*</td>\s*<td[^>]*>\s*([0-9,]+)\s*<").unwrap()
});

fn extract_metric(html: &str, zone: i32) -> String {
    let pat = format!(
        r#"id=["']zone-{}["'][^>]*defaultmetric=["']([^"']+)"#,
        zone
    );
    Regex::new(&pat)
        .ok()
        .and_then(|re| re.captures(html).map(|c| c[1].to_string()))
        .unwrap_or_else(|| "points_and_healing".to_string())
}

fn extract_default_partition(html: &str, zone: i32) -> Option<i32> {
    for c in RE_DEFAULT_PARTITION.captures_iter(html) {
        if c[1].parse::<i32>().ok() == Some(zone) {
            if let Ok(n) = c[2].parse::<i32>() {
                return Some(n);
            }
        }
    }
    None
}

fn extract_char_meta(html: &str, zone: i32) -> Option<CharMeta> {
    let char_id = RE_CHAR_ID.captures(html)?[1].to_string();
    let csrf = RE_CSRF.captures(html)?[1].to_string();
    let metric = extract_metric(html, zone);
    // Last match on the page corresponds to the current-zone tab's signature.
    let mut zone_sig = None;
    for m in RE_ZONE_SIG.captures_iter(html) {
        zone_sig = Some(m[1].to_string());
    }
    Some(CharMeta {
        char_id,
        metric,
        zone_sig: zone_sig?,
        csrf,
        default_partition: extract_default_partition(html, zone),
    })
}

async fn load_character_meta(
    client: &Client,
    page_url: &str,
    zone: i32,
) -> Result<CharMeta> {
    let resp = client.get(page_url).send().await
        .with_context(|| format!("GET {page_url}"))?;
    if !resp.status().is_success() {
        bail!("Character page returned HTTP {}", resp.status());
    }
    let html = resp.text().await?;
    extract_char_meta(&html, zone)
        .ok_or_else(|| anyhow!("could not locate character metadata on page"))
}

// --- HTML row parsing -------------------------------------------------------

// Matches <tr>...</tr> non-greedily. `(?s)` makes `.` span newlines.
static RE_TR: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)<tr>(.*?)</tr>").unwrap());
static RE_DNAME: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"class="Boss zone-boss-cell">([^<]+)</a>"#).unwrap()
});
static RE_KILLS_CELL: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"<td class="main-table-number kills-cell">\s*([^<\s]+)"#).unwrap()
});
static RE_PCT_CELL: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"<td class="rank-percent hist-cell[^"]*">\s*([^<\s]+)"#).unwrap()
});
static RE_BEST_KEY: Lazy<Regex> =
    Lazy::new(|| Regex::new(r">Level\s*\+(\d+)<").unwrap());

fn parse_int_lossy(s: &str) -> Option<i32> {
    s.trim().trim_matches(|c: char| matches!(c, '+' | '%' | '*'))
        .parse::<i32>().ok()
}

/// Like `parse_int_lossy` but only accepts values that could plausibly
/// be a percentile (0–100 inclusive). WCL's rankings table mixes
/// point-totals, DPS numbers and percents under the same class set, so
/// a percent-specific filter avoids picking up "411" (Points column)
/// as a 411% parse.
fn parse_pct(s: &str) -> Option<i32> {
    parse_int_lossy(s).filter(|v| (0..=100).contains(v))
}

pub fn parse_rows(html: &str) -> Vec<DungeonRow> {
    let mut out = Vec::new();
    for caps in RE_TR.captures_iter(html) {
        let row = &caps[1];
        let Some(name_m) = RE_DNAME.captures(row) else { continue };
        let dname = name_m[1].replace("&#039;", "'").trim().to_string();

        let kills: Vec<&str> = RE_KILLS_CELL
            .captures_iter(row)
            .map(|c| c.get(1).unwrap().as_str())
            .collect();
        let highest_key = kills.first().and_then(|s| parse_int_lossy(s));
        let runs = kills.get(2).and_then(|s| parse_int_lossy(s));

        // WCL marks several cells with class "rank-percent hist-cell" —
        // Points, Best DPS (in some layouts) and both the Best% and
        // Median% columns. Picking the first value that actually parses
        // as 0–100 reliably identifies Best%, regardless of the column
        // ordering shifts WCL has done over seasons.
        let pcts: Vec<&str> = RE_PCT_CELL
            .captures_iter(row)
            .map(|c| c.get(1).unwrap().as_str())
            .collect();
        let best_percent = pcts.iter().find_map(|s| parse_pct(s));

        let best_key = RE_BEST_KEY
            .captures(row)
            .and_then(|c| c[1].parse::<i32>().ok());

        out.push(DungeonRow {
            name: dname,
            highest_key,
            runs,
            best_percent,
            best_key,
            boss_percent: None,
            raid_difficulty: None,
        });
    }
    out
}

// --- Boss-rankings table (different shape) ---------------------------------
//
// The boss-dps table isn't wrapped in <tbody>, and its <tr>s don't have a
// clean </tr> before the next one — the Python version uses lookahead to
// slice until the next <tr> or </table>. Rust's `regex` crate has no
// lookahead, so we split the body by `<tr` manually and work on each chunk.

static RE_SPAN_HIDDEN: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?s)<span[^>]*display\s*:\s*none[^>]*>.*?</span>").unwrap()
});
static RE_ANY_TAG: Lazy<Regex> = Lazy::new(|| Regex::new(r"<[^>]+>").unwrap());
static RE_BOSS_PCT_SIMPLE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?s)<td class="rank-percent hist-cell[^"]*">(.*)"#).unwrap()
});

/// Scrape per-boss rows from `boss-table-46` (raid mode XHR). Same
/// shape as M+'s boss-dps table — each chunk has one `.Boss.zone-boss-cell`
/// link and one `.rank-percent.hist-cell` td for the Best %. Kills are
/// in the first `kills-cell` td.
///
/// The whole table reflects a single difficulty (the one WCL's XHR
/// returned — read from `best-perf-avg-caption` elsewhere). The caller
/// stamps `raid_difficulty` on each row, since the per-row markup
/// doesn't carry it.
pub fn parse_raid_rows(html: &str, diff_letter: Option<&str>) -> Vec<DungeonRow> {
    let Some(idx) = html.find("boss-table-46") else { return Vec::new() };
    let body = &html[idx..];
    let body = body.split_once("</table>").map(|(a, _)| a).unwrap_or(body);

    let mut out = Vec::new();
    for chunk in body.split("<tr").skip(1) {
        let Some(name_m) = RE_DNAME.captures(chunk) else { continue };
        let dname = name_m[1].replace("&#039;", "'").trim().to_string();
        let row = chunk.split_once("</tr>").map(|(a, _)| a).unwrap_or(chunk);

        // Each Best % cell has a hidden sortkey span + the visible
        // number — same shape as the M+ bossdps table. Strip the
        // hidden span + any remaining tags, then parse the text that
        // remains. `RE_PCT_CELL` alone grabbed the hidden sortkey
        // ("05921$" → 5921, rejected by parse_pct) because its capture
        // stops at the first non-space non-`<` character, which is the
        // hidden span's text.
        let best_percent = RE_BOSS_PCT_SIMPLE.captures(row).and_then(|cell_m| {
            let cell = &cell_m[1];
            let cell = cell.split_once("<td").map(|(a, _)| a).unwrap_or(cell);
            let cell = RE_SPAN_HIDDEN.replace_all(cell, "");
            let cell = RE_ANY_TAG.replace_all(&cell, "");
            parse_pct(cell.trim())
        });

        // Kills — first `kills-cell` td. Also has a hidden sortkey
        // span, so strip the same way before parsing.
        let kills = RE_KILLS_CELL_RAW.captures(row).and_then(|cell_m| {
            let cell = &cell_m[1];
            let cell = cell.split_once("<td").map(|(a, _)| a).unwrap_or(cell);
            let cell = RE_SPAN_HIDDEN.replace_all(cell, "");
            let cell = RE_ANY_TAG.replace_all(&cell, "");
            parse_int_lossy(cell.trim())
        });

        // Only stamp a difficulty when the boss was actually killed —
        // an unkilled boss shouldn't claim "Heroic 0%" in the overlay.
        let raid_difficulty = match (best_percent, kills.unwrap_or(0) > 0) {
            (Some(_), true) => diff_letter.map(str::to_string),
            _ => None,
        };
        out.push(DungeonRow {
            name: dname,
            highest_key: None,
            runs: kills,
            best_percent,
            best_key: None,
            boss_percent: None,
            raid_difficulty,
        });
    }
    out
}

// kills-cell variant that captures the cell body up to the next `<td`,
// mirroring RE_BOSS_PCT_SIMPLE — needed so the hidden sortkey span can
// be stripped before parsing. `RE_KILLS_CELL` (elsewhere) grabs only
// the first non-space token, which picks up the hidden sortkey instead.
static RE_KILLS_CELL_RAW: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?s)<td class="verbose main-table-number kills-cell">(.*)"#).unwrap()
});

pub fn parse_boss_rows(html: &str) -> HashMap<String, i32> {
    let Some(idx) = html.find("boss-table-47") else {
        return HashMap::new();
    };
    // Drop everything after the closing </table> so trailing page markup
    // can't leak into the last row.
    let body = &html[idx..];
    let body = body.split_once("</table>").map(|(a, _)| a).unwrap_or(body);

    let mut out = HashMap::new();
    // `body.split("<tr")` yields one chunk per row (first chunk is pre-row
    // table-header junk, discarded). Each chunk starts right after "<tr".
    for chunk in body.split("<tr").skip(1) {
        let Some(name_m) = RE_DNAME.captures(chunk) else { continue };
        let dname = name_m[1].replace("&#039;", "'").trim().to_string();
        // Trim each chunk at the next </tr> (or end) so %-cells from the
        // following row can't spill in.
        let row = chunk.split_once("</tr>").map(|(a, _)| a).unwrap_or(chunk);
        let Some(cell_m) = RE_BOSS_PCT_SIMPLE.captures(row) else { continue };
        // Stop at the next <td ...> (the lookahead in the Python regex).
        let cell = &cell_m[1];
        let cell = cell.split_once("<td").map(|(a, _)| a).unwrap_or(cell);
        let cell = RE_SPAN_HIDDEN.replace_all(cell, "");
        let cell = RE_ANY_TAG.replace_all(&cell, "");
        if let Some(v) = parse_pct(cell.trim()) {
            out.insert(dname, v);
        }
    }
    out
}

// --- Raid rankings-zone summary --------------------------------------------
// The raid XHR (see `probe_raid_xhr.rs`) returns a compact page fragment
// with a caption like `<div class="best-perf-avg-caption">Heroic</div>`
// and a stats block holding the best + median performance averages and a
// kill count. We just lift the aggregates; per-boss rows are available
// further down but aren't rendered in the MVP overlay.

static RE_RAID_DIFF: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?s)class="best-perf-avg-caption"\s*>\s*([A-Za-z]+)"#).unwrap()
});
// `<b>NUMBER` in a <b> tag. Used to lift the first number out of a
// div slice (we scope the slice separately via string splitting).
static RE_BOLD_NUMBER: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"<b[^>]*>\s*([0-9]+(?:\.[0-9]+)?)"#).unwrap()
});
static RE_RAID_MEDIAN: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?s)Median Perf\. Avg:[^<]*<[^>]*class="[^"]*"[^>]*>\s*([0-9]+(?:\.[0-9]+)?)"#)
        .unwrap()
});
static RE_RAID_KILLS: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?s)Kills Logged:[^<]*<[^>]*>\s*([0-9]+)"#).unwrap()
});

pub fn parse_raid_summary(html: &str) -> RaidSummary {
    let difficulty = RE_RAID_DIFF
        .captures(html)
        .map(|c| c[1].trim().to_string())
        .filter(|s| !s.is_empty());
    // Rust's `regex` crate rejects lookaround, so scope the "best perf"
    // lookup by slicing from the `best-perf-avg` div to the next
    // `</div>` boundary, then finding the first <b>NUMBER inside.
    // Anchor on `class="best-perf-avg"` — a bare `best-perf-avg` string
    // would match the sibling `best-perf-avg-caption` first, which
    // holds the difficulty label ("Heroic") and no number.
    let best_perf_avg = html.find(r#"class="best-perf-avg""#).and_then(|i| {
        let tail = &html[i..];
        let slice = tail.split_once("</div>").map(|(a, _)| a).unwrap_or(tail);
        RE_BOLD_NUMBER
            .captures(slice)
            .and_then(|c| c[1].parse::<f32>().ok())
    });
    let median_perf_avg = RE_RAID_MEDIAN
        .captures(html)
        .and_then(|c| c[1].parse::<f32>().ok());
    let kills_logged = RE_RAID_KILLS
        .captures(html)
        .and_then(|c| c[1].parse::<i32>().ok());
    RaidSummary { difficulty, best_perf_avg, median_perf_avg, kills_logged }
}

// --- Top-level fetch ---------------------------------------------------------

pub async fn fetch_parses(
    client: &Client,
    region: &str,
    realm: &str,
    name: &str,
    zone: i32,
    mode: ParseMode,
    api_creds: Option<(String, String)>,
) -> Result<ParseData> {
    let cache_key: CacheKey = (
        region.to_lowercase(),
        realm_slug(realm),
        format!(
            "{}:{}",
            match mode { ParseMode::Raid => "raid", _ => "mplus" },
            name.to_lowercase(),
        ),
    );
    if let Some((t, data)) = PARSE_CACHE.lock().unwrap().get(&cache_key) {
        if t.elapsed() < PARSE_CACHE_TTL {
            return Ok(data.clone());
        }
    }

    // Prefer the official GraphQL API whenever creds are set — it's one
    // HTTP request instead of two-to-three against Cloudflare-fingerprinted
    // endpoints. `rankPercent` from `zoneRankings.rankings[]` tracks the
    // website's "Best %" column for both M+ dungeons and raid bosses; the
    // earlier doubt in this file predated the current season's schema and
    // doesn't survive re-probing (see `_probe_api.json`).
    //
    // On any failure we fall through to HTML scraping so a stale token or
    // schema drift doesn't break the overlay.
    if let Some((id, secret)) = &api_creds {
        match crate::wcl_api::fetch_via_api(
            client, id, secret, region, realm, name, mode,
        ).await {
            Ok(data) => {
                // "Success" isn't always useful — for raid the API can
                // return 0 kills across every difficulty × metric when
                // the character's logs live under a slightly different
                // name or realm slug than what Blizzard's LFG API
                // handed us. Fall through to the scraper in that case;
                // the scraper reads WCL's rendered page, which is more
                // forgiving about name matching and often shows data
                // the API query misses.
                let empty = match mode {
                    ParseMode::Raid => data.raid.as_ref()
                        .map(|r| r.kills_logged.unwrap_or(0) == 0)
                        .unwrap_or(true),
                    ParseMode::Mplus => data.rows.iter().all(|r|
                        r.best_percent.is_none() && r.runs.unwrap_or(0) == 0
                    ),
                };
                if !empty {
                    PARSE_CACHE.lock().unwrap()
                        .insert(cache_key, (Instant::now(), data.clone()));
                    return Ok(data);
                }
                tracing::info!(
                    "WCL API returned empty {mode_label} result for \
                     {name}-{realm}, trying scraper",
                    mode_label = match mode { ParseMode::Raid => "raid", _ => "m+" },
                );
            }
            Err(e) => {
                tracing::warn!(
                    "WCL API fetch failed for {name}-{realm}, \
                     falling back to scraper: {e:#}"
                );
            }
        }
    }
    // Target zone depends on mode: 47 = current M+ season, 46 = current
    // raid tier. Using the right zone on the character page ensures
    // _extract_char_meta grabs the correct `defaultmetric` for the
    // rankings XHR that follows.
    const RAID_ZONE: i32 = 46;
    let target_zone = match mode { ParseMode::Raid => RAID_ZONE, _ => zone };
    let page_url = wcl_character_url(region, realm, name, target_zone);

    // One retry: 419 (Laravel "page expired") → bust token cache, refetch.
    let mut last_err: Option<anyhow::Error> = None;
    let mut ranking_html: Option<String> = None;
    let mut meta_used: Option<CharMeta> = None;
    for attempt in 0..2 {
        let meta = {
            let cache = CHAR_CACHE.lock().unwrap();
            cache.get(&cache_key).cloned()
        };
        let meta = match meta {
            Some(m) => m,
            None => {
                let m = load_character_meta(client, &page_url, target_zone).await?;
                CHAR_CACHE.lock().unwrap().insert(cache_key.clone(), m.clone());
                m
            }
        };

        // rankings-zone URL format differs between modes (segment order
        // in WCL's loadString template — see the raid page's JS block).
        // M+ path segments: /{metric}/2/{zone}/0/10/5/{part}/Any/rankings/0/0
        // Raid:            /{metric}/3/{zone}/0/5000/5000/{part}/Any/rankings/0/0
        //
        // Partition defaults to whatever the character page declares
        // (`defaultPartition[zone]`), falling back to 1. M+ has a single
        // partition per season so the value is usually 1; raid grows a
        // new partition per patch and the website's default bumps to the
        // current one — hardcoding /1/ leaves us on the old partition.
        let partition = meta.default_partition.unwrap_or(1);
        let post_url = match mode {
            ParseMode::Mplus => format!(
                "https://www.warcraftlogs.com/character/rankings-zone/\
                 {cid}/{metric}/2/{zone}/0/10/5/{part}/Any/rankings/0/0\
                 ?dpstype=rdps&class=Any&signature={sig}",
                cid = meta.char_id, metric = meta.metric,
                zone = zone, part = partition, sig = meta.zone_sig,
            ),
            ParseMode::Raid => format!(
                "https://www.warcraftlogs.com/character/rankings-zone/\
                 {cid}/{metric}/3/{zone}/0/5000/5000/{part}/Any/rankings/0/0\
                 ?dpstype=rdps&class=Any&signature={sig}",
                cid = meta.char_id, metric = meta.metric,
                zone = RAID_ZONE, part = partition, sig = meta.zone_sig,
            ),
        };

        let req = client
            .post(&post_url)
            .form(&[("_token", meta.csrf.as_str())])
            .header("Referer", &page_url)
            .header("X-Requested-With", "XMLHttpRequest")
            .header("Origin", "https://www.warcraftlogs.com")
            .header("Accept", "text/html, */*; q=0.01");

        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                CHAR_CACHE.lock().unwrap().remove(&cache_key);
                last_err = Some(anyhow!("rankings fetch failed: {e}"));
                break;
            }
        };

        let status = resp.status();
        if status.is_success() {
            ranking_html = Some(resp.text().await?);
            meta_used = Some(meta);
            break;
        }
        if status.as_u16() == 419 && attempt == 0 {
            CHAR_CACHE.lock().unwrap().remove(&cache_key);
            continue;
        }
        CHAR_CACHE.lock().unwrap().remove(&cache_key);
        last_err = Some(anyhow!("rankings returned HTTP {status}"));
        break;
    }

    let html = ranking_html.ok_or_else(|| {
        last_err.unwrap_or_else(|| anyhow!("rankings fetch: unknown error"))
    })?;
    let meta = meta_used.unwrap();
    let partition = meta.default_partition.unwrap_or(1);

    let (rows, raid, mplus_score, total_runs) = match mode {
        ParseMode::Mplus => {
            let mut rows = parse_rows(&html);
            if rows.is_empty() {
                bail!("No dungeon rows parsed for {name}");
            }
            // Boss-only metric — nice-to-have; swallow failures. Fired
            // in parallel with nothing else at this point, but kicked
            // off without an `await` in between to keep the connection
            // warm.
            let boss_url = format!(
                "https://www.warcraftlogs.com/character/rankings-zone/\
                 {cid}/bossdps/2/{zone}/0/10/5/{part}/Any/rankings/0/0\
                 ?dpstype=rdps&class=Any&signature={sig}",
                cid = meta.char_id, zone = zone,
                part = partition, sig = meta.zone_sig,
            );
            if let Ok(resp) = client
                .post(&boss_url)
                .form(&[("_token", meta.csrf.as_str())])
                .header("Referer", &page_url)
                .header("X-Requested-With", "XMLHttpRequest")
                .header("Origin", "https://www.warcraftlogs.com")
                .header("Accept", "text/html, */*; q=0.01")
                .send().await
            {
                if resp.status().is_success() {
                    if let Ok(boss_html) = resp.text().await {
                        let boss_map = parse_boss_rows(&boss_html);
                        for r in &mut rows {
                            r.boss_percent = boss_map.get(&r.name).copied();
                        }
                    }
                }
            }
            let mplus_score = RE_MPLUS_SCORE
                .captures(&html).map(|c| c[1].replace(',', ""));
            let total_runs = RE_TOTAL_RUNS
                .captures(&html).map(|c| c[1].replace(',', ""));
            (rows, None, mplus_score, total_runs)
        }
        ParseMode::Raid => {
            let summary = parse_raid_summary(&html);
            // Compress WCL's difficulty label ("Heroic", "Mythic"…)
            // to the single-letter form the overlay renders.
            let diff_letter = summary.difficulty.as_deref().map(|d| {
                let c = d.chars().next().unwrap_or('?').to_ascii_uppercase();
                match c { 'M' | 'H' | 'N' | 'L' => c.to_string(), _ => "?".to_string() }
            });
            let rows = parse_raid_rows(&html, diff_letter.as_deref());
            (rows, Some(summary), None, None)
        }
    };

    let data = ParseData {
        name: name.to_string(),
        realm: realm.to_string(),
        region: region.to_string(),
        metric: meta.metric,
        mplus_score,
        total_runs,
        rows,
        page_url,
        raid,
        source: "scraper".to_string(),
    };
    PARSE_CACHE
        .lock()
        .unwrap()
        .insert(cache_key, (Instant::now(), data.clone()));
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn realm_slug_strips_and_lowercases() {
        assert_eq!(realm_slug("Twisting Nether"), "twistingnether");
        assert_eq!(realm_slug("Kil'jaeden"), "kiljaeden");
        assert_eq!(realm_slug("Area-52"), "area52");
        // Unicode is preserved (Cyrillic).
        assert_eq!(realm_slug("Ревущий фьорд"), "ревущийфьорд");
    }

    #[test]
    fn url_build_respects_slug() {
        let url = wcl_character_url("EU", "Kil'jaeden", "Someone", 47);
        assert!(url.ends_with("/eu/kiljaeden/someone?zone=47"));
    }
}
