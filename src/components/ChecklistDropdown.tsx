import { useEffect, useLayoutEffect, useRef, useState } from "react";

interface Props<T extends string> {
  label: string;
  options: readonly T[];
  labelFor?: (o: T) => string;
  /** Optional accent colour for a selected item — used by the Class
   *  dropdown to tint each entry with its WoW class colour. Unselected
   *  entries always render grey regardless. */
  colorFor?: (o: T) => string | undefined;
  selected: Set<T>;
  total: number;
  onToggle: (opt: T) => void;
}

/**
 * Borderless title-bar dropdown. Opens on click; closes on outside click
 * or Escape. Survives overlay content rebuilds because it's DOM-local to
 * the button — no geometry-triggered dismissal like the old Tk tk.Menu.
 */
export function ChecklistDropdown<T extends string>(props: Props<T>) {
  const [open, setOpen] = useState(false);
  const [maxHeight, setMaxHeight] = useState<number | undefined>(undefined);
  const wrapperRef = useRef<HTMLDivElement | null>(null);
  const buttonRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (!wrapperRef.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDocClick);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDocClick);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  // Cap the dropdown to whatever vertical space is available between the
  // button's bottom edge and the viewport's bottom edge. Never extends
  // the Tauri window — instead, scrolls internally when the option list
  // is longer than the available space.
  useLayoutEffect(() => {
    if (!open || !buttonRef.current) return;
    const btnRect = buttonRef.current.getBoundingClientRect();
    const available = window.innerHeight - btnRect.bottom - 8;
    setMaxHeight(Math.max(80, available));
  }, [open]);

  const full = props.selected.size === props.total;
  const active = !full;

  return (
    <div ref={wrapperRef} className="relative">
      <button
        ref={buttonRef}
        type="button"
        className={`font-ui text-[13px] font-bold cursor-pointer px-2
                    ${active ? "text-q-gold" : "text-q-muted"}
                    hover:text-q-gold transition-colors`}
        onClick={() => setOpen((v) => !v)}
      >
        {props.label} ▾
      </button>
      {open && (
        <div
          className="absolute right-0 top-full mt-1 z-50
                     bg-wcl-bg border border-wcl-border
                     shadow-lg py-1 min-w-[160px] overflow-y-auto wcl-scroll"
          style={maxHeight ? { maxHeight } : undefined}
        >
          {props.options.map((opt) => {
            const on = props.selected.has(opt);
            const accent = on ? (props.colorFor?.(opt) ?? "#FFFFFF") : "#555";
            return (
              <button
                key={opt}
                type="button"
                className="block w-full text-left px-3 py-1 font-ui
                           text-[13px] font-bold cursor-pointer hover:bg-wcl-band"
                style={{ color: accent }}
                onClick={() => props.onToggle(opt)}
              >
                {props.labelFor ? props.labelFor(opt) : opt}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
