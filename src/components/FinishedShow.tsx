import { lazy, Suspense, useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useT } from "../i18n";
import type { FinishedShow as Show, Series } from "../types";
import { relatedToSheet, useAnimeSheet } from "../views/AnimeSheet";

const FinishedShowCard = lazy(() => import("./FinishedShowCard"));

/** `card` is null when the mark that ended the show has been taken back. */
interface ShowFinished {
  series_ids: number[];
  card: Show | null;
}

/** Waits for a show to end, wherever its last episode was marked, and shows its card once somebody
 *  is looking: the mark is often made in the player, with this window behind it. */
export function FinishedShow({ onOpenSeries, onChanged }: { onOpenSeries: (s: Series) => void; onChanged: () => void }) {
  const t = useT();
  const [show, setShow] = useState<Show | null>(null);
  const [looking, setLooking] = useState(() => document.hasFocus());
  // Here and not in the card, which is gone by the time the sheet of the next season opens.
  const sheet = useAnimeSheet({ onOpenSeries });

  useEffect(() => {
    const unlisten = listen<ShowFinished>("show-finished", ({ payload }) => {
      setLooking(document.hasFocus());
      setShow((now) => payload.card ?? (now && payload.series_ids.includes(now.series_id) ? null : now));
    });
    const look = () => setLooking(true);
    window.addEventListener("focus", look);
    window.addEventListener("pointerdown", look);
    return () => {
      void unlisten.then((off) => off());
      window.removeEventListener("focus", look);
      window.removeEventListener("pointerdown", look);
    };
  }, []);

  function openSequel(origin: Element) {
    const next = show?.sequel;
    if (!next) return;
    if (next.series) onOpenSeries(next.series);
    else void relatedToSheet(next).then((anime) => sheet.open(anime, origin));
  }

  const close = useCallback(() => setShow(null), []);
  const visible = looking ? show : null;
  return (
    <>
      {/* Always there: a region that arrives together with its text is not read out. */}
      <span className="sr-only" role="status">
        {visible && `${t("finished.title")}: ${visible.title}`}
      </span>
      {visible && (
        <Suspense fallback={null}>
          <FinishedShowCard
            key={visible.series_id}
            show={visible}
            onClose={close}
            onOpenSequel={openSequel}
            onChanged={onChanged}
          />
        </Suspense>
      )}
      {sheet.element}
    </>
  );
}
