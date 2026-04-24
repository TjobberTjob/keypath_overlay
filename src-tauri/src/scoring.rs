//! Colour bands, weighted parse score, class/armor metadata, and the
//! dungeon-abbreviation table. Pure functions — no I/O, no Tauri — so the
//! frontend can shadow these in TS if it needs to render offline, but the
//! canonical values live here.

use std::collections::{HashMap, HashSet};

use once_cell::sync::Lazy;

// --- Palette -----------------------------------------------------------------
// Quality-tier colours matching WoW's item-colour convention. Kept as string
// hex so they drop straight into CSS / JSON events without conversion.

pub const PAL_GREY: &str = "#9E9E9E";
pub const PAL_WHITE: &str = "#FFFFFF";
pub const PAL_GREEN: &str = "#1EFF00";
pub const PAL_BLUE: &str = "#40C4FF";
pub const PAL_PURPLE: &str = "#A335EE";
pub const PAL_ORANGE: &str = "#FF8000";
pub const PAL_GOLD: &str = "#FFD100";
pub const PAL_MUTED: &str = "#888888";

// --- Parse % -----------------------------------------------------------------

const PCT_BANDS: &[(i32, &str)] = &[
    (25, PAL_GREY),
    (50, PAL_GREEN),
    (75, PAL_BLUE),
    (90, PAL_PURPLE),
    (100, PAL_ORANGE),
];

pub fn color_for_pct(pct: Option<i32>) -> &'static str {
    let Some(p) = pct else { return PAL_MUTED };
    for (threshold, color) in PCT_BANDS {
        if p <= *threshold {
            return color;
        }
    }
    PAL_ORANGE
}

// --- Key level (monochromatic white -> red) ---------------------------------

fn key_color_from_diff(diff: i32) -> &'static str {
    if diff >= 0 {
        return "#FFFFFF";
    }
    match diff {
        -1 => "#F2C8C8",
        -2 => "#E69090",
        -3 => "#D85858",
        -4 => "#B02828",
        _  => "#7A1212",
    }
}

/// White at/above target, fading through pink to deep red below. `target=None`
/// uses +13 as an implicit reference so absolute bands still gradient.
pub fn color_for_key(level: Option<i32>, target: Option<i32>) -> &'static str {
    let Some(lv) = level else { return PAL_MUTED };
    let tgt = target.unwrap_or(13);
    key_color_from_diff(lv - tgt)
}

// --- M+ score ----------------------------------------------------------------

const SCORE_BANDS: &[(i32, &str)] = &[
    (500, PAL_GREY),
    (1500, PAL_GREEN),
    (2500, PAL_BLUE),
    (3200, PAL_PURPLE),
];

pub fn color_for_score(score: Option<i32>) -> &'static str {
    let Some(s) = score else { return PAL_MUTED };
    for (t, c) in SCORE_BANDS {
        if s <= *t {
            return c;
        }
    }
    PAL_ORANGE
}

// --- Item level --------------------------------------------------------------

const ILVL_BANDS: &[(i32, &str)] = &[
    (620, PAL_GREY),
    (640, PAL_GREEN),
    (655, PAL_BLUE),
    (670, PAL_PURPLE),
];

pub fn color_for_ilvl(ilvl: Option<i32>) -> &'static str {
    let Some(lv) = ilvl else { return PAL_MUTED };
    for (t, c) in ILVL_BANDS {
        if lv <= *t {
            return c;
        }
    }
    PAL_ORANGE
}

// --- Weighted parse score ---------------------------------------------------
// Exponential per-level decay + coverage floor. A single 100% parse on one
// dungeon reads as ~17 instead of an inflated 100. See the Python version
// for the historical rationale.

fn level_factor(diff: i32) -> f64 {
    if diff >= 0 {
        return 1.0;
    }
    // 0.5 ^ |diff|
    0.5_f64.powi(-diff)
}

/// Minimum divisor floor. Players with fewer public parses get proportionally
/// less credit — `sum / max(n_parses, PARSE_MIN_COVERAGE)`.
pub const PARSE_MIN_COVERAGE: usize = 6;

#[derive(Debug, Clone, Copy)]
pub struct RowScore {
    pub pct: Option<i32>,
    pub highest_key: Option<i32>,
}

pub fn parse_weighted_score(rows: &[RowScore], target: Option<i32>) -> f64 {
    if rows.is_empty() {
        return 0.0;
    }
    let tgt = target.unwrap_or(10);
    let mut acc = 0.0_f64;
    let mut n = 0usize;
    for r in rows {
        let (Some(p), Some(k)) = (r.pct, r.highest_key) else { continue };
        acc += (p as f64) * level_factor(k - tgt);
        n += 1;
    }
    if n == 0 {
        return 0.0;
    }
    acc / (n.max(PARSE_MIN_COVERAGE) as f64)
}

// --- Dungeon abbreviations --------------------------------------------------

pub const BATCH_DUNGEONS: &[&str] = &["MC", "POS", "SEAT", "WS", "NPX", "AA", "MT", "SR"];

static DUNGEON_ABBR: Lazy<HashMap<&'static str, &'static str>> = Lazy::new(|| {
    HashMap::from([
        ("Algeth'ar Academy", "AA"),
        ("Magisters' Terrace", "MT"),
        ("Maisara Caverns", "MC"),
        ("Nexus-Point Xenas", "NPX"),
        ("Pit of Saron", "POS"),
        ("Seat of the Triumvirate", "SEAT"),
        ("Skyreach", "SR"),
        ("Windrunner Spire", "WS"),
    ])
});

