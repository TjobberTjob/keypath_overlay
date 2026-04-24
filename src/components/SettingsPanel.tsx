import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";

import type { Settings } from "../lib/types";
import { settingsStore } from "../lib/store";
import { setMode, setPollInterval, testWclCredentials } from "../lib/api";

// Compact inline settings — pause/resume, source, order, poll interval.
// Kept inside the overlay window rather than a separate Tauri window so
// there's only one thing to position. Hidden by default; cog in the
// title bar toggles it.
export function SettingsPanel({ settings }: { settings: Settings }) {
  const mode = settings.mode ?? "clipboard";
  const order = settings.roster_order ?? "rating";
  const poll = settings.qr_poll_seconds ?? 0.5;

  return (
    <div className="border-t border-wcl-border bg-wcl-bg px-3 py-2 font-ui text-[12px]">
      <Section label="Source">
        <Pill
          left="Clipboard" right="QR"
          value={mode}
          values={["clipboard", "qr"]}
          onChange={(v) => {
            settingsStore.update({ mode: v as "clipboard" | "qr" });
            setMode(v as "clipboard" | "qr");
          }}
        />
      </Section>
      <Section label="Order">
        <Pill
          left="Rating" right="Parse"
          value={order}
          values={["rating", "parse"]}
          onChange={(v) =>
            settingsStore.update({ roster_order: v as "rating" | "parse" })
          }
        />
      </Section>
      {/* Parse feed toggle lives in the title bar (next to the Class
          dropdown) — kept out of the settings panel so the common flip
          between M+ and Raid is one click away. */}
      {/* Window tray/taskbar toggle was removed — minimize always goes
          to the taskbar and ✕ always hides to the tray regardless of
          the setting, so keeping it was just a confusing knob. */}
      <Section label="Layout">
        <Pill
          left="Wide" right="Compact"
          value={settings.layout_mode ?? "wide"}
          values={["wide", "compact"]}
          onChange={(v) =>
            settingsStore.update({ layout_mode: v as "wide" | "compact" })
          }
        />
      </Section>
      <Section label="Rows before scroll">
        <NumberInput
          value={settings.scroll_rows ?? 12}
          min={3} max={40} step={1}
          onChange={(v) => settingsStore.update({ scroll_rows: v })}
        />
      </Section>
      <Section label="Scan interval (s)">
        <NumberInput
          value={poll}
          min={0.1} max={2.0} step={0.1}
          onChange={(v) => {
            settingsStore.update({ qr_poll_seconds: v });
            setPollInterval(v);
          }}
        />
      </Section>

      <WclApiSection settings={settings} />
    </div>
  );
}

/** WCL API credentials block — setup instructions, ID/Secret inputs,
 *  connection-status indicator with a Test button. Kept in its own
 *  component so the status effect hooks don't clutter SettingsPanel. */
