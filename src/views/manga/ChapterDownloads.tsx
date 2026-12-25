import { useEffect, useMemo, useRef, useState } from "react";
import {
  mangaChapters,
  mangaGetLanguages,
  readingDownload,
  readingDownloadDelete,
  readingDownloadRetry,
  readingDownloadStop,
  type Chapter,
  type Manga,
} from "../../api";
import { DownloadBar, DownloadControl, DownloadTag, type DownloadState } from "../../components/downloads/DownloadControl";
import { DownloadPanel } from "../../components/downloads/DownloadPanel";
import { ChevronIcon, DownloadMark, HostMark } from "../../components/HostMark";
import { Menu, type MenuItem } from "../../components/Menu";
import { useT } from "../../i18n";
import { parseLanguages, readableRows, rowSource, sourceName } from "../../lib/mangaChapters";
import { loadPrefs, savePrefs } from "../../lib/readerPrefs";
import {
  batchSizes,
  currentReadingItems,
  notDownloaded,
  percentOf,
  reloadReadingDownloads,
  useReadingItem,
  useReadingSummary,
} from "../../lib/readingDownloads";
import { warmOnIntent } from "../../lib/warmChapter";

type Title = Pick<Manga, "id" | "anilist_id">;

export interface TitleChapters {
  manga: Title;
  /** Unread, in reading order. */
  numbers: string[];
  /** The list a novel is read in. */
  language?: string;
}

/** Queue chapters of a title, from the copy the reader prefers. */
async function queue({ manga, numbers, language }: TitleChapters) {
  const preferred = language ? null : loadPrefs(localStorage, String(manga.anilist_id)).source;
  return readingDownload(manga.id, numbers, language ?? null, preferred ?? null);
}

/** Queues chapters. `quiet` for a single one, whose own row already shows how it goes. */
export type Download = (titles: TitleChapters[], quiet?: boolean) => Promise<void>;

/** Downloads, and says how the request went. */
export function useDownloadMessage() {
  const t = useT();
  const [message, setMessage] = useState<string | null>(null);
  // "5 in the queue" is over once nothing is.
  const { active } = useReadingSummary();
  const wasActive = useRef(active);
  useEffect(() => {
    if (wasActive.current > 0 && active === 0) setMessage(null);
    wasActive.current = active;
  }, [active]);

  const download: Download = async (titles, quiet = false) => {
    setMessage(null);
    try {
      let queued = 0;
      let unavailable = 0;
      for (const title of titles) {
        if (!title.numbers.length) continue;
        const batch = await queue(title);
        queued += batch.queued;
        unavailable += batch.unavailable;
      }
      await reloadReadingDownloads();
      const said = [
        !quiet && t("download.batchQueued", { count: queued }),
        unavailable > 0 && t("download.batchUnavailable", { count: unavailable }),
      ];
      setMessage(said.filter(Boolean).join(" ") || null);
    } catch (err) {
      console.error("reading download failed", err);
      setMessage(t(batchError(err)));
    }
  };
  return { message, setMessage, download };
}

const remove = (mangaId: number, numbers: string[] | null, language?: string) =>
  readingDownloadDelete(mangaId, numbers, language ?? null).catch((err) =>
    console.error("reading download not removed", err)
  );

/** What could not be queued, in the user's words. */
const batchError = (err: unknown) => (String(err).includes("METERED_DATA_DISABLED") ? "download.meteredBlocked" : "download.batchError");

/** The download state of a chapter as its row shows it. */
function useChapterDownload(mangaId: number, number: string, language?: string) {
  const item = useReadingItem(mangaId, number, language);
  const percent = item?.status === "downloading" ? percentOf(item) : null;
  const state: DownloadState = item?.status ?? "none";
  return { state, percent };
}

/** Download, cancel, delete or retry one chapter, on its row of the title page. */
export function ChapterDownloadControl({
  manga,
  number,
  language,
  onDownload,
}: {
  manga: Title;
  number: string;
  language?: string;
  onDownload: Download;
}) {
  const t = useT();
  const { state, percent } = useChapterDownload(manga.id, number, language);
  const discard = () => void remove(manga.id, [number], language);
  return (
    <DownloadControl
      state={state}
      percent={percent}
      deleteHint={t("download.deleteKeepsRead")}
      onDownload={() => void onDownload([{ manga, numbers: [number], language }], true)}
      onCancel={discard}
      onDelete={discard}
    />
  );
}

export function ChapterDownloadBar({ mangaId, number, language }: { mangaId: number; number: string; language?: string }) {
  const { percent } = useChapterDownload(mangaId, number, language);
  return percent === null ? null : <DownloadBar percent={percent} />;
}

/** The state of a chapter next to its name, in Pendientes. */
export function ChapterDownloadTag({ mangaId, number, language }: { mangaId: number; number: string; language?: string }) {
  const { state, percent } = useChapterDownload(mangaId, number, language);
  return <DownloadTag state={state} percent={percent} />;
}

