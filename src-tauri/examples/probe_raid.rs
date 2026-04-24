//! Probe WCL's raid-parse page to figure out the HTML structure we
//! need to scrape. Takes one positional arg: the character ID printed
//! by fetch_smoke (dig `characterID` out of the page HTML if needed).

use std::env;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let char_id = args.get(1).cloned().unwrap_or_else(|| "74496461".to_string());
    let url = format!("https://www.warcraftlogs.com/character/id/{char_id}?partition=1");
    println!("GET {url}");
    let client = rquest::Client::builder()
        .impersonate(rquest::Impersonate::Chrome131)
        .redirect(rquest::redirect::Policy::limited(5))
        .cookie_store(true)
        .build()?;
    let resp = client.get(&url).send().await?;
    println!("status: {}", resp.status());
    let html = resp.text().await?;
    println!("bytes: {}", html.len());
    // Save to disk for inspection.
    std::fs::write("C:/Users/tobiasgr/Desktop/wcl_hover/rs/_raid.html", &html)?;
    println!("saved to _raid.html");
    // Peek at a few interesting lines.
    for (i, line) in html.lines().enumerate() {
        let lo = line.to_lowercase();
        if (lo.contains("zone-boss")
            || lo.contains("bosses")
            || lo.contains("partition")
            || lo.contains("defaultmetric")
            || lo.contains("var zoneid")
            || lo.contains("var zonename")
            || lo.contains("current_zone")
            || lo.contains("difficulty"))
            && line.len() < 400
        {
            println!("{i:4}: {}", line.trim());
        }
    }
    Ok(())
}
