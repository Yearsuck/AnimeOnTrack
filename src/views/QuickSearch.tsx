import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { decideCatalogCard, getAnimeCatalog, linkCatalogSeries, listLibrary, mangaLibrary, type MangaLibraryItem } from "../api";
import { UndoToast, type ToastContent } from "../components/UndoToast";
import { useT } from "../i18n";
import { useBackLayer } from "../lib/backStack";
import { decideArgs, startAndFind } from "../lib/catalogDecision";
import { playNextUp } from "../lib/firstEpisode";
import { formatLabel } from "../lib/formatLabel";
import { initials, resolveCoverUrl, useCoverFailure } from "../lib/posterFallback";
import { bestMatches, byMatch, moveActive } from "../lib/quickSearch";
import { useFocusTrap } from "../lib/useFocusTrap";
import { useAnimeSheet } from "./AnimeSheet";
import type { MediaKind } from "./manga/MediaKindSwitch";
import type { CatalogAnime, LibraryItem, Series } from "../types";
import "../styles/quick-search.css";

export interface QuickAction {
  id: string;
  label: string;
  run: () => void;
  /** Its own shortcut, shown on the right. */
  keys?: string;
}

interface Row {
  id: string;
  label: string;
  meta?: string;
  /** Undefined for an action, null for a title without one. */
  cover?: string | null;
  keys?: string;
  run: () => void;
}

interface QuickSearchProps {
  /** What the app is showing: its titles come first. */
  kind: MediaKind;
  actions: QuickAction[];
  onClose: () => void;
  onOpenSeries: (series: Series) => void;
  onOpenManga: (anilistId: number) => void;
}

interface QuickSearchHostProps extends QuickSearchProps {
  open: boolean;
  /** A catalog title was added to the user's lists. */
  onChanged: () => void;
}

const LIBRARY_ROWS = 6;
const MANGA_ROWS = 4;
const CATALOG_ROWS = 6;
const RECENT_ROWS = 5;
/** Enough to skip the query of every letter typed in a row; the catalog is local. */
const CATALOG_DELAY_MS = 120;

function Cover({ title, url }: { title: string; url: string | null }) {
  const [failed, markFailed] = useCoverFailure(url);
  const src = resolveCoverUrl(url);
  return (
    <span className="quick-cover" aria-hidden="true">
      {src && !failed ? <img src={src} alt="" decoding="async" onError={markFailed} /> : initials(title)}
    </span>
  );
}

/**
 * Ctrl+K: one box to open anything of yours, any title of the catalog or a screen. Opens without
 * animation on purpose, it is a keyboard tool.
 */
