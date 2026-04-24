import { openUrl } from "@tauri-apps/plugin-opener";

import type { RosterEntry, Settings } from "../lib/types";
import {
  BATCH_DUNGEONS, BATCH_RAID_BOSSES, CLASS_COLOR,
} from "../lib/types";
import {
  abbr, colorForIlvl, colorForKey, colorForPct, colorForScore,
  parseRaidWeightedScore, parseWeightedScore,
} from "../lib/colors";
import { applicantPassesFilters, overlayStore } from "../lib/store";

// Route accept/decline through the store so it can track which roles
// the user has filled in their party (drives the title-bar slot
// indicators). The store delegates to the IPC layer underneath.
const inviteApplicant = (id: string) => overlayStore.inviteApplicant(id);
const declineApplicant = (id: string) => overlayStore.declineApplicant(id);
const declineAll = (ids: string[]) => overlayStore.declineAll(ids);

// Shared classes that pin the table header to the top of the scroll
// container and make sure the opaque navy bg covers rows scrolling past.
const STICKY = "sticky top-0 z-10 bg-wcl-bg";

// PNGs live in rs/public/ and ship with the Vite bundle so the webview
// can load them via normal relative URLs — no custom asset protocol
// plumbing needed.
const WCL_ICON = "wcl_icon.png";
const ROLE_ICONS: Record<string, string> = {
  TANK:    "role_tank.png",
  HEALER:  "role_healer.png",
  DAMAGER: "role_damager.png",
};

const DIFF_FULL: Record<string, string> = {
  M: "Mythic", H: "Heroic", N: "Normal", L: "LFR",
};

interface Props {
  roster: Map<string, RosterEntry>;
  targetKey: number | null;
  settings: Settings;
  /** Roles already filled by the user + accepted applicants. Drives
   *  the deprioritise-and-grey behaviour for now-redundant rows. */
  acceptedRoles?: ("TANK" | "HEALER" | "DAMAGER")[];
  /** Applicant IDs we've already invited — swaps ✓/✕ for a green
   *  "Invited" badge on that row. */
  invitedIds?: Set<string>;
}

// M+ party caps. Anything beyond these and the slot strip can't show
// it, so the matching role is treated as "filled".
const ROLE_CAPS: Record<"TANK" | "HEALER" | "DAMAGER", number> = {
  TANK: 1, HEALER: 1, DAMAGER: 3,
};

