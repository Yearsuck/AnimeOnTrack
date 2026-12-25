import { memo, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  decideCatalogCard,
  getAnimeCatalog,
  getCatalogFacets,
  linkCatalogSeries,
  syncAnimeCatalog,
} from "../api";
import { useT } from "../i18n";
import { createFilterCache } from "../lib/createFilterCache";
import { genreLabel } from "../lib/genreLabel";
import { formatLabel, sortFormats } from "../lib/formatLabel";
import { useFormatNumber } from "../lib/formatNumber";
import { PosterCard, posterMetaLine } from "../components/PosterCard";
import { Menu } from "../components/Menu";
import { ProgressTrack } from "../components/ProgressTrack";
import { usePresence } from "../lib/usePresence";
import { decideArgs, startAndFind, startTitle } from "../lib/catalogDecision";
import { playNextUp, type NextUp } from "../lib/firstEpisode";
import { startSeriesSequentially, summarizeStart } from "../lib/startWatchingQueue";
import type { CatalogAnime, CatalogFacets, CatalogFilter, CatalogSyncProgress } from "../types";
import type { MessageKey } from "../i18n";
import { SortSelect } from "../components/filters";
import { BatchBar } from "../components/BatchBar";
import { FilterDrawer } from "../components/catalog/FilterDrawer";
import { ActiveFilters, FiltersButton, GenreTiles, LoadMore } from "../components/catalog/Results";
import { useCatalogFilters, type CatalogFilterMemory } from "../components/catalog/useCatalogFilters";
import { SearchField } from "../components/SearchField";
import { PosterGridSkeleton } from "../components/Skeletons";
import { isBrowseFilter, pickThisWeek } from "./catalog/browse";
import { CatalogHero, useCountdownText, useNowSecs } from "./catalog/CatalogHero";
import { CatalogShelf, clearShelfCache } from "./catalog/CatalogShelf";
import { useAnimeSheet } from "./AnimeSheet";
import { Icon } from "../components/Icon";
import { LoadFailed } from "../components/LoadFailed";
import { catalogView, type Answered } from "../components/catalog/catalogView";
import { useSelection } from "../lib/useSelection";
import { SelectToggle } from "../components/SelectToggle";
import "../styles/filters.css";
import "../styles/catalog.css";

// decide_catalog_card args for a catalog row. CatalogAnime.id is AniList's
// own numeric id (the catalog PK), which is exactly the anilistId the
// command keys its synthetic series row on.
const RESTORE_PAGE_CAP = 4;

// Browse-mode shelves. Module constants so a re-render hands each shelf the
// same filter object.
const AIRING_FILTER: CatalogFilter = { status: "RELEASING" };
const UPCOMING_FILTER: CatalogFilter = { status: "NOT_YET_RELEASED" };
const TOP_RATED_FILTER: CatalogFilter = { sort: "score_desc" };
const FINISHED_FILTER: CatalogFilter = { status: "FINISHED" };

const STATUSES = [
  ["RELEASING", "filters.statusReleasing"],
  ["FINISHED", "filters.statusFinished"],
  ["NOT_YET_RELEASED", "filters.statusNotYetReleased"],
  ["HIATUS", "filters.statusHiatus"],
  ["CANCELLED", "filters.statusCancelled"],
] as const;
const STATUS_LABEL: Record<string, MessageKey> = Object.fromEntries(STATUSES);

const SORT_LABEL: Record<string, MessageKey> = {
  popularity: "filters.sortPopularity",
  score_desc: "filters.sortScoreDesc",
  score_asc: "filters.sortScoreAsc",
  newest: "filters.sortNewest",
  oldest: "filters.sortOldest",
  title: "filters.sortTitle",
};


const EMPTY_FACETS: CatalogFacets = { genres: [], formats: [], studios: [] };

// Module-level cache for catalog facets so tab switching does not re-run the
// ~150ms SQLite scan across all ~22k titles on every remount.
let cachedFacets: CatalogFacets | null = null;
// Same for browse mode's airing rows (hero + first shelf).
let airingCache: CatalogAnime[] | null = null;

