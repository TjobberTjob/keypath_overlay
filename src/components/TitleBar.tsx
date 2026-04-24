import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

import {
  ARMOR_TYPES, WOW_CLASSES, CLASS_DISPLAY_NAME, CLASS_COLOR,
} from "../lib/types";
import type { ArmorType, Settings } from "../lib/types";
import { settingsStore } from "../lib/store";
import { refetchAll, setMonitoring } from "../lib/api";
import { ChecklistDropdown } from "./ChecklistDropdown";

const BLOODLUST_ICON = "icon_bloodlust.png";
const BATTLERES_ICON = "icon_battleres.png";
const WCL_ICON       = "wcl_icon.png";
const ROLE_TANK_ICON   = "role_tank.png";
const ROLE_HEALER_ICON = "role_healer.png";
const ROLE_DAMAGER_ICON = "role_damager.png";

interface Props {
  title: string;
  pageUrl: string | null;
  settings: Settings;
  /** null when not in roster mode / nothing fetched yet. */
  source?: "api" | "scraper" | "mixed" | null;
  /** Roles the user has clicked ✓ on this LFG session. Drives the
   *  M+ slot indicators (1T / 1H / 3D). Empty in non-roster modes. */
  acceptedRoles?: ("TANK" | "HEALER" | "DAMAGER")[];
}

export function TitleBar({
  title, pageUrl, settings, source, acceptedRoles,
}: Props) {
  const appWindow = getCurrentWindow();

  const armorSelected = new Set<ArmorType>(
    (settings.armor_filter ?? ARMOR_TYPES) as ArmorType[]
  );
  const classSelected = new Set<string>(settings.class_filter ?? WOW_CLASSES);

  const toggleArmor = (a: ArmorType) => {
    const next = new Set(armorSelected);
    next.has(a) ? next.delete(a) : next.add(a);
    settingsStore.update({ armor_filter: Array.from(next) });
  };
  const toggleClass = (c: string) => {
    const next = new Set(classSelected);
    next.has(c) ? next.delete(c) : next.add(c);
    settingsStore.update({ class_filter: Array.from(next) });
  };
  const toggleFilter = (key: "filter_bloodlust" | "filter_battleres") => {
    settingsStore.update({ [key]: !settings[key] });
  };

  const setMyRole = (r: NonNullable<Settings["my_role"]> | null) => {
    settingsStore.update({ my_role: r ?? undefined });
  };

  return (
    <div
      data-tauri-drag-region
      className="flex items-center gap-2 px-3 py-1.5
                 bg-wcl-bg cursor-move select-none"
    >
      {/* Tauri's drag-region attribute doesn't propagate through children
          in all webview versions — explicitly mark the title text + the
          flex filler so the entire top band drags reliably. */}
      <div
        data-tauri-drag-region
        className="flex items-baseline gap-2 truncate"
      >
        <span className="text-white font-ui text-[15px] font-bold truncate">
          {title}
        </span>
        {source && (
          <span
            className="text-[10px] text-q-muted font-normal truncate"
            title={
              source === "api"
                ? "Parse data fetched via Warcraft Logs API"
                : source === "scraper"
                ? "Parse data fetched via HTML scraper (no API creds, or API unavailable)"
                : "Some rows via API, others via HTML scraper"
            }
          >
            via {source === "mixed" ? "API + Scraper" : source === "api" ? "API" : "Scraper"}
          </span>
        )}
      </div>

      {/* Two flex spacers sandwich the slot strip so it sits centred
          between the title and the right-side dropdowns. Each spacer
          keeps data-tauri-drag-region so the whole empty band stays
          draggable. */}
      <div data-tauri-drag-region className="flex-1" />

      <RoleSlots
        accepted={acceptedRoles ?? []}
        myRole={settings.my_role ?? null}
        onSetMyRole={setMyRole}
      />

      <div data-tauri-drag-region className="flex-1" />

      <FeedDropdown
        value={settings.parse_source ?? "mplus"}
        onChange={(v) => {
          if (v === (settings.parse_source ?? "mplus")) return;
          settingsStore.update({ parse_source: v });
          // Per-mode parse cache starts cold, so re-enqueue every
          // applicant when the user flips modes. Same call the old
          // SettingsPanel toggle used.
          refetchAll().catch(() => {});
        }}
      />

      <ChecklistDropdown
        label="Class"
        options={WOW_CLASSES}
        labelFor={(c) => CLASS_DISPLAY_NAME[c] ?? c}
        colorFor={(c) => CLASS_COLOR[c]}
        selected={classSelected}
        total={WOW_CLASSES.length}
        onToggle={toggleClass}
      />
      <ChecklistDropdown
        label="Armor"
        options={ARMOR_TYPES}
        labelFor={(a) => a[0].toUpperCase() + a.slice(1)}
        selected={armorSelected}
        total={ARMOR_TYPES.length}
        onToggle={toggleArmor}
      />

      <FilterIcon
        src={BLOODLUST_ICON}
        active={!!settings.filter_bloodlust}
        title="Bloodlust / Heroism / Time Warp / Primal Rage"
        onClick={() => toggleFilter("filter_bloodlust")}
      />
      <FilterIcon
        src={BATTLERES_ICON}
        active={!!settings.filter_battleres}
        title="Battle Res (Druid / DK / Warlock)"
        onClick={() => toggleFilter("filter_battleres")}
      />

      {pageUrl && (
        <img
          src={WCL_ICON} width={24} height={24}
          alt="Open in WCL"
          className="cursor-pointer"
          onClick={() => openUrl(pageUrl)}
          title="Open in Warcraft Logs"
        />
      )}

      <button
        type="button"
        className="bg-wcl-close text-white text-xs font-black
                   border border-wcl-close2 px-1.5 py-0 cursor-pointer ml-1"
        onClick={async () => {
          // Pause scanning, surface the main window so the user always
          // has a visible way back in, then hide the overlay. Earlier
          // the ✕ just called `appWindow.minimize()`, which on a
          // decoration-less window meant "disappears forever" until
          // the tray menu was discovered — locking users out.
          try { await setMonitoring(false); } catch { /* best-effort */ }
          try {
            await invoke("show_main_window");
          } catch { /* best-effort */ }
          await appWindow.hide();
        }}
        title="Pause and close overlay (reopen from the main window)"
      >
        ✕
      </button>
    </div>
  );
}

