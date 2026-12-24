import { useCallback, useEffect, useRef, useState } from "react";
import { mangaPending, mangaSetRead, type Manga, type PendingManga } from "../../api";
import { CheckMark } from "../../components/CheckMark";
import { PendingBlock, PendingList, PendingSort, pendingPlace, type PendingOrder } from "../../components/PendingBlock";
import { PendingSkeleton } from "../../components/Skeletons";
import { UndoToast, type ToastContent } from "../../components/UndoToast";
import { useT } from "../../i18n";
import { fadeAway } from "../../lib/fadeAway";
import { ChapterDownloadTag, ChapterTileActions, DownloadEachMenu, useDownloadMessage, type TitleChapters } from "./ChapterDownloads";
import { NovelPendingList } from "./NovelPending";
import "../../styles/manga-home.css";
import "../../styles/parity-pending.css";

const REMOVE_MS = 220;

/** Pendientes for manga: the anime blocks, with chapters in place of episodes. */
export function MangaPendingList({
  version,
  onOpen,
  onRead,
  onSearch,
  onChanged,
}: {
  version: number;
  onOpen: (anilistId: number) => void;
  onRead: (manga: Manga, number: string) => void;
  onSearch: () => void;
  onChanged: () => void;
}) {
  const t = useT();
  const [items, setItems] = useState<PendingManga[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  // null until the novel list has answered: emptiness is not decided before.
  const [novelCount, setNovelCount] = useState<number | null>(null);
  const [toast, setToast] = useState<ToastContent | null>(null);
  const toastId = useRef(0);
  const [sort, setSort] = useState<PendingOrder>("asc");
  /** The chapter being marked in each title, folding away meanwhile. */
  const [marking, setMarking] = useState<Map<number, string>>(new Map());
  const latest = useRef(0);
  const { message, download } = useDownloadMessage();
  /** The novels below, with the chapters left in the language each is read in. */
  const novels = useRef(new Map<number, TitleChapters>());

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

  /** Marks `number` and everything before it read; Undo leaves the title as it was. */
  async function mark(item: PendingManga, number: string, message: string) {
    const { manga, numbers } = item;
    if (marking.has(manga.id)) return;
    setMarking((prev) => new Map(prev).set(manga.id, number));
    const last = number === numbers[numbers.length - 1];
    const block = last ? document.querySelector<HTMLElement>(`[data-series="${manga.id}"]`) : null;
    const fold = block ? fadeAway(block, REMOVE_MS) : null;
    try {
      await Promise.all([
        mangaSetRead(manga.id, number, true),
        new Promise((resolve) => setTimeout(resolve, REMOVE_MS)),
      ]);
      await load();
      onChanged();
      setToast({
        id: ++toastId.current,
        message,
        actionLabel: t("manga.undo"),
        onAction: () => {
          mangaSetRead(manga.id, numbers[0], false)
            .catch((err) => console.error("manga undo failed", err))
            .finally(() => {
              void load();
              onChanged();
            });
        },
      });
    } catch (err) {
      console.error("manga mark read failed", err);
      setToast({
        id: ++toastId.current,
        message: t("manga.markFailed", { title: manga.title }),
        actionLabel: t("reader.retry"),
        onAction: () => void mark(item, number, message),
      });
    } finally {
      // A new chapter may have arrived meanwhile: the block then stays and must be unfolded.
      if (fold) requestAnimationFrame(() => requestAnimationFrame(() => fold.cancel()));
      setMarking((prev) => {
        const next = new Map(prev);
        next.delete(manga.id);
        return next;
      });
    }
  }

  const chapters = items?.reduce((n, i) => n + i.unread, 0) ?? 0;
  const sorted = [...(items ?? [])].sort((a, b) => (sort === "asc" ? a.unread - b.unread : b.unread - a.unread));

  return (
    <div className="page manga-pending-page">
      <div className="page-head">
        <h2 className="page-title">{t("nav.pending")}</h2>
        <span className="muted pending-head-count">
          {items && (chapters > 0 || !novelCount) ? t("manga.home.chaptersToRead", { count: chapters }) : ""}
        </span>
        <div className="spacer" />
        {(sorted.length > 0 || !!novelCount) && (
          <DownloadEachMenu
            titles={() => [...(items ?? []), ...novels.current.values()]}
            onDownload={download}
          />
        )}
        {sorted.length > 0 && (
          <PendingSort
            value={sort}
            onChange={setSort}
            fewest={t("manga.home.sortFewest")}
            most={t("manga.home.sortMost")}
          />
        )}
      </div>

      {message && (
        <p className="muted settings-msg" role="status">
          {message}
        </p>
      )}

      {!items ? (
        <PendingSkeleton />
      ) : failed && !items.length ? (
        <div className="empty" role="alert">
          {t("manga.loadFailed")}
          <div className="empty-actions">
            <button type="button" className="btn btn-primary" onClick={() => setAttempt((n) => n + 1)}>
              {t("reader.retry")}
            </button>
          </div>
        </div>
      ) : !items.length && novelCount === 0 ? (
        <div className="empty">
          {t("manga.nothingPending")}
          <br />
          {t("manga.home.emptyHint")}
          <div className="empty-actions">
            <button type="button" className="btn btn-primary" onClick={onSearch}>
              {t("manga.find")}
            </button>
          </div>
        </div>
      ) : (
        <PendingList order={sorted.map((i) => pendingPlace(i.manga.id, i.numbers.length))}>
          {sorted.map((item) => {
            const { manga, numbers, unread } = item;
            const current = marking.get(manga.id);
            const upTo = current === undefined ? -1 : numbers.indexOf(current);
            return (
              <PendingBlock
                key={manga.id}
                id={manga.id}
                title={manga.title}
                coverUrl={manga.cover_url}
                count={t("manga.home.newCount", { count: unread })}
                onOpen={() => onOpen(manga.anilist_id)}
                tiles={numbers.map((number, index) => ({
                  key: number,
                  label: t("reader.chapter", { number }),
                  removing: index <= upTo,
                  tag: <ChapterDownloadTag mangaId={manga.id} number={number} />,
                  actions: (
                    <>
                      <ChapterTileActions
                        manga={manga}
                        number={number}
                        onRead={() => onRead(manga, number)}
                        onDownload={download}
                      />
                      <button
                        type="button"
                        className={`check ${index <= upTo ? "on" : ""}`}
                        title={t("manga.markRead", { number })}
                        aria-label={t("manga.markRead", { number })}
                        onClick={() => void mark(item, number, t("manga.markedRead", { title: manga.title, number }))}
                      >
                        <CheckMark />
                      </button>
                    </>
                  ),
                }))}
                catchUp={{
                  label: t("manga.home.catchUp"),
                  aria: t("manga.home.catchUpLabel", { title: manga.title, count: unread }),
                  onClick: () =>
                    void mark(
                      item,
                      numbers[numbers.length - 1],
                      t("manga.home.caughtUp", { title: manga.title, count: unread })
                    ),
                }}
              />
            );
          })}
        </PendingList>
      )}
      <NovelPendingList
        version={version}
        onOpen={onOpen}
        onRead={onRead}
        onCount={setNovelCount}
        onDownload={download}
        chapters={novels.current}
      />
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </div>
  );
}
