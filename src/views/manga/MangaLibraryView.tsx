import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  mangaGetLanguages,
  mangaLibrary,
  mangaNovels,
  mangaSetLanguages,
  mangaSetStatus,
  type MangaLibraryItem,
  type NovelProgress,
} from "../../api";
import { Menu } from "../../components/Menu";
import { UndoToast, type ToastContent } from "../../components/UndoToast";
import { useT } from "../../i18n";
import { rememberCover } from "../../lib/coverOrigin";
import type { MangaFormat } from "../../lib/mangaFormat";
import {
  applyFilters,
  filtersActive,
  genreOptions,
  MANGA_SORTS,
  MANGA_STATUSES,
  MANGA_TABS,
  NO_FILTERS,
  parseStored,
  statusOf,
  tabCounts,
  visibleGenres,
  visibleItems,
  type MangaLibraryFilters,
  type MangaSort,
  type MangaStatus,
  type MangaTab,
} from "../../lib/mangaLibrary";
import { MangaPosterCard } from "./MangaPosterCard";
// The anime shelf, card badge and skeleton rules live in catalog.css, which only the
// lazily loaded anime Catalog imports: load it here so a cold start into manga is styled.
import "../../styles/catalog.css";
import "../../styles/parity-library.css";

const TAB_KEY = "aot.manga.library.tab";
const SORT_KEY = "aot.manga.library.sort";
const LANGUAGE_CHOICES = ["es,en", "es", "en"] as const;
const FORMATS: MangaFormat[] = ["manga", "manhwa", "manhua", "novel"];

function readStored(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function writeStored(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* ignore */
  }
}


