//! WoW client interaction: focus the game window, then inject an
//! Enter → Ctrl+V → Enter sequence so the `/wcl accept <id>` /
//! `/wcl decline <id>` text in the clipboard lands in-game chat. Each
//! invite / decline has to be its own user-input event because
//! `C_LFGList.DeclineApplicant` is protected against bulk calls.

#[cfg(windows)]
use std::collections::VecDeque;
#[cfg(windows)]
use std::sync::Mutex;
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
use anyhow::{anyhow, Result};
#[cfg(windows)]
use arboard::Clipboard;
#[cfg(windows)]
use once_cell::sync::Lazy;
#[cfg(windows)]
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_RETURN, VK_V,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible,
    SetForegroundWindow,
};

#[cfg(windows)]
const KEYSTROKE_DELAY: Duration = Duration::from_millis(70);
#[cfg(windows)]
const FOCUS_SETTLE: Duration   = Duration::from_millis(120);
/// Gap between consecutive injected slash commands — WoW's chat pipeline
/// drops events if we fire faster than this.
#[cfg(windows)]
const QUEUE_GAP: Duration = Duration::from_millis(300);

/// Serialised worker queue so overlapping invite / decline calls don't
/// race on the clipboard or fire keystrokes before WoW's chat consumed
/// the previous one.
#[cfg(windows)]
static QUEUE: Lazy<Mutex<VecDeque<String>>> = Lazy::new(|| Mutex::new(VecDeque::new()));
#[cfg(windows)]
static WORKER: Lazy<Mutex<bool>> = Lazy::new(|| Mutex::new(false));

/// Public API — enqueue a slash command and ensure the worker is running.
#[cfg(windows)]
pub fn enqueue(cmd: String) -> Result<()> {
    QUEUE.lock().unwrap().push_back(cmd);
    let mut started = WORKER.lock().unwrap();
    if !*started {
        *started = true;
        thread::Builder::new()
            .name("wcl-keystrokes".into())
            .spawn(|| worker_loop())
            .map_err(|e| anyhow!("spawn keystroke worker: {e}"))?;
    }
    Ok(())
}

#[cfg(windows)]
fn worker_loop() {
    let mut clip = match Clipboard::new() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("keystroke worker: clipboard: {e}");
            *WORKER.lock().unwrap() = false;
            return;
        }
    };
    loop {
        let cmd = QUEUE.lock().unwrap().pop_front();
        let Some(cmd) = cmd else {
            // Queue drained — let the worker exit so subsequent bursts
            // can start cleanly after WoW's chat has quiesced.
            *WORKER.lock().unwrap() = false;
            return;
        };
        if let Err(e) = clip.set_text(cmd.clone()) {
            tracing::warn!("clipboard set_text: {e}");
            continue;
        }
        if let Err(e) = focus_wow_window() {
            tracing::debug!("focus wow: {e:?}");
        }
        thread::sleep(FOCUS_SETTLE);
        send_invite_sequence();
        thread::sleep(QUEUE_GAP);
    }
}

#[cfg(windows)]
fn send_invite_sequence() {
    // Enter (open chat box) → Ctrl+V (paste command) → Enter (send).
    // Deliberately no leading Escape — that closes PVEFrame/LFGListFrame.
    send_key(VK_RETURN, false);
    send_key(VK_RETURN, true);
    thread::sleep(KEYSTROKE_DELAY);
    send_key(VK_CONTROL, false);
    send_key(VK_V, false);
    send_key(VK_V, true);
    send_key(VK_CONTROL, true);
    thread::sleep(KEYSTROKE_DELAY);
    send_key(VK_RETURN, false);
    send_key(VK_RETURN, true);
}

#[cfg(windows)]
fn send_key(vk: VIRTUAL_KEY, up: bool) {
    let flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0,
            },
        },
    };
    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(windows)]
fn focus_wow_window() -> Result<()> {
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let target = &mut *(lparam.0 as *mut Option<HWND>);
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return BOOL(1);
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let got = GetWindowTextW(hwnd, &mut buf);
        if got <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&buf[..got as usize]).to_lowercase();
        if title.contains("world of warcraft") && IsWindowVisible(hwnd).as_bool() {
            *target = Some(hwnd);
            return BOOL(0); // stop enumeration
        }
        BOOL(1)
    }

    let mut target: Option<HWND> = None;
    unsafe {
        let lparam = LPARAM(&mut target as *mut _ as isize);
        let _ = EnumWindows(Some(cb), lparam);
        if let Some(hwnd) = target {
            let _ = SetForegroundWindow(hwnd);
            return Ok(());
        }
    }
    Err(anyhow!("WoW window not found"))
}

// Non-Windows stub — Linux/Mac can add their own implementations.
#[cfg(not(windows))]
pub fn enqueue(_cmd: String) -> anyhow::Result<()> {
    Err(anyhow::anyhow!("keystroke injection only implemented on Windows"))
}
