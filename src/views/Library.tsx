import { memo, useCallback, useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { listLibrary, reclassifySeries, setWatchStatus } from "../api";
import { playNextUp } from "../lib/firstEpisode";
import { useT, type MessageKey } from "../i18n";
import { createFilterCache } from "../lib/createFilterCache";
import { formatProgress } from "../lib/airCountdown";
import { Menu } from "../components/Menu";
import { parseWatchStatus, watchStatusKey, WATCH_STATUSES, type WatchStatus } from "../lib/watchStatus";
import { PosterCard } from "../components/PosterCard";
import { BatchBar } from "../components/BatchBar";
import { ConfirmButton } from "../components/ConfirmButton";
import { UndoToast, type ToastContent } from "../components/UndoToast";
import { GradualGrid } from "../components/GradualGrid";
import { GenreFilter } from "../components/library/GenreFilter";
import { LibraryFilterBar, SegRow } from "../components/library/LibraryFilterBar";
import { ProgressTrack } from "../components/ProgressTrack";
import { PosterGridSkeleton } from "../components/Skeletons";
import { genreFilterCount, genreKey, matchesGenres, NO_GENRES, type GenreFilterState } from "../lib/genreFilter";
import type { LibraryItem, Series } from "../types";
import { sheetForAnilistId, useAnimeSheet } from "./AnimeSheet";
import { byScore } from "../lib/userScore";
import { Icon } from "../components/Icon";
import { LoadFailed } from "../components/LoadFailed";
import { keepSame } from "../lib/keepSame";
import { useSelection } from "../lib/useSelection";
import { SelectToggle } from "../components/SelectToggle";

type Status = "completed" | "watching" | "plan" | "paused" | "dropped";
// Airing / finished filter (lives under "Más filtros"; applies to every tab).
type AiringFilter = "all" | "airing" | "finished";
// The single primary navigation: one tab per derived status, plus "all".
type StatusFilter = "all" | Status;
type SortKey = "recent" | "title" | "progress" | "pending" | "score";
const SORT_KEYS: SortKey[] = ["recent", "title", "progress", "pending", "score"];
const STATUS_KEYS: StatusFilter[] = ["watching", "plan", "completed", "paused", "dropped", "all"];
const TAB_LABEL: Record<StatusFilter, MessageKey> = {
  watching: "library.watching",
  plan: "library.tabPlan",
  completed: "library.completed",
  paused: watchStatusKey("paused"),
  dropped: "library.dropped",
  all: "library.statusAll",
};
const SORT_LABEL: Record<SortKey, MessageKey> = {
  recent: "library.sortRecent",
  title: "library.sortTitle",
  progress: "library.sortProgress",
  pending: "library.sortPending",
  score: "library.sortScore",
};
const STATUS_ORDER: Record<Status, number> = { watching: 0, plan: 1, completed: 2, paused: 3, dropped: 4 };
const TAB_STORAGE_KEY = "aot.library.tab";
const SORT_STORAGE_KEY = "aot.library.sort";

// localStorage can throw or be empty (private window, blocked data): the view
// must render fine without it.
function readStored<T extends string>(key: string, allowed: readonly T[], fallback: T): T {
  try {
    const v = localStorage.getItem(key);
    if (v && (allowed as readonly string[]).includes(v)) return v as T;
  } catch {
    /* ignore */
  }
  return fallback;
}
function writeStored(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* ignore */
  }
}

// series.kind is dirty scraped free text: real type badges under a Spanish
// alias ("Pelicula") mixed in with the site's quality/version tags
// ("4K"/"Blu-Ray"/"Resubido"/"Sin Censura"/"Yaoi") and null. Fold all of
// that into a fixed, small set for the Tipo filter — the non-type tags (and
// null) bucket under "OTROS" rather than each becoming its own noisy
// option. See docs/superpowers/specs/2026-07-13-library-filters-design.md.
type NormalizedKind = "TV" | "MOVIE" | "OVA" | "ONA" | "SPECIAL" | "OTROS";
const KNOWN_KINDS: NormalizedKind[] = ["TV", "MOVIE", "OVA", "ONA", "SPECIAL"];

