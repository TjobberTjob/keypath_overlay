// Thin wrappers around Tauri's IPC. Keeps component code free of raw
// `invoke()` strings so command-rename refactors touch one file.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { ParseData, Settings } from "./types";

export async function getSettings(): Promise<Settings> {
  return invoke<Settings>("get_settings");
}

export async function saveSettings(settings: Settings): Promise<void> {
  return invoke("save_settings", { settings });
}

export async function fetchCharacter(
  region: string,
  realm: string,
  name: string,
): Promise<ParseData> {
  return invoke<ParseData>("fetch_character", { region, realm, name });
}

export async function health(): Promise<{ ok: boolean; settings_path: string }> {
  return invoke("health");
}

export interface CachedParse {
  region: string;
  name: string;
  realm: string;
  data: ParseData | null;
  err: string | null;
}

export interface InitialState {
  qr_payload: string | null;
  parses: Record<string, CachedParse>;
}

export async function getInitialState(): Promise<InitialState> {
  return invoke<InitialState>("get_initial_state");
}

export async function testWclCredentials(
  clientId: string,
  clientSecret: string,
): Promise<boolean> {
  return invoke<boolean>("test_wcl_credentials", { clientId, clientSecret });
}

// Event helpers — typed listeners so the UI layer doesn't have to remember
// each payload shape.

export function onEvent<T>(
  name: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  return listen<T>(name, (e) => handler(e.payload));
}

export async function inviteApplicant(id: string): Promise<void> {
  return invoke("invite_applicant", { applicantId: id });
}

export async function declineApplicant(id: string): Promise<void> {
  return invoke("decline_applicant", { applicantId: id });
}

export async function declineAll(ids: string[]): Promise<void> {
  return invoke("decline_all", { applicantIds: ids });
}

export async function saveOverlayPosition(
  x: number,
  y: number,
  anchor: "TL" | "TR" | "BL" | "BR",
): Promise<void> {
  return invoke("save_overlay_position", { x, y, anchor });
}

export async function setMonitoring(enabled: boolean): Promise<void> {
  return invoke("set_monitoring", { enabled });
}

export async function setMode(mode: "clipboard" | "qr"): Promise<void> {
  return invoke("set_mode", { mode });
}

export async function setPollInterval(secs: number): Promise<void> {
  return invoke("set_poll_interval", { secs });
}

/** Clear the fetcher's dedup cache and re-enqueue every current
 *  applicant. Call after toggling parse_source so the new mode (M+ ↔
 *  raid) populates instead of leaving the existing cells empty. */
export async function refetchAll(): Promise<void> {
  return invoke("refetch_all");
}
