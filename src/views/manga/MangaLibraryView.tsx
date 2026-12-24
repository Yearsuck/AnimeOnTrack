import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  mangaGetLanguages,
  mangaLibrary,
  mangaNovels,
  mangaSetLanguages,
  mangaSetStatus,
  mangaUnfollow,
  type Manga,
  type MangaLibraryItem,
  type NovelProgress,
} from "../../api";
import { BatchBar } from "../../components/BatchBar";
import { ConfirmButton } from "../../components/ConfirmButton";
import { GradualGrid } from "../../components/GradualGrid";
import { GenreFilter } from "../../components/library/GenreFilter";
import { LibraryFilterBar, SegRow } from "../../components/library/LibraryFilterBar";
import { Menu } from "../../components/Menu";
import { PosterGridSkeleton } from "../../components/Skeletons";
import { UndoToast, type ToastContent } from "../../components/UndoToast";
import { useT } from "../../i18n";
import { createFilterCache } from "../../lib/createFilterCache";
import { genreFilterCount, genreKey } from "../../lib/genreFilter";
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
  visibleItems,
  withNovelCounts,
  type MangaLibraryFilters,
  type MangaSort,
  type MangaStatus,
  type MangaTab,
} from "../../lib/mangaLibrary";
import { MangaPosterCard } from "./MangaPosterCard";
// The card badge and skeleton rules live there; only the lazy anime Catalog loads it otherwise.
import "../../styles/catalog.css";
import "../../styles/filters.css";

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

// Survives the tab switches that unmount this view.
const filterCache = createFilterCache<MangaLibraryFilters>();

