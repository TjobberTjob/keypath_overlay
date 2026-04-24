// Tiny state layer. React's `useSyncExternalStore` would also work but
// this hand-rolled store is simpler and avoids the "can this hook run on
// server" noise React hooks carry.

import { useEffect, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type {
  ParseData,
  RosterEntry,
  Settings,
  AnchorCorner,
  ArmorType,
} from "./types";
import {
  ARMOR_BY_CLASS,
  BATTLERES_CLASSES,
  BLOODLUST_CLASSES,
  WOW_CLASSES,
} from "./types";
import {
  declineApplicant as apiDeclineApplicant,
  declineAll as apiDeclineAll,
  getInitialState,
  getSettings,
  inviteApplicant as apiInviteApplicant,
  saveSettings,
} from "./api";

// --- Overlay state -----------------------------------------------------------

type OverlayMode = "idle" | "loading" | "char" | "roster" | "error";

export interface OverlayState {
  mode: OverlayMode;
  title: string;
  errorText: string | null;
  // Character view
  char: ParseData | null;
  pageUrl: string | null;
  // Roster view
  roster: Map<string, RosterEntry>;
  // Live addon-pushed keystone reference.
  targetKey: number | null;
  /**
   * Roles of applicants the user clicked ✓ on for the current LFG
   * session, in the order accepted. We don't get a real "is in party"
   * signal from the addon yet, so accept-clicks are the proxy. Cleared
   * when the addon stops broadcasting (qr-gone) or the user declines
   * the whole roster.
   */
  acceptedRoles: ("TANK" | "HEALER" | "DAMAGER")[];
  /**
   * Applicant IDs we've sent an invite for. Drives the "Invited"
   * badge in the roster row — swaps the ✓/✕ buttons for a green
   * confirmation so the user can see at a glance who's been acted on.
   */
  invitedIds: Set<string>;
}

type Listener = () => void;

class OverlayStore {
  private state: OverlayState = {
    mode: "idle",
    title: "KeyPath Companion",
    errorText: null,
    char: null,
    pageUrl: null,
    roster: new Map(),
    targetKey: null,
    acceptedRoles: [],
    invitedIds: new Set(),
  };
  private listeners = new Set<Listener>();
  /** applicant_id → role of every accept-click in this session. */
  private acceptedById = new Map<string, "TANK" | "HEALER" | "DAMAGER">();

  get(): OverlayState {
    return this.state;
  }

  subscribe(l: Listener): () => void {
    this.listeners.add(l);
    return () => { this.listeners.delete(l); };
  }

  private commit(next: Partial<OverlayState>) {
    this.state = { ...this.state, ...next };
    this.listeners.forEach((l) => l());
  }

  setLoading(info: { region: string; realm: string; name: string; page_url: string }) {
    this.commit({
      mode: "loading",
      title: `${info.name} (${info.realm})`,
      pageUrl: info.page_url,
      errorText: null,
    });
  }

  setChar(data: ParseData) {
    this.commit({
      mode: "char",
      title: `${data.name} (${data.realm})`,
      char: data,
      pageUrl: data.page_url,
      errorText: null,
    });
  }

  setError(msg: string) {
    this.commit({ mode: "error", errorText: msg, title: "Warcraft Logs — error" });
  }

  setIdle() {
    this.commit({ mode: "idle", title: "KeyPath Companion", errorText: null });
  }

  handleQrList(payload: string) {
    const { entries, leaderRole, partyRoles } = parseRosterPayload(payload);
    if (leaderRole && settingsStore.get().my_role !== leaderRole) {
      // Trust the addon — it pulls the player's selected LFG role from
      // Blizzard's API, so it's always the source of truth when present.
      // Manual click-to-claim in the title bar is for users running the
      // overlay without the addon installed.
      settingsStore.update({ my_role: leaderRole });
    }
    // Real party composition (when in a group >1) overrides the
    // accept-click tracker — this lights up slots based on who's
    // actually in the WoW party rather than who the user clicked ✓
    // on. Subtract the leader's own role since the slot strip already
    // pre-fills that from `my_role`; otherwise a leader-tank +
    // accepted-tank-applicant would double-count the tank slot.
    if (partyRoles) {
      const others = [...partyRoles];
      if (leaderRole) {
        const idx = others.indexOf(leaderRole);
        if (idx >= 0) others.splice(idx, 1);
      }
      this.acceptedById.clear();
      // Synthesize fake ids per role so future decline_all clears
      // them along with the rest.
      others.forEach((r, i) => this.acceptedById.set(`__party_${i}`, r));
    }
    const next = new Map(this.state.roster);
    const seen = new Set<string>();
    let targetKey = this.state.targetKey;
    for (const e of entries) {
      const key = `${e.region}|${e.name}|${e.realm}`;
      seen.add(key);
      if (e.target != null) targetKey = e.target;
      const existing = next.get(key);
      if (existing) {
        if (e.cls && !existing.class) existing.class = e.cls;
        if (e.applicant_id && !existing.applicant_id) existing.applicant_id = e.applicant_id;
        if (e.game_score != null) existing.game_score = e.game_score;
        if (e.role) existing.role = e.role;
        if (e.ilvl != null) existing.ilvl = e.ilvl;
      } else {
        next.set(key, {
          region: e.region, name: e.name, realm: e.realm,
          class: e.cls ?? null,
          applicant_id: e.applicant_id ?? null,
          game_score: e.game_score ?? null,
          role: e.role ?? null,
          ilvl: e.ilvl ?? null,
          state: "loading",
          data: null, err: null,
        });
      }
    }
    // Drop roster entries no longer present in the payload.
    for (const k of Array.from(next.keys())) {
      if (!seen.has(k)) next.delete(k);
    }
    this.commit({
      mode: "roster",
      title: `LFG Applicants (${next.size})`,
      roster: next,
      targetKey,
      errorText: null,
      acceptedRoles: [...this.acceptedById.values()],
    });
  }

  handleQrRow(row: {
    region: string; name: string; realm: string;
    data: ParseData | null; err: string | null;
  }) {
    const key = `${row.region}|${row.name}|${row.realm}`;
    const existing = this.state.roster.get(key);
    if (!existing) return;
    const next = new Map(this.state.roster);
    next.set(key, {
      ...existing,
      state: row.data ? "ok" : "error",
      data: row.data,
      err: row.err,
    });
    this.commit({ roster: next });
  }

  handleQrGone() {
    this.acceptedById.clear();
    this.commit({
      mode: "idle", roster: new Map(), targetKey: null,
      acceptedRoles: [], invitedIds: new Set(),
    });
  }

  /**
   * Accept an applicant: fire the IPC and remember the role so the
   * title-bar slot indicators light up. Idempotent — a double-click
   * doesn't fill two slots.
   */
  async inviteApplicant(id: string): Promise<void> {
    const entry = [...this.state.roster.values()]
      .find((e) => e.applicant_id === id);
    if (entry?.role && !this.acceptedById.has(id)) {
      this.acceptedById.set(id, entry.role);
    }
    // Remember who we invited so the row flips to the green "Invited"
    // badge. Kept separate from acceptedById because some flows (PARTY
    // broadcast) synthesize role tracking without real applicant IDs.
    const nextInvited = new Set(this.state.invitedIds);
    nextInvited.add(id);
    this.commit({
      acceptedRoles: [...this.acceptedById.values()],
      invitedIds: nextInvited,
    });
    return apiInviteApplicant(id);
  }

  async declineApplicant(id: string): Promise<void> {
    const droppedAccept = this.acceptedById.delete(id);
    const nextInvited = new Set(this.state.invitedIds);
    const droppedInvite = nextInvited.delete(id);
    if (droppedAccept || droppedInvite) {
      this.commit({
        acceptedRoles: [...this.acceptedById.values()],
        invitedIds: nextInvited,
      });
    }
    return apiDeclineApplicant(id);
  }

  async declineAll(ids: string[]): Promise<void> {
    if (this.acceptedById.size > 0 || this.state.invitedIds.size > 0) {
      this.acceptedById.clear();
      this.commit({ acceptedRoles: [], invitedIds: new Set() });
    }
    return apiDeclineAll(ids);
  }
}

export const overlayStore = new OverlayStore();

export function useOverlay(): OverlayState {
  const [, tick] = useState(0);
  useEffect(() => overlayStore.subscribe(() => tick((n) => n + 1)), []);
  return overlayStore.get();
}

// --- Settings store ---------------------------------------------------------

class SettingsStore {
  private state: Settings = {};
  private loaded = false;
  private listeners = new Set<Listener>();

  async init() {
    if (this.loaded) return;
    this.state = await getSettings();
    this.loaded = true;
    this.listeners.forEach((l) => l());
    // Cross-window sync: any `settings-changed` event from the Rust side
    // (emitted by save_settings / set_mode / set_poll_interval / etc)
    // refreshes our local copy so the overlay picks up main-window
    // changes and vice versa without a restart.
    listen<Settings>("settings-changed", (e) => {
      this.state = e.payload;
      this.listeners.forEach((l) => l());
    }).catch(() => {});
  }

  get(): Settings {
    return this.state;
  }

  subscribe(l: Listener): () => void {
    this.listeners.add(l);
    return () => { this.listeners.delete(l); };
  }

  async update(patch: Partial<Settings>) {
    this.state = { ...this.state, ...patch };
    this.listeners.forEach((l) => l());
    await saveSettings(this.state);
  }
}

export const settingsStore = new SettingsStore();

export function useSettings(): Settings {
  const [, tick] = useState(0);
  useEffect(() => settingsStore.subscribe(() => tick((n) => n + 1)), []);
  return settingsStore.get();
}

// --- Payload parsing --------------------------------------------------------

interface ParsedEntry {
  region: string;
  name: string;
  realm: string;
  cls: string | null;
  applicant_id: string | null;
  game_score: number | null;
  target: number | null;
  role: "TANK" | "HEALER" | "DAMAGER" | null;
  ilvl: number | null;
}

interface ParsedRoster {
  entries: ParsedEntry[];
  /** Set when the addon prepended a `LEADER|<ROLE>` sentinel entry. */
  leaderRole: "TANK" | "HEALER" | "DAMAGER" | null;
  /** Roles of every current party member when the addon broadcasts
   *  a `PARTY|TANK,HEALER,...` sentinel. Null when the player is
   *  solo-listing — overlay then falls back to accept-click tracking. */
  partyRoles: ("TANK" | "HEALER" | "DAMAGER")[] | null;
}

function parseRosterPayload(payload: string): ParsedRoster {
  const entries: ParsedEntry[] = [];
  let leaderRole: ParsedRoster["leaderRole"] = null;
  let partyRoles: ParsedRoster["partyRoles"] = null;
  for (const entry of payload.split(";")) {
    const e = entry.trim();
    if (!e) continue;
    const parts = e.split("|");
    // Sentinel for the addon-broadcast leader role. Lives at the head
    // of the payload but the loop is order-agnostic — works wherever
    // the addon emits it.
    if (parts[0] === "LEADER") {
      leaderRole = roleOrNull(parts[1]);
      continue;
    }
    // PARTY sentinel: comma-joined roles of every current party
    // member. Drives the title-bar slot indicators directly so we
    // don't have to infer composition from accept-clicks.
    if (parts[0] === "PARTY") {
      partyRoles = (parts[1] || "")
        .split(",")
        .map((r) => roleOrNull(r))
        .filter((r): r is "TANK" | "HEALER" | "DAMAGER" => r !== null);
      continue;
    }
    if (parts.length < 3) continue;
    const [region, name, realm] = parts;
    if (!region || !name || !realm) continue;
    const cls = (parts[3] || "").toUpperCase() || null;
    const applicant_id = (parts[4] || "").trim() || null;
    const game_score = intOrNull(parts[5]);
    const target = intOrNull(parts[6]);
    const role = roleOrNull(parts[7]);
    const ilvl = intOrNull(parts[8]);
    entries.push({ region, name, realm, cls, applicant_id, game_score, target, role, ilvl });
  }
  return { entries, leaderRole, partyRoles };
}

function intOrNull(s: string | undefined): number | null {
  if (!s) return null;
  const n = parseInt(s.trim(), 10);
  return Number.isFinite(n) ? n : null;
}

function roleOrNull(s: string | undefined): "TANK" | "HEALER" | "DAMAGER" | null {
  const r = (s || "").trim().toUpperCase();
  if (r === "TANK" || r === "HEALER" || r === "DAMAGER") return r;
  return null;
}

// --- Event wiring -----------------------------------------------------------

export async function bootEventBus(): Promise<UnlistenFn[]> {
  const unlisten: UnlistenFn[] = [];
  unlisten.push(await listen<string>("qr-list", (e) => overlayStore.handleQrList(e.payload)));
  unlisten.push(await listen<{
    region: string; name: string; realm: string;
    data: ParseData | null; err: string | null;
  }>("qr-row", (e) => overlayStore.handleQrRow(e.payload)));
  unlisten.push(await listen("qr-gone", () => overlayStore.handleQrGone()));
  unlisten.push(await listen<ParseData>("char", (e) => overlayStore.setChar(e.payload)));
  unlisten.push(await listen<{
    region: string; realm: string; name: string; page_url: string;
  }>("loading", (e) => overlayStore.setLoading(e.payload)));
  unlisten.push(await listen<string>("error", (e) => overlayStore.setError(e.payload)));

  // Replay any events the backend emitted before our listeners bound —
  // especially important on cold start when the scanner + fetcher have
  // already seen an existing roster and issued their first qr-list /
  // qr-row bursts. Without this, those applicants would show forever
  // as "loading" because the fetcher's dedup set thinks they were
  // already handled.
  try {
    const initial = await getInitialState();
    if (initial.qr_payload) {
      overlayStore.handleQrList(initial.qr_payload);
      for (const row of Object.values(initial.parses)) {
        overlayStore.handleQrRow({
          region: row.region,
          name: row.name,
          realm: row.realm,
          data: row.data,
          err: row.err,
        });
      }
    }
  } catch {
    /* no backend yet (unlikely) — live events will carry us forward */
  }

  return unlisten;
}

// --- Filter helpers (shared with UI) ----------------------------------------

export function applicantPassesFilters(
  cls: string | null | undefined,
  s: Settings,
): boolean {
  const c = (cls ?? "").toUpperCase();
  if (s.filter_bloodlust && !BLOODLUST_CLASSES.has(c)) return false;
  if (s.filter_battleres && !BATTLERES_CLASSES.has(c)) return false;
  const armor = ARMOR_BY_CLASS[c];
  if (armor && s.armor_filter && !s.armor_filter.includes(armor as ArmorType)) {
    return false;
  }
  if (
    WOW_CLASSES.includes(c as (typeof WOW_CLASSES)[number]) &&
    s.class_filter &&
    !s.class_filter.includes(c)
  ) {
    return false;
  }
  return true;
}

export const ALL_ANCHORS: AnchorCorner[] = ["TL", "TR", "BL", "BR"];