function normalizeKind(raw: string | null): NormalizedKind {
  if (!raw) return "OTROS";
  const upper = raw.trim().toUpperCase();
  if (upper === "PELICULA" || upper === "PELÍCULA") return "MOVIE";
  if ((KNOWN_KINDS as string[]).includes(upper)) return upper as NormalizedKind;
  return "OTROS";
}

// Status is derived, never stored (no user-set field exists). A catalog "Ya
// lo vi" swipe (watched_externally) is checked FIRST and unconditionally
// lands in "completed" — it has 0 scraped episodes (AniList catalog Seen
// never scrapes), so the total>0 rule below would otherwise misread it as
// "plan". Completed otherwise means the series is FINISHED (not airing) AND
// everything available is watched — an airing series you're caught up on
// (allSeen && is_airing) stays in "watching", because more episodes are
// still coming (it isn't done). A nonzero total is required so a
// followed-but-never-scraped series (total=0) never reads as completed.
// Everything with >0 seen that isn't completed is "watching" (incl.
// caught-up airing and partly-watched finished shows); 0 seen is "plan",
// never dividing by zero.
export function progressPct(seen: number, total: number): number {
  if (!total || total <= 0) return 0;
  return Math.min(100, Math.max(0, Math.round((seen / total) * 100)));
}

export function isAiring(it: LibraryItem): boolean {
  if (it.catalog_status) {
    const s = it.catalog_status.toUpperCase();
    if (s === "RELEASING" || s === "NOT_YET_RELEASED" || s === "HIATUS") return true;
    if (s === "FINISHED" || s === "CANCELLED") return false;
  }
  return it.series.is_airing;
}

/** The airing/finished filter, by the same notion of airing as the tabs (`isAiring`). */
export function byAiring(items: LibraryItem[], filter: AiringFilter): LibraryItem[] {
  return filter === "all" ? items : items.filter((it) => (filter === "airing") === isAiring(it));
}

export function effectiveTotal(it: LibraryItem): number {
  return Math.max(it.total_episodes, it.catalog_episodes ?? 0);
}

/** What the bulk "unfollow" may touch. A title that is not followed and was marked as watched is
 *  here only for that mark: removing it would erase the mark and drop it from the Library. */
export function bulkRemovable(items: readonly LibraryItem[], ids: readonly number[]): number[] {
  const kept = new Set(items.filter((it) => it.watched_externally && !it.series.followed).map((it) => it.series.id));
  return ids.filter((id) => !kept.has(id));
}

/** A followed title marked as watched keeps the mark when it is no longer followed. */
export function unfollowedAs(items: readonly LibraryItem[], id: number): "None" | "WatchedExternally" {
  return items.some((it) => it.series.id === id && it.watched_externally) ? "WatchedExternally" : "None";
}

export function statusOf(it: LibraryItem): Status {
  // The user's own choice wins over everything derived below.
  const explicit = parseWatchStatus(it.watch_status);
  if (explicit) return explicit === "planned" ? "plan" : explicit;
  if (it.watched_externally) return "completed";
  const allScrapedSeen = it.total_episodes > 0 && it.seen_episodes >= it.total_episodes;
  const catalogSeen = it.catalog_episodes != null ? it.seen_episodes >= it.catalog_episodes : true;
  const allSeen = allScrapedSeen && catalogSeen;
  if (allSeen && !isAiring(it)) return "completed";
  if (it.seen_episodes > 0) return "watching";
  return "plan";
}

// "Viendo"/"Completadas" sort: most-recently-watched first, NULLs (never
// watched, or watched before the `seen_at` column existed) sort last,
// title as a stable tie-break.
function byRecentWatched(a: LibraryItem, b: LibraryItem): number {
  if (a.last_watched_at == null && b.last_watched_at == null) {
    return a.series.title.localeCompare(b.series.title);
  }
  if (a.last_watched_at == null) return 1;
  if (b.last_watched_at == null) return -1;
  return (
    b.last_watched_at.localeCompare(a.last_watched_at) ||
    a.series.title.localeCompare(b.series.title)
  );
}

function byTitle(a: LibraryItem, b: LibraryItem): number {
  return a.series.title.localeCompare(b.series.title);
}

export function progressRatio(it: LibraryItem): number {
  if (it.watched_externally && it.total_episodes === 0) return 1;
  const total = effectiveTotal(it);
  return total ? it.seen_episodes / total : 0;
}

export function pendingCount(it: LibraryItem): number {
  const total = effectiveTotal(it);
  return Math.max(0, total - it.seen_episodes);
}

