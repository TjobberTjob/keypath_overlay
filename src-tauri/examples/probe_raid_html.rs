//! Fetch the raid character page with varying partition and difficulty
//! query params so we can see which combination actually returns data.

use std::env;
use anyhow::Result;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    // Default: the character ID the user provided.
    let char_id = args.get(1).cloned().unwrap_or_else(|| "74496461".into());

    let client = rquest::Client::builder()
        .impersonate(rquest::Impersonate::Chrome131)
        .redirect(rquest::redirect::Policy::limited(5))
        .build()?;

    // Try a matrix: no query / zone=46 / zone=46&partition=1 /
    // zone=46&partition=1&difficulty=5.
    let urls = [
        format!("https://www.warcraftlogs.com/character/id/{char_id}"),
        format!("https://www.warcraftlogs.com/character/id/{char_id}?zone=46"),
        format!("https://www.warcraftlogs.com/character/id/{char_id}?partition=1"),
        format!("https://www.warcraftlogs.com/character/id/{char_id}?zone=46&partition=1"),
        format!("https://www.warcraftlogs.com/character/id/{char_id}?zone=46&partition=1&difficulty=5"),
    ];

    for (i, url) in urls.iter().enumerate() {
        let resp = client.get(url)
            .header("Accept", "text/html")
            .send().await?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        // Extract quick signals.
        let has_perf = body.contains("best-perf-avg");
        let has_kills = body.contains("Kills Logged");
        let has_mythic = body.contains("Mythic");
        let redirect = body.find("charactername").is_some();
        println!(
            "#{i} {status}  len={}  has_perf={has_perf}  has_kills={has_kills}  has_mythic={has_mythic}",
            body.len()
        );
        let fname = format!(
            "C:/Users/tobiasgr/Desktop/wcl_hover/rs/_raid_html_{i}.html"
        );
        std::fs::write(&fname, &body)?;
        let _ = redirect;
    }
    Ok(())
}