export function RosterTable({
  roster, targetKey, settings, acceptedRoles, invitedIds,
}: Props) {
  const visible = Array.from(roster.values())
    .filter((e) => applicantPassesFilters(e.class, settings));
  const order = settings.roster_order ?? "rating";
  const layout: "wide" | "compact" = settings.layout_mode ?? "wide";
  const parseSource = settings.parse_source ?? "mplus";

  // Compute which roles are already saturated. The user's own role
  // counts as one filled slot, plus any accepted applicants.
  const roleCounts = { TANK: 0, HEALER: 0, DAMAGER: 0 };
  if (settings.my_role) roleCounts[settings.my_role] += 1;
  for (const r of acceptedRoles ?? []) roleCounts[r] += 1;
  const filledRoles = new Set<"TANK" | "HEALER" | "DAMAGER">();
  for (const r of ["TANK", "HEALER", "DAMAGER"] as const) {
    if (roleCounts[r] >= ROLE_CAPS[r]) filledRoles.add(r);
  }

  // An entry is deprioritised when its own role is already filled. For
  // multi-member groups, the whole group is deprioritised if ANY
  // member's role is filled — accepting a group is all-or-nothing in
  // LFG, so a single redundant member spoils the whole listing.
  const deprioritisedGroup = new Set<string>();
  for (const e of visible) {
    if (e.applicant_id && e.role && filledRoles.has(e.role)) {
      deprioritisedGroup.add(e.applicant_id);
    }
  }
  const isDeprioritised = (e: RosterEntry): boolean => {
    if (e.applicant_id) return deprioritisedGroup.has(e.applicant_id);
    return !!e.role && filledRoles.has(e.role);
  };

  const sorted = sortRoster(visible, order, targetKey, isDeprioritised, parseSource);

  // Note: when filters hide every applicant (sorted.length === 0 but the
  // raw roster is non-empty) we still render the table with its full
  // header row so the window width stays constant. Previously we swapped
  // in a narrow "Waiting…" placeholder, which caused the window to snap
  // between wide and narrow as filters flipped.
  const empty = sorted.length === 0;

  // Track group membership for the ↳ continuation + rowspan on actions.
  const groupSizes = new Map<string, number>();
  for (const e of sorted) {
    if (e.applicant_id) {
      groupSizes.set(e.applicant_id, (groupSizes.get(e.applicant_id) ?? 0) + 1);
    }
  }
  const seenGroups = new Set<string>();
  let groupCounter = 0;

  const allIds = Array.from(
    new Set(sorted.map((e) => e.applicant_id).filter((x): x is string => !!x)),
  );

  // Raid boss order: prefer the live data (so a future tier transitions
  // cleanly the moment fresh logs arrive), fall back to the static
  // BATCH_RAID_BOSSES list so the headers exist before anyone's parses
  // have come back. M+ does the same thing implicitly via BATCH_DUNGEONS;
  // raid had no static fallback before, which is why columns appeared
  // empty until the first applicant with raid data landed.
  const raidBosses: string[] = (() => {
    if (parseSource !== "raid") return [];
    const live = sorted.find((e) => e.data?.rows.length)?.data?.rows;
    if (live && live.length > 0) return live.map((r) => r.name);
    return [...BATCH_RAID_BOSSES];
  })();

  // Column widths locked in the <colgroup> below. Fixed layout makes the
  // window width deterministic — filter toggles rebuild the rows but the
  // columns never resize around shorter/longer content.
  const COL_NAME    = 170;
  const COL_ILVL    = 56;
  const COL_RATING  = 64;
  const COL_PARSE   = 56;
  const COL_DUNGEON = layout === "compact" ? 52 : 90;
  // Raid cells are always two-line (difficulty letter / parse %) so use
  // the compact width regardless of layout setting — 9 bosses won't fit
  // the wide-mode 90px each.
  const COL_BOSS    = 52;
  const COL_ACTION  = 24;
  const cols = parseSource === "raid" ? raidBosses.length : BATCH_DUNGEONS.length;
  const colWidth = parseSource === "raid" ? COL_BOSS : COL_DUNGEON;
  const tableWidth =
    COL_NAME + COL_ILVL + COL_RATING + COL_PARSE
    + colWidth * cols
    + COL_ACTION * 2;

  return (
    <table
      className="text-[13px] font-mono border-collapse"
      style={{ tableLayout: "fixed", width: tableWidth }}
    >
      <colgroup>
        <col style={{ width: COL_NAME }} />
        <col style={{ width: COL_ILVL }} />
        <col style={{ width: COL_RATING }} />
        <col style={{ width: COL_PARSE }} />
        {parseSource === "raid"
          ? raidBosses.map((b) => (
              <col key={b} style={{ width: COL_BOSS }} />
            ))
          : BATCH_DUNGEONS.map((d) => (
              <col key={d} style={{ width: COL_DUNGEON }} />
            ))}
        <col style={{ width: COL_ACTION }} />
        <col style={{ width: COL_ACTION }} />
      </colgroup>
      <thead>
        <tr className="text-q-gold font-bold">
          {/* Widths come from the <colgroup> above — table-layout: fixed
              means these th widths are ignored in favour of col widths. */}
          <th className={`${STICKY} text-left px-2 py-1`}></th>
          <th className={`${STICKY} text-center px-1 py-1`}>ilvl</th>
          <th className={`${STICKY} text-center px-1 py-1`}>M+</th>
          <th className={`${STICKY} text-center px-1 py-1`}>P</th>
          {parseSource === "raid" ? raidBosses.map((b) => (
            <th
              key={b}
              className={`${STICKY} text-center py-1 px-1`}
              title={b}
            >
              {abbr(b)}
            </th>
          )) : BATCH_DUNGEONS.map((d) => (
            <th
              key={d}
              className={`${STICKY} text-center py-1 ${
                layout === "compact" ? "px-1" : "px-2"
              }`}
            >
              {d}
            </th>
          ))}
          <th className={STICKY}></th>
          <th className={STICKY}>
            {allIds.length > 0 && (
              <button
                type="button"
                className="text-[#E04747] font-mono cursor-pointer px-1"
                title="Decline all"
                onClick={() => declineAll(allIds)}
              >
                ✕
              </button>
            )}
          </th>
        </tr>
      </thead>
      <tbody>
        {empty ? (
          <tr>
            <td
              colSpan={4 + cols + 2}
              className="text-q-muted italic px-2 py-2 text-center"
            >
              No applicants match the current filters.
            </td>
          </tr>
        ) : sorted.map((e) => {
          const isGrouped = e.applicant_id
            && (groupSizes.get(e.applicant_id) ?? 1) > 1;
          const isLeader = !e.applicant_id || !seenGroups.has(e.applicant_id);
          if (isLeader) groupCounter += 1;
          const bandBg = groupCounter % 2 === 0 ? "bg-wcl-band" : "bg-wcl-bg";
          const groupSpan = e.applicant_id
            ? (groupSizes.get(e.applicant_id) ?? 1) : 1;
          const row = (
            <RosterRow
              key={`${e.region}|${e.name}|${e.realm}`}
              entry={e}
              isContinuation={Boolean(isGrouped && !isLeader && e.applicant_id)}
              rowBg={bandBg}
              targetKey={targetKey}
              showActions={isLeader}
              rowSpan={groupSpan}
              layout={layout}
              parseSource={parseSource}
              raidBosses={raidBosses}
              deprioritised={isDeprioritised(e)}
              invited={!!e.applicant_id && !!invitedIds?.has(e.applicant_id)}
            />
          );
          if (e.applicant_id) seenGroups.add(e.applicant_id);
          return row;
        })}
      </tbody>
    </table>
  );
}