// Survives unmount/remount of this view (tab switch in App.tsx).
const catalogFilterCache = createFilterCache<CatalogFilterMemory>();
// How far the results had been paged, for the same trip.
let pageCache = 1;

/** Memoized: a page more, a selection or a tick of the countdowns redrew every card shown. */
const ResultCard = memo(function ResultCard({
  anime: a,
  selecting,
  selected,
  busy,
  onToggle,
  onWatch,
  onInfo,
}: {
  anime: CatalogAnime;
  /** Cards are being picked: a click selects instead of opening the sheet. */
  selecting: boolean;
  selected: boolean;
  busy: boolean;
  onToggle: (a: CatalogAnime) => void;
  onWatch: (a: CatalogAnime, origin: Element) => void;
  onInfo: (a: CatalogAnime, origin?: Element | null) => void;
}) {
  const t = useT();
  return (
    <PosterCard
      title={a.title}
      coverUrl={a.cover_url}
      format={a.format}
      genres={a.genres}
      meta={posterMetaLine(t, { episodes: a.episodes, score: a.average_score })}
      selectable={selecting}
      action={
        <button
          type="button"
          className="btn btn-primary btn-sm"
          disabled={busy}
          onClick={(e) => onWatch(a, e.currentTarget)}
        >
          <Icon name="play" /> {t("catalog.watchNow")}
        </button>
      }
      selected={selected}
      onActivate={(poster) => (selecting ? onToggle(a) : onInfo(a, poster))}
      onCheck={() => onToggle(a)}
    />
  );
});