/** "Descargas offline" on the page of a manga or a novel. */
export function ChapterDownloadPanel({ manga, numbers, language }: TitleChapters) {
  const t = useT();
  const { message, setMessage, download } = useDownloadMessage();
  const { downloaded, active, failed } = useReadingSummary(manga.id);
  const left = notDownloaded(currentReadingItems(), manga.id, numbers, language);
  const take = (count: number) => void download([{ manga, numbers: left.slice(0, count), language }]);
  return (
    <DownloadPanel
      downloaded={downloaded}
      active={active}
      failed={failed}
      hint={t("download.keepReadHint")}
      message={message}
      onDeleteAll={() => remove(manga.id, null).then(() => setMessage(null))}
      onStop={() => {
        setMessage(null);
        readingDownloadStop(manga.id).catch((err) => console.error("reading downloads not stopped", err));
      }}
      onRetry={() => {
        setMessage(null);
        readingDownloadRetry(manga.id)
          .then(reloadReadingDownloads)
          .catch((err) => {
            console.error("reading downloads not retried", err);
            setMessage(t(batchError(err)));
          });
      }}
    >
      {left.length === 0 ? (
        <button type="button" className="btn btn-primary" disabled title={t("download.nothingLeft")}>
          {t("download.chapters")}
        </button>
      ) : left.length === 1 ? (
        <button type="button" className="btn btn-primary" onClick={() => take(1)}>
          {t("download.chapters")}
        </button>
      ) : (
        <Menu
          className="btn btn-primary dl-menu"
          label={t("download.chapters")}
          trigger={
            <>
              {t("download.chapters")} <ChevronIcon />
            </>
          }
          items={[
            ...batchSizes(left.length).map((count) => ({
              label: t("download.next", { count }),
              onSelect: () => take(count),
            })),
            { label: t("download.nextAll", { count: left.length }), onSelect: () => take(left.length) },
          ]}
        />
      )}
    </DownloadPanel>
  );
}

/** Pendientes: the next few of every title at once. */
export function DownloadEachMenu({
  titles,
  onDownload,
}: {
  titles: () => TitleChapters[];
  onDownload: Download;
}) {
  const t = useT();
  const each = (count: number) =>
    onDownload(
      titles().map((title) => {
        const ahead = title.numbers.slice(0, count);
        return { ...title, numbers: notDownloaded(currentReadingItems(), title.manga.id, ahead, title.language) };
      })
    );
  return (
    <Menu
      className="btn dl-menu"
      label={t("download.chapters")}
      trigger={
        <>
          {t("download.chapters")} <ChevronIcon />
        </>
      }
      items={[1, 3, 5, 10].map((count) => ({
        label: t("download.nextEach", { count }),
        onSelect: () => void each(count),
      }))}
    />
  );
}

/** A chapter of Pendientes: read it, and behind the arrow, download it or pick the site. */
export function ChapterTileActions({
  manga,
  number,
  language,
  onRead,
  onDownload,
}: {
  manga: Title;
  number: string;
  language?: string;
  onRead: () => void;
  onDownload: Download;
}) {
  const t = useT();
  const { state } = useChapterDownload(manga.id, number, language);
  const [copies, setCopies] = useState<Chapter[] | null>(null);

  // A novel is read in the one site its chapter numbers come from.
  function loadCopies() {
    if (language) return;
    Promise.all([mangaChapters(manga.id), mangaGetLanguages()]).then(
      ([{ chapters }, languages]) => {
        const rows = readableRows(chapters, number, parseLanguages(languages));
        setCopies([...new Map([...rows].reverse().map((r) => [rowSource(r), r])).values()].reverse());
      },
      (err) => {
        console.error("chapter copies failed", err);
        setCopies([]);
      }
    );
  }

  function readFrom(copy: Chapter) {
    const key = String(manga.anilist_id);
    savePrefs(localStorage, key, { ...loadPrefs(localStorage, key), source: rowSource(copy) });
    onRead();
  }

  const warm = useMemo(() => (language ? {} : warmOnIntent(manga, number)), [manga, number, language]);
  const discard = () => void remove(manga.id, [number], language);
  const file: MenuItem =
    state === "downloaded"
      ? { id: "download-delete", label: t("download.delete"), icon: <DownloadMark>✕</DownloadMark>, onSelect: discard }
      : state === "queued" || state === "downloading"
        ? { id: "download-cancel", label: t("download.cancel"), icon: <DownloadMark>✕</DownloadMark>, onSelect: discard }
        : {
            id: "download",
            label: t(state === "failed" ? "download.tryAgain" : "pending.download"),
            icon: <DownloadMark />,
            onSelect: () => void onDownload([{ manga, numbers: [number], language }], true),
          };

  return (
    <div className="split">
      <button type="button" className="btn btn-sm split-main" aria-label={t("manga.home.readNext", { number })} onClick={onRead} {...warm}>
        {t("manga.read")}
      </button>
      <Menu
        className="btn btn-sm split-toggle"
        label={`${t("pending.chooseSite")}: ${t("reader.chapter", { number })}`}
        trigger={<ChevronIcon />}
        onOpen={loadCopies}
        note={!language && !copies ? t("common.loading") : undefined}
        items={[
          file,
          ...(copies ?? []).map((copy) => ({
            label: sourceName(copy.source),
            hint: copy.language.toUpperCase(),
            icon: <HostMark id={copy.source} name={sourceName(copy.source)} />,
            onSelect: () => readFrom(copy),
          })),
        ]}
      />
    </div>
  );
}
