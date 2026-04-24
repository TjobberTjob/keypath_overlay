//! Probe `encounterRankings` per-encounter for a character to see if
//! those `rankPercent` values match WCL's website "Best %" column for
//! M+ dungeons. If so, we can wire this into the API path for M+.

use std::env;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

// Season M+ dungeon encounter IDs from a prior `zoneRankings` probe.
const ENCOUNTERS: &[(&str, i64)] = &[
    ("Algeth'ar Academy",      112526),
    ("Magisters' Terrace",     12811),
    ("Maisara Caverns",        12874),
    ("Nexus-Point Xenas",      12915),
    ("Pit of Saron",           10658),
    ("Seat of the Triumvirate",361753),
    ("Skyreach",               61209),
    ("Windrunner Spire",       12805),
];

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    let region = args.get(1).cloned().unwrap_or_else(|| "eu".into());
    let realm  = args.get(2).cloned().unwrap_or_else(|| "twisting-nether".into());
    let name   = args.get(3).cloned().unwrap_or_else(|| "tàrzán".into());

    let client_id = env::var("WCL_ID").map_err(|_| anyhow!("WCL_ID env var not set"))?;
    let client_secret = env::var("WCL_SECRET").map_err(|_| anyhow!("WCL_SECRET env var not set"))?;

    let client = rquest::Client::builder()
        .impersonate(rquest::Impersonate::Chrome131)
        .redirect(rquest::redirect::Policy::limited(5))
        .build()?;

    let tr: Value = client.post("https://www.warcraftlogs.com/oauth/token")
        .basic_auth(&client_id, Some(&client_secret))
        .form(&[("grant_type", "client_credentials")])
        .send().await?.json().await?;
    let token = tr["access_token"].as_str()
        .ok_or_else(|| anyhow!("no token: {tr}"))?;
    println!("token ok");

    // Build an aliased query: d0..d7 each call encounterRankings for one
    // encounter ID. One HTTP request, 8 per-boss ranking blobs.
    let mut aliases = String::new();
    for (i, (_, id)) in ENCOUNTERS.iter().enumerate() {
        aliases.push_str(&format!(
            "d{i}: encounterRankings(encounterID: {id}, metric: dps)\n            "
        ));
    }
    let query = format!(r#"
      query ($name: String!, $server: String!, $region: String!) {{
        characterData {{
          character(name: $name, serverSlug: $server, serverRegion: $region) {{
            id
            name
            {aliases}
          }}
        }}
      }}
    "#);
    let body = json!({
        "query": query,
        "variables": json!({
            "name": name, "server": realm, "region": region.to_uppercase(),
        }),
    });
    let resp = client.post("https://www.warcraftlogs.com/api/v2/client")
        .bearer_auth(token).json(&body).send().await?;
    println!("status: {}", resp.status());
    let v: Value = resp.json().await?;
    let pretty = serde_json::to_string_pretty(&v)?;
    std::fs::write("C:/Users/tobiasgr/Desktop/wcl_hover/rs/_probe_encounter.json", &pretty)?;
    println!("saved _probe_encounter.json ({} bytes)", pretty.len());

    let char_obj = v.pointer("/data/characterData/character")
        .ok_or_else(|| anyhow!("no character in response"))?;

    println!("\n== per-encounter rankings (metric: dps) ==");
    for (i, (name, _)) in ENCOUNTERS.iter().enumerate() {
        let key = format!("d{i}");
        let Some(blob) = char_obj.get(&key) else {
            println!("  {name:28}  <missing>");
            continue;
        };
        let best_amt = blob.get("bestAmount").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let median_pct = blob.get("medianPercentile").and_then(|v| v.as_f64());
        let best_pct = blob.get("bestPercentile").and_then(|v| v.as_f64());
        let total_kills = blob.get("totalKills").and_then(|v| v.as_i64()).unwrap_or(0);
        let ranks = blob.get("ranks").and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|r| r.get("rankPercent").and_then(|v| v.as_f64()))
                    .collect::<Vec<_>>()
            }).unwrap_or_default();
        let top_rank = ranks.iter().cloned().fold(0.0_f64, f64::max);
        println!(
            "  {name:28}  kills={total_kills}  bestAmt={best_amt:.0}  \
             bestPct={:?}  medPct={:?}  topRank={:.2}",
            best_pct, median_pct, top_rank,
        );
    }

    Ok(())
}
