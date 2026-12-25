import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import {
  mangaNovelProgress,
  mangaNovelSetRead,
  mangaNovelSetUnit,
  type Manga,
  type NovelProgress as Progress,
  type NovelUnit,
} from "../../api";
import { ProgressTrack } from "../../components/ProgressTrack";
import { UndoToast, type ToastContent } from "../../components/UndoToast";
import { useT } from "../../i18n";
import { novelDone, novelProgressText, parseNovelInput } from "../../lib/mangaNovel";
import "../../styles/manga-home.css";
import "../../styles/manga-novel.css";

/** Toast for a +1, shared by the detail panel and the pending list. */
export function useNovelToast() {
  const t = useT();
  const [toast, setToast] = useState<ToastContent | null>(null);
  const id = useRef(0);
  const show = (title: string, after: Progress, undo: () => void) =>
    setToast({
      id: ++id.current,
      message: t(after.unit === "volume" ? "manga.novel.readVolume" : "manga.novel.readChapter", { title, read: after.read }),
      actionLabel: t("manga.undo"),
      onAction: undo,
    });
  const fail = () =>
    setToast({ id: ++id.current, message: t("manga.novel.saveFailed"), actionLabel: t("reader.retry"), onAction: () => setToast(null) });
  return { toast, setToast, show, fail };
}

/** The counter of one novel: text, bar, +1, a typed number and the unit switch. */
export function NovelProgressPanel({
  manga,
  onComplete,
  onChanged,
  action,
  version,
}: {
  manga: Pick<Manga, "id" | "title" | "reading_status">;
  /** Marks the title Completed; offered, never done on its own. */
  onComplete: () => void;
  onChanged?: () => void;
  /** First among the controls: going on reading. */
  action?: ReactNode;
  /** Moves when the counter may have changed elsewhere; what is shown stays meanwhile. */
  version: number;
}) {
  const t = useT();
  const [progress, setProgress] = useState<Progress | null>(null);
  const [typed, setTyped] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { toast, setToast, show, fail } = useNovelToast();

  useEffect(() => {
    let cancelled = false;
    mangaNovelProgress(manga.id).then(
      (p) => !cancelled && setProgress(p),
      (err) => console.error("novel progress failed", err)
    );
    return () => {
      cancelled = true;
    };
  }, [manga.id, version]);

  const write = useCallback(
    async (value: number, withUndo: boolean) => {
      if (busy || !progress) return;
      const before = progress;
      setBusy(true);
      try {
        const after = await mangaNovelSetRead(manga.id, value);
        setProgress(after);
        onChanged?.();
        if (withUndo) {
          show(manga.title, after, () => {
            mangaNovelSetRead(manga.id, before.read)
              .then((p) => {
                setProgress(p);
                onChanged?.();
              })
              .catch((err) => console.error("novel undo failed", err));
          });
        }
      } catch (err) {
        console.error("novel progress not saved", err);
        fail();
      } finally {
        setBusy(false);
        setTyped(null);
      }
    },
    // `show`/`fail` only close over `t` and refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [busy, progress, manga.id, manga.title, onChanged, t]
  );

  async function chooseUnit(unit: NovelUnit) {
    if (!progress || progress.unit === unit) return;
    try {
      setProgress(await mangaNovelSetUnit(manga.id, unit));
    } catch (err) {
      console.error("novel unit not saved", err);
      fail();
    }
  }

  function commitTyped() {
    if (typed === null || !progress) return;
    const value = parseNovelInput(typed);
    if (value === null || value === progress.read) return setTyped(null);
    void write(value, true);
  }

  if (!progress) return null;
  const unitName = progress.unit === "volume" ? "Volume" : "Chapter";
  const done = novelDone(progress);
  return (
    <div className="novel-panel">
      <strong className="novel-text">{novelProgressText(t, progress)}</strong>
      {progress.total != null && (
        <ProgressTrack
          label={novelProgressText(t, progress)}
          value={Math.min(progress.read, progress.total)}
          max={progress.total}
        />
      )}
      <div className="novel-controls">
        {action}
        <button
          type="button"
          className={action ? "btn" : "btn btn-primary"}
          disabled={busy}
          aria-label={t(`manga.novel.plus${unitName}`)}
          onClick={() => void write(progress.read + 1, true)}
        >
          +1
        </button>
        <input
          className="novel-input"
          type="text"
          inputMode="numeric"
          aria-label={t(`manga.novel.value${unitName}`)}
          value={typed ?? String(progress.read)}
          onFocus={(e) => e.currentTarget.select()}
          onChange={(e) => setTyped(e.target.value)}
          onBlur={commitTyped}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") setTyped(null);
          }}
        />
        <div className="seg" role="group" aria-label={t("manga.novel.unitAria")}>
          {(["volume", "chapter"] as const).map((unit) => (
            <button
              key={unit}
              type="button"
              className={`seg-btn${progress.unit === unit ? " active" : ""}`}
              aria-pressed={progress.unit === unit}
              onClick={() => void chooseUnit(unit)}
            >
              {t(unit === "volume" ? "manga.novel.unitVolume" : "manga.novel.unitChapter")}
            </button>
          ))}
        </div>
      </div>
      {done && manga.reading_status !== "completed" && (
        <div className="novel-done" role="note">
          <span>{t("manga.novel.doneTitle")}</span>
          <button type="button" className="btn" onClick={onComplete}>
            {t("manga.novel.markCompleted")}
          </button>
        </div>
      )}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </div>
  );
}
