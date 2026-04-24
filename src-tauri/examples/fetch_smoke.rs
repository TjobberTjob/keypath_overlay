//! Phase-1 smoke test. Use:
//!   cargo run --example fetch_smoke -- eu twisting_nether tjruid
//! to exercise the WCL scraper end-to-end without spinning up Tauri.

use std::env;
use wcl_checker_lib::{scoring, wcl};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 4 {
        eprintln!(
            "usage: {} <region> <realm> <name>\n\
             example: {} eu twisting_nether tjruid",
            args[0], args[0]
        );
        std::process::exit(2);
    }
    let region = &args[1];
    let realm = &args[2];
    let name = &args[3];

    println!("fetching {region} / {realm} / {name} …");
    let client = wcl::build_client()?;
    let data = wcl::fetch_parses(
        &client, region, realm, name, wcl::DEFAULT_ZONE, wcl::ParseMode::Mplus,
        None,
    ).await?;

    println!("page: {}", data.page_url);
    println!(
        "M+ score: {:?}   total runs: {:?}",
        data.mplus_score, data.total_runs,
    );
    for r in &data.rows {
        println!(
            "  {:30}  +{:<3}  {:>3}%   boss {:>3}%",
            r.name,
            r.highest_key.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            r.best_percent.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            r.boss_percent.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
        );
    }

    let tgt = 13;
    let rows: Vec<_> = data.rows.iter().map(|r| scoring::RowScore {
        pct: r.best_percent,
        highest_key: r.highest_key,
    }).collect();
    let score = scoring::parse_weighted_score(&rows, Some(tgt));
    println!("weighted score (tgt={tgt}): {score:.2}");
    Ok(())
}
