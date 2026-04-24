//! Hit the raid rankings-zone XHR the same way the browser does. Give
//! us the actual HTML that the scraper needs to parse.

use std::env;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let char_id = args.get(1).cloned().unwrap_or_else(|| "74496461".to_string());

    let client = rquest::Client::builder()
        .impersonate(rquest::Impersonate::Chrome131)
        .redirect(rquest::redirect::Policy::limited(5))
        .cookie_store(true)
        .build()?;

    // 1. Prime session + extract signature + csrf. No ?partition=N: let
    //    WCL serve whatever the current default is, then read
    //    `defaultPartition[46]` straight out of the page JS.
    let page_url = format!("https://www.warcraftlogs.com/character/id/{char_id}?zone=46");
    let html = client.get(&page_url).send().await?.text().await?;
    let sig = regex::Regex::new(r#"signature=['"]?\s*\+\s*['"]([a-f0-9]{40,})"#)?
        .captures_iter(&html)
        .last()
        .unwrap()[1].to_string();
    let csrf = regex::Regex::new(r#"<meta\s+name=['"]csrf-token['"]\s+content=['"]([^'"]+)"#)?
        .captures(&html).unwrap()[1].to_string();
    // defaultmetric for zone 46
    let metric_re = regex::Regex::new(r#"id=['"]zone-46['"][^>]*defaultmetric=['"]([^'"]+)"#)?;
    let metric = metric_re.captures(&html).map(|c| c[1].to_string())
        .unwrap_or_else(|| "hps".into());
    let partition = regex::Regex::new(r"defaultPartition\[46\]\s*=\s*(-?\d+)")?
        .captures(&html)
        .and_then(|c| c[1].parse::<i32>().ok())
        .unwrap_or(1);
    println!("metric={metric} defaultPartition[46]={partition}");

    // 2. Call the rankings-zone XHR for raid. Segments:
    //    charId/metric/raidType=3/zone=46/boss=0/diff=5000/size=5000/partition/spec=Any/compare=rankings/bybracket=0/private=0
    let xhr = format!(
        "https://www.warcraftlogs.com/character/rankings-zone/\
         {char_id}/{metric}/3/46/0/5000/5000/{partition}/Any/rankings/0/0\
         ?dpstype=rdps&class=Any&signature={sig}"
    );
    println!("POST {xhr}");
    let resp = client.post(&xhr)
        .form(&[("_token", csrf.as_str())])
        .header("Referer", &page_url)
        .header("X-Requested-With", "XMLHttpRequest")
        .header("Origin", "https://www.warcraftlogs.com")
        .header("Accept", "text/html, */*; q=0.01")
        .send().await?;
    println!("status: {}", resp.status());
    let body = resp.text().await?;
    std::fs::write("C:/Users/tobiasgr/Desktop/wcl_hover/rs/_raid_xhr.html", &body)?;
    println!("saved _raid_xhr.html, {} bytes", body.len());
    Ok(())
}
