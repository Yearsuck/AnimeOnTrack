import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { addTitles, type LibraryImportReport, type ListTitle } from "../api";
import { useT } from "../i18n";
import { useBackLayer } from "../lib/backStack";
import { useFocusTrap } from "../lib/useFocusTrap";
import { Starter } from "./Starter";

/** "What have you already seen?" again, over any screen, for those already using the app. */
export function StarterOverlay({
  onClose,
  onAdded,
}: {
  onClose: () => void;
  onAdded: (report: LibraryImportReport) => void;
}) {
  const t = useT();
  const ref = useRef<HTMLDivElement>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [marks, setMarks] = useState(0);
  // Escape or back with marks not saved: said once, and the next one leaves.
  const [warned, setWarned] = useState(false);
  // Also when a save starts or ends: it may have failed.
  const onMarks = useCallback((count: number) => {
    setMarks(count);
    setWarned(false);
  }, []);

  function leave() {
    if (marks > 0 && !warned) setWarned(true);
    else onClose();
  }
  // Two layers, because the back button uses up the one it closes.
  useBackLayer(!warned, leave);
  useBackLayer(warned, onClose);
  // The screen behind listens for keys on `window`: none may reach it. Before the focus trap, which
  // must not see the Escape that empties the search box.
  useEffect(() => {
    const keep = (e: KeyboardEvent) => {
      e.stopPropagation();
      const box = e.target;
      if (e.key === "Escape" && box instanceof HTMLInputElement && box.type === "search" && box.value) {
        e.stopImmediatePropagation();
      }
    };
    document.addEventListener("keydown", keep);
    return () => document.removeEventListener("keydown", keep);
  }, []);
  useFocusTrap(true, ref, { onEscape: leave });

  async function save(titles: ListTitle[]) {
    setFailed(null);
    try {
      onAdded(await addTitles(titles));
      onClose();
    } catch (e) {
      setFailed(t("starter.saveFailed", { detail: String(e) }));
    }
  }

  const error = warned
    ? { message: t("starter.unsaved"), actionLabel: t("starter.leave"), onAction: onClose }
    : failed
      ? { message: failed }
      : null;
  return createPortal(
    <div ref={ref} className="starter-overlay" role="dialog" aria-modal="true" aria-label={t("starter.title")}>
      <Starter onSave={save} onSkip={onClose} onMarks={onMarks} error={error} />
    </div>,
    document.body
  );
}
