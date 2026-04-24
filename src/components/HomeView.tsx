import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";

import { setMonitoring } from "../lib/api";

interface AddonStatus {
  installed: boolean;
  addons_dir: string | null;
}

// Hold-to-reinstall: how long the user must hold the button before
// the install fires. Tick is the per-frame countdown granularity.
const HOLD_REINSTALL_MS = 3000;
const HOLD_TICK_MS = 100;

/**
 * Landing view — shown whenever there's no roster or character to
 * display. Branded as "KeyPath Companion". Has:
 *  - a start / stop toggle for scanning
 *  - a Download / Installed button for the companion addon
 */
export function HomeView() {
  const [monitoring, setMon] = useState(true);
  const [addon, setAddon] = useState<AddonStatus>({
    installed: false, addons_dir: null,
  });
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  // ms remaining on the hold-to-reinstall countdown, or null when idle.
  const [holdMs, setHoldMs] = useState<number | null>(null);
  const holdTimer = useRef<number | null>(null);
  const holdStart = useRef<number | null>(null);

  const refreshAddonStatus = async () => {
    try {
      const s = await invoke<AddonStatus>("get_addon_status");
      setAddon(s);
    } catch {
      /* ignore */
    }
  };

  useEffect(() => {
    refreshAddonStatus();
  }, []);

  const toggleMonitoring = async () => {
    const next = !monitoring;
    setMon(next);
    try { await setMonitoring(next); } catch { /* ignore */ }
  };

  const runInstall = async () => {
    if (busy) return;
    let dir = addon.addons_dir;
    if (!dir) {
      const picked = await openDialog({
        directory: true,
        multiple: false,
        title: "Select your WoW Interface\\AddOns folder",
      });
      if (!picked || Array.isArray(picked)) return;
      dir = picked;
    }
    setBusy(true);
    setStatus(null);
    try {
      // install_addon already does a clean reinstall — it removes any
      // existing WCLHover folder before unzipping a fresh copy from
      // GitHub main, so the same command serves install + reinstall.
      const path = await invoke<string>("install_addon", { addonsDir: dir });
      setStatus(`Installed to ${path}`);
      await refreshAddonStatus();
    } catch (e) {
      setStatus(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleInstall = () => {
    // Single-click install only when not yet installed. Once installed,
    // the button switches to hold-to-reinstall to avoid accidentally
    // wiping a working addon with a stray click.
    if (addon.installed || busy) return;
    void runInstall();
  };

  const cancelHold = () => {
    if (holdTimer.current != null) {
      window.clearInterval(holdTimer.current);
      holdTimer.current = null;
    }
    holdStart.current = null;
    setHoldMs(null);
  };

  const startHold = () => {
    if (!addon.installed || busy) return;
    holdStart.current = performance.now();
    setHoldMs(HOLD_REINSTALL_MS);
    holdTimer.current = window.setInterval(() => {
      if (holdStart.current == null) return;
      const elapsed = performance.now() - holdStart.current;
      const remaining = Math.max(0, HOLD_REINSTALL_MS - elapsed);
      setHoldMs(remaining);
      if (remaining <= 0) {
        cancelHold();
        void runInstall();
      }
    }, HOLD_TICK_MS);
  };

  // Always tear down the timer if the component unmounts mid-hold.
  useEffect(() => () => cancelHold(), []);

  return (
    <div className="p-5 flex flex-col gap-4 items-stretch min-w-[360px]">
      <div className="text-center">
        <h1 className="text-q-gold font-bold text-[20px] tracking-wide">
          KeyPath Companion
        </h1>
        <p className="text-q-muted text-[11px] mt-1">
          Live WCL parses for LFG applicants and search results
        </p>
      </div>

      <button
        type="button"
        onClick={toggleMonitoring}
        className={`self-center px-5 py-1.5 border border-wcl-border
                    text-[13px] font-bold cursor-pointer
                    ${monitoring
                      ? "bg-wcl-band text-q-green hover:bg-[#1A2038]"
                      : "bg-wcl-band text-q-orange hover:bg-[#1A2038]"}`}
      >
        {monitoring ? "● Scanning" : "⏸ Paused"}
      </button>

      <button
        type="button"
        disabled={busy && !addon.installed}
        onClick={handleInstall}
        onMouseDown={startHold}
        onMouseUp={cancelHold}
        onMouseLeave={cancelHold}
        onTouchStart={startHold}
        onTouchEnd={cancelHold}
        title={addon.installed
          ? "Hold for 3 seconds to wipe + reinstall from GitHub"
          : "Click to download and install the WoW addon"}
        className={`self-center px-5 py-1.5 border text-[13px] font-bold
                    transition-colors min-w-[200px]
                    ${addon.installed
                      ? holdMs != null
                        ? "border-q-orange text-q-orange bg-wcl-band cursor-pointer"
                        : "border-[#333] text-q-muted cursor-pointer hover:border-q-orange hover:text-q-orange"
                      : busy
                        ? "border-wcl-border text-q-muted cursor-wait"
                        : "border-wcl-border text-white cursor-pointer hover:bg-wcl-band"}`}
      >
        {busy
          ? (addon.installed ? "Reinstalling…" : "Installing…")
          : holdMs != null
            ? `Reinstalling in ${Math.ceil(holdMs / 1000)}…`
            : addon.installed
              ? "✓ Addon installed"
              : "Download Addon"}
      </button>

      {status && (
        <div className="text-q-muted text-[11px] text-center px-2 break-words">
          {status}
        </div>
      )}
    </div>
  );
}
