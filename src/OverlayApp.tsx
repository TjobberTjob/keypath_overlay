import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  getCurrentWindow, LogicalSize, PhysicalPosition,
} from "@tauri-apps/api/window";

import { AnchorHandles } from "./components/AnchorHandles";
import { TitleBar } from "./components/TitleBar";
import { CharacterView } from "./components/CharacterView";
import { RosterTable } from "./components/RosterTable";
import {
  bootEventBus, settingsStore, useOverlay, useSettings,
} from "./lib/store";
import { bindAnchorPersist } from "./lib/window";
import type { AnchorCorner } from "./lib/types";

/**
 * Transparent borderless overlay that renders parse data. Only shown
 * when there's something to show (roster / single-character view /
 * loading / error). When the idle state comes around (grid gone, no
 * clipboard URL) this window hides itself — the main dashboard window
 * remains in the taskbar for start/stop control.
 */
export default function OverlayApp() {
  const overlay = useOverlay();
  const settings = useSettings();
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    let cleanup: (() => void) | null = null;
    (async () => {
      await settingsStore.init();
      cleanup = bindAnchorPersist();
    })();
    const pending = bootEventBus();
    return () => {
      pending.then((list) => list.forEach((u) => u()));
      if (cleanup) cleanup();
    };
  }, []);

  // Size the Tauri window to match content + keep the user's anchor
  // corner pinned as the roster grows / shrinks.
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const win = getCurrentWindow();
    let raf = 0;
    const push = () => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(async () => {
        try {
          const rect = el.getBoundingClientRect();
          const newW = Math.max(1, Math.ceil(rect.width));
          const newH = Math.max(1, Math.ceil(rect.height));
          await win.setSize(new LogicalSize(newW, newH));
          const s = settingsStore.get();
          if (!s.anchor_pos) return;
          const anchor = (s.anchor ?? "TL") as AnchorCorner;
          const [cx, cy] = s.anchor_pos;
          const newSize = await win.outerSize();
          const [nx, ny] = topLeftFromCorner(
            cx, cy, newSize.width, newSize.height, anchor,
          );
          await win.setPosition(new PhysicalPosition(nx, ny));
        } catch {
          /* window hidden or disposed; ignore */
        }
      });
    };
    const ro = new ResizeObserver(push);
    ro.observe(el);
    push();
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
    };
  }, []);

  if (overlay.mode === "idle") {
    // Keep a dummy element so the ResizeObserver has something to watch
    // before the overlay gets data — otherwise mount/unmount loops.
    return <div ref={containerRef} className="w-1 h-1" />;
  }

  return (
    <div
      ref={containerRef}
      className="inline-block font-ui"
      style={{ minWidth: 360 }}
    >
      <div
        className="relative border border-wcl-border bg-wcl-bg
                   inline-block min-w-full"
      >
        <AnchorHandles
          active={(settings.anchor ?? "TL") as "TL" | "TR" | "BL" | "BR"}
        />
        <TitleBar
          title={overlay.title}
          pageUrl={overlay.pageUrl}
          settings={settings}
          source={rosterSource(overlay)}
          acceptedRoles={
            overlay.mode === "roster" ? overlay.acceptedRoles : []
          }
        />
        <div className="p-2">
          {overlay.mode === "roster" && (
            <RosterScrollBox
              rows={Math.max(1, Math.min(60, settings.scroll_rows ?? 12))}
              // Re-measure when the layout switches between wide/compact
              // since row height changes; key bump reruns the layout
              // effect cleanly without a separate dep array.
              measureKey={`${settings.layout_mode ?? "wide"}|${overlay.roster.size > 0}`}
            >
              <RosterTable
                roster={overlay.roster}
                targetKey={overlay.targetKey}
                settings={settings}
                acceptedRoles={overlay.acceptedRoles}
                invitedIds={overlay.invitedIds}
              />
            </RosterScrollBox>
          )}
          {overlay.mode === "char" && overlay.char && (
            <CharacterView data={overlay.char} />
          )}
          {overlay.mode === "loading" && (
            <div className="text-q-muted italic px-2">loading parses…</div>
          )}
          {overlay.mode === "error" && (
            <div className="text-q-orange px-2">{overlay.errorText}</div>
          )}
        </div>
      </div>
    </div>
  );
}

function topLeftFromCorner(
  cx: number, cy: number, w: number, h: number, anchor: AnchorCorner,
): [number, number] {
  switch (anchor) {
    case "TR": return [cx - w, cy];
    case "BL": return [cx, cy - h];
    case "BR": return [cx - w, cy - h];
    default:   return [cx, cy];
  }
}

/**
 * Aggregate "API" vs "Scraper" signal for the roster header. Looks only
 * at entries that have actual parse data so in-flight rows don't skew
 * the result. Mixed sources (e.g. API fallback kicked in mid-batch)
 * render as "API+Scraper".
 */
function rosterSource(
  overlay: ReturnType<typeof useOverlay>,
): "api" | "scraper" | "mixed" | null {
  if (overlay.mode !== "roster") return null;
  let hasApi = false;
  let hasScraper = false;
  for (const e of overlay.roster.values()) {
    if (!e.data) continue;
    if (e.data.source === "api") hasApi = true;
    else if (e.data.source === "scraper") hasScraper = true;
  }
  if (hasApi && hasScraper) return "mixed";
  if (hasApi) return "api";
  if (hasScraper) return "scraper";
  return null;
}

/**
 * Wraps the roster table and caps it at exactly N data rows of scroll
 * height. Measures the actual rendered thead + tbody-row height each
 * layout pass instead of guessing pixel constants — earlier hardcoded
 * values (HEADER=36, rowPx=30) overshot the true row height (~24px),
 * so "8 rows" gave room for nearly 10. Real measurement keeps the cap
 * accurate across font / padding / layout-mode changes.
 */
function RosterScrollBox({
  rows, measureKey, children,
}: {
  rows: number;
  measureKey: string;
  children: React.ReactNode;
}) {
  const ref = useRef<HTMLDivElement | null>(null);
  const [maxHeight, setMaxHeight] = useState<number | undefined>(undefined);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const measure = () => {
      const thead = el.querySelector("thead") as HTMLElement | null;
      const tr = el.querySelector("tbody tr") as HTMLElement | null;
      if (!tr) return;
      const headerH = thead?.getBoundingClientRect().height ?? 0;
      const rowH = tr.getBoundingClientRect().height;
      // +1 absorbs sub-pixel rounding so the bottom row's border doesn't
      // get clipped by half a pixel.
      setMaxHeight(Math.ceil(headerH + rows * rowH) + 1);
    };
    measure();
    // Row height can change after fonts swap in or roster data lands;
    // observe both the table and the first row to recompute.
    const ro = new ResizeObserver(measure);
    el.querySelectorAll("thead, tbody tr").forEach((n) => ro.observe(n));
    return () => ro.disconnect();
  }, [rows, measureKey]);

  return (
    <div
      ref={ref}
      className="overflow-y-auto wcl-scroll"
      style={{ maxHeight }}
    >
      {children}
    </div>
  );
}
