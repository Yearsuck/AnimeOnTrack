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
  readOutOfTotal,
  statusOf,
  tabCounts,
  visibleGenres,
  visibleItems,
  type MangaLibraryFilters,
  type MangaSort,
  type MangaStatus,
  type MangaTab,
} from "../../lib/mangaLibrary";
import { novelLibraryText } from "../../lib/mangaNovel";
import { readFraction } from "../../lib/mangaProgress";
import { MangaCover, MangaGridSkeleton } from "./MangaCover";
import "../../styles/manga-library.css";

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

const stagger = (i: number) => ({ "--i": Math.min(i, 8) }) as React.CSSProperties;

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

  if (!items) return <MangaGridSkeleton label={t("common.loading")} count={12} />;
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
  if (!items.length) {
    return (
      <div className="empty">
        <p>{t("manga.noneFollowed")}</p>
        <button type="button" className="btn btn-primary" onClick={onSearch}>
          {t("mlib.goCatalog")}
        </button>
      </div>
    );
  }

  // Re-keyed on every view change so the new set fades in with the entrance stagger.
  const gridKey = `${tab}|${sort}|${filters.query}|${filters.format}|${filters.genre}|${filters.onlyNew}`;

  return (
    <div className="mlib">
      <div className="mlib-bar">
        <input
          type="search"
          className="input mlib-search"
          data-shortcut-search
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t("manga.searchPlaceholder")}
          aria-label={t("manga.searchPlaceholder")}
        />
        <select
          className="input filter-select mlib-select"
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
          className="input filter-select mlib-select"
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
          className={`chip-toggle mlib-new${filters.onlyNew ? " active" : ""}`}
          aria-pressed={filters.onlyNew}
          onClick={() => setFilter({ onlyNew: !filters.onlyNew })}
        >
          {t("mlib.onlyNew")}
        </button>
        <div className="seg mlib-langs" role="group" aria-label={t("manga.languages")}>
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

      <div className="seg mlib-tabs" role="group" aria-label={t("mlib.tabsLabel")}>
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

      {genres.length > 0 && (
        <div className="chip-row mlib-genres" role="group" aria-label={t("mlib.genreLabel")}>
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

      {visible.length === 0 ? (
        <div className="empty">
          <p>{active ? t("manga.noResults") : t("mlib.emptyTab")}</p>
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
      ) : (
        <div className="manga-grid mlib-grid" key={gridKey}>
          {visible.map((item, i) => {
            const { manga } = item;
            const current = statusOf(item);
            const novel = novels.get(manga.id);
            return (
              <div key={manga.id} className="mlib-card manga-enter" style={stagger(i)}>
                <button
                  type="button"
                  className="mlib-open"
                  onClick={(e) => {
                    rememberCover(e.currentTarget.querySelector(".manga-cover"));
                    onOpen(manga.anilist_id);
                  }}
                >
                  <span className="mlib-cover">
                    <MangaCover url={manga.cover_url} title={manga.title} country={manga.country} format={manga.format} />
                    {item.unread > 0 && (
                      <span className="mlib-badge" aria-label={t("mlib.unreadAria", { count: item.unread })}>
                        {item.unread}
                      </span>
                    )}
                    <span className="mlib-bar-track" aria-hidden="true">
                      <span
                        className="mlib-bar-fill"
                        style={{ transform: `scaleX(${novel ? readFraction(novel.read, novel.total ?? 0) : readFraction(item.read_count, item.total)})` }}
                      />
                    </span>
                  </span>
                  <span className="mlib-title">{manga.title}</span>
                  <span className="manga-meta">
                    {novel ? novelLibraryText(t, novel) : readOutOfTotal(item)}
                  </span>
                </button>
                <div className="mlib-menu">
                  <Menu
                    label={t("mlib.statusMenu", { title: manga.title })}
                    items={MANGA_STATUSES.filter((s) => s !== current).map((s) => ({
                      label: t(`manga.status.${s}`),
                      onSelect: () => changeStatus(item, s),
                    }))}
                  />
                </div>
              </div>
            );
          })}
        </div>
      )}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </div>
  );
}
