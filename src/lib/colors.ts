// TS mirror of src-tauri/src/scoring.rs. Kept in lockstep so the UI can
// colour cells without round-tripping through Rust. Update both when bands
// change (WoW season resets).

export const PAL = {
  grey:   "#9E9E9E",
  white:  "#FFFFFF",
  green:  "#1EFF00",
  blue:   "#40C4FF",
  purple: "#A335EE",
  orange: "#FF8000",
  gold:   "#FFD100",
  muted:  "#888888",
} as const;

const PCT_BANDS: [number, string][] = [
  [25, PAL.grey],
  [50, PAL.green],
  [75, PAL.blue],
  [90, PAL.purple],
  [100, PAL.orange],
];

export function colorForPct(pct: number | null | undefined): string {
  if (pct == null) return PAL.muted;
  for (const [t, c] of PCT_BANDS) if (pct <= t) return c;
  return PAL.orange;
}

// Monochromatic white → red ramp anchored at the listing's target key.
const KEY_REL_RAMP: Record<number, string> = {
  0:  "#FFFFFF",
  [-1]: "#F2C8C8",
  [-2]: "#E69090",
  [-3]: "#D85858",
  [-4]: "#B02828",
};
const KEY_REL_DEEP = "#7A1212";

export function colorForKey(
  level: number | null | undefined,
  target: number | null | undefined,
): string {
  if (level == null) return PAL.muted;
  const tgt = target ?? 13;
  const diff = level - tgt;
  if (diff >= 0) return KEY_REL_RAMP[0];
  return KEY_REL_RAMP[diff] ?? KEY_REL_DEEP;
}

const SCORE_BANDS: [number, string][] = [
  [500,  PAL.grey],
  [1500, PAL.green],
  [2500, PAL.blue],
  [3200, PAL.purple],
];
export function colorForScore(score: number | null | undefined): string {
  if (score == null) return PAL.muted;
  for (const [t, c] of SCORE_BANDS) if (score <= t) return c;
  return PAL.orange;
}

const ILVL_BANDS: [number, string][] = [
  [620, PAL.grey],
  [640, PAL.green],
  [655, PAL.blue],
  [670, PAL.purple],
];
export function colorForIlvl(ilvl: number | null | undefined): string {
  if (ilvl == null) return PAL.muted;
  for (const [t, c] of ILVL_BANDS) if (ilvl <= t) return c;
  return PAL.orange;
}

export const PARSE_MIN_COVERAGE = 6;

function levelFactor(diff: number): number {
  if (diff >= 0) return 1.0;
  return 0.5 ** -diff;
}

export function parseWeightedScore(
  rows: { pct: number | null; highest_key: number | null }[],
  target: number | null,
): number {
  if (rows.length === 0) return 0;
  const tgt = target ?? 10;
  let acc = 0, n = 0;
  for (const r of rows) {
    if (r.pct == null || r.highest_key == null) continue;
    acc += r.pct * levelFactor(r.highest_key - tgt);
    n += 1;
  }
  if (n === 0) return 0;
  return acc / Math.max(n, PARSE_MIN_COVERAGE);
}

// Raid-difficulty multiplier: a 90% Mythic parse counts more than a
// 90% Heroic, which counts more than a 90% Normal. Same shape as the
// M+ key-level decay but discrete (raid difficulty has 4 fixed tiers,
// not a continuous +N scale).
const RAID_DIFFICULTY_WEIGHT: Record<string, number> = {
  M: 1.0,
  H: 0.66,
  N: 0.33,
  L: 0.0,
};

/**
 * Raid-mode counterpart to `parseWeightedScore`. Sums per-boss
 * `pct × difficulty_weight`, divided by max(killed_bosses, MIN_COVERAGE)
 * so a single 100% LFR parse can't read as a 100 score. Coverage floor
 * is the same 6 used for M+, since M+ has 8 dungeons / Midnight has 9
 * bosses — close enough that the same constant gives comparable scaling.
 */
export function parseRaidWeightedScore(
  rows: { pct: number | null; raid_difficulty: string | null }[],
): number {
  if (rows.length === 0) return 0;
  let acc = 0, n = 0;
  for (const r of rows) {
    if (r.pct == null || !r.raid_difficulty) continue;
    const w = RAID_DIFFICULTY_WEIGHT[r.raid_difficulty] ?? 0;
    acc += r.pct * w;
    n += 1;
  }
  if (n === 0) return 0;
  return acc / Math.max(n, PARSE_MIN_COVERAGE);
}

// Dungeon-name → abbreviation; mirrors the Python/Rust table.
const DUNGEON_ABBR: Record<string, string> = {
  "Algeth'ar Academy": "AA",
  "Magisters' Terrace": "MT",
  "Maisara Caverns": "MC",
  "Nexus-Point Xenas": "NPX",
  "Pit of Saron": "POS",
  "Seat of the Triumvirate": "SEAT",
  "Skyreach": "SR",
  "Windrunner Spire": "WS",
};

export function abbr(name: string): string {
  if (DUNGEON_ABBR[name]) return DUNGEON_ABBR[name];
  const words = name.split(/[\s-]+/).filter(Boolean);
  if (words.length <= 1) return name.slice(0, 4).toUpperCase();
  return words.map(w => w[0]).join("").toUpperCase();
}
