import { useCallback, useEffect, useRef, useState } from "react";
import { mangaNovelSetRead, mangaNovels, type Manga, type NovelItem } from "../../api";
import { PendingBlock, type PendingTile } from "../../components/PendingBlock";
import { UndoToast } from "../../components/UndoToast";
import { useT } from "../../i18n";
import { novelDone, novelProgressText } from "../../lib/mangaNovel";
import { reloadAsks } from "../../lib/novelChapterFeed";
import { chapterHeading } from "../../lib/novelChapters";
import { useNovelChapters } from "../../lib/useNovelChapters";
import { ChapterDownloadTag, ChapterTileActions, type Download, type TitleChapters } from "./ChapterDownloads";
import { useNovelToast } from "./NovelProgress";

interface RowActions {
  onOpen: (anilistId: number) => void;
  onRead: (manga: Manga, number: string) => void;
  onAdvance: (item: NovelItem) => void;
  onDownload: Download;
  /** What each novel shown has left, for whoever downloads several at once. */
  chapters: Map<number, TitleChapters>;
}

/** One novel: its counter first, then the chapters left in the language it is read in. */
function NovelBlock({
  item,
  version,
  onOpen,
  onRead,
  onAdvance,
  onDownload,
  chapters,
}: { item: NovelItem; version: number } & RowActions) {
  const t = useT();
  const { manga, progress } = item;
  const { entries, language, load } = useNovelChapters(manga.id);
  // A chapter read elsewhere or the counter: the marks are read again, the list stays meanwhile.
  const shown = useRef({ version, read: progress.read });
  useEffect(() => {
    const now = { version, read: progress.read };
    const asks = reloadAsks(shown.current, now);
    if (asks === null) return;
    shown.current = now;
    void load(asks);
  }, [version, progress.read, load]);
  const unread = entries.filter((e) => !e.read);
  useEffect(() => {
    chapters.set(manga.id, { manga, language, numbers: entries.filter((e) => !e.read).map((e) => e.number) });
    return () => void chapters.delete(manga.id);
  }, [chapters, manga, language, entries]);
  const tiles: PendingTile[] = [
    {
      key: "counter",
      label: novelProgressText(t, progress),
      actions: (
        <button
          type="button"
          className="btn btn-sm"
          aria-label={t(progress.unit === "volume" ? "manga.novel.plusVolume" : "manga.novel.plusChapter")}
          onClick={() => onAdvance(item)}
        >
          +1
        </button>
      ),
    },
    ...unread.map((entry) => ({
      key: entry.number,
      label: chapterHeading(entry) ?? t("reader.chapter", { number: entry.number }),
      tag: <ChapterDownloadTag mangaId={manga.id} number={entry.number} language={language} />,
      actions: (
        <ChapterTileActions
          manga={manga}
          number={entry.number}
          language={language}
          onRead={() => onRead(manga, entry.number)}
          onDownload={onDownload}
        />
      ),
    })),
  ];
  return (
    <PendingBlock
      id={manga.id}
      title={manga.title}
      coverUrl={manga.cover_url}
      count={unread.length ? t("manga.home.newCount", { count: unread.length }) : ""}
      onOpen={() => onOpen(manga.anilist_id)}
      tiles={tiles}
    />
  );
}

/** Pending: the novels being read, below the manga. */
export function NovelPendingList({
  version,
  onCount,
  onOpen,
  onRead,
  onDownload,
  chapters,
}: {
  version: number;
  onCount: (count: number) => void;
} & Omit<RowActions, "onAdvance">) {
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
      {items.length > 0 && <h3 className="section-title pending-novels-title">{t("manga.novel.pendingTitle")}</h3>}
      {items.map((item) => (
        <NovelBlock
          key={item.manga.id}
          item={item}
          version={version}
          onOpen={onOpen}
          onRead={onRead}
          onAdvance={(i) => void advance(i)}
          onDownload={onDownload}
          chapters={chapters}
        />
      ))}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </>
  );
}
