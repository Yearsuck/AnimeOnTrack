import { useCallback, useRef, useState } from "react";
import { mangaUndoRead, type Marked } from "../api";
import { useT } from "../i18n";
import { reloadReadingDownloads } from "../lib/readingDownloads";
import type { ToastContent } from "./UndoToast";

/** How long an Undo stays. */
export const UNDO_MS = 10_000;

/**
 * The Undo offered after a mark that took several chapters of a manga or a novel. `onUndone` reads
 * the screen again.
 */
export function useMarkUndo(onUndone: () => void) {
  const t = useT();
  const [toast, setToast] = useState<ToastContent | null>(null);
  const id = useRef(0);
  const done = useRef(onUndone);
  done.current = onUndone;
  const close = useCallback(() => setToast(null), []);

  const show = useCallback((content: Omit<ToastContent, "id">) => setToast({ id: ++id.current, ...content }), []);

  /** Without a `message`, only a mark of more than one chapter is offered back. */
  const offer = useCallback(
    ({ changed, undo }: Marked, read: boolean, message?: string) => {
      // A later mark takes the earlier Undo with it: the backend would refuse it.
      if (changed <= 1 && !message) return setToast(null);
      show({
        message: message ?? t(read ? "manga.markedMany" : "manga.unmarkedMany", { count: changed }),
        actionLabel: t("manga.undo"),
        onAction: () => {
          mangaUndoRead(undo)
            .catch((err) => {
              console.error("manga undo failed", err);
              show({ message: t("manga.novel.saveFailed") });
            })
            .finally(() => {
              void reloadReadingDownloads();
              done.current();
            });
        },
      });
    },
    [show, t]
  );

  return { toast, offer, show, close };
}
