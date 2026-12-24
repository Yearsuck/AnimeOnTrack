import { useEffect, useMemo, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useT } from "../i18n";
import { isMobile } from "../lib/platform";

// Custom minimize / maximize-restore / close controls for the frameless
// window (the native title bar is disabled via `decorations: false` in
// tauri.conf.json, so these replace it). Dragging the window is handled
// separately by the `data-tauri-drag-region` attribute on the topbar.
//
// The maximize glyph flips to a "restore" (overlapping squares) icon while
// the window is maximized; state is kept in sync via the window's own resize
// event so it stays correct even when the OS maximizes the window some other
// way (double-click drag region, Win+Up, snapping).
export function WindowControls() {
  // No window chrome on phones (the OS owns the window).
  return isMobile ? null : <DesktopWindowControls />;
}

function DesktopWindowControls() {
  const t = useT();
  const win = useMemo(() => getCurrentWindow(), []);
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    let cancelled = false;
    win
      .isMaximized()
      .then((isMax) => {
        if (!cancelled) setMaximized(isMax);
      })
      .catch(() => {});

    const unlistenPromise = win.onResized(() => {
      win
        .isMaximized()
        .then((isMax) => {
          if (!cancelled) setMaximized(isMax);
        })
        .catch(() => {});
    });

    return () => {
      cancelled = true;
      unlistenPromise.then((fn) => fn()).catch(() => {});
    };
  }, [win]);

  return (
    <div className="win-controls">
      <button
        type="button"
        className="win-btn"
        aria-label={t("window.minimize")}
        onClick={() => win.minimize()}
      >
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
          <rect x="0" y="4.5" width="10" height="1" fill="currentColor" />
        </svg>
      </button>
      <button
        type="button"
        className="win-btn"
        aria-label={t(maximized ? "window.restore" : "window.maximize")}
        onClick={() => win.toggleMaximize()}
      >
        {maximized ? (
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
            <rect x="0.5" y="2.5" width="6" height="6" fill="none" stroke="currentColor" />
            <path d="M2.5 2.5V0.5H9.5V7.5H7.5" fill="none" stroke="currentColor" />
          </svg>
        ) : (
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
            <rect x="0.5" y="0.5" width="9" height="9" fill="none" stroke="currentColor" />
          </svg>
        )}
      </button>
      <button
        type="button"
        className="win-btn win-btn-close"
        aria-label={t("common.close")}
        onClick={() => win.close()}
      >
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
          <path d="M0.5 0.5L9.5 9.5M9.5 0.5L0.5 9.5" stroke="currentColor" />
        </svg>
      </button>
    </div>
  );
}
