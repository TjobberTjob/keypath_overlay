// Mirrors the Rust `wcl::ParseData` / `config::Settings` Serde shapes so the
// Tauri IPC boundary stays typed. If Rust drifts, update here in the same PR.

export interface DungeonRow {
  name: string;
  highest_key: number | null;
  runs: number | null;
  best_percent: number | null;
  best_key: number | null;
  boss_percent: number | null;
  /** "M" / "H" / "N" / "L" — set on raid rows so each cell can show the
   *  difficulty the boss was killed in. Null on M+ rows. */
  raid_difficulty: string | null;
}

export interface RaidSummary {
  difficulty: string | null;          // "Mythic" | "Heroic" | "Normal" | "LFR"
  best_perf_avg: number | null;       // 0-100
  median_perf_avg: number | null;
  kills_logged: number | null;
}

export interface ParseData {
  name: string;
  realm: string;
  region: string;
  metric: string;
  mplus_score: string | null;
  total_runs: string | null;
  rows: DungeonRow[];
  page_url: string;
  raid: RaidSummary | null;
  /** "api" = GraphQL client, "scraper" = HTML fallback. */
  source: "api" | "scraper";
}

export interface RosterEntry {
  region: string;
  name: string;
  realm: string;
  class: string | null;
  applicant_id: string | null;
  game_score: number | null;
  role: "TANK" | "HEALER" | "DAMAGER" | null;
  ilvl: number | null;
  state: "loading" | "ok" | "error";
  data: ParseData | null;
  err: string | null;
}

export type AnchorCorner = "TL" | "TR" | "BL" | "BR";
export type Mode = "clipboard" | "qr";
export type RosterOrder = "rating" | "parse";
export type LayoutMode = "wide" | "compact";
export const ARMOR_TYPES = ["cloth", "leather", "mail", "plate"] as const;
export type ArmorType = typeof ARMOR_TYPES[number];

export interface Settings {
  anchor?: AnchorCorner;
  anchor_pos?: [number, number];
  geometry?: string;
  mode?: Mode;
  qr_poll_seconds?: number;
  roster_order?: RosterOrder;
  target_key?: number;
  filter_bloodlust?: boolean;
  filter_battleres?: boolean;
  armor_filter?: ArmorType[];
  class_filter?: string[];
  layout_mode?: LayoutMode;
  /** Applicant rows shown before the roster becomes scrollable. */
  scroll_rows?: number;
  parse_source?: "mplus" | "raid";
  wcl_client_id?: string;
  wcl_client_secret?: string;
  /** User's own role in the LFG group; pre-fills one slot in the
   *  title-bar composition strip. */
  my_role?: "TANK" | "HEALER" | "DAMAGER";
}

export const BATCH_DUNGEONS = [
  "MC", "POS", "SEAT", "WS", "NPX", "AA", "MT", "SR",
] as const;

/**
 * Boss roster for the current Midnight raid tier (zone 46), matching
 * WCL's encounter order. Used as the fallback raid header before any
 * applicant data lands — without this the raid columns render empty
 * until someone with logs joins. Update when WCL publishes a new raid
 * (same maintenance burden as BATCH_DUNGEONS).
 */
export const BATCH_RAID_BOSSES = [
  "Imperator Averzian",
  "Vorasius",
  "Fallen-King Salhadaar",
  "Vaelgor & Ezzorak",
  "Lightblinded Vanguard",
  "Crown of the Cosmos",
  "Chimaerus, the Undreamt God",
  "Belo'ren, Child of Al'ar",
  "Midnight Falls",
] as const;

export const WOW_CLASSES = [
  "DEATHKNIGHT", "DEMONHUNTER", "DRUID", "EVOKER", "HUNTER", "MAGE",
  "MONK", "PALADIN", "PRIEST", "ROGUE", "SHAMAN", "WARLOCK", "WARRIOR",
] as const;

export const CLASS_DISPLAY_NAME: Record<string, string> = {
  DEATHKNIGHT: "Death Knight", DEMONHUNTER: "Demon Hunter",
  DRUID: "Druid", EVOKER: "Evoker", HUNTER: "Hunter", MAGE: "Mage",
  MONK: "Monk", PALADIN: "Paladin", PRIEST: "Priest", ROGUE: "Rogue",
  SHAMAN: "Shaman", WARLOCK: "Warlock", WARRIOR: "Warrior",
};

export const CLASS_COLOR: Record<string, string> = {
  DEATHKNIGHT: "#C41E3A", DEMONHUNTER: "#A330C9",
  DRUID:       "#FF7C0A", EVOKER:      "#33937F",
  HUNTER:      "#AAD372", MAGE:        "#3FC7EB",
  MONK:        "#00FF98", PALADIN:     "#F48CBA",
  PRIEST:      "#FFFFFF", ROGUE:       "#FFF468",
  SHAMAN:      "#0070DD", WARLOCK:     "#8788EE",
  WARRIOR:     "#C69B6D",
};

export const BLOODLUST_CLASSES = new Set([
  "SHAMAN", "MAGE", "EVOKER", "HUNTER",
]);
export const BATTLERES_CLASSES = new Set([
  "DRUID", "DEATHKNIGHT", "WARLOCK",
]);
export const ARMOR_BY_CLASS: Record<string, ArmorType> = {
  MAGE: "cloth", PRIEST: "cloth", WARLOCK: "cloth",
  DEMONHUNTER: "leather", DRUID: "leather",
  MONK: "leather", ROGUE: "leather",
  HUNTER: "mail", SHAMAN: "mail", EVOKER: "mail",
  DEATHKNIGHT: "plate", PALADIN: "plate", WARRIOR: "plate",
};