function QuickSearch({
  kind,
  actions,
  onClose,
  onOpenSeries,
  onOpenManga,
  onOpenCatalog,
}: QuickSearchProps & { onOpenCatalog: (anime: CatalogAnime) => void }) {
  const t = useT();
  const [query, setQuery] = useState("");
  // The row picked by hand; the first one until then, and again once it is gone.
  const [picked, setPicked] = useState<string | null>(null);
  const [library, setLibrary] = useState<LibraryItem[]>([]);
  const [manga, setManga] = useState<MangaLibraryItem[]>([]);
  const [catalog, setCatalog] = useState<{ query: string; items: CatalogAnime[] }>({ query: "", items: [] });
  const dialogRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  useBackLayer(true, onClose);
  // The screen behind listens for keys on `window` (arrows decide on the discover deck, Escape
  // closes a detail): while this is open none may reach it, wherever the focus is. Before the focus
  // trap, whose Escape closes this and would take the listener away first.
  useEffect(() => {
    const keep = (e: globalThis.KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== "k") e.stopPropagation();
    };
    document.addEventListener("keydown", keep);
    return () => document.removeEventListener("keydown", keep);
  }, []);
  useFocusTrap(true, dialogRef, { onEscape: onClose, initialFocus: () => inputRef.current });

  useEffect(() => {
    listLibrary().then(setLibrary).catch((e) => console.error("quick search: library failed", e));
    mangaLibrary().then(setManga).catch((e) => console.error("quick search: manga failed", e));
  }, []);

  const text = query.trim();
  useEffect(() => {
    if (text.length < 2) return;
    let current = true;
    const id = setTimeout(() => {
      getAnimeCatalog(1, { search: text })
        .then((page) => {
          if (!current) return;
          setCatalog({ query: text, items: byMatch(page.items, (a) => [a.title, a.title_romaji, a.title_english], text) });
        })
        .catch((e) => {
          console.error("quick search: catalog failed", e);
          if (current) setCatalog({ query: text, items: [] });
        });
    }, CATALOG_DELAY_MS);
    return () => {
      current = false;
      clearTimeout(id);
    };
  }, [text]);

  const sections = useMemo(() => {
    const seriesRow = (i: LibraryItem): Row => ({
      id: `s${i.series.id}`,
      label: i.series.title,
      cover: i.series.cover_url,
      meta: i.next_episode ? t("common.episodeNumber", { number: i.next_episode.number }) : undefined,
      run: () => onOpenSeries(i.series),
    });
    const mangaRow = (i: MangaLibraryItem): Row => ({
      id: `m${i.manga.id}`,
      label: i.manga.title,
      cover: i.manga.cover_url,
      meta: i.next_number ? t("reader.chapter", { number: i.next_number }) : undefined,
      run: () => onOpenManga(i.manga.anilist_id),
    });
    const actionRow = (a: QuickAction): Row => ({ id: `a${a.id}`, label: a.label, keys: a.keys, run: a.run });
    const out: { title: string; rows: Row[] }[] = [];
    const add = (title: string, rows: Row[]) => rows.length > 0 && out.push({ title, rows });
    if (!text) {
      if (kind === "manga") {
        const recent = manga
          .filter((i) => i.next_number && i.last_read_at)
          .sort((a, b) => (b.last_read_at ?? "").localeCompare(a.last_read_at ?? ""));
        add(t("quick.continueReading"), recent.slice(0, RECENT_ROWS).map(mangaRow));
      } else {
        const recent = library
          .filter((i) => i.next_episode && i.last_watched_at)
          .sort((a, b) => (b.last_watched_at ?? "").localeCompare(a.last_watched_at ?? ""));
        add(t("quick.continue"), recent.slice(0, RECENT_ROWS).map(seriesRow));
      }
      add(t("quick.goTo"), actions.map(actionRow));
      return out;
    }
    const mine = bestMatches(library, (i) => i.series.title, text, LIBRARY_ROWS);
    const mangaRows = bestMatches(manga, (i) => i.manga.title, text, MANGA_ROWS).map(mangaRow);
    if (kind === "manga") add(t("quick.manga"), mangaRows);
    add(t("quick.library"), mine.map(seriesRow));
    if (kind !== "manga") add(t("quick.manga"), mangaRows);
    const shown = new Set(mine.map((i) => i.series.title));
    // Kept on screen while the next letters are looked up, so the list does not blink, but only
    // what still fits them: Enter must never open a title of the previous search.
    const found =
      catalog.query === text ? catalog.items : bestMatches(catalog.items, (a) => a.title, text, CATALOG_ROWS);
    add(
      t("quick.catalog"),
      (text.length < 2 ? [] : found)
        .filter((a) => !shown.has(a.title))
        .slice(0, CATALOG_ROWS)
        .map((a) => ({
          id: `c${a.id}`,
          label: a.title,
          cover: a.cover_url,
          meta: [a.format ? formatLabel(t, a.format) : null, a.start_date ? new Date(a.start_date * 1000).getUTCFullYear() : null]
            .filter(Boolean)
            .join(" · "),
          run: () => onOpenCatalog(a),
        }))
    );
    add(t("quick.goTo"), bestMatches(actions, (a) => a.label, text, actions.length).map(actionRow));
    return out;
  }, [kind, text, library, manga, catalog, actions, t, onOpenSeries, onOpenManga, onOpenCatalog]);

  const rows = sections.flatMap((s) => s.rows);
  const index = Math.max(0, rows.findIndex((r) => r.id === picked));
  const activeId = rows[index]?.id;
  useEffect(() => {
    listRef.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }, [activeId]);

  function choose(row: Row | undefined) {
    if (!row) return;
    onClose();
    row.run();
  }

  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    // Enter also confirms the text being composed by an input method (Japanese titles).
    if (e.nativeEvent.isComposing) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      setPicked(rows[moveActive(index, e.key === "ArrowDown" ? 1 : -1, rows.length)]?.id ?? null);
    } else if (e.key === "Enter") {
      e.preventDefault();
      choose(rows[index]);
    }
  }

  const waiting = text.length >= 2 && catalog.query !== text;
  let empty: ReactNode = null;
  if (rows.length === 0 && !waiting) empty = <p className="quick-empty">{t("quick.nothing", { query: text })}</p>;

  return (
    <div className="quick-backdrop" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div
        ref={dialogRef}
        className="quick"
        // A press on a heading or a gap must not take the focus from the box.
        onMouseDown={(e) => e.target !== inputRef.current && e.preventDefault()}
        role="dialog" aria-modal="true"
        aria-label={t("quick.title")}
      >
        <input
          ref={inputRef}
          className="quick-input"
          type="text"
          role="combobox"
          aria-expanded="true"
          aria-controls="quick-list"
          aria-activedescendant={activeId ? `quick-${activeId}` : undefined}
          aria-label={t("quick.title")}
          placeholder={t("quick.placeholder")}
          spellCheck={false}
          autoComplete="off"
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setPicked(null);
          }}
          onKeyDown={onKeyDown}
        />
        <div ref={listRef} id="quick-list" className="quick-list" role="listbox" aria-label={t("quick.title")}>
          {sections.map((section) => (
            <div key={section.title} role="group" aria-label={section.title}>
              <div className="quick-section" aria-hidden="true">
                {section.title}
              </div>
              {section.rows.map((row) => (
                <div
                  key={row.id}
                  id={`quick-${row.id}`}
                  role="option"
                  aria-selected={row.id === activeId}
                  className="quick-row"
                  // Moving, not entering: rows that scroll under a still pointer must not take over.
                  onMouseMove={() => row.id !== activeId && setPicked(row.id)}
                  onClick={() => choose(row)}
                >
                  {row.cover !== undefined && <Cover title={row.label} url={row.cover} />}
                  <span className="quick-label">{row.label}</span>
                  {row.meta && <span className="quick-meta">{row.meta}</span>}
                  {row.keys && <kbd className="shortcuts-key">{row.keys}</kbd>}
                </div>
              ))}
            </div>
          ))}
          {empty}
        </div>
      </div>
    </div>
  );
}

