"""Smoke-test helper: draws a WCL addon-style pixel grid in the top-left of
the screen so the Rust scanner can decode it without an actual WoW client.

Usage:
    python fake_grid.py                  # 2 synthetic applicants
    python fake_grid.py --cell 8         # bump cell size
    python fake_grid.py --seconds 90     # keep the window up for N seconds

Requires: pillow  (pip install pillow)
"""

import argparse
import time
import tkinter as tk
from itertools import count

try:
    # DPI awareness so our 4-pixel cells really are 4 pixels.
    import ctypes
    ctypes.windll.shcore.SetProcessDpiAwareness(2)
except Exception:
    try:
        ctypes.windll.user32.SetProcessDPIAware()
    except Exception:
        pass

GRID_COLS = 32
LOCATOR = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 0, 255)]

# Two canned applicants — one with an applicant_id (so the invite/decline
# row buttons render), one leader-only search result. Classes chosen so
# the default filters show them both.
FAKE_PAYLOAD = (
    "WCL:eu|tjruid|twistingnether|DRUID|1001|2450|13|DAMAGER|658"
    ";eu|hipposlack|ysondre|WARLOCK||2810|13||672"
)


def rgb_cells(payload: str):
    """Yield (col, row, (R, G, B)) for every cell to draw."""
    # Row 0 cells 0..3: locator.
    for i, (r, g, b) in enumerate(LOCATOR):
        yield i, 0, (r, g, b)
    length = len(payload)
    hi = length // 256
    lo = length % 256
    seq = next(_seq) & 0xFF
    yield 4, 0, (hi, 0, 0)
    yield 5, 0, (lo, 0, 0)
    yield 6, 0, (seq, 0, 0)

    # Data cells — 3 bytes per pixel.
    data = payload.encode("utf-8")
    pixels = (len(data) + 2) // 3
    for p in range(pixels):
        col = p % GRID_COLS
        row = 1 + p // GRID_COLS
        b1 = data[p * 3]     if p * 3     < len(data) else 0
        b2 = data[p * 3 + 1] if p * 3 + 1 < len(data) else 0
        b3 = data[p * 3 + 2] if p * 3 + 2 < len(data) else 0
        yield col, row, (b1, b2, b3)


_seq = count(1)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--cell", type=int, default=4, help="cell size in px")
    ap.add_argument("--seconds", type=int, default=60)
    ap.add_argument("--payload", default=FAKE_PAYLOAD)
    args = ap.parse_args()

    root = tk.Tk()
    root.overrideredirect(True)
    root.wm_attributes("-topmost", True)
    root.geometry(f"+0+0")
    canvas = tk.Canvas(
        root, width=GRID_COLS * args.cell,
        height=20 * args.cell, bg="#000000", highlightthickness=0,
    )
    canvas.pack()

    def redraw():
        canvas.delete("all")
        for col, row, (r, g, b) in rgb_cells(args.payload):
            x0 = col * args.cell
            y0 = row * args.cell
            canvas.create_rectangle(
                x0, y0, x0 + args.cell, y0 + args.cell,
                fill=f"#{r:02x}{g:02x}{b:02x}", outline="",
            )

    # Re-draw every 500 ms so the seq byte increments — mirrors what the
    # addon does when the in-game roster actually changes.
    deadline = time.time() + args.seconds
    def tick():
        redraw()
        if time.time() < deadline:
            root.after(500, tick)
        else:
            root.destroy()
    tick()
    root.mainloop()


if __name__ == "__main__":
    main()
