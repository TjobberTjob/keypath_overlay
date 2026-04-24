//! Call the existing scraper pipeline for a character and dump the
//! parsed DungeonRow list. Lets us see whether what the scraper reads
//! off the HTML matches the user's screenshot — independent of the API.

use std::env;
use anyhow::Result;

use wcl_checker_lib::wcl;
use wcl_checker_lib::wcl::ParseMode;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    let region = args.get(1).cloned().unwrap_or_else(|| "eu".into());
    let realm  = args.get(2).cloned().unwrap_or_else(|| "twisting-nether".into());
    let name   = args.get(3).cloned().unwrap_or_else(|| "tàrzán".into());
    let mode_s = args.get(4).cloned().unwrap_or_else(|| "mplus".into());
    let mode = if mode_s == "raid" { ParseMode::Raid } else { ParseMode::Mplus };

    let client = wcl::build_client()?;
    let data = wcl::fetch_parses(
        &client, &region, &realm, &name, wcl::DEFAULT_ZONE, mode, None,
    ).await?;

    println!("scraped {} rows for {}-{}", data.rows.len(), data.name, data.realm);
    println!("page_url: {}", data.page_url);
    println!("mplus_score: {:?}, total_runs: {:?}", data.mplus_score, data.total_runs);
    for r in &data.rows {
        println!(
            "  {:28}  highestKey={:?}  runs={:?}  best%={:?}  boss%={:?}",
            r.name, r.highest_key, r.runs, r.best_percent, r.boss_percent,
        );
    }
    if let Some(raid) = &data.raid {
        println!("raid: {:?}", raid);
    }
    Ok(())
}
