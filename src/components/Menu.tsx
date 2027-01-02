import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { computeMenuPosition, entryMenuIndex, nextMenuIndex } from "../lib/menuPlacement";
import { useBackLayer } from "../lib/backStack";

export interface MenuItem {
  label: string;
  onSelect: () => void;
  danger?: boolean;
  icon?: React.ReactNode;
  /** Small badge after the label. */
  hint?: string;
  /** `data-item`, for whoever has to find this entry. */
  id?: string;
}

/**
 * Overflow menu. The list is portalled to document.body with position:fixed,
 * so no ancestor's overflow/containment/transform can clip it.
 */
export function Menu({
  label,
  items,
  className = "",
  trigger,
  note,
  onOpen,
  disabled,
}: {
  label: string;
  items: MenuItem[];
  className?: string;
  /** Replaces the default dots button look; `className` is then used as is. */
  trigger?: React.ReactNode;
  /** Non-interactive line under the items (loading, nothing else available). */
  note?: string;
  /** Called each time the user opens the menu, to load lazy items. */
  onOpen?: () => void;
  disabled?: boolean;
}) {
  const [open, setOpen] = useState(false);
  // `mounted` outlives `open` by the exit animation, so the list can scale
  // out toward its button instead of vanishing. While it is leaving it is
  // inert (pointer-events:none in CSS) and `open` is already false.
  const [mounted, setMounted] = useState(false);
  const [pos, setPos] = useState<{ top: number; left: number; origin: string } | null>(null);
  const btnRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const close = useCallback((refocus: boolean) => {
    setOpen(false);
    if (refocus) btnRef.current?.focus();
  }, []);

  // Measure the (hidden) list once rendered, then place it.
  useLayoutEffect(() => {
    if (!open) return;
    setMounted(true);
    if (!btnRef.current || !listRef.current) return;
    const r = btnRef.current.getBoundingClientRect();
    // Layout size, not getBoundingClientRect: the list is mid scale-in here.
    const m = { width: listRef.current.offsetWidth, height: listRef.current.offsetHeight };
    const p = computeMenuPosition(
      r,
      { width: m.width, height: m.height },
      { width: window.innerWidth, height: window.innerHeight }
    );
    // Grow from the trigger: origin = the button's centre in the list's own
    // coordinates (so a menu flipped above/left of the button still scales
    // out of it).
    const ox = Math.round(r.left + r.width / 2 - p.left);
    const oy = Math.round(r.top + r.height / 2 - p.top);
    setPos({ top: p.top, left: p.left, origin: `${ox}px ${oy}px` });
  }, [open, mounted, items.length, note]);

  const show = () => {
    setOpen(true);
    onOpen?.();
  };

  const placed = pos !== null;
  // By entry, not by place: one arriving above must not take over the focused button.
  const keys = items.map((it) => it.id ?? `${it.label} ${it.hint ?? ""}`);
  // An entry that changes while open takes the focused button with it: the focus must go back in.
  const entries = keys.join("\n");
  useEffect(() => {
    if (!open || !placed || !mounted) return;
    const els = Array.from(listRef.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
    const first = entryMenuIndex(els.indexOf(document.activeElement as HTMLElement), els.length);
    if (first !== null) els[first].focus();
  }, [open, placed, mounted, entries]);

  // Safety net: if the exit animation never reports (e.g. animations
  // disabled), unmount anyway.
  useEffect(() => {
    if (open || !mounted) return;
    const id = window.setTimeout(() => {
      setMounted(false);
      setPos(null);
    }, 250);
    return () => window.clearTimeout(id);
  }, [open, mounted]);

  useEffect(() => {
    if (!open) return;
    function onDown(e: PointerEvent) {
      const n = e.target as Node;
      if (listRef.current?.contains(n) || btnRef.current?.contains(n)) return;
      close(false);
    }
    const onAway = () => close(false);
    document.addEventListener("pointerdown", onDown, true);
    window.addEventListener("scroll", onAway, true);
    window.addEventListener("resize", onAway);
    return () => {
      document.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("scroll", onAway, true);
      window.removeEventListener("resize", onAway);
    };
  }, [open, close]);
  useBackLayer(open, () => close(false));

  if (items.length === 0 && !note && !trigger) return null;

  function onListKeyDown(e: React.KeyboardEvent) {
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      close(true);
      return;
    }
    if (e.key === "Tab") {
      // The list hangs from the body: Tab has to go on from the button, not from the end of the page.
      close(true);
      return;
    }
    const els = Array.from(
      listRef.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []
    );
    const cur = els.indexOf(document.activeElement as HTMLElement);
    const next = nextMenuIndex(e.key, cur, els.length);
    if (next !== null) {
      e.preventDefault();
      els[next]?.focus();
    }
  }

  return (
    <>
      <button
        ref={btnRef}
        type="button"
        className={trigger ? className : `card-menu-btn ${className}`.trim()}
        aria-label={label}
        disabled={disabled}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={(e) => {
          e.stopPropagation();
          if (open) close(false);
          else show();
        }}
        onKeyDown={(e) => {
          // A closed menu has no use for Escape: it belongs to whatever is around.
          if (e.key !== "Escape" || open) e.stopPropagation();
          if (e.key === "ArrowDown" && !open) {
            e.preventDefault();
            show();
          } else if (e.key === "Escape" && open) {
            // Focus stays here while the items are still loading.
            e.preventDefault();
            close(false);
          } else if (e.key === "Tab" && open) {
            close(false);
          }
        }}
      >
        {trigger ?? <DotsIcon />}
      </button>
      {mounted &&
        createPortal(
          <div
            ref={listRef}
            className="menu-list"
            role="menu"
            aria-label={label}
            data-state={open ? "open" : "closed"}
            style={{
              top: pos?.top ?? 0,
              left: pos?.left ?? 0,
              visibility: pos ? "visible" : "hidden",
              transformOrigin: pos?.origin,
            }}
            onAnimationEnd={(e) => {
              if (!open && e.animationName.startsWith("menu-")) {
                setMounted(false);
                setPos(null);
              }
            }}
            onClick={(e) => e.stopPropagation()}
            onKeyDown={onListKeyDown}
          >
            {items.map((it, i) => (
              <Fragment key={keys[i]}>
                {/* What destroys sits apart from the rest. */}
                {it.danger && i > 0 && !items[i - 1].danger && <div className="menu-sep" role="separator" />}
                <button
                  type="button"
                  role="menuitem"
                  data-item={it.id}
                  tabIndex={-1}
                  className={`menu-item${it.danger ? " danger" : ""}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    close(true);
                    it.onSelect();
                  }}
                >
                  {it.icon && <span className="menu-item-icon">{it.icon}</span>}
                  {it.label}
                  {it.hint && <span className="menu-item-hint">{it.hint}</span>}
                </button>
              </Fragment>
            ))}
            {note && (
              <div className="menu-note" role="status">
                {note}
              </div>
            )}
          </div>,
          document.body
        )}
    </>
  );
}

export function DotsIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
      <circle cx="3" cy="8" r="1.4" />
      <circle cx="8" cy="8" r="1.4" />
      <circle cx="13" cy="8" r="1.4" />
    </svg>
  );
}