function sortRoster(
  entries: RosterEntry[],
  order: "rating" | "parse",
  targetKey: number | null,
  isDeprioritised: (e: RosterEntry) => boolean,
  parseSource: "mplus" | "raid",
): RosterEntry[] {
  const score = (e: RosterEntry): number => {
    if (order === "rating") {
      if (e.game_score != null) return e.game_score;
      if (e.data?.mplus_score) return parseInt(e.data.mplus_score, 10) || 0;
      return 0;
    }
    if (!e.data) return 0;
    return parseSource === "raid"
      ? parseRaidWeightedScore(
          e.data.rows.map((r) => ({
            pct: r.best_percent, raid_difficulty: r.raid_difficulty,
          })),
        )
      : parseWeightedScore(
          e.data.rows.map((r) => ({
            pct: r.best_percent, highest_key: r.highest_key,
          })),
          targetKey,
        );
  };
  const groupScores = new Map<string, number>();
  const groupCounts = new Map<string, number>();
  for (const e of entries) {
    if (!e.applicant_id) continue;
    groupScores.set(e.applicant_id, (groupScores.get(e.applicant_id) ?? 0) + score(e));
    groupCounts.set(e.applicant_id, (groupCounts.get(e.applicant_id) ?? 0) + 1);
  }
  return [...entries].sort((a, b) => {
    // Deprioritised entries always sink below useful ones, regardless
    // of rating/parse order. Within each tier the requested sort
    // applies as before.
    const ad = isDeprioritised(a) ? 1 : 0;
    const bd = isDeprioritised(b) ? 1 : 0;
    if (ad !== bd) return ad - bd;
    const sa = a.applicant_id
      ? (groupScores.get(a.applicant_id) ?? 0) / (groupCounts.get(a.applicant_id) ?? 1)
      : score(a);
    const sb = b.applicant_id
      ? (groupScores.get(b.applicant_id) ?? 0) / (groupCounts.get(b.applicant_id) ?? 1)
      : score(b);
    return sb - sa;
  });
}

