import { useCallback, useEffect, useRef, useState } from "react";
import { mangaPending, mangaSetRead, type Manga, type PendingManga } from "../../api";
import { UndoToast, type ToastContent } from "../../components/UndoToast";
import { useT } from "../../i18n";
import { ProgressTrack } from "../../components/ProgressTrack";
import { collapseAway } from "../../lib/collapseAway";
import { rememberCover } from "../../lib/coverOrigin";
import { mangaFormat } from "../../lib/mangaFormat";
import { MangaCover } from "./MangaCover";
import { NovelPendingList } from "./NovelProgress";
import "../../styles/manga-home.css";
import "../../styles/parity-pending.css";

const coverOf = (el: HTMLElement) => el.querySelector(".manga-cover");

/** Followed manga with unread chapters: one block per title, same shell as the anime Pendientes. */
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

  const shell = (body: React.ReactNode) => (
    <div className="page manga-pending-page">
      <div className="page-head">
        <h2 className="page-title">{t("nav.pending")}</h2>
        <span className="muted pending-head-count">{items?.length ? t("manga.home.count", { count: items.length }) : ""}</span>
        <div className="spacer" />
      </div>
      {body}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </div>
  );

  if (!items) {
    return shell(
      <div role="status" aria-label={t("common.loading")} aria-busy="true">
        {[0, 1, 2].map((i) => (
          <div className="series-block pending-block" key={i} aria-hidden="true">
            <div className="skeleton pending-skeleton-thumb" />
            <div className="pending-skeleton-body">
              <div className="skeleton skeleton-title" />
              <div className="skeleton skeleton-text" />
              <div className="skeleton skeleton-text" />
            </div>
          </div>
        ))}
      </div>
    );
  }
  if (failed && !items.length) {
    return shell(
      <div className="empty" role="alert">
        <p>{t("manga.loadFailed")}</p>
        <button type="button" className="btn btn-primary" onClick={() => setAttempt((n) => n + 1)}>
          {t("reader.retry")}
        </button>
      </div>
    );
  }

  return shell(
    <>
      {!items.length ? (
        novelCount === null || novelCount > 0 ? null : <div className="empty">
          <p>{t("manga.nothingPending")}</p>
          <button type="button" className="btn btn-primary" onClick={onSearch}>
            {t("manga.find")}
          </button>
        </div>
      ) : (
        items.map((item) => {
          const { manga, next_number, unread, read_count, total } = item;
          const hasBar = total > 0;
          const format = mangaFormat(manga.country, manga.format);
          const open = (el: HTMLElement) => {
            rememberCover(coverOf(el.closest<HTMLElement>(".pending-block") ?? el));
            onOpen(manga.anilist_id);
          };
          const meta = [
            format ? t(`manga.format.${format}`) : "",
            hasBar ? t("manga.home.readProgress", { read: read_count, total }) : "",
          ]
            .filter(Boolean)
            .join(" · ");
          return (
            <div key={manga.id} className="series-block pending-block">
              {/* Mouse shortcut only; the title button is the keyboard path. */}
              <div className="pending-thumb clickable" aria-hidden="true" onClick={(e) => open(e.currentTarget)}>
                <MangaCover url={manga.cover_url} title={manga.title} country={manga.country} format={manga.format} />
              </div>
              <div className="pending-main">
                <button type="button" className="pending-head" onClick={(e) => open(e.currentTarget)}>
                  <span className="pending-title">{manga.title}</span>
                  <span className="pending-count">{t("manga.home.newCount", { count: unread })}</span>
                </button>
                {meta && <span className="muted text-sm pending-meta">{meta}</span>}
                {hasBar && (
                  <ProgressTrack
                    className="pending-progress"
                    label={t("manga.home.readProgress", { read: read_count, total })}
                    value={read_count}
                    max={total}
                  />
                )}
                <div className="pending-eps">
                  <div className="ep-item">
                    <div className="ep-item-content">
                      <div className="ep-row">
                        <span className="ep-label">{t("manga.chPill", { number: next_number })}</span>
                        <div className="ep-actions">
                          <button
                            type="button"
                            className="btn btn-sm"
                            aria-label={t("manga.plusOne", { number: next_number })}
                            onClick={(e) => advance(item, e.currentTarget.closest<HTMLElement>(".pending-block"))}
                          >
                            +1
                          </button>
                          <button
                            type="button"
                            className="btn btn-sm btn-primary"
                            aria-label={t("manga.home.readNext", { number: next_number })}
                            onClick={() => onRead(manga, next_number)}
                          >
                            {t("manga.read")}
                          </button>
                        </div>
                      </div>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          );
        })
      )}
      <div className="pending-novels">
        <NovelPendingList version={version} onOpen={onOpen} onCount={setNovelCount} />
      </div>
    </>
  );
}
