//! Screen-grid scanner. The addon draws a block of coloured cells at the
//! top-left of the WoW client; this loop captures that patch, finds the
//! 4-cell locator, decodes the header (length + seq) and payload bytes.
//!
//! Protocol (RGB-packed):
//!   Row 0 cells 0..3 = locator RED/GREEN/BLUE/MAGENTA
//!   Row 0 cell  4    = length high byte (R channel)
//!   Row 0 cell  5    = length low byte  (R channel)
//!   Row 0 cell  6    = sequence id
//!   Rows 1..         = payload bytes, 3 per pixel packed into (R,G,B)
//!
//! Restricting capture to a 512x512 top-left patch keeps per-tick cost
//! <2 ms even at 2 Hz (the Python `mss`-based version did the same).

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use image::RgbaImage;
use xcap::Monitor;

use crate::state::{AppState, BackendEvent};

/// Cells within this tolerance of the locator colours count as a match.
/// 48 covers anti-aliased edges + DWM colour-space jitter while still
/// rejecting coincidental reds/greens in Blizzard UI textures.
const TOL: i16 = 48;
const SCAN_W: u32 = 512;
const SCAN_H: u32 = 512;
const GRID_COLS: u32 = 32;
const MAX_PAYLOAD: u32 = 4096;
const GONE_AFTER_MISSES: u32 = 2;

/// Locator RGB sequence — unlikely to ever appear in Blizzard's UI art.
const LOC: [(u8, u8, u8); 4] = [
    (255, 0, 0),
    (0, 255, 0),
    (0, 0, 255),
    (255, 0, 255),
];

/// Entry point: spawn the scanner thread. Blocking `sct.capture()` calls
/// live on a dedicated OS thread so they can't stall the tokio runtime.
pub fn spawn(state: Arc<AppState>) {
    thread::Builder::new()
        .name("wcl-grid-scanner".into())
        .spawn(move || scanner_loop(state))
        .expect("spawn grid scanner thread");
}

fn scanner_loop(state: Arc<AppState>) {
    let mut last_seq: Option<u8> = None;
    let mut misses: u32 = 0;
    let mut was_active = false;

    loop {
        let poll = *state.qr_poll_seconds.lock().unwrap();
        let sleep = Duration::from_millis((poll * 1000.0).max(50.0) as u64);
        let active = state.monitoring_enabled.load(Ordering::Relaxed)
            && state.is_qr_mode();

        if !active {
            was_active = false;
            thread::sleep(sleep);
            continue;
        }

        // Just resumed after a pause / mode flip: clear any cached seq
        // so the NEXT successful decode re-emits the current payload as
        // a fresh QrList. Without this the overlay would only reappear
        // once an applicant joined / left.
        if !was_active {
            last_seq = None;
            misses = 0;
            was_active = true;
        }

        match scan_once(&mut last_seq, &state) {
            Ok(ScanOutcome::NewPayload(s)) => {
                misses = 0;
                state.emit(BackendEvent::QrList(s));
            }
            Ok(ScanOutcome::SameSeq) => {
                misses = 0;
                state.emit(BackendEvent::QrSeen);
            }
            Ok(ScanOutcome::Missing) => {
                misses += 1;
                if misses == GONE_AFTER_MISSES {
                    last_seq = None;
                    state.emit(BackendEvent::QrGone);
                }
            }
            Err(e) => {
                // Capture failures are usually transient (screen-lock, RDP
                // switch). Don't spam the UI — just log and keep scanning.
                tracing::debug!("grid scan error: {e:?}");
            }
        }

        thread::sleep(sleep);
    }
}

enum ScanOutcome {
    NewPayload(String),
    SameSeq,
    Missing,
}