export function MangaLibraryView({
  version,
  onOpen,
  onSearch,
  onChanged,
}: {
  version: number;
  onOpen: (anilistId: number) => void;
  onSearch: () => void;
  onChanged?: () => void;
}) {
  const t = useT();
  const [items, setItems] = useState<MangaLibraryItem[] | null>(null);
  const [novels, setNovels] = useState<Map<number, NovelProgress>>(new Map());
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [languages, setLanguages] = useState("es,en");
  const [tab, setTab] = useState<MangaTab>(() => parseStored(readStored(TAB_KEY), MANGA_TABS, "reading"));
  const [sort, setSort] = useState<MangaSort>(() => parseStored(readStored(SORT_KEY), MANGA_SORTS, "recent"));
  const [filters, setFilters] = useState<MangaLibraryFilters>(NO_FILTERS);
  const [query, setQuery] = useState("");
  const [showAllGenres, setShowAllGenres] = useState(false);
  const [toast, setToast] = useState<ToastContent | null>(null);
  const toastId = useRef(0);
  const latest = useRef(0);

  useEffect(() => writeStored(TAB_KEY, tab), [tab]);
  useEffect(() => writeStored(SORT_KEY, sort), [sort]);

  // Typing is debounced; clearing applies at once.
  useEffect(() => {
    const timer = setTimeout(() => setFilters((f) => (f.query === query ? f : { ...f, query })), query ? 150 : 0);
    return () => clearTimeout(timer);
  }, [query]);

  // Only the newest answer counts.
  const load = useCallback(() => {
    const mine = ++latest.current;
    return mangaLibrary().then(
      (list) => {
        if (mine !== latest.current) return;
        setFailed(false);
        setItems(list);
      },
      (err) => {
        if (mine !== latest.current) return;
        console.error("manga library failed", err);
        setFailed(true);
        setItems((prev) => prev ?? []);
      }
    );
  }, []);
  useEffect(() => {
    void load();
    // Light novels count volumes or chapters read, not a chapter list.
    mangaNovels().then(
      (list) => setNovels(new Map(list.map((n) => [n.manga.id, n.progress]))),
      (err) => console.error("novel progress failed", err)
    );
  }, [load, version, attempt]);
  useEffect(() => {
    mangaGetLanguages().then(setLanguages, () => {});
  }, []);

  function chooseLanguages(value: string) {
    setLanguages(value);
    mangaSetLanguages(value)
      .then(() => {
        onChanged?.();
        return load();
      })
      .catch((err) => console.error("manga languages not saved", err));
  }

  function changeStatus(item: MangaLibraryItem, status: MangaStatus) {
    const id = item.manga.id;
    const before = statusOf(item);
    const apply = (value: MangaStatus) =>
      setItems((prev) =>
        prev?.map((p) => (p.manga.id === id ? { ...p, manga: { ...p.manga, reading_status: value } } : p)) ?? prev
      );
    apply(status);
    mangaSetStatus(id, status).then(
      () => {
        onChanged?.();
        setToast({
          id: ++toastId.current,
          message: t("mlib.statusChanged", { title: item.manga.title, status: t(`manga.status.${status}`) }),
          actionLabel: t("manga.undo"),
          onAction: () => {
            apply(before);
            mangaSetStatus(id, before)
              .then(() => onChanged?.())
              .catch((err) => console.error("manga status undo failed", err))
              .finally(() => void load());
          },
        });
      },
      (err) => {
        console.error("manga status failed", err);
        apply(before);
        setToast({
          id: ++toastId.current,
          message: t("mlib.statusFailed", { title: item.manga.title }),
          actionLabel: t("reader.retry"),
          onAction: () => changeStatus(item, status),
        });
      }
    );
  }

  const all = items ?? [];
  const scoped = useMemo(() => applyFilters(all, filters), [all, filters]);
  const counts = useMemo(() => tabCounts(scoped), [scoped]);
  const visible = useMemo(() => visibleItems(scoped, tab, sort), [scoped, tab, sort]);
  const genres = useMemo(() => genreOptions(all), [all]);
  const shownGenres = visibleGenres(genres, filters.genre, showAllGenres);
  const active = filtersActive(filters) || query.trim() !== "";
  const setFilter = (patch: Partial<MangaLibraryFilters>) => setFilters((f) => ({ ...f, ...patch }));
  function clearFilters() {
    setQuery("");
    setFilters(NO_FILTERS);
  }

  const shell = (body: React.ReactNode, count?: number) => (
    <div className="page manga-library-page">
      <div className="page-head">
        <h2 className="page-title">{t("nav.library")}</h2>
        <div className="spacer" />
        {count !== undefined && <span className="muted">{t("common.seriesCount", { count })}</span>}
      </div>
      {body}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </div>
  );

  if (!items) {
    return shell(
      <div className="grid" role="status" aria-label={t("common.loading")} aria-busy="true">
        {Array.from({ length: 12 }, (_, i) => (
          <div className="skeleton skeleton-poster" key={i} aria-hidden="true" />
        ))}
      </div>
    );
  }
  if (failed && !items.length) {
    return shell(
      <div className="empty" role="alert">
        <p>{t("manga.loadFailed")}</p>
        <div className="empty-actions">
          <button type="button" className="btn btn-primary" onClick={() => setAttempt((n) => n + 1)}>
            {t("reader.retry")}
          </button>
        </div>
      </div>,
      0
    );
  }
  if (!items.length) {
    return shell(
      <div className="empty">
        <p>{t("manga.noneFollowed")}</p>
        <div className="empty-actions">
          <button type="button" className="btn btn-primary" onClick={onSearch}>
            {t("mlib.goCatalog")}
          </button>
        </div>
      </div>,
      0
    );
  }

  // Re-keyed on every view change so the new set fades in.
  const gridKey = `${tab}|${sort}|${filters.query}|${filters.format}|${filters.genre}|${filters.onlyNew}`;

  return shell(
    <>
      <div className="filter-bar lib-filters">
        <div className="filter-row">
          <div className="search">
            <span className="icon" aria-hidden="true">
              ⌕
            </span>
            <label htmlFor="manga-library-search" className="sr-only">
              {t("manga.searchPlaceholder")}
            </label>
            <input
              id="manga-library-search"
              type="search"
              className="input"
              data-shortcut-search
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t("manga.searchPlaceholder")}
            />
          </div>
          <div className="seg lib-tabs" role="group" aria-label={t("mlib.tabsLabel")}>
            {MANGA_TABS.map((k) => (
              <button
                key={k}
                type="button"
                className={`seg-btn${tab === k ? " active" : ""}`}
                aria-pressed={tab === k}
                onClick={() => setTab(k)}
              >
                {t(k === "all" ? "mlib.tab.all" : `manga.status.${k}`)}
                <span className="seg-count">{counts[k]}</span>
              </button>
            ))}
          </div>
          <select
            className="input filter-select"
            aria-label={t("mlib.sortLabel")}
            value={sort}
            onChange={(e) => setSort(e.target.value as MangaSort)}
          >
            {MANGA_SORTS.map((k) => (
              <option key={k} value={k}>
                {t(`mlib.sort.${k}`)}
              </option>
            ))}
          </select>
          <select
            className="input filter-select"
            aria-label={t("mlib.formatLabel")}
            value={filters.format}
            onChange={(e) => setFilter({ format: e.target.value as MangaFormat | "all" })}
          >
            <option value="all">{t("mlib.formatAll")}</option>
            {FORMATS.map((f) => (
              <option key={f} value={f}>
                {t(`manga.format.${f}`)}
              </option>
            ))}
          </select>
          <button
            type="button"
            className={`chip-toggle${filters.onlyNew ? " active" : ""}`}
            aria-pressed={filters.onlyNew}
            onClick={() => setFilter({ onlyNew: !filters.onlyNew })}
          >
            {t("mlib.onlyNew")}
          </button>
          <div className="seg" role="group" aria-label={t("manga.languages")}>
            {LANGUAGE_CHOICES.map((value) => (
              <button
                key={value}
                type="button"
                className={`seg-btn${languages === value ? " active" : ""}`}
                aria-pressed={languages === value}
                title={t("manga.languages")}
                onClick={() => chooseLanguages(value)}
              >
                {value.toUpperCase().replace(",", " + ")}
              </button>
            ))}
          </div>
          {active && (
            <button type="button" className="btn btn-ghost" onClick={clearFilters}>
              {t("mlib.clearFilters")}
            </button>
          )}
        </div>

        {genres.length > 0 && (
          <div className="chip-row" role="group" aria-label={t("mlib.genreLabel")}>
            {shownGenres.map((g) => (
              <button
                key={g}
                type="button"
                className={`chip-toggle${filters.genre === g ? " active" : ""}`}
                aria-pressed={filters.genre === g}
                onClick={() => setFilter({ genre: filters.genre === g ? "all" : g })}
              >
                {g}
              </button>
            ))}
            {genres.length > shownGenres.length && (
              <button type="button" className="btn btn-sm btn-ghost" onClick={() => setShowAllGenres(true)}>
                {t("library.showMoreGenres", { count: genres.length - shownGenres.length })}
              </button>
            )}
            {showAllGenres && genres.length > 12 && (
              <button type="button" className="btn btn-sm btn-ghost" onClick={() => setShowAllGenres(false)}>
                {t("library.showLessGenres")}
              </button>
            )}
          </div>
        )}
      </div>

      {visible.length === 0 ? (
        <div className="empty">
          <p>{active ? t("manga.noResults") : t("mlib.emptyTab")}</p>
          <div className="empty-actions">
            {active ? (
              <button type="button" className="btn btn-primary" onClick={clearFilters}>
                {t("mlib.clearFilters")}
              </button>
            ) : (
              <button type="button" className="btn btn-primary" onClick={onSearch}>
                {t("mlib.goCatalog")}
              </button>
            )}
          </div>
        </div>
      ) : (
        <div className="grid" key={gridKey}>
          {visible.map((item) => {
            const { manga } = item;
            const current = statusOf(item);
            return (
              <MangaPosterCard
                key={manga.id}
                item={item}
                novel={novels.get(manga.id)}
                onOpen={(poster) => {
                  rememberCover(poster);
                  onOpen(manga.anilist_id);
                }}
                menu={
                  <Menu
                    label={t("mlib.statusMenu", { title: manga.title })}
                    items={MANGA_STATUSES.filter((s) => s !== current).map((s) => ({
                      label: t(`manga.status.${s}`),
                      onSelect: () => changeStatus(item, s),
                    }))}
                  />
                }
              />
            );
          })}
        </div>
      )}
    </>,
    visible.length
  );
}