/**
 * Five M+ slot indicators (1 tank, 1 healer, 3 dps). Each slot lights
 * up as a slot fills:
 *   • the user's own role (set via `myRole`) takes one slot up-front
 *   • each ✓-clicked applicant of that role takes the next slot
 * Caps at 1/1/3 — a sixth accepted dps doesn't draw a fourth slot
 * because that's how M+ groups work.
 *
 * Each slot is also click-to-claim for the user's role: clicking the
 * tank icon sets `my_role = TANK`; clicking the same role again clears
 * it. Lets a healer mark themselves once and have it persist across
 * sessions without touching the settings panel.
 */
function RoleSlots({
  accepted, myRole, onSetMyRole,
}: {
  accepted: ("TANK" | "HEALER" | "DAMAGER")[];
  myRole: "TANK" | "HEALER" | "DAMAGER" | null;
  onSetMyRole: (r: "TANK" | "HEALER" | "DAMAGER" | null) => void;
}) {
  // Counts per role include the user themselves so a healer-leader's
  // healer slot lights up before they accept anyone.
  const filled = { TANK: 0, HEALER: 0, DAMAGER: 0 };
  if (myRole) filled[myRole] += 1;
  for (const r of accepted) filled[r] += 1;
  const slots: { role: "TANK" | "HEALER" | "DAMAGER"; idx: number }[] = [
    { role: "TANK",    idx: 0 },
    { role: "HEALER",  idx: 0 },
    { role: "DAMAGER", idx: 0 },
    { role: "DAMAGER", idx: 1 },
    { role: "DAMAGER", idx: 2 },
  ];
  const icons = {
    TANK: ROLE_TANK_ICON,
    HEALER: ROLE_HEALER_ICON,
    DAMAGER: ROLE_DAMAGER_ICON,
  };
  const labels = { TANK: "Tank", HEALER: "Healer", DAMAGER: "DPS" };
  return (
    <div className="flex items-center gap-0.5">
      {slots.map((s, i) => {
        const isFilled = filled[s.role] > s.idx;
        const isMine = myRole === s.role && s.idx === 0;
        const tip = isMine
          ? `${labels[s.role]} slot — your role (click to clear)`
          : `${labels[s.role]} slot${isFilled ? " — filled" : " — empty (click to claim as your role)"}`;
        return (
          <img
            key={i}
            src={icons[s.role]}
            width={20} height={20}
            alt={labels[s.role]}
            title={tip}
            onClick={(e) => {
              // Stop the title-bar drag handler from swallowing the click.
              e.stopPropagation();
              onSetMyRole(myRole === s.role ? null : s.role);
            }}
            className={`cursor-pointer transition-all ${
              isFilled ? "" : "grayscale opacity-30"
            }`}
          />
        );
      })}
    </div>
  );
}

/**
 * Single-select parse-feed dropdown. Mirrors the visual of
 * ChecklistDropdown (same `Label ▾` button style, same popover) but
 * with radio semantics — clicking either option closes the menu.
 * Label reflects the current value so the user can see which mode is
 * active without opening it.
 */
function FeedDropdown({
  value, onChange,
}: {
  value: "mplus" | "raid";
  onChange: (v: "mplus" | "raid") => void;
}) {
  const [open, setOpen] = useState(false);
  const wrapperRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (!wrapperRef.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDocClick);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDocClick);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const label = value === "raid" ? "Raid" : "M+";
  return (
    <div ref={wrapperRef} className="relative">
      <button
        type="button"
        className="font-ui text-[13px] font-bold cursor-pointer px-2
                   text-q-gold hover:text-q-gold transition-colors"
        onClick={() => setOpen((v) => !v)}
        title="Parse feed"
      >
        {label} ▾
      </button>
      {open && (
        <div
          className="absolute right-0 top-full mt-1 z-50
                     bg-wcl-bg border border-wcl-border
                     shadow-lg py-1 min-w-[100px]"
        >
          {(["mplus", "raid"] as const).map((opt) => {
            const on = opt === value;
            return (
              <button
                key={opt}
                type="button"
                className="block w-full text-left px-3 py-1 font-ui
                           text-[13px] font-bold cursor-pointer hover:bg-wcl-band"
                style={{ color: on ? "#FFFFFF" : "#555" }}
                onClick={() => {
                  onChange(opt);
                  setOpen(false);
                }}
              >
                {opt === "raid" ? "Raid" : "M+"}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

function FilterIcon({
  src, active, title, onClick,
}: {
  src: string; active: boolean; title: string; onClick: () => void;
}) {
  return (
    <img
      src={src}
      width={30}
      height={30}
      title={title}
      onClick={onClick}
      className={`cursor-pointer transition-all ${
        active ? "" : "grayscale brightness-[0.55]"
      }`}
      alt=""
    />
  );
}
