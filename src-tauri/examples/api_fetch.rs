//! Smoke-test `wcl_api::fetch_via_api` end-to-end — builds a client,
//! calls the same function the fetcher uses in prod, and prints the
//! resulting ParseData. Args: region realm name mode(mplus|raid).

use std::env;

use anyhow::{anyhow, Result};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    let region = args.get(1).cloned().unwrap_or_else(|| "eu".into());
    let realm  = args.get(2).cloned().unwrap_or_else(|| "twisting-nether".into());
    let name   = args.get(3).cloned().unwrap_or_else(|| "tàrzán".into());
    let mode_s = args.get(4).cloned().unwrap_or_else(|| "mplus".into());

    let mode = wcl_checker_lib::wcl::ParseMode::from_str_opt(Some(&mode_s));
    let client_id = env::var("WCL_ID").map_err(|_| anyhow!("WCL_ID env var not set"))?;
    let client_secret = env::var("WCL_SECRET").map_err(|_| anyhow!("WCL_SECRET env var not set"))?;

    let client = wcl_checker_lib::wcl::build_client()?;
    let data = wcl_checker_lib::wcl_api::fetch_via_api(
        &client, &client_id, &client_secret,
        &region, &realm, &name, mode,
    ).await?;

    println!("name={} realm={} region={}", data.name, data.realm, data.region);
    println!("metric={} mplus_score={:?} total_runs={:?}",
             data.metric, data.mplus_score, data.total_runs);
    println!("raid={:?}", data.raid);
    println!("rows:");
    for r in &data.rows {
        println!("  {:28}  key={:?}  runs={:?}  best_pct={:?}  diff={:?}",
                 r.name, r.highest_key, r.runs, r.best_percent, r.raid_difficulty);
    }
    Ok(())
}