function RosterRow({
  entry, isContinuation, rowBg, targetKey, showActions, rowSpan, layout,
  parseSource, raidBosses, deprioritised, invited,
}: {
  entry: RosterEntry;
  isContinuation: boolean;
  rowBg: string;
  targetKey: number | null;
  showActions: boolean;
  rowSpan: number;
  layout: "wide" | "compact";
  parseSource: "mplus" | "raid";
  raidBosses: string[];
  /** Role already filled by the user's party — render greyed out so
   *  it's visually obvious this applicant or group can't help. */
  deprioritised: boolean;
  /** True once the user clicked ✓ on this applicant; swaps the ✓/✕
   *  buttons for a green "Invited" badge. */
  invited: boolean;
}) {
  const nameColor = (entry.class && CLASS_COLOR[entry.class]) || "#FFFFFF";
  const roleIcon = entry.role ? ROLE_ICONS[entry.role] : null;
  const byAbbr = new Map<string, {
    highest_key: number | null;
    best_percent: number | null;
    boss_percent: number | null;
  }>();
  // Per-boss lookup keyed by full boss name — abbreviation collisions
  // are common in raids (two bosses starting with the same letter), so
  // for the raid path we key by name and let the column header carry
  // the abbreviation only.
  const byBossName = new Map<string, {
    best_percent: number | null;
    raid_difficulty: string | null;
  }>();
  if (entry.data) {
    for (const r of entry.data.rows) {
      byAbbr.set(abbr(r.name), {
        highest_key: r.highest_key,
        best_percent: r.best_percent,
        boss_percent: r.boss_percent,
      });
      byBossName.set(r.name, {
        best_percent: r.best_percent,
        raid_difficulty: r.raid_difficulty,
      });
    }
  }

  const openWcl = () => {
    openUrl(wclUrl(entry.region, entry.realm, entry.name));
  };

  const rating = entry.game_score
    ?? (entry.data?.mplus_score ? parseInt(entry.data.mplus_score, 10) : null);
  const parseScore = entry.data
    ? (parseSource === "raid"
        ? parseRaidWeightedScore(
            entry.data.rows.map((r) => ({
              pct: r.best_percent, raid_difficulty: r.raid_difficulty,
            })),
          )
        : parseWeightedScore(
            entry.data.rows.map((r) => ({
              pct: r.best_percent, highest_key: r.highest_key,
            })),
            targetKey,
          ))
    : null;

  // "Hidden" = fetch finished (not loading) AND either errored or came
  // back with zero usable parse rows. Reads as "this player's logs are
  // private / non-existent" instead of 8 indistinguishable "--%" cells.
  // For raid mode, raid_difficulty doubles as the kill flag (only set
  // when there's a kill on that boss).
  const hasAnyParseRow = entry.data
    ? entry.data.rows.some(
        (r) => r.best_percent != null
            || r.highest_key != null
            || r.raid_difficulty != null,
      )
    : false;
  const isHidden = entry.state !== "loading"
    && (entry.state === "error" || !hasAnyParseRow);

  return (
    <tr
      className={`${rowBg} ${deprioritised ? "opacity-40 grayscale" : ""}`}
      title={deprioritised
        ? "Role already filled in your party — click ✓ anyway if you want them"
        : undefined}
    >
      <td className="px-2 py-0.5">
        <div className="flex items-center gap-1">
          <img src={WCL_ICON} alt="WCL" width={14} height={14}
               className="cursor-pointer" onClick={openWcl} />
          {roleIcon ? (
            <img src={roleIcon} alt={entry.role ?? ""} width={18} height={18} />
          ) : <span className="w-[18px]" />}
          <span
            className="font-bold truncate block w-[96px]"
            style={{ color: nameColor }}
            title={cap(entry.name)}
          >
            {isContinuation ? "↳ " : ""}{cap(entry.name)}
          </span>
        </div>
      </td>
      <td className="text-center" style={{ color: colorForIlvl(entry.ilvl) }}>
        {entry.ilvl ?? "---"}
      </td>
      <td className="text-center" style={{ color: colorForScore(rating) }}>
        {rating ?? "----"}
      </td>
      <td className="text-center" style={{
        color: parseScore && parseScore > 0
          ? colorForPct(Math.round(parseScore)) : "#888",
      }}>
        {parseScore && parseScore > 0 ? parseScore.toFixed(0) : "--"}
      </td>
      {parseSource === "raid" && isHidden ? (
        <td
          colSpan={Math.max(1, raidBosses.length)}
          className="text-center text-q-muted italic font-bold tracking-widest"
        >
          {entry.state === "loading" ? "…" : "HIDDEN"}
        </td>
      ) : parseSource === "raid" ? raidBosses.map((b) => {
        const cell = byBossName.get(b);
        const pct = cell?.best_percent ?? null;
        const diff = cell?.raid_difficulty ?? null;
        const diffColor = diff === "M" ? "#FF8000"
          : diff === "H" ? "#A335EE"
          : diff === "N" ? "#40C4FF"
          : "#888";
        const diffText = diff ?? "—";
        const pctText = pct != null ? `${pct}%` : "--%";
        // Surface the metric in the tooltip — for healers we auto-pick
        // HPS rankings, which look "wrong" against WCL's default DPS
        // view of the page. Telling the user "Heroic HPS parse: 99%"
        // makes the divergence self-explanatory.
        const metric = entry.data?.metric?.toUpperCase() ?? "";
        const diffName = DIFF_FULL[diff ?? ""] ?? "no kill";
        const tip = pct != null
          ? `${b} — ${diffName} ${metric} parse: ${pct}%`
          : `${b} — no kills logged`;
        return (
          <td
            key={b}
            className="text-center leading-tight text-[12px] px-1 py-0.5"
            title={tip}
          >
            <div style={{ color: diffColor }} className="font-bold">{diffText}</div>
            <div style={{ color: colorForPct(pct) }}>{pctText}</div>
          </td>
        );
      }) : isHidden ? (
        <td
          colSpan={BATCH_DUNGEONS.length}
          className="text-center text-q-muted italic font-bold tracking-widest"
        >
          HIDDEN
        </td>
      ) : BATCH_DUNGEONS.map((d) => {
        const cell = byAbbr.get(d);
        const hk = cell?.highest_key ?? null;
        const pct = cell?.best_percent ?? null;
        const keyText = hk != null ? `+${hk}` : "+--";
        const pctText = pct != null ? `${pct}%` : "--%";
        if (layout === "compact") {
          return (
            <td
              key={d}
              className="text-center leading-tight text-[12px] px-1 py-0.5"
            >
              <div style={{ color: colorForKey(hk, targetKey) }}>{keyText}</div>
              <div style={{ color: colorForPct(pct) }}>{pctText}</div>
            </td>
          );
        }
        return (
          <td key={d} className="text-center whitespace-nowrap px-2">
            <span style={{ color: colorForKey(hk, targetKey) }}>{keyText}</span>{" "}
            <span style={{ color: colorForPct(pct) }}>{pctText}</span>
          </td>
        );
      })}
      {showActions ? (
        invited ? (
          // "Invited" replaces the ✓/✕ pair as a single label spanning
          // both action columns, so the user sees who they've acted on
          // at a glance. Goes away when the applicant is re-declined
          // (store.declineApplicant clears the invitedIds entry) or on
          // qr-gone.
          <td
            rowSpan={rowSpan}
            colSpan={2}
            className="text-center text-[#8BD67C] font-bold text-[11px]
                       tracking-wide"
            title="Invite sent"
          >
            Invited
          </td>
        ) : (
        <>
          <td rowSpan={rowSpan} className="text-center">
            <button
              type="button"
              className="text-[#8BD67C] font-bold cursor-pointer px-1"
              title={entry.applicant_id
                ? "Invite applicant" : "Invite (manual)"}
              onClick={() => {
                if (entry.applicant_id) {
                  inviteApplicant(entry.applicant_id);
                }
              }}
            >
              ✓
            </button>
          </td>
          <td rowSpan={rowSpan} className="text-center">
            {entry.applicant_id && (
              <button
                type="button"
                className="text-[#E04747] font-bold cursor-pointer px-1"
                title="Decline applicant"
                onClick={() => declineApplicant(entry.applicant_id!)}
              >
                ✕
              </button>
            )}
          </td>
        </>
        )
      ) : null}
    </tr>
  );
}

function wclUrl(region: string, realm: string, name: string): string {
  const slug = realm.replace(/[\s\-']/g, "").toLowerCase();
  return (
    `https://www.warcraftlogs.com/character/` +
    `${encodeURIComponent(region.toLowerCase())}/` +
    `${encodeURIComponent(slug)}/` +
    `${encodeURIComponent(name.toLowerCase())}?zone=47`
  );
}

function cap(s: string): string {
  return s ? s[0].toUpperCase() + s.slice(1).toLowerCase() : s;
}