pub fn abbr(name: &str) -> String {
    if let Some(a) = DUNGEON_ABBR.get(name) {
        return (*a).to_string();
    }
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() <= 1 {
        return name.chars().take(4).collect::<String>().to_uppercase();
    }
    words
        .iter()
        .filter_map(|w| w.chars().next())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

// --- Class / role metadata --------------------------------------------------

pub static CLASS_COLOR: Lazy<HashMap<&'static str, &'static str>> = Lazy::new(|| {
    HashMap::from([
        ("DEATHKNIGHT", "#C41E3A"),
        ("DEMONHUNTER", "#A330C9"),
        ("DRUID",       "#FF7C0A"),
        ("EVOKER",      "#33937F"),
        ("HUNTER",      "#AAD372"),
        ("MAGE",        "#3FC7EB"),
        ("MONK",        "#00FF98"),
        ("PALADIN",     "#F48CBA"),
        ("PRIEST",      "#FFFFFF"),
        ("ROGUE",       "#FFF468"),
        ("SHAMAN",      "#0070DD"),
        ("WARLOCK",     "#8788EE"),
        ("WARRIOR",     "#C69B6D"),
    ])
});

// Utility providers — bloodlust/heroism/time warp/fury of the aspects/primal
// rage and combat resurrection.
pub static BLOODLUST_CLASSES: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    HashSet::from(["SHAMAN", "MAGE", "EVOKER", "HUNTER"])
});
pub static BATTLERES_CLASSES: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    HashSet::from(["DRUID", "DEATHKNIGHT", "WARLOCK"])
});

pub const ARMOR_TYPES: &[&str] = &["cloth", "leather", "mail", "plate"];

pub static ARMOR_BY_CLASS: Lazy<HashMap<&'static str, &'static str>> = Lazy::new(|| {
    HashMap::from([
        ("MAGE", "cloth"), ("PRIEST", "cloth"), ("WARLOCK", "cloth"),
        ("DEMONHUNTER", "leather"), ("DRUID", "leather"),
        ("MONK", "leather"), ("ROGUE", "leather"),
        ("HUNTER", "mail"), ("SHAMAN", "mail"), ("EVOKER", "mail"),
        ("DEATHKNIGHT", "plate"), ("PALADIN", "plate"), ("WARRIOR", "plate"),
    ])
});

pub const WOW_CLASSES: &[&str] = &[
    "DEATHKNIGHT", "DEMONHUNTER", "DRUID", "EVOKER", "HUNTER", "MAGE",
    "MONK", "PALADIN", "PRIEST", "ROGUE", "SHAMAN", "WARLOCK", "WARRIOR",
];

pub static CLASS_DISPLAY_NAME: Lazy<HashMap<&'static str, &'static str>> = Lazy::new(|| {
    HashMap::from([
        ("DEATHKNIGHT", "Death Knight"), ("DEMONHUNTER", "Demon Hunter"),
        ("DRUID",       "Druid"),        ("EVOKER",      "Evoker"),
        ("HUNTER",      "Hunter"),       ("MAGE",        "Mage"),
        ("MONK",        "Monk"),         ("PALADIN",     "Paladin"),
        ("PRIEST",      "Priest"),       ("ROGUE",       "Rogue"),
        ("SHAMAN",      "Shaman"),       ("WARLOCK",     "Warlock"),
        ("WARRIOR",     "Warrior"),
    ])
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_ramp_matches_python() {
        // Reference values produced by the Python color_for_key at target=13.
        assert_eq!(color_for_key(Some(15), Some(13)), "#FFFFFF");
        assert_eq!(color_for_key(Some(13), Some(13)), "#FFFFFF");
        assert_eq!(color_for_key(Some(12), Some(13)), "#F2C8C8");
        assert_eq!(color_for_key(Some(11), Some(13)), "#E69090");
        assert_eq!(color_for_key(Some(10), Some(13)), "#D85858");
        assert_eq!(color_for_key(Some(9),  Some(13)), "#B02828");
        assert_eq!(color_for_key(Some(3),  Some(13)), "#7A1212");
    }

    #[test]
    fn weighted_score_matches_python() {
        // Values cross-checked against the Python parse_weighted_score at tgt=13.
        let one_at_target = [RowScore { pct: Some(100), highest_key: Some(13) }];
        let val = parse_weighted_score(&one_at_target, Some(13));
        assert!((val - 100.0 / 6.0).abs() < 1e-9);

        let three_at_target = vec![
            RowScore { pct: Some(100), highest_key: Some(13) }; 3
        ];
        let val = parse_weighted_score(&three_at_target, Some(13));
        assert!((val - 50.0).abs() < 1e-9);

        let eight_at_target = vec![
            RowScore { pct: Some(75), highest_key: Some(13) }; 8
        ];
        let val = parse_weighted_score(&eight_at_target, Some(13));
        assert!((val - 75.0).abs() < 1e-9);

        let eight_3below = vec![
            RowScore { pct: Some(100), highest_key: Some(10) }; 8
        ];
        let val = parse_weighted_score(&eight_3below, Some(13));
        // 100 * 0.125 * 8 / 8 = 12.5
        assert!((val - 12.5).abs() < 1e-9);
    }

    #[test]
    fn abbr_uses_known_table_then_falls_back() {
        assert_eq!(abbr("Pit of Saron"), "POS");
        assert_eq!(abbr("Seat of the Triumvirate"), "SEAT");
        assert_eq!(abbr("Skyreach"), "SR");
        // Unknown single-word dungeon → first 4 chars upper.
        assert_eq!(abbr("Moonglow"), "MOON");
        // Unknown multi-word → initials.
        assert_eq!(abbr("Hidden Brand New Dungeon"), "HBND");
    }
}