export function Catalog({
  onChanged,
  headExtra,
}: {
  onChanged?: () => void;
  /** Section switch (Explorar / Descubrir / Listas) rendered next to the title. */
  headExtra?: ReactNode;
}) {
  const t = useT();
  const formatNumber = useFormatNumber();

  const EPISODE_OPTIONS: { value: string; label: string }[] = useMemo(
    () => [
      { value: "", label: t("catalog.anyDuration") },
      { value: "1", label: t("catalog.oneEpisode") },
      { value: "2-12", label: t("catalog.episodes2to12") },
      { value: "13-26", label: t("catalog.episodes13to26") },
      { value: "27+", label: t("catalog.episodes27plus") },
      { value: "unknown", label: t("catalog.unknownDuration") },
    ],
    [t]
  );
  const [items, setItems] = useState<CatalogAnime[]>([]);
  const [page, setPage] = useState(() => Math.min(pageCache, RESTORE_PAGE_CAP));
  const [hasNextPage, setHasNextPage] = useState(true);
  const [totalSynced, setTotalSynced] = useState<number | null>(null);
  const [totalMatching, setTotalMatching] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  // The filters the answer on screen was asked with, and those whose request failed.
  const [answered, setAnswered] = useState<CatalogFilter | null>(null);
  const [failedFor, setFailedFor] = useState<CatalogFilter | null>(null);
  const [syncFailed, setSyncFailed] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [syncProgress, setSyncProgress] = useState<CatalogSyncProgress | null>(null);
  const syncingRef = useRef(false);
  const syncPresence = usePresence(syncing);
  const [moreFailed, setMoreFailed] = useState(false);
  // Browse mode's airing rows feed both the hero and the first shelf.
  const [airing, setAiring] = useState<CatalogAnime[] | null>(() => airingCache);
  const [airingFailed, setAiringFailed] = useState(false);
  useEffect(() => {
    airingCache = airing;
  }, [airing]);

  const [facets, setFacets] = useState<CatalogFacets>(() => cachedFacets ?? EMPTY_FACETS);
  const {
    filters,
    patch,
    toggleGenre,
    clear: clearFilters,
    browse,
    chips,
    ...tools
  } = useCatalogFilters(catalogFilterCache, {
    genre: (g) => genreLabel(t, g),
    format: (f) => formatLabel(t, f),
    status: (s) => (s in STATUS_LABEL ? t(STATUS_LABEL[s]) : s),
    sort: (s) => t("catalog.sortChip", { sort: s in SORT_LABEL ? t(SORT_LABEL[s]) : s }),
    episodes: (e) => EPISODE_OPTIONS.find((o) => o.value === e)?.label ?? e,
    hideWatched: t("catalog.hideWatched"),
  });
  useEffect(() => {
    pageCache = page;
  }, [page]);

  // Multi-select + batch actions. The selected map holds the full card object
  // (not just the id) so a selection survives pagination / scroll-out.
  const [batching, setBatching] = useState(false);
  const viewTopRef = useRef<HTMLDivElement>(null);
  const selection = useSelection<CatalogAnime>(batching, viewTopRef);
  const { selecting: selectMode, selected, toggle, clear: clearSelected, end: endSelection } = selection;
  const [batchMsg, setBatchMsg] = useState<string | null>(null);
  /** Goes with the message: the first episode of the one title just started. */
  const [next, setNext] = useState<NextUp | null>(null);

  const batchingRef = useRef(false);
  batchingRef.current = batching;
  const toggleSelect = useCallback(
    (a: CatalogAnime) => {
      toggle(a.id, a);
      if (!batchingRef.current) setBatchMsg(null);
    },
    [toggle]
  );

  // "Quiero ver" is fully local (decide_catalog_card never scrapes), so the
  // decides may run concurrently.
  async function batchWant() {
    setBatching(true);
    setBatchMsg(null);
    try {
      const cards = [...selected.values()];
      await Promise.all(cards.map((a) => decideCatalogCard(decideArgs(a, "Want"))));
      endSelection();
      setBatchMsg(t("catalog.batchWantDone", { count: cards.length }));
    } catch (e) {
      setBatchMsg(t("errors.generic", { detail: String(e) }));
    } finally {
      setBatching(false);
    }
  }

  // "Ya visto": the decides are local (batched), but each resulting site link
  // is a real scrape — those are run STRICTLY serialized (one at a time) so
  // marking 50 seen can never fire 50 parallel scrapes at the Cloudflare-
  // fronted site. See project-scraping-scope.
  async function batchSeen() {
    setBatching(true);
    setBatchMsg(null);
    try {
      const cards = [...selected.values()];
      const ids = await Promise.all(cards.map((a) => decideCatalogCard(decideArgs(a, "Seen"))));
      endSelection();
      for (let i = 0; i < ids.length; i++) {
        setBatchMsg(t("catalog.linking", { current: i + 1, total: ids.length }));
        try {
          await linkCatalogSeries(ids[i]);
        } catch (e) {
          console.error("linkCatalogSeries failed for", ids[i], e);
        }
      }
      setBatchMsg(t("catalog.batchSeenDone", { count: cards.length }));
    } catch (e) {
      setBatchMsg(t("errors.generic", { detail: String(e) }));
    } finally {
      setBatching(false);
    }
  }

  // "Empezar a ver": turns each catalog card into a local "Want" series and
  // requests startWatching to scrape/link on the active pirate site.
  // Must run strictly serialized via startSeriesSequentially because scraping
  // hits Cloudflare-fronted sites.
  async function runStartWatching(cards: CatalogAnime[], clearSelection = false) {
    if (cards.length === 0) return;
    setBatching(true);
    setNext(null);
    setBatchMsg(t("catalog.starting", { current: 1, total: cards.length }));
    try {
      let found: NextUp | null = null;
      const counts = await startSeriesSequentially(
        cards,
        async (a) => {
          if (cards.length > 1) return startTitle(a);
          const started = await startAndFind(a);
          found = started.next;
          return started.result;
        },
        (current, total) => {
          setBatchMsg(t("catalog.starting", { current, total }));
        }
      );

      if (clearSelection) {
        endSelection();
      }

      // Started series show up in Pendientes: refresh its badge now, not at the next refresh.
      if (counts.started + counts.alreadyStarted > 0) onChanged?.();

      if (cards.length === 1 && counts.notFound === 1) {
        setBatchMsg(t("catalog.startNotFound", { title: cards[0].title }));
      } else if (found) {
        setNext(found);
        setBatchMsg(t("catalog.startedOne", { title: cards[0].title }));
      } else {
        const { started, problems } = summarizeStart(counts);
        setBatchMsg(t("catalog.batchStartDone", { started, problems }));
      }
    } catch (e) {
      setBatchMsg(t("errors.generic", { detail: String(e) }));
    } finally {
      setBatching(false);
    }
  }

  /** "Ver" on a card: start it and open its first episode left, in one click. */
  async function watchNow(a: CatalogAnime, origin: Element) {
    setBatching(true);
    setNext(null);
    setBatchMsg(t("catalog.lookingFor", { title: a.title }));
    try {
      const { result, next: found } = await startAndFind(a);
      if (result === "started" || result === "alreadyStarted") onChanged?.();
      if (found) {
        setBatchMsg(null);
        await playNextUp(found, origin.isConnected ? origin : null);
      } else {
        const why = result === "failed" ? "startFailed" : result === "notFound" ? "startNotFound" : "nothingToWatch";
        setBatchMsg(t(`catalog.${why}`, { title: a.title }));
      }
    } finally {
      setBatching(false);
    }
  }

  const watchRef = useRef(watchNow);
  watchRef.current = watchNow;
  const watch = useCallback((a: CatalogAnime, origin: Element) => void watchRef.current(a, origin), []);

  async function batchStart() {
    await runStartWatching([...selected.values()], true);
  }

  const filter = useMemo<CatalogFilter>(
    () => ({
      search: filters.search || undefined,
      genres: filters.selectedGenres.length ? filters.selectedGenres : undefined,
      format: filters.format || undefined,
      min_score: filters.minScore ?? undefined,
      max_score: filters.maxScore ?? undefined,
      min_start_date: filters.minStartDate ?? undefined,
      max_start_date: filters.maxStartDate ?? undefined,
      status: filters.status || undefined,
      sort: filters.sort || undefined,
      episodes: filters.episodes || undefined,
      studio: filters.studio || undefined,
      hide_watched: filters.hideWatched || undefined,
    }),
    [filters]
  );

  // Monotonic id for the newest in-flight load, same guard Stats.tsx uses.
  // Several triggers can overlap — a "Cargar más" click, the debounced
  // search settling, a filter select, a finished sync — and without this the
  // state reflected whichever request happened to settle last: a page-4
  // response landing after the user retyped the search got appended to the
  // now-unrelated filtered list.
  const loadSeq = useRef(0);
  // Leaving the tab must stop a load that is still walking pages: every page
  // is a DB read behind the AppState mutex and the synchronous Stats commands
  // opened next wait on that mutex on the main thread, so a quick
  // Catálogo -> Estadísticas froze the window until the old loop finished.
  useEffect(
    () => () => {
      loadSeq.current++;
    },
    []
  );

  // Replace the list with pages 1..lastPage. `lastPage === 1` is the
  // ordinary reload; larger values only come from the remount restore below.
  // Sequential rather than Promise.all: get_anime_catalog is a local SQLite
  // read behind the AppState mutex, so parallel invokes would just queue on
  // that lock.
  const loadThrough = useCallback(
    async (lastPage: number) => {
      const seq = ++loadSeq.current;
      setLoading(true);
      setFailedFor(null);
      setMoreFailed(false);
      try {
        const acc: CatalogAnime[] = [];
        let reached = 1;
        let hasNext = false;
        let synced: number | null = null;
        let matching: number | null = null;
        for (let p = 1; p <= Math.max(1, lastPage); p++) {
          const result = await getAnimeCatalog(p, filter);
          if (seq !== loadSeq.current) return;
          acc.push(...result.items);
          reached = p;
          hasNext = result.has_next_page;
          synced = result.total_synced;
          matching = result.total_matching;
          // The stored page can outrun a list that has since shrunk (a
          // narrower filter, rows removed by a sync) — stop at the real end.
          if (!result.has_next_page) break;
        }
        setItems(acc);
        setHasNextPage(hasNext);
        setTotalSynced(synced);
        setTotalMatching(matching);
        setPage(reached);
        setAnswered(filter);
      } catch (e) {
        if (seq !== loadSeq.current) return;
        console.error("catalog load failed", e);
        setFailedFor(filter);
      } finally {
        if (seq === loadSeq.current) setLoading(false);
      }
    },
    [filter]
  );

  const loadRef = useRef(loadThrough);
  loadRef.current = loadThrough;

  // "Cargar más": append the next page onto what's already shown.
  const loadMore = useCallback(async () => {
    const targetPage = page + 1;
    const seq = ++loadSeq.current;
    setLoading(true);
    setMoreFailed(false);
    try {
      const result = await getAnimeCatalog(targetPage, filter);
      if (seq !== loadSeq.current) return;
      setItems((prev) => [...prev, ...result.items]);
      setHasNextPage(result.has_next_page);
      setTotalSynced(result.total_synced);
      setTotalMatching(result.total_matching);
      setPage(targetPage);
    } catch (e) {
      if (seq !== loadSeq.current) return;
      console.error("catalog page failed", e);
      // Stops the infinite-scroll sentinel from retrying in a loop; the
      // "Cargar más" button is the manual retry.
      setMoreFailed(true);
    } finally {
      if (seq === loadSeq.current) setLoading(false);
    }
  }, [page, filter]);

  // How far the user had paged when this view was last unmounted. Read once
  // at mount, before the persist effect above rewrites the cache.
  // Capped: rebuilding 40 pages one by one (and rendering 2000 cards) on every
  // return to the tab took seconds. "Cargar más" gets the rest back.
  const restorePageRef = useRef(Math.min(pageCache, RESTORE_PAGE_CAP));
  // Identity of the `filter` this effect last acted on. The mount run sees
  // the very filter it was initialized with, which is how a remount is told
  // apart from a real filter change — and it survives StrictMode's
  // dev-only double-invoke (refs persist, and the memoized filter object
  // does not change identity across it), unlike a plain "first run" flag.
  const lastFilterRef = useRef(filter);

  // Any filter change (including the debounced search settling) reloads from
  // page 1. A remount instead rebuilds pages 1..cached: reloading only page
  // 1 threw the rest of the list away while App.tsx was still spending its
  // scroll-restore budget (up to 5s of rAF ticks) chasing an offset that no
  // longer existed in a 30-row list, so the scroll silently ended up pinned
  // to the bottom.
  useEffect(() => {
    const isRemount = lastFilterRef.current === filter;
    lastFilterRef.current = filter;
    // Browse mode only needs the totals from page 1; walking the restored
    // pages would read rows nobody sees.
    loadThrough(isRemount && !isBrowseFilter(filter) ? restorePageRef.current : 1);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filter]);

  useEffect(() => {
    if (cachedFacets) {
      setFacets(cachedFacets);
      return;
    }
    getCatalogFacets()
      .then((data) => {
        cachedFacets = data;
        setFacets(data);
      })
      .catch((e) => console.error("get_catalog_facets failed", e));
  }, []);

  useEffect(() => {
    const un = listen<CatalogSyncProgress>("catalog-sync-progress", (e) => {
      setSyncProgress(e.payload);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  const runSync = useCallback(async () => {
    if (syncingRef.current) return;
    syncingRef.current = true;
    setSyncFailed(false);
    setSyncing(true);
    setSyncProgress(null);
    try {
      await syncAnimeCatalog();
      cachedFacets = null;
      getCatalogFacets()
        .then((data) => {
          cachedFacets = data;
          setFacets(data);
        })
        .catch((e) => console.error("get_catalog_facets failed after sync", e));
      clearShelfCache();
      setAiring(null);
      setAiringFailed(false);
      // The filters may have changed while it synced: reload what they ask for now.
      await loadRef.current(1);
    } catch (e) {
      console.error("catalog sync failed", e);
      setSyncFailed(true);
    } finally {
      setSyncing(false);
      syncingRef.current = false;
    }
  }, []);

  // One read for the hero and the first shelf, only while browse is on screen.
  const hasCatalog = (totalSynced ?? 0) > 0;
  useEffect(() => {
    if (!browse || !hasCatalog || airing !== null || airingFailed) return;
    let alive = true;
    getAnimeCatalog(1, AIRING_FILTER)
      .then((p) => {
        if (alive) setAiring(p.items);
      })
      .catch((e) => {
        console.error("catalog airing shelf failed", e);
        // The shelf then fetches on its own and shows its error state.
        if (alive) setAiringFailed(true);
      });
    return () => {
      alive = false;
    };
  }, [browse, hasCatalog, airing, airingFailed]);
  // Ticks every 30 s so the shelf badges agree with the hero's countdowns.
  const nowSecs = useNowSecs();
  const thisWeek = useMemo(() => (airing ? pickThisWeek(airing, nowSecs) : []), [airing, nowSecs]);

  // Selecting lives in results mode only: a selection must not linger
  // invisibly while browsing and come back on the next search. Other filters
  // hide what was picked: as in the library, it is let go.
  useEffect(() => {
    if (browse) endSelection();
    else clearSelected();
  }, [browse, filter, endSelection, clearSelected]);
  const countdownText = useCountdownText();

  async function wantOne(a: CatalogAnime) {
    setBatching(true);
    try {
      await decideCatalogCard(decideArgs(a, "Want"));
      setBatchMsg(t("catalog.wantOneDone", { title: a.title }));
    } catch (e) {
      setBatchMsg(t("errors.generic", { detail: String(e) }));
    } finally {
      setBatching(false);
    }
  }

  const answeredKind: Answered = answered === null ? null : isBrowseFilter(answered) ? "browse" : "results";
  const view = catalogView({
    browse,
    answered: answeredKind,
    current: answered === filter,
    failed: failedFor === filter,
  });
  // Old results with nothing in them would read as "nothing found" for the new query.
  const skeleton = view.show === "skeleton" || (view.stale && view.show === "results" && items.length === 0);
  function seeAll(apply: () => void) {
    apply();
    viewTopRef.current?.scrollIntoView({ block: "start" });
  }

  // The info sheet's actions are the same single-title flows the hero and
  // the batch bar use. Its cards are full CatalogAnime rows.
  const sheet = useAnimeSheet({
    onStart: (a) => runStartWatching([a as CatalogAnime]),
    onWant: (a) => wantOne(a as CatalogAnime),
    onSeen: async (a) => {
      const id = await decideCatalogCard(decideArgs(a as CatalogAnime, "Seen"));
      await linkCatalogSeries(id);
      setBatchMsg(t("catalog.batchSeenDone", { count: 1 }));
    },
  });
  const info = sheet.open;

  return (
    <div className="page cat-page" ref={viewTopRef}>
      {sheet.element}
      <div className="page-head cat-head">
        <h2 className="page-title">{t("nav.catalog")}</h2>
        {headExtra}
        <div className="cat-head-tools">
          <SearchField
            id="catalog-search"
            className="cat-search"
            label={t("catalog.searchAria")}
            placeholder={
              totalSynced
                ? t("catalog.searchPlaceholderCount", { count: formatNumber(totalSynced) })
                : t("catalog.searchPlaceholder")
            }
            value={tools.searchInput}
            onChange={tools.setSearchInput}
          />
          <FiltersButton open={tools.drawerOpen} count={chips.length} onToggle={tools.toggleDrawer} />
          <Menu
            label={t("catalog.moreActions")}
            items={[{ label: syncing ? t("catalog.syncing") : t("catalog.syncButton"), onSelect: runSync }]}
          />
        </div>
      </div>

      {syncPresence !== "hidden" && (
        <div
          className="series-block catalog-sync presence"
          data-leaving={syncPresence === "leaving" ? "" : undefined}
        >
          <div className="muted catalog-sync-label" role="status">
            {t("catalog.syncInfo")}
          </div>
          {/* Indeterminate on purpose: the backend total is an estimate while syncing,
              so a percentage would be invented. The exact count is the text below. */}
          <ProgressTrack label={t("catalog.syncProgressAria")} indeterminate />
          {syncProgress && (
            <div className="muted catalog-sync-note">{t("catalog.syncedCount", { count: syncProgress.synced })}</div>
          )}
        </div>
      )}

      {syncFailed && (
        <p className="muted catalog-count" role="alert">
          {t("catalog.loadError")}
        </p>
      )}

      <div className={`cat-layout${tools.drawerOpen ? " with-drawer" : ""}`}>
        <div className="cat-main">
          {/* Not over the browse screen kept while the first answer comes: nothing there is a result. */}
          {!browse && !(view.stale && view.show === "browse") && (
            <ActiveFilters
              count={
                !view.stale && view.show === "results" && totalMatching !== null
                  ? t("catalog.resultsCount", { count: formatNumber(totalMatching) })
                  : null
              }
              chips={chips}
              onClear={clearFilters}
            >
              <SortSelect value={filters.sort} onChange={(sort) => patch({ sort })} />
              {(selectMode || (view.show === "results" && items.length > 0)) && (
                <SelectToggle selection={selection} busy={batching} className="btn btn-ghost btn-sm" />
              )}
            </ActiveFilters>
          )}

          {batchMsg && (
            <p className="muted catalog-count" role="status">
              {batchMsg}{" "}
              {next && (
                <button type="button" className="btn btn-primary btn-sm" onClick={(e) => void playNextUp(next, e.currentTarget)}>
                  {t("catalog.watchEpisode", { number: next.episode.number })}
                </button>
              )}
            </p>
          )}

          {view.show === "failed" ? (
            <LoadFailed
              onRetry={() => {
                setAiringFailed(false);
                void loadThrough(1);
              }}
            />
          ) : skeleton ? (
            <PosterGridSkeleton />
          ) : totalSynced === 0 ? (
            <div className="empty">
              {t("catalog.emptyNotSynced")}
              <div className="empty-actions">
                <button type="button" className="btn btn-primary" onClick={runSync} disabled={syncing} aria-busy={syncing}>
                  {syncing ? t("catalog.syncing") : t("catalog.syncButton")}
                </button>
              </div>
            </div>
          ) : view.show === "browse" ? (
            <div className={`cat-browse${view.stale ? " cat-stale" : ""}`} aria-busy={view.stale || undefined}>
              {thisWeek.length > 0 && (
                <CatalogHero
                  items={thisWeek}
                  busy={batching}
                  onStart={(a) => runStartWatching([a])}
                  onWant={wantOne}
                  onInfo={info}
                />
              )}
              <CatalogShelf
                title={t("catalog.shelfAiring")}
                filter={AIRING_FILTER}
                items={airingFailed ? undefined : airing}
                badgeFor={(a) => {
                  const when = countdownText(a.next_airing_at, nowSecs);
                  return a.next_episode != null && when
                    ? t("catalog.railEpisodeIn", { ep: a.next_episode, when })
                    : null;
                }}
                onOpen={info}
                onSeeAll={() => seeAll(() => patch({ status: "RELEASING" }))}
              />
              <CatalogShelf
                title={t("catalog.shelfUpcoming")}
                hint={t("catalog.shelfUpcomingHint")}
                filter={UPCOMING_FILTER}
                onOpen={info}
                onSeeAll={() => seeAll(() => patch({ status: "NOT_YET_RELEASED" }))}
              />
              <CatalogShelf
                title={t("catalog.shelfTopRated")}
                filter={TOP_RATED_FILTER}
                badgeFor={(a) => (a.average_score ? `${a.average_score}%` : null)}
                onOpen={info}
                onSeeAll={() => seeAll(() => patch({ sort: "score_desc" }))}
              />
              <CatalogShelf
                title={t("catalog.shelfClassics")}
                hint={t("catalog.shelfClassicsHint")}
                filter={FINISHED_FILTER}
                onOpen={info}
                onSeeAll={() => seeAll(() => patch({ status: "FINISHED" }))}
              />
              <GenreTiles genres={facets.genres} onPick={(g) => seeAll(() => toggleGenre(g))} />
            </div>
          ) : items.length === 0 ? (
            <div className="empty">{t("catalog.noResultsFiltered")}</div>
          ) : (
            <div className={view.stale ? "cat-stale" : undefined} aria-busy={view.stale || undefined}>
              <div className="select-stack">
                {selectMode && (
                  <BatchBar label={t("catalog.selectedCount", { count: selected.size })}>
                    <button className="btn btn-primary" onClick={batchStart} disabled={batching || selected.size === 0}>
                      {t("catalog.batchStart")}
                    </button>
                    <button className="btn" onClick={batchWant} disabled={batching || selected.size === 0}>
                      {t("catalog.batchWant")}
                    </button>
                    <button className="btn" onClick={batchSeen} disabled={batching || selected.size === 0}>
                      {t("catalog.batchSeen")}
                    </button>
                    <button className="btn btn-ghost" onClick={endSelection} disabled={batching || selected.size === 0}>
                      {t("catalog.deselectAll")}
                    </button>
                  </BatchBar>
                )}
                <div className="grid">
                  {items.map((a) => (
                    <ResultCard
                      key={a.id}
                      anime={a}
                      selecting={selectMode}
                      selected={selected.has(a.id)}
                      busy={batching}
                      onToggle={toggleSelect}
                      onWatch={watch}
                      onInfo={info}
                    />
                  ))}
                </div>
              </div>

              {moreFailed && (
                <p className="muted cat-shelf-note" role="alert">
                  {t("catalog.loadError")}
                </p>
              )}
              {/* A page more of old rows would be appended to them. */}
              {!view.stale && (
                <LoadMore
                  hasMore={hasNextPage}
                  loading={loading}
                  failed={moreFailed}
                  shown={items.length}
                  onMore={loadMore}
                />
              )}
            </div>
          )}
        </div>

        {tools.drawerOpen && (
          <FilterDrawer
            statuses={STATUSES}
            status={filters.status}
            setStatus={(status) => patch({ status })}
            genres={facets.genres}
            selectedGenres={filters.selectedGenres}
            toggleGenre={toggleGenre}
            selects={[
              {
                label: t("catalog.format"),
                any: t("catalog.anyFormat"),
                options: sortFormats(facets.formats).map((f) => ({ value: f, label: formatLabel(t, f) })),
                value: filters.format,
                onChange: (format) => patch({ format }),
              },
              {
                label: t("catalog.duration"),
                options: EPISODE_OPTIONS,
                value: filters.episodes,
                onChange: (episodes) => patch({ episodes }),
              },
              {
                label: t("catalog.studio"),
                any: t("catalog.anyStudio"),
                options: facets.studios.map((s) => ({ value: s, label: s })),
                value: filters.studio,
                onChange: (studio) => patch({ studio }),
              },
            ]}
            minScore={filters.minScore}
            maxScore={filters.maxScore}
            onScoreChange={(minScore, maxScore) => patch({ minScore, maxScore })}
            minStartDate={filters.minStartDate}
            maxStartDate={filters.maxStartDate}
            onDateChange={(minStartDate, maxStartDate) => patch({ minStartDate, maxStartDate })}
            hide={{
              label: t("catalog.hideWatched"),
              title: t("catalog.hideWatchedTooltip"),
              value: filters.hideWatched,
              onChange: (hideWatched) => patch({ hideWatched }),
            }}
            autoFocus={tools.drawerFocus}
            onClose={tools.closeDrawer}
          />
        )}
      </div>
    </div>
  );
}
