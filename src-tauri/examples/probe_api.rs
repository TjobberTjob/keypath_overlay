//! Dump the raw GraphQL zoneRankings JSON for a character across several
//! metrics so we can see which one lines up with the website's "Best %"
//! column.

use std::env;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    let region = args.get(1).cloned().unwrap_or_else(|| "eu".into());
    let realm  = args.get(2).cloned().unwrap_or_else(|| "twisting-nether".into());
    let name   = args.get(3).cloned().unwrap_or_else(|| "tàrzán".into());
    let _mode  = args.get(4).cloned().unwrap_or_else(|| "mplus".into());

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

    let zone_id: i32 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(47);
    let query = r#"
      query ($name: String!, $server: String!, $region: String!,
             $zoneId: Int!) {
        characterData {
          character(name: $name, serverSlug: $server, serverRegion: $region) {
            id
            name
            server { name slug }
            dps: zoneRankings(zoneID: $zoneId, metric: dps)
            hps: zoneRankings(zoneID: $zoneId, metric: hps)
          }
        }
      }
    "#;
    let body = json!({
        "query": query,
        "variables": json!({
            "name": name, "server": realm, "region": region.to_uppercase(),
            "zoneId": zone_id,
        }),
    });
    let resp = client.post("https://www.warcraftlogs.com/api/v2/client")
        .bearer_auth(token).json(&body).send().await?;
    println!("status: {}", resp.status());
    let v: Value = resp.json().await?;
    let pretty = serde_json::to_string_pretty(&v)?;
    std::fs::write("C:/Users/tobiasgr/Desktop/wcl_hover/rs/_probe_api.json", &pretty)?;
    println!("saved _probe_api.json ({} bytes)", pretty.len());

    let char_name = v.pointer("/data/characterData/character/name")
        .and_then(|x| x.as_str()).unwrap_or("?");
    let server = v.pointer("/data/characterData/character/server/slug")
        .and_then(|x| x.as_str()).unwrap_or("?");
    println!("resolved character: {char_name} @ {server}");

    for metric in ["dps", "hps"] {
        let path = format!("/data/characterData/character/{metric}/rankings");
        let Some(arr) = v.pointer(&path).and_then(|x| x.as_array()) else { continue };
        println!("\n=== metric: {metric} ===");
        for r in arr {
            let name = r.pointer("/encounter/name").and_then(|x| x.as_str()).unwrap_or("?");
            let rp = r.get("rankPercent").cloned().unwrap_or(Value::Null);
            let mp = r.get("medianPercent").cloned().unwrap_or(Value::Null);
            let tk = r.get("totalKills").cloned().unwrap_or(Value::Null);
            let spec = r.get("spec").cloned().unwrap_or(Value::Null);
            println!("  {name:28}  rankPct={rp}  medianPct={mp}  kills={tk}  spec={spec}");
        }
    }
    Ok(())
}
