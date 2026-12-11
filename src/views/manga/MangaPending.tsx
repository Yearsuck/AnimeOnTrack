import { useCallback, useEffect, useRef, useState } from "react";
import { mangaPending, mangaSetRead, type Manga, type PendingManga } from "../../api";
import { UndoToast, type ToastContent } from "../../components/UndoToast";
import { useT } from "../../i18n";
import { collapseAway } from "../../lib/collapseAway";
import { rememberCover } from "../../lib/coverOrigin";
import { mangaFormat } from "../../lib/mangaFormat";
import { splitPending } from "../../lib/mangaHome";
import { readFraction } from "../../lib/mangaProgress";
import { MangaCover, MangaRowsSkeleton } from "./MangaCover";
import { NovelPendingList } from "./NovelProgress";
import "../../styles/manga-home.css";

/** Entrance staggers are capped so a long list never waits on its tail (8 x 30ms). */
const stagger = (i: number) => ({ "--i": Math.min(i, 8) }) as React.CSSProperties;
const coverOf = (el: HTMLElement) => el.querySelector(".manga-cover");

/** Followed manga with unread chapters: big cards first, then a compact list. */
export function MangaPendingList({
  version,
  onOpen,
  onRead,
  onSearch,
}: {
  version: number;
  onOpen: (anilistId: number) => void;
  onRead: (manga: Manga, number: string) => void;
  onSearch: () => void;
}) {
  const t = useT();
  const [items, setItems] = useState<PendingManga[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  // null until the novel list has answered: emptiness is not decided before.
  const [novelCount, setNovelCount] = useState<number | null>(null);
  const [toast, setToast] = useState<ToastContent | null>(null);
  const toastId = useRef(0);
  const busy = useRef(new Set<number>());
  const latest = useRef(0);

  // Only the newest answer counts: a slow older one must not bring a read row back.
  const load = useCallback(() => {
    const mine = ++latest.current;
    return mangaPending().then(
      (list) => {
        if (mine !== latest.current) return;
        setFailed(false);
        setItems(list);
      },
      (err) => {
        if (mine !== latest.current) return;
        console.error("manga pending failed", err);
        setFailed(true);
        setItems((prev) => prev ?? []);
      }
    );
  }, []);
  useEffect(() => {
    load();
  }, [load, version, attempt]);

  /** Marks the next chapter read at once (the card folds away or its count drops); Undo brings it back. */
  async function advance(item: PendingManga, row: HTMLElement | null) {
    const { manga, next_number } = item;
    if (busy.current.has(manga.id)) return;
    busy.current.add(manga.id);
    const gone = item.unread <= 1;
    const fold = gone && row ? collapseAway(row, 220) : null;
    if (!gone) {
      setItems((prev) => prev?.map((p) => (p.manga.id === manga.id ? { ...p, unread: p.unread - 1 } : p)) ?? prev);
    }
    try {
      await mangaSetRead(manga.id, next_number, true);
    } catch (err) {
      console.error("manga +1 failed", err);
      fold?.cancel();
      setItems((prev) => prev?.map((p) => (p.manga.id === manga.id ? item : p)) ?? prev);
      busy.current.delete(manga.id);
      setToast({
        id: ++toastId.current,
        message: t("manga.markFailed", { title: manga.title }),
        actionLabel: t("reader.retry"),
        onAction: () => void advance(item, null),
      });
      return;
    }
    if (fold) await fold.finished.catch(() => {});
    await load();
    // The row is gone by now; if it is not (stale or failed reload) it must not stay folded.
    if (fold) setTimeout(() => fold.cancel(), 60);
    busy.current.delete(manga.id);
    setToast({
      id: ++toastId.current,
      message: t("manga.markedRead", { title: manga.title, number: next_number }),
      actionLabel: t("manga.undo"),
      onAction: () => {
        // Put the row back before the round trip, then settle on the real state.
        setItems((prev) => {
          if (!prev || prev.some((p) => p.manga.id === manga.id)) return prev;
          return [item, ...prev];
        });
        mangaSetRead(manga.id, next_number, false)
          .catch((err) => console.error("manga undo failed", err))
          .finally(load);
      },
    });
  }

  if (!items) return <MangaRowsSkeleton label={t("common.loading")} />;
  if (failed && !items.length) {
    return (
      <div className="empty" role="alert">
        <p>{t("manga.loadFailed")}</p>
        <button type="button" className="btn btn-primary" onClick={() => setAttempt((n) => n + 1)}>
          {t("reader.retry")}
        </button>
      </div>
    );
  }

  const { hero, rest } = splitPending(items);
  return (
    <>
      {!items.length ? (
        novelCount === null || novelCount > 0 ? null : <div className="empty">
          <p>{t("manga.nothingPending")}</p>
          <button type="button" className="btn btn-primary" onClick={onSearch}>
            {t("manga.find")}
          </button>
        </div>
      ) : (
        <>
          <div className="mh-section">
            <h2>{t("manga.home.title")}</h2>
            <span className="manga-meta">{t("manga.home.count", { count: items.length })}</span>
          </div>
          <ul className="mh-hero">
            {hero.map((item, i) => {
              const { manga, next_number, unread, read_count, total } = item;
              const hasBar = total > 0;
              return (
                <li key={manga.id} className="mh-card manga-enter" style={stagger(i)}>
                  <button
                    type="button"
                    className="mh-cover"
                    aria-label={manga.title}
                    onClick={(e) => {
                      rememberCover(coverOf(e.currentTarget));
                      onOpen(manga.anilist_id);
                    }}
                  >
                    <MangaCover url={manga.cover_url} title={manga.title} country={manga.country} format={manga.format} />
                  </button>
                  <div className="mh-info">
                    <h3>{manga.title}</h3>
                    {hasBar && (
                      <div className="mh-bar" role="progressbar" aria-valuemin={0} aria-valuemax={total} aria-valuenow={read_count} aria-label={t("manga.home.readProgress", { read: read_count, total })}>
                        <span style={{ transform: `scaleX(${readFraction(read_count, total)})` }} />
                      </div>
                    )}
                    <span className="manga-meta">
                      {hasBar && `${t("manga.home.readProgress", { read: read_count, total })} · `}
                      <b className="mh-new">{t("manga.home.newCount", { count: unread })}</b>
                    </span>
                    <div className="mh-actions">
                      <button type="button" className="btn btn-primary manga-read" onClick={() => onRead(manga, next_number)}>
                        {t("manga.home.readNext", { number: next_number })}
                      </button>
                      <button
                        type="button"
                        className="btn manga-plus"
                        aria-label={t("manga.plusOne", { number: next_number })}
                        onClick={(e) => advance(item, e.currentTarget.closest("li"))}
                      >
                        +1
                      </button>
                    </div>
                  </div>
                </li>
              );
            })}
          </ul>

          {!!rest.length && (
            <>
              <div className="mh-section">
                <h2>{t("manga.home.rest")}</h2>
              </div>
              <ul className="manga-rows">
                {rest.map((item, i) => {
                  const { manga, next_number, unread } = item;
                  const format = mangaFormat(manga.country, manga.format);
                  return (
                    <li key={manga.id} className="manga-enter" style={stagger(i)}>
                      <button
                        type="button"
                        className="manga-row"
                        onClick={(e) => {
                          rememberCover(coverOf(e.currentTarget));
                          onOpen(manga.anilist_id);
                        }}
                      >
                        <MangaCover url={manga.cover_url} title={manga.title} format={manga.format} />
                        <span className="manga-row-text">
                          <strong>{manga.title}</strong>
                          <span className="manga-meta">
                            {format ? `${t(`manga.format.${format}`)} · ` : ""}
                            {t("manga.pendingLine", { number: next_number, count: unread })}
                          </span>
                        </span>
                      </button>
                      <button
                        type="button"
                        className="btn manga-plus"
                        aria-label={t("manga.plusOne", { number: next_number })}
                        onClick={(e) => advance(item, e.currentTarget.closest("li"))}
                      >
                        +1
                      </button>
                      <button type="button" className="btn btn-primary manga-read" onClick={() => onRead(manga, next_number)}>
                        {t("manga.read")}
                      </button>
                    </li>
                  );
                })}
              </ul>
            </>
          )}
        </>
      )}
      <NovelPendingList version={version} onOpen={onOpen} onCount={setNovelCount} />
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </>
  );
}
