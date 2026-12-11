import { useCallback, useEffect, useRef, useState } from "react";
import {
  mangaNovelProgress,
  mangaNovelSetRead,
  mangaNovelSetUnit,
  mangaNovels,
  type Manga,
  type NovelItem,
  type NovelProgress as Progress,
  type NovelUnit,
} from "../../api";
import { UndoToast, type ToastContent } from "../../components/UndoToast";
import { useT } from "../../i18n";
import { rememberCover } from "../../lib/coverOrigin";
import { novelDone, novelProgressText, parseNovelInput } from "../../lib/mangaNovel";
import { readFraction } from "../../lib/mangaProgress";
import { MangaCover } from "./MangaCover";
import "../../styles/manga-home.css";
import "../../styles/manga-novel.css";

/** Toast for a +1, shared by the detail panel and the pending list. */
function useNovelToast() {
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
}: {
  manga: Pick<Manga, "id" | "title" | "reading_status">;
  /** Marks the title Completed; offered, never done on its own. */
  onComplete: () => void;
  onChanged?: () => void;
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
  }, [manga.id]);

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
        <div
          className="mh-bar"
          role="progressbar"
          aria-valuemin={0}
          aria-valuemax={progress.total}
          aria-valuenow={Math.min(progress.read, progress.total)}
          aria-label={novelProgressText(t, progress)}
        >
          <span style={{ transform: `scaleX(${readFraction(progress.read, progress.total)})` }} />
        </div>
      )}
      <div className="novel-controls">
        <button
          type="button"
          className="btn btn-primary novel-plus"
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

/**
 * Novels being read, as compact rows under the manga pending list. A novel whose
 * counter reached the total has nothing left to read and is not listed.
 */
export function NovelPendingList({
  version,
  onOpen,
  onCount,
}: {
  version: number;
  onOpen: (anilistId: number) => void;
  onCount: (count: number) => void;
}) {
  const t = useT();
  const [items, setItems] = useState<NovelItem[]>([]);
  const { toast, setToast, show, fail } = useNovelToast();
  const busy = useRef(new Set<number>());
  const latest = useRef(0);
  const countRef = useRef(onCount);
  countRef.current = onCount;

  const load = useCallback(() => {
    const mine = ++latest.current;
    return mangaNovels().then(
      (list) => {
        if (mine !== latest.current) return;
        const rows = list.filter((n) => n.manga.reading_status === "reading" && !novelDone(n.progress));
        setItems(rows);
        countRef.current(rows.length);
      },
      (err) => {
        console.error("novels failed", err);
        if (mine === latest.current) countRef.current(0);
      }
    );
  }, []);
  useEffect(() => {
    void load();
  }, [load, version]);

  async function advance(item: NovelItem) {
    const { manga, progress } = item;
    if (busy.current.has(manga.id)) return;
    busy.current.add(manga.id);
    try {
      const after = await mangaNovelSetRead(manga.id, progress.read + 1);
      show(manga.title, after, () => {
        mangaNovelSetRead(manga.id, progress.read)
          .catch((err) => console.error("novel undo failed", err))
          .finally(load);
      });
      await load();
    } catch (err) {
      console.error("novel +1 failed", err);
      fail();
    } finally {
      busy.current.delete(manga.id);
    }
  }

  return (
    <>
      {!!items.length && (
        <>
          <div className="mh-section">
            <h2>{t("manga.novel.pendingTitle")}</h2>
          </div>
          <ul className="manga-rows">
            {items.map(({ manga, progress }) => (
              <li key={manga.id}>
                <button
                  type="button"
                  className="manga-row"
                  onClick={(e) => {
                    rememberCover(e.currentTarget.querySelector(".manga-cover"));
                    onOpen(manga.anilist_id);
                  }}
                >
                  <MangaCover url={manga.cover_url} title={manga.title} country={manga.country} format={manga.format} />
                  <span className="manga-row-text">
                    <strong>{manga.title}</strong>
                    <span className="manga-meta">{novelProgressText(t, progress)}</span>
                  </span>
                </button>
                <button
                  type="button"
                  className="btn manga-plus"
                  aria-label={t(progress.unit === "volume" ? "manga.novel.plusVolume" : "manga.novel.plusChapter")}
                  onClick={() => void advance({ manga, progress })}
                >
                  +1
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </>
  );
}