fn scan_once(last_seq: &mut Option<u8>, state: &AppState) -> Result<ScanOutcome> {
    let monitors = Monitor::all().context("enumerate monitors")?;
    let primary = monitors.first().context("no monitors found")?;
    let full = primary.capture_image().context("capture primary monitor")?;

    // Crop to the top-left SCAN_W x SCAN_H. xcap returns an RgbaImage so
    // image::SubImage gives us a zero-copy view.
    let w = full.width().min(SCAN_W);
    let h = full.height().min(SCAN_H);
    let patch = image::imageops::crop_imm(&full, 0, 0, w, h).to_image();

    let Some(loc) = find_locator(&patch) else {
        return Ok(ScanOutcome::Missing);
    };
    let (cell, x0, y0) = loc;

    // Header sample coordinates (cell-centre pixels).
    let sample_r = |col: u32, row: u32| -> Option<u8> {
        let cx = x0 + col * cell + cell / 2;
        let cy = y0 + row * cell + cell / 2;
        if cx >= patch.width() || cy >= patch.height() {
            return None;
        }
        Some(patch.get_pixel(cx, cy).0[0])
    };

    let Some(lo_hi) = sample_r(4, 0) else { return Ok(ScanOutcome::Missing) };
    let Some(lo_lo) = sample_r(5, 0) else { return Ok(ScanOutcome::Missing) };
    let Some(seq) = sample_r(6, 0) else { return Ok(ScanOutcome::Missing) };

    let length = (u32::from(lo_hi) << 8) | u32::from(lo_lo);
    if length > MAX_PAYLOAD {
        return Ok(ScanOutcome::Missing);
    }

    if *last_seq == Some(seq) {
        return Ok(ScanOutcome::SameSeq);
    }

    // Data cells: rows 1+, 3 bytes per pixel.
    let pixels_needed = (length + 2) / 3;
    let mut bytes: Vec<u8> = Vec::with_capacity(length as usize);
    for p in 0..pixels_needed {
        let col = p % GRID_COLS;
        let row = 1 + p / GRID_COLS;
        let cx = x0 + col * cell + cell / 2;
        let cy = y0 + row * cell + cell / 2;
        if cx >= patch.width() || cy >= patch.height() {
            return Ok(ScanOutcome::Missing);
        }
        let px = patch.get_pixel(cx, cy).0;
        bytes.extend_from_slice(&px[..3]);
    }
    bytes.truncate(length as usize);

    let Ok(payload) = String::from_utf8(bytes) else {
        return Ok(ScanOutcome::Missing);
    };
    const PREFIX: &str = "WCL:";
    let Some(body) = payload.strip_prefix(PREFIX) else {
        return Ok(ScanOutcome::Missing);
    };

    // Push the addon-reported target keystone up through AppState so the
    // UI can re-colour the key-level cells as soon as parses land.
    if let Some(target) = extract_first_target(body) {
        let mut tgt = state.target_key.lock().unwrap();
        *tgt = Some(target);
    }

    *last_seq = Some(seq);
    Ok(ScanOutcome::NewPayload(body.to_string()))
}

/// Find the locator by scanning rows of a red mask. Matches the Python
/// `_find_locator` strategy: first row containing any red, find a run of
/// red pixels, measure cell width from that run, spot-check the next
/// three cells for green/blue/magenta.
fn find_locator(img: &RgbaImage) -> Option<(u32, u32, u32)> {
    let w = img.width();
    let h = img.height();
    let match_rgb = |px: &[u8; 4], tgt: (u8, u8, u8)| -> bool {
        let (tr, tg, tb) = tgt;
        let dr = px[0] as i16 - tr as i16;
        let dg = px[1] as i16 - tg as i16;
        let db = px[2] as i16 - tb as i16;
        dr.abs() <= TOL && dg.abs() <= TOL && db.abs() <= TOL
    };
    let is_red = |x: u32, y: u32| match_rgb(&img.get_pixel(x, y).0, LOC[0]);

    // Stride through candidate rows; cells are >=3 px tall, so step 2
    // can't skip over a locator row.
    let mut y = 0u32;
    while y < h {
        // Quick reject — skip entire empty row.
        let mut x = 0u32;
        while x < w && !is_red(x, y) {
            x += 1;
        }
        if x < w {
            // Measure the red run starting at x.
            let red_start = x;
            while x < w && is_red(x, y) {
                x += 1;
            }
            let run = x - red_start;
            if (3..=40).contains(&run) {
                let cell = run;
                let mut ok = true;
                for (i, tgt) in LOC.iter().enumerate().skip(1) {
                    let cx = red_start + (i as u32) * cell + cell / 2;
                    let cy = y;
                    if cx >= w || cy >= h {
                        ok = false;
                        break;
                    }
                    if !match_rgb(&img.get_pixel(cx, cy).0, *tgt) {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    // Vertical confirmation: red cell's vertical middle
                    // should still be red.
                    let cy = y + cell / 2;
                    let cx = red_start + cell / 2;
                    if cy < h && is_red(cx, cy) {
                        return Some((cell, red_start, y));
                    }
                }
            }
        }
        y += 2;
    }
    None
}

/// Peek at the 7th pipe-field of the first entry (per-listing target key)
/// so the UI can start applying the right colour scheme immediately.
fn extract_first_target(body: &str) -> Option<i32> {
    let first_entry = body.split(';').next()?;
    let fields: Vec<&str> = first_entry.split('|').collect();
    if fields.len() < 7 {
        return None;
    }
    fields[6].trim().parse::<i32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locator_search_returns_cell_size_and_origin() {
        // Synthesise a 4-cell locator at (10, 6) with cell size 5 px.
        let mut img = RgbaImage::from_pixel(64, 64, image::Rgba([0, 0, 0, 255]));
        let draw_cell = |img: &mut RgbaImage, cx: u32, cy: u32, size: u32, rgb: (u8, u8, u8)| {
            for dy in 0..size {
                for dx in 0..size {
                    img.put_pixel(cx + dx, cy + dy, image::Rgba([rgb.0, rgb.1, rgb.2, 255]));
                }
            }
        };
        let size = 5;
        let (x, y) = (10, 6);
        for (i, rgb) in LOC.iter().enumerate() {
            draw_cell(&mut img, x + i as u32 * size, y, size, *rgb);
        }
        let found = find_locator(&img).expect("locator found");
        assert_eq!(found, (size, x, y));
    }

    #[test]
    fn locator_search_returns_none_on_blank() {
        let img = RgbaImage::from_pixel(64, 64, image::Rgba([0, 0, 0, 255]));
        assert!(find_locator(&img).is_none());
    }
}