function WclApiSection({ settings }: { settings: Settings }) {
  type Status = "unknown" | "testing" | "connected" | "error";
  const [status, setStatus] = useState<Status>("unknown");
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const id = settings.wcl_client_id ?? "";
  const secret = settings.wcl_client_secret ?? "";

  const runTest = async () => {
    if (!id.trim() || !secret.trim()) {
      setStatus("error");
      setStatusMsg("Enter both Client ID and Secret first");
      return;
    }
    setStatus("testing");
    setStatusMsg(null);
    try {
      const ok = await testWclCredentials(id, secret);
      setStatus(ok ? "connected" : "error");
      if (!ok) setStatusMsg("Token exchange succeeded but returned false");
    } catch (e) {
      setStatus("error");
      setStatusMsg(String(e));
    }
  };

  // Auto-test once on mount if creds are already saved. Subsequent edits
  // reset status to "unknown" so the user gets a manual re-test prompt.
  useEffect(() => {
    if (id && secret && status === "unknown") runTest();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <div className="border-t border-wcl-border mt-3 pt-3">
      <div className="text-q-gold font-bold text-[11px] uppercase tracking-widest mb-1">
        WCL API (optional)
      </div>
      <div className="text-q-muted text-[11px] leading-snug mb-2">
        Used by Raid mode for stable aggregates. M+ still reads the
        rendered character page (the API's M+ percentile is score-based,
        not the "Best %" parse shown on the site). Leave blank to scrape
        for both. To create a client:
      </div>
      <ol className="text-q-muted text-[11px] leading-snug mb-2 pl-4 list-decimal space-y-0.5">
        <li>
          Open{" "}
          <button
            type="button"
            className="text-q-blue underline cursor-pointer bg-transparent border-0 p-0"
            onClick={() =>
              openUrl("https://www.warcraftlogs.com/api/clients").catch(() => {})
            }
          >
            warcraftlogs.com/api/clients
          </button>
        </li>
        <li>
          Set <span className="text-white font-bold">Name</span> to:{" "}
          <code className="text-white">KeyPath Companion</code>
        </li>
        <li>
          Set <span className="text-white font-bold">Redirect URL</span> to:{" "}
          <code className="text-white">http://localhost</code>
        </li>
        <li>
          Leave <span className="text-white font-bold">Public Client</span> UNCHECKED
        </li>
        <li>Paste the resulting Client ID + Secret below</li>
      </ol>

      <Section label="Client ID">
        <TextInput
          value={id}
          onChange={(v) => {
            settingsStore.update({ wcl_client_id: v || undefined });
            setStatus("unknown");
          }}
          placeholder="e.g. 4a8f2e73-…"
        />
      </Section>
      <Section label="Client Secret">
        <TextInput
          value={secret}
          onChange={(v) => {
            settingsStore.update({ wcl_client_secret: v || undefined });
            setStatus("unknown");
          }}
          secret
          placeholder="kept local, never shared"
        />
      </Section>

      <div className="flex items-center gap-3 pt-2">
        <button
          type="button"
          onClick={runTest}
          disabled={status === "testing"}
          className="px-3 py-0.5 border border-wcl-border text-[11px]
                     font-bold cursor-pointer hover:bg-wcl-band
                     disabled:opacity-60 disabled:cursor-wait"
        >
          {status === "testing" ? "Testing…" : "Test connection"}
        </button>
        <div className="text-[11px]">
          Connected:{" "}
          {status === "connected" && (
            <span className="text-q-green font-bold">True</span>
          )}
          {status === "error" && (
            <span className="text-q-orange font-bold">False</span>
          )}
          {(status === "unknown" || status === "testing") && (
            <span className="text-q-muted font-bold">—</span>
          )}
        </div>
      </div>
      {statusMsg && (
        <div className="text-q-muted text-[10px] mt-1 break-words">
          {statusMsg}
        </div>
      )}
    </div>
  );
}

function Section({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex items-center gap-4 py-1">
      <div className="text-q-gold font-bold w-32">{label}</div>
      <div>{children}</div>
    </div>
  );
}

/**
 * Inline text/password input with the same navy+tan styling as the
 * number input. `secret` swaps to password type + reveal toggle so the
 * client secret can be shown on demand but doesn't default to plaintext
 * on screen.
 */
function TextInput({
  value, onChange, placeholder, secret,
}: {
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
  secret?: boolean;
}) {
  const [reveal, setReveal] = useState(false);
  // Outer wrapper is width-locked. When a reveal button is present, the
  // input shrinks to `flex-1` inside the same overall box so both
  // Client ID and Client Secret line up at identical total widths.
  return (
    <div className="inline-flex items-center bg-wcl-band border border-wcl-border w-52">
      <input
        type={secret && !reveal ? "password" : "text"}
        value={value}
        onChange={(e) => onChange(e.currentTarget.value)}
        placeholder={placeholder}
        spellCheck={false}
        autoComplete="off"
        autoCorrect="off"
        className="flex-1 min-w-0 bg-transparent text-white font-mono
                   text-[12px] px-2 py-0.5 outline-none
                   placeholder:text-[#555]"
      />
      {secret && (
        <button
          type="button"
          className="px-2 text-[11px] font-bold text-q-muted
                     hover:text-q-gold border-l border-wcl-border cursor-pointer
                     flex-none"
          onClick={() => setReveal((v) => !v)}
          title={reveal ? "Hide" : "Reveal"}
        >
          {reveal ? "🙈" : "👁"}
        </button>
      )}
    </div>
  );
}

/** Number input with explicit ▲▼ steppers. Native `<input type=number>`
 *  spinners would work too, but their styling is inconsistent across
 *  WebView2 versions — these buttons guarantee a consistent look. */
function NumberInput({
  value, min, max, step, onChange,
}: {
  value: number; min: number; max: number; step: number;
  onChange: (v: number) => void;
}) {
  const clamp = (v: number) =>
    Math.max(min, Math.min(max, Number(v.toFixed(step < 1 ? 2 : 0))));
  const display = step < 1 ? value.toFixed(1) : String(value);
  return (
    <div className="inline-flex items-center bg-wcl-band border border-wcl-border">
      <input
        type="number"
        value={display}
        min={min} max={max} step={step}
        onChange={(e) => {
          const v = parseFloat(e.currentTarget.value);
          if (Number.isFinite(v)) onChange(clamp(v));
        }}
        className="w-14 bg-transparent text-white font-mono
                   text-[12px] text-center outline-none
                   [appearance:textfield]
                   [&::-webkit-inner-spin-button]:appearance-none
                   [&::-webkit-outer-spin-button]:appearance-none"
      />
      <div className="flex flex-col border-l border-wcl-border">
        <button
          type="button"
          className="px-1 text-[10px] leading-none hover:text-q-gold cursor-pointer"
          onClick={() => onChange(clamp(value + step))}
        >
          ▲
        </button>
        <button
          type="button"
          className="px-1 text-[10px] leading-none hover:text-q-gold cursor-pointer border-t border-wcl-border"
          onClick={() => onChange(clamp(value - step))}
        >
          ▼
        </button>
      </div>
    </div>
  );
}

function Pill({
  left, right, value, values, onChange,
}: {
  left: string; right: string;
  value: string; values: [string, string];
  onChange: (v: string) => void;
}) {
  // Track 40px wide, 20px tall. Knob 16x16 with 2px padding on each side;
  // positions clamp to 2px (left state) and 40 - 16 - 2 = 22px (right).
  // Using explicit `left` instead of transform so the knob origin is
  // unambiguous — absolute-positioned children without `left` inherit
  // from the prev sibling's layout, which was why the knob rendered
  // outside the track previously.
  const isRight = value === values[1];
  return (
    <div className="flex items-center gap-2 text-[12px]">
      <button
        type="button"
        className={`cursor-pointer ${isRight ? "text-[#555]" : "text-white"}`}
        onClick={() => onChange(values[0])}
      >
        {left}
      </button>
      <button
        type="button"
        className="relative w-10 h-5 rounded-full cursor-pointer
                   overflow-hidden transition-colors"
        style={{ background: isRight ? "#305AB5" : "#262C3E" }}
        onClick={() => onChange(isRight ? values[0] : values[1])}
      >
        <span
          className="absolute rounded-full bg-[#E8E8E8] transition-[left]
                     duration-150 ease-out"
          style={{
            top: 2,
            left: isRight ? 22 : 2,
            width: 16,
            height: 16,
          }}
        />
      </button>
      <button
        type="button"
        className={`cursor-pointer ${isRight ? "text-white" : "text-[#555]"}`}
        onClick={() => onChange(values[1])}
      >
        {right}
      </button>
    </div>
  );
}