// Most progress first; ties fall back to recency.
function comparatorFor(sort: SortKey): (a: LibraryItem, b: LibraryItem) => number {
  switch (sort) {
    case "title":
      return byTitle;
    case "progress":
      return (a, b) => progressRatio(b) - progressRatio(a) || byRecentWatched(a, b);
    case "score":
      return byScore((it: LibraryItem) => it.user_score, byRecentWatched);
    case "pending":
      return (a, b) => pendingCount(b) - pendingCount(a) || byRecentWatched(a, b);
    default:
      return byRecentWatched;
  }
}

const LibraryCard = memo(function LibraryCard({
  item,
  onOpenSeries,
  onChanged,
  selectMode,
  selected,
  onToggleSelect,
  onOpenNewSeason,
}: {
  item: LibraryItem;
  onOpenSeries: (s: Series) => void;
  /** Open the airing sequel (AniList id) in the app's anime sheet. */
  onOpenNewSeason: (anilistId: number) => void;
  onChanged: () => void;
  selectMode: boolean;
  selected: boolean;
  onToggleSelect: (id: number) => void;
}) {
  const t = useT();

  // Overflow menu — reclassify actions
  // (see docs/superpowers/specs/2026-07-11-reversibility-classifications-design.md).
  async function unfollow() {
    await reclassifySeries(item.series.id, "None");
    onChanged();
  }

  async function moveToWant() {
    await reclassifySeries(item.series.id, "Want");
    onChanged();
  }

  // Menu: "watching" cards, plus watched-externally cards ("Ya lo vi" from the
  // catalog), which are a manual mark and so always need an undo path.
  // "Plan" and derived-completed cards have nothing to reclassify from.
  const showMenu = true;
  const current = statusOf(item);
  const currentWatch: WatchStatus = current === "plan" ? "planned" : current;
  async function changeState(next: WatchStatus) {
    await setWatchStatus(item.series.id, next);
    onChanged();
  }
  const stateItems = WATCH_STATUSES.filter((s) => s !== currentWatch).map((s) => ({
    label: t("watch.moveTo", { status: t(watchStatusKey(s)) }),
    onSelect: () => changeState(s),
  }));
  const next = item.next_episode;
  const noEpisodes = item.watched_externally && item.total_episodes === 0;
  // Nothing out yet: "0 / 0" and an empty bar would look like something not started.
  const nothingYet = !noEpisodes && effectiveTotal(item) === 0 && item.seen_episodes === 0;

  // The play button sits in PosterCard's action slot, which already stops
  // click/keys from reaching the card, so Enter on it never also opens the
  // series.
  function playNext(e: MouseEvent<HTMLElement>) {
    if (next) {
      void playNextUp({ series: item.series, episode: next }, e.currentTarget);
    }
  }

  return (
    <PosterCard
      title={item.series.title}
      coverUrl={item.series.cover_url}
      genres={item.genres}
      meta={
        noEpisodes
          ? t("library.watchedExternally")
          : nothingYet
            ? t("library.noEpisodesYet")
            : formatProgress(item.seen_episodes, effectiveTotal(item))
      }
      selectable={selectMode}
      selected={selectMode && selected}
      onActivate={() => (selectMode ? onToggleSelect(item.series.id) : onOpenSeries(item.series))}
      corner={
        <>
          {next && <span className="chip lib-ep-pill">{t("library.epPill", { number: next.number })}</span>}
          {item.new_season_anilist_id != null && !selectMode && (
            <button
              type="button"
              className="chip lib-ep-pill"
              onClick={(e) => {
                e.stopPropagation();
                if (item.new_season_anilist_id != null) onOpenNewSeason(item.new_season_anilist_id);
              }}
            >
              {t("watch.newSeasonAiring")}
            </button>
          )}
          {showMenu && !selectMode && (
            <div className="card-menu-wrap">
              <Menu
                label={t("library.cardMenuAria")}
                items={[
                  ...stateItems,
                  ...(item.watched_externally
                    ? [{ label: t("library.markNotWatched"), onSelect: unfollow, danger: true }]
                    : current === "watching" || item.series.followed
                      ? [
                          { label: t("library.moveToWant"), onSelect: moveToWant },
                          { label: t("library.unfollow"), onSelect: unfollow, danger: true },
                        ]
                      : []),
                ]}
              />
            </div>
          )}
        </>
      }
      action={
        next ? (
          <button type="button" className="btn btn-primary btn-sm" onClick={playNext}>
            <Icon name="play" /> {t("library.playNext", { number: next.number })}
          </button>
        ) : undefined
      }
      footer={
        nothingYet ? undefined : (
          <ProgressTrack
            className="lib-progress"
            label={t("library.progressAria", {
              title: item.series.title,
              seen: item.seen_episodes,
              total: effectiveTotal(item),
            })}
            value={noEpisodes ? 1 : item.seen_episodes}
            max={noEpisodes ? 1 : effectiveTotal(item)}
          />
        )
      }
    />
  );
});

