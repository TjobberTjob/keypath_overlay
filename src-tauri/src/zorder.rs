//! Smart always-on-top: keep the overlay above WoW, but let other apps
//! cover it when the user alt-tabs out to a browser / Discord / notes.
//!
//! Strategy: poll the foreground window every 250 ms. Flip the overlay's
//! `always_on_top` on when WoW (or the overlay itself) is foreground;
//! off when anything else is, so normal Windows z-order applies and the
//! user's active app stays visible.

#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
use tauri::{AppHandle, Manager};
#[cfg(windows)]
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
    IsWindowVisible,
};

#[cfg(windows)]
pub fn spawn(app: AppHandle) {
    thread::Builder::new()
        .name("wcl-zorder".into())
        .spawn(move || loop_controller(app))
        .expect("spawn zorder thread");
}

#[cfg(windows)]
fn loop_controller(app: AppHandle) {
    // Track desired state to avoid spamming set_always_on_top when nothing
    // changed — both for efficiency and to sidestep focus flicker some
    // WebView2 builds exhibit on rapid toggles.
    static DESIRED_TOP: AtomicBool = AtomicBool::new(true);

    loop {
        thread::sleep(Duration::from_millis(250));
        let Some(overlay) = app.get_webview_window("overlay") else { continue };
        if !overlay.is_visible().unwrap_or(false) {
            continue;
        }
        let overlay_hwnd_raw = overlay.hwnd().map(|h| h.0 as isize).unwrap_or(0);
        let wow_hwnd_raw = find_wow_window().map(|h| h.0 as isize);
        let fg_hwnd_raw = unsafe { GetForegroundWindow() }.0 as isize;

        // WoW foreground, our overlay foreground, or the user has no
        // active window → stay on top. Any other foreground → step down
        // so their app renders above us normally.
        let should_top = fg_hwnd_raw == 0
            || fg_hwnd_raw == overlay_hwnd_raw
            || Some(fg_hwnd_raw) == wow_hwnd_raw;

        if DESIRED_TOP.swap(should_top, Ordering::Relaxed) != should_top {
            let _ = overlay.set_always_on_top(should_top);
        }
    }
}

#[cfg(windows)]
fn find_wow_window() -> Option<HWND> {
    struct Found(Option<HWND>);
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let found = &mut *(lparam.0 as *mut Found);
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
            found.0 = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut found = Found(None);
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut _ as isize));
    }
    found.0
}

#[cfg(not(windows))]
pub fn spawn(_app: tauri::AppHandle) {
    // Non-Windows: the alwaysOnTop flag stays as-configured.
}
