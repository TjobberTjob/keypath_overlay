//! Probe several common EU realms to locate a character by name —
//! lets us run diagnostics without the user having to dig out the
//! realm slug. Args: name [region]. Defaults: name=tjaladin region=eu.

use std::env;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

const REALMS: &[&str] = &[
    // Top high-pop + common EN/DE realms
    "twisting-nether", "draenor", "kazzak", "tarren-mill", "ravencrest",
    "silvermoon", "argent-dawn", "stormrage", "outland", "sylvanas",
    "ragnaros", "blackrock", "ysondre", "hyjal", "antonidas",
    "khaz-modan", "thrall", "azjol-nerub", "frostmane", "burning-legion",
    "burning-blade", "dethecus", "wrathbringer", "dalaran", "mazrigos",
    "kor-gall", "khadgar", "magtheridon", "doomhammer", "gordunni",
    "soulflayer", "emerald-dream", "bronzebeard", "earthen-ring",
    "shadowsong", "moonglade", "scarshield-legion", "blackmoore",
    "lightnings-blade", "stormscale", "twilights-hammer", "die-aldor",
    "blackhand",
    // Expanded: more EU realms the first pass missed
    "aegwynn", "aggramar", "alakir", "arathor", "auchindoun",
    "azshara", "azuregos", "balnazzar", "blackscar", "bloodhoof",
    "bloodscalp", "boulderfist", "chamber-of-aspects", "chogall",
    "crushridge", "daggerspine", "darksorrow", "darkspear", "deathwing",
    "defias-brotherhood", "dentarg", "destromath", "drakthul",
    "dragonblight", "dunemaul", "elune", "eonar", "eredar", "exodar",
    "frostwhisper", "genjuros", "grim-batol", "hakkar", "jaedenar",
    "karazhan", "kazak", "kelthuzad", "kiljaeden", "kilrogg", "laughing-skull",
    "lightbringer", "lordaeron", "madmortem", "malfurion", "malorne",
    "malygos", "mannoroth", "medivh", "mograine", "nagrand", "nazjatar",
    "nemesis", "neptulon", "nerzhul", "nethersturm", "nordrassil",
    "norgannon", "onyxia", "outland", "perenolde", "pozzo-delleternita",
    "proudmoore", "quelthalas", "rajaxx", "rashgarroth", "rexxar",
    "sanguino", "sargeras", "saurfang", "sen-jin", "senjin",
    "shattrath", "silvermoon", "skullcrusher", "spinebreaker",
    "steamwheedle-cartel", "sunstrider", "suramar", "svenbo",
    "taerar", "talnivarr", "terenas", "terrordar", "the-maelstrom",
    "the-sha-tar", "the-venture-co", "theradras", "tichondrius",
    "turalyon", "twilights-hammer", "uldaman", "ulduar",
    "undermine", "vashj", "vekn'ilash", "wildhammer", "wrathbringer",
    "xavius", "zenedar", "zuluhed",
];

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    let name = args.get(1).cloned().unwrap_or_else(|| "nekrovios".into());
    let region = args.get(2).cloned().unwrap_or_else(|| "eu".into());

    let cid = env::var("WCL_ID").map_err(|_| anyhow!("WCL_ID not set"))?;
    let cs  = env::var("WCL_SECRET").map_err(|_| anyhow!("WCL_SECRET not set"))?;
    let client = rquest::Client::builder()
        .impersonate(rquest::Impersonate::Chrome131)
        .redirect(rquest::redirect::Policy::limited(5))
        .build()?;
    let tr: Value = client.post("https://www.warcraftlogs.com/oauth/token")
        .basic_auth(&cid, Some(&cs))
        .form(&[("grant_type", "client_credentials")])
        .send().await?.json().await?;
    let token = tr["access_token"].as_str().unwrap().to_string();

    println!("Searching {} realms for {name}...", REALMS.len());
    for realm in REALMS {
        let q = r#"
          query ($name: String!, $server: String!, $region: String!) {
            characterData {
              character(name: $name, serverSlug: $server, serverRegion: $region) {
                id name server { name slug }
              }
            }
          }
        "#;
        let body = json!({
            "query": q,
            "variables": { "name": name, "server": realm, "region": region.to_uppercase() },
        });
        let resp: Value = client.post("https://www.warcraftlogs.com/api/v2/client")
            .bearer_auth(&token).json(&body).send().await?.json().await?;
        if let Some(c) = resp.pointer("/data/characterData/character") {
            if c.is_object() {
                println!("FOUND: {} on {} (id={})",
                    c["name"], c["server"]["slug"],
                    c["id"]);
            }
        }
    }
    Ok(())
}