/** The quick search plus the info sheet of a catalog title chosen in it, which outlives the box. */
export function QuickSearchHost({ open, onChanged, ...props }: QuickSearchHostProps) {
  const t = useT();
  const [toast, setToast] = useState<ToastContent | null>(null);
  const say = (message: string, action?: Pick<ToastContent, "actionLabel" | "onAction">) =>
    setToast({ id: Date.now(), message, ...action });

  async function decide(a: CatalogAnime, decision: "Want" | "Seen", done: string) {
    try {
      const id = await decideCatalogCard(decideArgs(a, decision));
      if (decision === "Seen") await linkCatalogSeries(id);
      say(done);
      onChanged();
    } catch (e) {
      say(t("errors.generic", { detail: String(e) }));
    }
  }

  // The same actions as in the catalog. Its rows are full `CatalogAnime`.
  const sheet = useAnimeSheet({
    onStart: async (a) => {
      const { result, next } = await startAndFind(a as CatalogAnime);
      const ok = result === "started" || result === "alreadyStarted";
      if (ok) onChanged();
      if (next) {
        return say(t("catalog.startedOne", { title: a.title }), {
          actionLabel: t("catalog.watchEpisode", { number: next.episode.number }),
          onAction: () => void playNextUp(next),
        });
      }
      say(
        result === "notFound"
          ? t("catalog.startNotFound", { title: a.title })
          : t("catalog.batchStartDone", { started: ok ? 1 : 0, problems: ok ? 0 : 1 })
      );
    },
    onWant: (a) => decide(a as CatalogAnime, "Want", t("catalog.wantOneDone", { title: a.title })),
    onSeen: (a) => decide(a as CatalogAnime, "Seen", t("catalog.batchSeenDone", { count: 1 })),
    onOpenSeries: props.onOpenSeries,
  });
  return (
    <>
      {sheet.element}
      {open && <QuickSearch {...props} onOpenCatalog={sheet.open} />}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </>
  );
}