// Survives unmount/remount of this view (tab switch in App.tsx).
const libraryFilterCache = createFilterCache<{
  query: string;
  airingFilter: AiringFilter;
  statusFilter: StatusFilter;
  typeFilter: string;
  genres: GenreFilterState;
  studioFilter: string;
}>();
// The last list read, shown at once on the way back to this tab while it is read again.
let lastItems: LibraryItem[] | null = null;

export function Library({
  refreshSignal,
  onOpenSeries,
  onGoToListas,
  onGoAiring,
  onAddSeen,
}: {
  refreshSignal?: number;
  onOpenSeries: (s: Series) => void;
  onGoToListas?: () => void;
  onGoAiring?: () => void;
  onAddSeen?: () => void;
}) {
  const t = useT();
  const [items, setItems] = useState<LibraryItem[]>(() => lastItems ?? []);
  // The "new season airing" chip opens the sequel in the app's sheet, not on AniList.
  const newSeasonSheet = useAnimeSheet();
  const openSheet = newSeasonSheet.open;
  const openNewSeason = useCallback(
    (id: number) => {
      const fallback = { id, title: t("watch.newSeasonAiring"), cover_url: "", url: `https://anilist.co/anime/${id}` };
      void sheetForAnilistId(id, fallback).then((a) => openSheet(a));
    },
    [openSheet, t]
  );
  // False until the first listLibrary settles: skeleton cards hold the grid's
  // space instead of flashing the empty state.
  const [loaded, setLoaded] = useState(lastItems !== null && lastItems.length > 0);
  const [failed, setFailed] = useState(false);
  const [query, setQuery] = useState(() => libraryFilterCache.current?.query ?? "");
  const [debouncedQuery, setDebouncedQuery] = useState(query);

  // Typing is debounced so each keystroke does not re-filter every card;
  // clearing the search applies at once.
  useEffect(() => {
    if (!query) {
      setDebouncedQuery("");
      return;
    }
    const timer = setTimeout(() => {
      setDebouncedQuery(query);
    }, 150);
    return () => clearTimeout(timer);
  }, [query]);
  const [airingFilter, setAiringFilter] = useState<AiringFilter>(() => libraryFilterCache.current?.airingFilter ?? "all");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>(
    () => libraryFilterCache.current?.statusFilter ?? readStored(TAB_STORAGE_KEY, STATUS_KEYS, "watching")
  );
  const [sort, setSort] = useState<SortKey>(() => readStored(SORT_STORAGE_KEY, SORT_KEYS, "recent"));
  useEffect(() => writeStored(TAB_STORAGE_KEY, statusFilter), [statusFilter]);
  useEffect(() => writeStored(SORT_STORAGE_KEY, sort), [sort]);
  const [typeFilter, setTypeFilter] = useState<string>(() => libraryFilterCache.current?.typeFilter ?? "all");
  const [genres, setGenres] = useState<GenreFilterState>(() => libraryFilterCache.current?.genres ?? NO_GENRES);
  const [studioFilter, setStudioFilter] = useState<string>(() => libraryFilterCache.current?.studioFilter ?? "all");
  const secondaryActiveCount =
    genreFilterCount(genres) + (studioFilter !== "all" ? 1 : 0) + (airingFilter !== "all" ? 1 : 0);
  // The status tab is navigation, not a filter, so it is not counted here.
  const anyFilterActive = query !== "" || typeFilter !== "all" || secondaryActiveCount > 0;
  function clearAllFilters() {
    setQuery("");
    setAiringFilter("all");
    setTypeFilter("all");
    setStudioFilter("all");
    setGenres(NO_GENRES);
  }

  // Persist filter state to the module-level cache on every change
  useEffect(() => {
    libraryFilterCache.write({ query, airingFilter, statusFilter, typeFilter, genres, studioFilter });
  }, [query, airingFilter, statusFilter, typeFilter, genres, studioFilter]);

  const [batching, setBatching] = useState(false);
  const [toast, setToast] = useState<ToastContent | null>(null);
  const pageRef = useRef<HTMLDivElement>(null);
  const selection = useSelection<true>(batching, pageRef);
  const { selecting: selectMode, selected, toggle, clear: clearSelected, end: endSelection } = selection;
  const toggleSelect = useCallback((id: number) => toggle(id, true), [toggle]);

  // A selection is scoped to the set it was made in: every filter here can
  // hide already-selected cards, and the batch bar kept claiming "5
  // seleccionadas" — and kept acting on all 5 — for rows the user could no
  // longer see under the new filter. Search-then-select is one search, so
  // any filter change drops the selection rather than silently carrying it
  // across. `selectMode` deliberately survives (the user is still picking).
  useEffect(clearSelected, [clearSelected, query, statusFilter, airingFilter, typeFilter, genres, studioFilter]);

  // Both bulk actions reconcile the UI in `finally`, never only on success:
  // the loop is one backend call per id, so a rejection on item 3 of 5 still
  // leaves items 1-2 reclassified in the DB. Reloading (and dropping the
  // selection) only in the happy path left those two rendering their
  // pre-action state, with the select-mode bar still up as if nothing had
  // happened.
  async function bulkMove(status: WatchStatus) {
    if (selected.size === 0) return;
    setBatching(true);
    try {
      const ids = [...selected.keys()];
      for (const id of ids) {
        await setWatchStatus(id, status);
      }
    } catch (e) {
      console.error("Bulk status change failed:", e);
    } finally {
      endSelection();
      setBatching(false);
      load();
    }
  }

  async function bulkRemove() {
    if (selected.size === 0) return;
    setBatching(true);
    const ids = [...selected.keys()];
    const removable = bulkRemovable(items, ids);
    const kept = ids.length - removable.length;
    let done = 0;
    try {
      for (const id of removable) {
        await reclassifySeries(id, unfollowedAs(items, id));
        done += 1;
      }
    } catch (e) {
      console.error("Bulk remove failed:", e);
    } finally {
      endSelection();
      setBatching(false);
      load();
      // Fewer than asked for: say so, and why.
      if (done < ids.length) {
        const failed = removable.length - done;
        const parts = [t("library.bulkRemoveDone", { done })];
        if (kept > 0) parts.push(t("library.bulkRemoveKept", { kept }));
        if (failed > 0) parts.push(t("library.bulkRemoveFailed", { failed }));
        setToast({ id: Date.now(), message: parts.join(" ") });
      }
    }
  }

  const load = useCallback(() => {
    listLibrary()
      .then((read) => {
        const next = keepSame(lastItems ?? [], read, (it) => it.series.id);
        lastItems = next;
        setItems(next);
        setFailed(false);
      })
      .catch((e) => {
        console.error("listLibrary failed:", e);
        setFailed(true);
      })
      .finally(() => setLoaded(true));
  }, []);

  useEffect(() => {
    load();
  }, [load, refreshSignal]);

  // Option lists are built from the whole library (not the currently
  // filtered subset), so picking one filter never makes the others' option
  // lists shrink out from under the user.
  const typeOptions = useMemo(() => {
    const present = new Set<NormalizedKind>(items.map((it) => normalizeKind(it.kind)));
    const ordered = KNOWN_KINDS.filter((k) => present.has(k));
    if (present.has("OTROS")) ordered.push("OTROS");
    return ordered;
  }, [items]);

  const genreOptions = useMemo(() => {
    const present = new Set<string>();
    for (const it of items) for (const g of it.genres) present.add(g);
    return [...present].sort((a, b) => a.localeCompare(b));
  }, [items]);

  // Derived client-side (not a backend facets call, unlike Catálogo's studio
  // select) — Library's full item list is already loaded client-side, same
  // reasoning as genreOptions above. Most rows will have studio: null
  // (unlinked followed series never get native studio data — see
  // LibraryItem.studio's doc comment), so those rows simply never
  // contribute an option here; they still show under the "all" default.
  const studioOptions = useMemo(() => {
    const present = new Set<string>();
    for (const it of items) if (it.studio) present.add(it.studio);
    return [...present].sort((a, b) => a.localeCompare(b));
  }, [items]);

  const filtered = useMemo(() => {
    const q = debouncedQuery.trim().toLowerCase();
    return items.filter((it) => {
      if (q && !it.series.title.toLowerCase().includes(q)) return false;
      if (typeFilter !== "all" && normalizeKind(it.kind) !== typeFilter) return false;
      if (!matchesGenres(genres, it.genres)) return false;
      // "all" never hides unlinked (studio: null) rows — only an explicit
      // studio selection filters them out.
      if (studioFilter !== "all" && it.studio !== studioFilter) return false;
      return true;
    });
  }, [items, debouncedQuery, typeFilter, genres, studioFilter]);

  // The airing/finished filter (under "Más filtros") applies to every tab.
  const scoped = useMemo(() => byAiring(filtered, airingFilter), [filtered, airingFilter]);

  // Tab counts follow the other filters, so a tab never promises rows the
  // grid will not show.
  const counts = useMemo(() => {
    const c = { watching: 0, plan: 0, completed: 0, paused: 0, dropped: 0, all: scoped.length };
    for (const it of scoped) c[statusOf(it)] += 1;
    return c;
  }, [scoped]);

  // "Todas" is one flat grid: grouped by status (watching, plan, completed)
  // with the chosen sort applied inside each group, except for a non-default
  // sort, which orders the whole list.
  const visible = useMemo(() => {
    const cmp = comparatorFor(sort);
    const list = scoped.filter((it) => statusFilter === "all" || statusOf(it) === statusFilter);
    if (statusFilter === "all" && sort === "recent") {
      return list.sort(
        (a, b) => STATUS_ORDER[statusOf(a)] - STATUS_ORDER[statusOf(b)] || cmp(a, b)
      );
    }
    return list.sort(cmp);
  }, [scoped, statusFilter, sort]);
  const visibleCount = visible.length;

  return (
    <div className="page" ref={pageRef}>
      <div className="page-head">
        <h2 className="page-title">{t("nav.library")}</h2>
        <div className="spacer" />
        <span className="muted">
          {items.length > 0 && t("common.seriesCount", { count: visibleCount })}
        </span>
        {(selectMode || items.length > 0) && <SelectToggle selection={selection} busy={batching} />}
      </div>

      {!loaded ? (
        <PosterGridSkeleton />
      ) : failed && items.length === 0 ? (
        <LoadFailed
          onRetry={() => {
            setLoaded(false);
            load();
          }}
        />
      ) : items.length === 0 ? (
        <div className="empty">
          {t("library.emptyTitle")}
          <br />
          {t("library.emptyHint")}
          {onGoAiring && (
            <div className="empty-actions">
              <button type="button" className="btn btn-primary" onClick={onGoAiring}>
                {t("library.goAiring")}
              </button>
              {onAddSeen && (
                <button type="button" className="btn" onClick={onAddSeen}>
                  {t("starter.open")}
                </button>
              )}
            </div>
          )}
        </div>
      ) : (
        <>
          <LibraryFilterBar
            idPrefix="library"
            query={query}
            onQuery={setQuery}
            tabs={STATUS_KEYS.map((f) => ({ value: f, label: t(TAB_LABEL[f]), count: counts[f] }))}
            tab={statusFilter}
            onTab={(f) => setStatusFilter(f as StatusFilter)}
            selects={[
              {
                label: t("library.filterType"),
                options: [
                  { value: "all", label: t("library.typeAll") },
                  ...typeOptions.map((k) => ({ value: k, label: k === "OTROS" ? t("library.typeOther") : k })),
                ],
                value: typeFilter,
                onChange: setTypeFilter,
              },
              {
                label: t("library.sortLabel"),
                options: SORT_KEYS.map((k) => ({ value: k, label: t(SORT_LABEL[k]) })),
                value: sort,
                onChange: (k) => setSort(k as SortKey),
              },
            ]}
            moreCount={secondaryActiveCount}
            anyActive={anyFilterActive}
            onClear={clearAllFilters}
          >
            <SegRow
              id="lib-airing-label"
              label={t("library.filterLabel")}
              options={[
                { value: "all", label: t("library.filterAll") },
                { value: "airing", label: t("library.filterAiring") },
                { value: "finished", label: t("library.filterFinished") },
              ]}
              value={airingFilter}
              onChange={(f) => setAiringFilter(f as AiringFilter)}
            />
            {studioOptions.length > 0 && (
              <div className="filter-collapsible-row">
                <label className="filter-label" htmlFor="lib-studio-select">
                  {t("library.filterStudio")}
                </label>
                <select
                  id="lib-studio-select"
                  className="input filter-select"
                  value={studioFilter}
                  onChange={(e) => setStudioFilter(e.target.value)}
                >
                  <option value="all">{t("library.studioAll")}</option>
                  {studioOptions.map((s) => (
                    <option key={s} value={s}>
                      {s}
                    </option>
                  ))}
                </select>
              </div>
            )}
            <GenreFilter id="lib-genre-label" options={genreOptions} value={genres} onChange={setGenres} />
          </LibraryFilterBar>

          {visibleCount === 0 ? (
            <div className="empty">
              {anyFilterActive || statusFilter === "all"
                ? t("common.noResults")
                : t(
                    statusFilter === "watching"
                      ? "library.emptyWatching"
                      : statusFilter === "plan"
                        ? "library.emptyPlan"
                        : statusFilter === "paused"
                          ? "library.emptyPaused"
                          : statusFilter === "dropped"
                            ? "library.emptyDropped"
                            : "library.emptyCompleted"
                  )}
              {statusFilter === "watching" && !anyFilterActive && (
                <div className="empty-actions">
                  <button type="button" className="btn btn-primary" onClick={() => setStatusFilter("plan")}>
                    {t("library.goPlan")}
                  </button>
                </div>
              )}
              {statusFilter === "plan" && !anyFilterActive && onGoToListas && (
                <>
                  <br />
                  <button type="button" className="btn btn-primary btn-sm lib-empty-cta" onClick={onGoToListas}>
                    {t("library.backlogBannerBtn")}
                  </button>
                </>
              )}
            </div>
          ) : (
            <>
              {statusFilter === "plan" && onGoToListas && (
                <div className="backlog-shortcut-banner">
                  <div className="backlog-shortcut-text">
                    <span className="backlog-shortcut-title">{t("library.backlogBannerTitle")}</span>
                    <span className="muted text-sm">{t("library.backlogBannerDesc")}</span>
                  </div>
                  <button type="button" className="btn btn-primary btn-sm" onClick={onGoToListas}>
                    {t("library.backlogBannerBtn")} <Icon name="forward" />
                  </button>
                </div>
              )}
              <div className="select-stack">
                {selectMode && (
                  <BatchBar label={t("library.selectedCount", { count: selected.size })}>
                    <Menu
                      label={t("library.batchMove")}
                      className="btn btn-ghost"
                      trigger={t("library.batchMove")}
                      disabled={batching || selected.size === 0}
                      items={WATCH_STATUSES.map((s) => ({
                        label: t(watchStatusKey(s)),
                        onSelect: () => void bulkMove(s),
                      }))}
                    />
                    <ConfirmButton
                      label={t("library.bulkRemove")}
                      question={t("library.bulkRemoveConfirm", { count: selected.size })}
                      className="btn btn-ghost"
                      disabled={batching || selected.size === 0}
                      onConfirm={() => void bulkRemove()}
                    />
                    <button
                      type="button"
                      className="btn btn-ghost"
                      onClick={endSelection}
                      disabled={batching || selected.size === 0}
                    >
                      {t("library.deselectAll")}
                    </button>
                  </BatchBar>
                )}
                <GradualGrid resetKey={[statusFilter, sort, debouncedQuery, airingFilter, typeFilter, studioFilter, genreKey(genres)].join("|")}>
                  {visible.map((it) => (
                    <LibraryCard
                      key={it.series.id}
                      item={it}
                      onOpenSeries={onOpenSeries}
                      onChanged={load}
                      selectMode={selectMode}
                      selected={selected.has(it.series.id)}
                      onToggleSelect={toggleSelect}
                      onOpenNewSeason={openNewSeason}
                    />
                  ))}
                </GradualGrid>
              </div>
            </>
          )}
        </>
      )}
      {newSeasonSheet.element}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </div>
  );
}
