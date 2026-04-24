// Anchor-corner persistence. When the user drags the overlay, save the
// position so the next launch lands on the same spot. Resize events also
// trigger a save so growing rosters don't unpin the corner.

import { getCurrentWindow, PhysicalPosition } from "@tauri-apps/api/window";
import { saveOverlayPosition } from "./api";
import type { AnchorCorner } from "./types";
import { settingsStore } from "./store";

let debounceId: number | null = null;

async function capturePos(anchor: AnchorCorner): Promise<[number, number]> {
  const w = getCurrentWindow();
  const outer = await w.outerPosition();
  const size = await w.outerSize();
  const px = outer.x;
  const py = outer.y;
  switch (anchor) {
    case "TR": return [px + size.width, py];
    case "BL": return [px, py + size.height];
    case "BR": return [px + size.width, py + size.height];
    default:   return [px, py];
  }
}

export async function persistAnchorPosition() {
  const s = settingsStore.get();
  const anchor = (s.anchor ?? "TL") as AnchorCorner;
  const [x, y] = await capturePos(anchor);
  // Win32's "hidden/minimized" sentinel is (-32000, -32000). If the
  // onMoved handler fires during hide/minimize we'd capture those
  // coordinates and persist them, putting the overlay permanently off
  // every monitor on next launch. Reject anything obviously off-screen
  // here too — the Rust save_overlay_position has matching validation
  // but `save_settings` (the generic persist path) doesn't, so we
  // also have to gate here or the garbage still lands in the JSON.
  if (x < -20000 || y < -20000 || x > 20000 || y > 20000) return;
  await saveOverlayPosition(x, y, anchor);
  settingsStore.update({ anchor_pos: [x, y], anchor });
}

export function bindAnchorPersist() {
  const w = getCurrentWindow();
  // Debounce: moving + resizing can fire dozens of events per drag.
  const schedule = () => {
    if (debounceId != null) window.clearTimeout(debounceId);
    debounceId = window.setTimeout(() => {
      debounceId = null;
      persistAnchorPosition().catch(() => {});
    }, 400);
  };
  // Return cleanup so callers can unbind on unmount.
  const pending: (() => void)[] = [];
  w.onMoved(schedule).then((u) => pending.push(u)).catch(() => {});
  w.onResized(schedule).then((u) => pending.push(u)).catch(() => {});
  return () => pending.forEach((u) => u());
}

export async function applyAnchorOnLoad() {
  const s = settingsStore.get();
  if (!s.anchor_pos) return;
  const [x, y] = s.anchor_pos;
  const anchor = (s.anchor ?? "TL") as AnchorCorner;
  const w = getCurrentWindow();
  const size = await w.outerSize();
  let px = x, py = y;
  switch (anchor) {
    case "TR": px = x - size.width; break;
    case "BL": py = y - size.height; break;
    case "BR": px = x - size.width; py = y - size.height; break;
    // TL: position as-is.
  }
  await w.setPosition(new PhysicalPosition(px, py));
}
