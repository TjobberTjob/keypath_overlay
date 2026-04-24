# WCL Hover — Rust / Tauri port

Rust + Tauri 2 rewrite of the Python/Tkinter overlay, sharing the in-game
addon (WCLHover.lua + ScreenGrid.lua) untouched. Same settings file path
and schema as the Python version — existing installs' window position,
filters, and mode carry over automatically.

## Stack

- **Backend**: Rust (tokio + rquest) — `src-tauri/src/`
  - `scoring.rs` — colour bands, weighted parse score, class/armor metadata
  - `config.rs` — settings I/O (`%APPDATA%\WCLHover\wcl_checker_settings.json`)
  - `wcl.rs` — WCL scraper with Chrome TLS impersonation via rquest + BoringSSL
  - `grid.rs` — screen-capture scanner (xcap) + addon pixel-grid decoder
  - `clipboard.rs` — arboard-based URL watcher
  - `fetcher.rs` — pool of 3 rquest workers that parse-fetch applicants
  - `keystrokes.rs` — Win32 `SendInput` flow for `/wcl accept` / `/wcl decline`
  - `state.rs` — shared AppState + backend-event channel
  - `lib.rs` — Tauri builder, commands, tray, event pump
- **Frontend**: React 19 + TypeScript + Tailwind — `src/`
  - `components/TitleBar.tsx` — drag handle, dropdowns, filter icons, gear
  - `components/RosterTable.tsx` — batch applicant table (QR mode)
  - `components/CharacterView.tsx` — single-character view (clipboard mode)
  - `components/ChecklistDropdown.tsx` — shared Armor / Class dropdown
  - `components/SettingsPanel.tsx` — inline gear panel (pause/source/order/poll)
  - `lib/store.ts` — overlay + settings stores with typed Tauri event bus
  - `lib/colors.ts` — TS mirror of `scoring.rs` bands
  - `lib/api.ts` — typed Tauri `invoke` wrappers
  - `lib/window.ts` — anchor-corner persistence

## One-time toolchain

If you've already got these, skip. Otherwise:

- **Rust** — `winget install Rustlang.Rustup` then `rustup default stable`
- **Node** — `winget install CoreyButler.NVMforWindows` then `nvm install lts`
- **MSVC Build Tools + Windows SDK** — `winget install Microsoft.VisualStudio.2022.BuildTools --override "--add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`
- **NASM** — `winget install NASM.NASM` (BoringSSL crypto asm)
- **LLVM / Clang** — `winget install LLVM.LLVM` (bindgen needs libclang)

`_env.bat` at the repo root activates the MSVC environment + adds the
NASM / LLVM / Node / Cargo dirs to PATH in one go:
```
_env.bat cargo build --release --features custom-protocol
```

## Build

```cmd
cd rs
npm install
npm run tauri build
```

Produces `src-tauri/target/release/wcl-checker.exe` (~22 MB) plus Windows
installers under `src-tauri/target/release/bundle/`.

## Dev

```cmd
npm run tauri dev
```

Runs Vite + Tauri with live reload.

## Smoke test without the addon

```cmd
python scripts/fake_grid.py --seconds 120
```

Draws a valid addon-style pixel grid in the top-left corner with two
synthetic applicants (tjruid + hipposlack). Launch the overlay alongside
to verify the scanner → fetcher → UI pipeline end-to-end.

## Settings

Same JSON schema as the Python version. Location: `%APPDATA%\WCLHover\wcl_checker_settings.json`.
Keys: `anchor`, `anchor_pos`, `mode`, `qr_poll_seconds`, `taskbar_mode`,
`roster_order`, `target_key`, `filter_bloodlust`, `filter_battleres`,
`armor_filter`, `class_filter`. Unknown keys round-trip via the serde
`extra` flatten, so a forward-version config doesn't lose fields on save.

## Event contract

| Event (Rust → JS) | Payload |
|---|---|
| `qr-list` | `string` (raw pipe-delimited roster) |
| `qr-row`  | `{ region, name, realm, data: ParseData \| null, err: string \| null }` |
| `qr-seen` | `null` — scanner heartbeat |
| `qr-gone` | `null` — locator missing for N scans |
| `char`    | `ParseData` — single clipboard fetch |
| `loading` | `{ region, realm, name, page_url }` |
| `error`   | `string` |

| Command (JS → Rust) |
|---|
| `get_settings` / `save_settings` |
| `set_monitoring(enabled)` |
| `set_mode(clipboard\|qr)` |
| `set_poll_interval(secs)` |
| `fetch_character(region, realm, name)` |
| `invite_applicant(applicantId)` |
| `decline_applicant(applicantId)` |
| `decline_all(applicantIds[])` |
| `save_overlay_position(x, y, anchor)` |
| `hide_overlay` / `show_overlay` |
