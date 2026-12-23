import { useCallback, useEffect, useRef, useState } from "react";
import { mangaNovelSetRead, mangaNovels, type Manga, type NovelItem } from "../../api";
import { PendingBlock, type PendingTile } from "../../components/PendingBlock";
import { UndoToast } from "../../components/UndoToast";
import { useT } from "../../i18n";
import { novelDone, novelProgressText } from "../../lib/mangaNovel";
import { useNovelChapters } from "../../lib/useNovelChapters";
import { useNovelToast } from "./NovelProgress";

interface RowActions {
  onOpen: (anilistId: number) => void;
  onRead: (manga: Manga, number: string) => void;
  onAdvance: (item: NovelItem) => void;
}

/** One novel: its counter first, then the chapters left in the language it is read in. */
function NovelBlock({ item, version, onOpen, onRead, onAdvance }: { item: NovelItem; version: number } & RowActions) {
  const t = useT();
  const { manga, progress } = item;
  const { entries, load } = useNovelChapters(manga.id);
  // A chapter read elsewhere or the counter: the marks are read again, the list stays meanwhile.
  const shown = useRef(`${version}:${progress.read}`);
  useEffect(() => {
    const now = `${version}:${progress.read}`;
    if (shown.current === now) return;
    shown.current = now;
    void load();
  }, [version, progress.read, load]);
  const unread = entries.filter((e) => !e.read);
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
    ...unread.map(({ number }) => ({
      key: number,
      label: t("reader.chapter", { number }),
      actions: (
        <button
          type="button"
          className="btn btn-sm"
          aria-label={t("manga.home.readNext", { number })}
          onClick={() => onRead(manga, number)}
        >
          {t("manga.read")}
        </button>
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
        />
      ))}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </>
  );
}
