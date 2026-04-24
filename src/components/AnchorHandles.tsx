import { getCurrentWindow } from "@tauri-apps/api/window";

import type { AnchorCorner } from "../lib/types";
import { settingsStore } from "../lib/store";
import { saveOverlayPosition } from "../lib/api";

const CORNERS: { name: AnchorCorner; pos: string }[] = [
  { name: "TL", pos: "top-0 left-0" },
  { name: "TR", pos: "top-0 right-0" },
  { name: "BL", pos: "bottom-0 left-0" },
  { name: "BR", pos: "bottom-0 right-0" },
];

/**
 * Small clickable corner handles. Whichever you click becomes the anchor
 * that stays pinned when the overlay resizes (settings opened, new
 * applicants land, layout switched). Active corner lights up amber;
 * the others read as dim grey.
 *
 * Switching corners doesn't move the window — it re-saves the *current*
 * position of the new corner as the pinned coordinate, so subsequent
 * resizes grow away from that corner.
 */
export function AnchorHandles({ active }: { active: AnchorCorner }) {
  const pickCorner = async (corner: AnchorCorner) => {
    // Capture where the chosen corner currently sits in screen pixels so
    // the next resize keeps it there.
    const w = getCurrentWindow();
    const outer = await w.outerPosition();
    const size = await w.outerSize();
    let cx = outer.x, cy = outer.y;
    if (corner === "TR" || corner === "BR") cx += size.width;
    if (corner === "BL" || corner === "BR") cy += size.height;
    await saveOverlayPosition(cx, cy, corner);
    settingsStore.update({ anchor: corner, anchor_pos: [cx, cy] });
  };

  return (
    <>
      {CORNERS.map(({ name, pos }) => (
        <button
          key={name}
          type="button"
          title={`Anchor corner: ${name}`}
          className={`absolute ${pos} w-2 h-2 cursor-pointer z-10
                      ${active === name
                        ? "bg-q-gold shadow-[0_0_4px_rgba(255,209,0,0.8)]"
                        : "bg-[#3A3A3A] hover:bg-[#5A5A5A]"}`}
          onClick={() => pickCorner(name)}
        />
      ))}
    </>
  );
}
