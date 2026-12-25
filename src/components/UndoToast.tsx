import { useEffect, useRef, useState } from "react";
import { usePresence } from "../lib/usePresence";

export interface ToastContent {
  /** Changes with every new toast so the timer restarts. */
  id: number;
  message: string;
  /** Both or neither: without them the toast only informs. */
  actionLabel?: string;
  onAction?: () => void;
}

const EXIT_MS = 200;

/** Bottom-centred status toast with at most one action (Undo). `toast === null` hides it. */
export function UndoToast({
  toast,
  onClose,
  duration = 5000,
}: {
  toast: ToastContent | null;
  onClose: () => void;
  duration?: number;
}) {
  const last = useRef<ToastContent | null>(toast);
  if (toast) last.current = toast;
  const presence = usePresence(toast !== null, EXIT_MS);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  const id = toast?.id;
  // The timer waits while the pointer or keyboard focus is on the toast, so Undo stays reachable.
  const [held, setHeld] = useState(false);
  const used = useRef<number | null>(null);

  // A toast that goes away under the pointer never says that the pointer left it.
  useEffect(() => {
    if (presence === "hidden") setHeld(false);
  }, [presence]);

  useEffect(() => {
    if (id === undefined || held) return;
    const timer = setTimeout(() => closeRef.current(), duration);
    return () => clearTimeout(timer);
  }, [id, duration, held]);

  const shown = toast ?? last.current;
  return (
    <div className="toast-region" role="status">
      {shown && presence !== "hidden" && (
        <div
          className={`toast${presence === "leaving" ? " leaving" : ""}`}
          onMouseEnter={() => setHeld(true)}
          onMouseLeave={() => setHeld(false)}
          onFocus={() => setHeld(true)}
          onBlur={() => setHeld(false)}
        >
          <span className="toast-message">{shown.message}</span>
          {shown.onAction && (
            <button
              type="button"
              className="toast-action"
              onClick={() => {
                if (used.current === shown.id) return;
                used.current = shown.id;
                shown.onAction?.();
                onClose();
              }}
            >
              {shown.actionLabel}
            </button>
          )}
        </div>
      )}
    </div>
  );
}