export function MangaLibraryView({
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
  const [filters, setFilters] = useState<MangaLibraryFilters>(() => filterCache.current ?? NO_FILTERS);
  const [query, setQuery] = useState(filters.query);
  const [selectMode, setSelectMode] = useState(false);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [batching, setBatching] = useState(false);
  const [toast, setToast] = useState<ToastContent | null>(null);
  const toastId = useRef(0);
  const latest = useRef(0);

  useEffect(() => writeStored(TAB_KEY, tab), [tab]);
  useEffect(() => writeStored(SORT_KEY, sort), [sort]);
  useEffect(() => filterCache.write(filters), [filters]);
  // A selection belongs to the set it was made in: any change that can hide cards drops it.
  useEffect(() => setSelected((prev) => (prev.size ? new Set() : prev)), [filters, tab]);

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

  function toggleSelect(id: number) {
    setSelected((prev) => {
      const next = new Set(prev);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }

  function endSelection() {
    setSelected(new Set());
    setSelectMode(false);
  }

  /** One call per title: whatever fails, the list is read again so it shows the real state. */
  async function forSelected(action: (id: number) => Promise<void>) {
    setBatching(true);
    try {
      for (const id of selected) await action(id);
    } catch (err) {
      console.error("manga batch failed", err);
      setToast({
        id: ++toastId.current,
        message: t("manga.loadFailed"),
        actionLabel: t("pending.dismiss"),
        onAction: () => {},
      });
    } finally {
      endSelection();
      setBatching(false);
      onChanged?.();
      void load();
    }
  }

  function unfollow(item: MangaLibraryItem) {
    mangaUnfollow(item.manga.id)
      .then(() => onChanged?.())
      .catch((err) => console.error("manga unfollow failed", err))
      .finally(() => void load());
  }

  const all = useMemo(() => withNovelCounts(items ?? [], novels), [items, novels]);
  const scoped = useMemo(() => applyFilters(all, filters), [all, filters]);
  const counts = useMemo(() => tabCounts(scoped), [scoped]);
  const visible = useMemo(() => visibleItems(scoped, tab, sort), [scoped, tab, sort]);
  const genres = useMemo(() => genreOptions(all), [all]);
  const active = filtersActive(filters) || query.trim() !== "";
  const setFilter = (patch: Partial<MangaLibraryFilters>) => setFilters((f) => ({ ...f, ...patch }));
  function clearFilters() {
    setQuery("");
    setFilters(NO_FILTERS);
  }

  return (
    <div className="page">
      <div className="page-head">
        <h2 className="page-title">{t("nav.library")}</h2>
        <div className="spacer" />
        <span className="muted">{t("common.titleCount", { count: visible.length })}</span>
        {all.length > 0 && (
          <button
            type="button"
            className="btn btn-ghost"
            onClick={() => (selectMode ? endSelection() : setSelectMode(true))}
          >
            {t(selectMode ? "library.cancelSelect" : "library.selectMode")}
          </button>
        )}
      </div>

      {!items ? (
        <PosterGridSkeleton />
      ) : !items.length ? (
        <div className="empty" role={failed ? "alert" : undefined}>
          {t(failed ? "manga.loadFailed" : "manga.noneFollowed")}
          <div className="empty-actions">
            <button
              type="button"
              className="btn btn-primary"
              onClick={failed ? () => setAttempt((n) => n + 1) : onSearch}
            >
              {t(failed ? "reader.retry" : "mlib.goCatalog")}
            </button>
          </div>
        </div>
      ) : (
        <>
          <LibraryFilterBar
            idPrefix="manga-library"
            query={query}
            onQuery={setQuery}
            tabs={MANGA_TABS.map((k) => ({
              value: k,
              label: t(k === "all" ? "library.statusAll" : `manga.status.${k}`),
              count: counts[k],
            }))}
            tab={tab}
            onTab={(k) => setTab(k as MangaTab)}
            selects={[
              {
                label: t("library.filterType"),
                options: [
                  { value: "all", label: t("library.typeAll") },
                  ...FORMATS.map((f) => ({ value: f, label: t(`manga.format.${f}`) })),
                ],
                value: filters.format,
                onChange: (format) => setFilter({ format: format as MangaFormat | "all" }),
              },
              {
                label: t("library.sortLabel"),
                options: MANGA_SORTS.map((k) => ({ value: k, label: t(`mlib.sort.${k}`) })),
                value: sort,
                onChange: (k) => setSort(k as MangaSort),
              },
            ]}
            moreCount={
              genreFilterCount(filters.genres) + (filters.publication !== "all" ? 1 : 0) + (filters.onlyNew ? 1 : 0)
            }
            anyActive={active}
            onClear={clearFilters}
          >
            <SegRow
              id="manga-publication-label"
              label={t("library.filterLabel")}
              options={[
                { value: "all", label: t("library.filterAll") },
                { value: "releasing", label: t("mangaCat.releasing") },
                { value: "finished", label: t("library.filterFinished") },
              ]}
              value={filters.publication}
              onChange={(v) => setFilter({ publication: v as MangaLibraryFilters["publication"] })}
            />
            <SegRow
              id="manga-new-label"
              label={t("manga.tab.chapters")}
              options={[
                { value: "all", label: t("library.filterAll") },
                { value: "new", label: t("mlib.onlyNew") },
              ]}
              value={filters.onlyNew ? "new" : "all"}
              onChange={(v) => setFilter({ onlyNew: v === "new" })}
            />
            <SegRow
              id="manga-language-label"
              label={t("manga.languages")}
              options={LANGUAGE_CHOICES.map((v) => ({ value: v, label: v.toUpperCase().replace(",", " + ") }))}
              value={languages}
              onChange={chooseLanguages}
            />
            <GenreFilter
              id="manga-genre-label"
              options={genres}
              value={filters.genres}
              onChange={(g) => setFilter({ genres: g })}
            />
          </LibraryFilterBar>

          {visible.length === 0 ? (
            <div className="empty">
              {t(active || tab === "all" ? "common.noResults" : "mlib.emptyTab")}
              {!active && (
                <div className="empty-actions">
                  <button type="button" className="btn btn-primary" onClick={onSearch}>
                    {t("mlib.goCatalog")}
                  </button>
                </div>
              )}
            </div>
          ) : (
            <>
              {selected.size > 0 && (
                <BatchBar label={t("library.selectedCount", { count: selected.size })}>
                  {!batching && (
                    <Menu
                      label={t("library.batchMove")}
                      className="btn btn-ghost"
                      trigger={t("library.batchMove")}
                      items={MANGA_STATUSES.map((s) => ({
                        label: t(`manga.status.${s}`),
                        onSelect: () => void forSelected((id) => mangaSetStatus(id, s)),
                      }))}
                    />
                  )}
                  <ConfirmButton
                    label={t("library.bulkRemove")}
                    question={t("mlib.bulkRemoveConfirm", { count: selected.size })}
                    className="btn btn-ghost"
                    disabled={batching || selected.size === 0}
                    onConfirm={() => void forSelected(mangaUnfollow)}
                  />
                  <button type="button" className="btn btn-ghost" disabled={batching} onClick={endSelection}>
                    {t("library.deselectAll")}
                  </button>
                </BatchBar>
              )}
              <GradualGrid resetKey={[tab, sort, JSON.stringify(filters), genreKey(filters.genres)].join("|")}>
                {visible.map((item) => {
                  const { manga } = item;
                  return (
                    <MangaPosterCard
                      key={manga.id}
                      item={item}
                      novel={novels.get(manga.id)}
                      selectable={selectMode}
                      selected={selected.has(manga.id)}
                      onOpen={() => (selectMode ? toggleSelect(manga.id) : onOpen(manga.anilist_id))}
                      onRead={onRead}
                      menu={
                        <Menu
                          label={t("library.cardMenuAria")}
                          items={[
                            ...MANGA_STATUSES.filter((s) => s !== statusOf(item)).map((s) => ({
                              label: t("watch.moveTo", { status: t(`manga.status.${s}`) }),
                              onSelect: () => changeStatus(item, s),
                            })),
                            { label: t("library.unfollow"), onSelect: () => unfollow(item), danger: true },
                          ]}
                        />
                      }
                    />
                  );
                })}
              </GradualGrid>
            </>
          )}
        </>
      )}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </div>
  );
}
