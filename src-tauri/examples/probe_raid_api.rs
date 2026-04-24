//! Probe the aliased-per-difficulty raid GraphQL query and print per-
//! difficulty kill counts so we can see which one the character has.

use std::env;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    let region = args.get(1).cloned().unwrap_or_else(|| "eu".into());
    let realm  = args.get(2).cloned().unwrap_or_else(|| "twisting-nether".into());
    let name   = args.get(3).cloned().unwrap_or_else(|| "tàrzán".into());
    let zone   : i32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(46);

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

    let partition: i32 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(1);
    let query = format!(r#"
      query ($name: String!, $server: String!, $region: String!, $zoneId: Int!) {{
        characterData {{
          character(name: $name, serverSlug: $server, serverRegion: $region) {{
            id name
            m_dps: zoneRankings(zoneID: $zoneId, difficulty: 5, metric: dps, partition: {partition})
            m_hps: zoneRankings(zoneID: $zoneId, difficulty: 5, metric: hps, partition: {partition})
            h_dps: zoneRankings(zoneID: $zoneId, difficulty: 4, metric: dps, partition: {partition})
            h_hps: zoneRankings(zoneID: $zoneId, difficulty: 4, metric: hps, partition: {partition})
            n_dps: zoneRankings(zoneID: $zoneId, difficulty: 3, metric: dps, partition: {partition})
            n_hps: zoneRankings(zoneID: $zoneId, difficulty: 3, metric: hps, partition: {partition})
            l_dps: zoneRankings(zoneID: $zoneId, difficulty: 1, metric: dps, partition: {partition})
            l_hps: zoneRankings(zoneID: $zoneId, difficulty: 1, metric: hps, partition: {partition})
          }}
        }}
      }}
    "#);
    let body = json!({
        "query": query.as_str(),
        "variables": json!({
            "name": name, "server": realm, "region": region.to_uppercase(),
            "zoneId": zone,
        }),
    });
    let resp = client.post("https://www.warcraftlogs.com/api/v2/client")
        .bearer_auth(token).json(&body).send().await?;
    println!("status: {}", resp.status());
    let v: Value = resp.json().await?;
    let pretty = serde_json::to_string_pretty(&v)?;
    std::fs::write("C:/Users/tobiasgr/Desktop/wcl_hover/rs/_probe_raid_api.json", &pretty)?;

    let ch = v.pointer("/data/characterData/character")
        .ok_or_else(|| anyhow!("no character"))?;
    for key in ["m_dps","m_hps","h_dps","h_hps","n_dps","n_hps","l_dps","l_hps"] {
        let Some(zr) = ch.get(key) else { continue };
        let best = zr.get("bestPerformanceAverage").cloned().unwrap_or(Value::Null);
        let median = zr.get("medianPerformanceAverage").cloned().unwrap_or(Value::Null);
        let diff = zr.get("difficulty").cloned().unwrap_or(Value::Null);
        let part = zr.get("partition").cloned().unwrap_or(Value::Null);
        let metric = zr.get("metric").cloned().unwrap_or(Value::Null);
        let kills: i64 = zr.get("rankings").and_then(|r| r.as_array())
            .map(|a| a.iter()
                .filter_map(|r| r.get("totalKills").and_then(|k| k.as_i64()))
                .sum::<i64>())
            .unwrap_or(0);
        println!("{key:>6}  diff={diff}  metric={metric}  part={part}  \
                  best={best}  median={median}  kills={kills}");
    }
    Ok(())
}
