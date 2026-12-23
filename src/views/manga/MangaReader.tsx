import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  mangaChapterPage,
  mangaChapterPageCount,
  mangaChapters,
  mangaGetLanguages,
  mangaLastPage,
  mangaSetPage,
  mangaSetRead,
  openEpisode,
  type Chapter,
  type Manga,
} from "../../api";
import { useT } from "../../i18n";
import { useBackLayer } from "../../lib/backStack";
import {
  chapterAfter,
  chapterList,
  parseLanguages,
  readableRows,
  rowSource,
  sourceName,
} from "../../lib/mangaChapters";
import { samePlace } from "../../lib/reader";
import { loadPrefs, savePrefs } from "../../lib/readerPrefs";
import { Reader } from "../Reader";
import "../../styles/reader.css";

interface Loaded {
  chapters: Chapter[];
  read: string[];
  languages: string[];
}

/** Pages of the next chapter fetched while the current one ends. */
const NEXT_PAGES = 3;

const label = (c: Chapter) => `${c.language.toUpperCase()} · ${sourceName(c.source)}`;

/** Connects the reader to the stored chapters of one manga. */
export function MangaReader({
  manga,
  number,
  onClose,
  onChanged,
}: {
  manga: Manga;
  number: string;
  onClose: () => void;
  onChanged: () => void;
}) {
  const t = useT();
  const prefsKey = String(manga.anilist_id);
  const [data, setData] = useState<Loaded | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  /** Chapter on screen and the page it opens at; changes only once both are known. */
  const [at, setAt] = useState<{ number: string; page: number } | null>(null);
  const [preferred, setPreferred] = useState(() => loadPrefs(localStorage, prefsKey).source ?? null);
  /** The source was picked just now: it opens even over a downloaded copy. */
  const [picked, setPicked] = useState(false);
  /** Rows of the current chapter that gave no pages. */
  const [failed, setFailed] = useState<readonly string[]>([]);
  /** Where the reader was in the copy that was left, to go on from there in the next one. */
  const [left, setLeft] = useState<{ page: number; count: number } | null>(null);

  useEffect(() => {
    let cancelled = false;
    setError(null);
    Promise.all([mangaChapters(manga.id), mangaGetLanguages()]).then(
      ([{ chapters, read }, languages]) =>
        !cancelled && setData({ chapters, read, languages: parseLanguages(languages) }),
      (err) => {
        console.error("manga reader: chapters failed", err);
        if (!cancelled) setError(String(err));
      }
    );
    return () => {
      cancelled = true;
    };
  }, [manga.id, attempt]);

  const show = useCallback(
    (target: string) =>
      mangaLastPage(manga.id, target)
        .catch(() => null)
        .then((page) => {
          setFailed([]);
          setLeft(null);
          setAt({ number: target, page: page ?? 0 });
        }),
    [manga.id]
  );

  useEffect(() => {
    show(number);
  }, [number, show]);

  const list = useMemo(() => data && chapterList(data.chapters, data.read, data.languages), [data]);
  const current = at?.number ?? number;
  const entry = list?.find((c) => c.number === current);
  const next = list ? chapterAfter(list, current) : undefined;
  const rows = useMemo(
    () => (data ? readableRows(data.chapters, current, data.languages, preferred, picked) : []),
    [data, current, preferred, picked]
  );
  // When every copy failed, the last one stays on screen with its error.
  const row = rows.find((r) => !failed.includes(r.source_chapter_id)) ?? rows[rows.length - 1];

  const finished = useCallback(() => {
    // A finished chapter reopens at its start.
    mangaSetPage(manga.id, current, 0)
      .then(() => mangaSetRead(manga.id, current, true))
      .then(onChanged)
      .catch((err) => console.error("manga reader: mark read failed", err));
  }, [manga.id, current, onChanged]);

  const prefetched = useRef("");
  function prefetchNext() {
    if (!data || !next || prefetched.current === next.number) return;
    prefetched.current = next.number;
    const target = readableRows(data.chapters, next.number, data.languages, preferred, picked)[0];
    if (!target) return;
    const { source, source_chapter_id: id } = target;
    mangaChapterPageCount(source, id)
      .then((count) =>
        Promise.all(Array.from({ length: Math.min(count, NEXT_PAGES) }, (_, i) => mangaChapterPage(source, id, i)))
      )
      // Only a head start: opening the chapter asks again and reports what fails.
      .catch((err) => console.warn("manga reader: next chapter not ready", err));
  }

  // Chapters that live only on an official site open there instead, however they were chosen.
  const external = entry && !rows.length ? entry.chapter.external_url : null;
  useEffect(() => {
    if (!external) return;
    openEpisode(external).then(onClose, (err) => {
      console.error("open chapter failed", err);
      setError(String(err));
    });
  }, [external]);

  if (error !== null || (list && !entry)) {
    return (
      <ReaderMessage
        title={manga.title}
        text={error !== null ? t("reader.error") : t("reader.missing", { number: current })}
        detail={error}
        onClose={onClose}
        onRetry={error !== null && !external ? () => setAttempt((n) => n + 1) : undefined}
      />
    );
  }
  if (external) return null;
  if (!row || !at) return <ReaderMessage title={manga.title} text={t("reader.loading")} onClose={onClose} />;

  const { source, source_chapter_id: chapterId } = row;
  const fallen = failed.length > 0 && !failed.includes(chapterId);
  // One entry per site and language; the best row of each.
  const sources = [...new Map([...rows].reverse().map((r) => [rowSource(r), r])).values()].reverse();

  return (
    <Reader
      title={manga.title}
      number={current}
      country={manga.country}
      prefsKey={prefsKey}
      copyKey={`${source}:${chapterId}`}
      initialPage={(count) => (left ? samePlace(left.page, left.count, count) : at.page)}
      loadPageCount={() => mangaChapterPageCount(source, chapterId)}
      loadPage={async (index) => convertFileSrc(await mangaChapterPage(source, chapterId, index))}
      onPageChange={(page) => {
        mangaSetPage(manga.id, current, page).catch(() => {});
      }}
      onFinished={finished}
      onClose={onClose}
      nextNumber={next?.number}
      onNext={next ? () => show(next.number) : undefined}
      onNearEnd={prefetchNext}
      notice={fallen ? t("reader.fellBack", { name: label(row) }) : null}
      sources={sources.map((r) => ({
        id: rowSource(r),
        label: r.downloaded ? `${label(r)} · ${t("download.downloaded")}` : label(r),
      }))}
      sourceId={rowSource(row)}
      onPickSource={(id) => {
        if (id === rowSource(row)) return;
        savePrefs(localStorage, prefsKey, { ...loadPrefs(localStorage, prefsKey), source: id });
        setFailed([]);
        setPreferred(id);
        setPicked(true);
      }}
      onUnavailable={(err, page, count) => {
        console.error(`manga reader: ${source} gave no pages for chapter ${current}`, err);
        if (failed.includes(chapterId) || !rows.some((r) => r !== row && !failed.includes(r.source_chapter_id))) return false;
        setLeft(count > 0 && page > 0 ? { page, count } : null);
        setFailed([...failed, chapterId]);
        return true;
      }}
    />
  );
}

/** What the reader says when there is no chapter to show (yet). */
function ReaderMessage({
  title,
  text,
  detail,
  onClose,
  onRetry,
}: {
  title: string;
  text: string;
  detail?: string | null;
  onClose: () => void;
  onRetry?: () => void;
}) {
  const t = useT();
  useBackLayer(true, onClose);
  return (
    <div className="reader" role="dialog" aria-modal="true" aria-label={title}>
      <div className="reader-state" role={detail ? "alert" : "status"}>
        <p>{text}</p>
        {detail && <p className="reader-detail">{detail}</p>}
        {onRetry && (
          <button type="button" className="btn btn-primary reader-button" onClick={onRetry}>
            {t("reader.retry")}
          </button>
        )}
        <button type="button" className="btn btn-ghost reader-button" onClick={onClose}>
          {t("reader.close")}
        </button>
      </div>
    </div>
  );
}
