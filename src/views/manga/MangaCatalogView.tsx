import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  mangaBrowse,
  mangaCatalogPage,
  mangaFollow,
  mangaGenres,
  mangaListFollowed,
  type CatalogManga,
  type MangaCatalogFilter,
} from "../../api";
import { BatchBar } from "../../components/BatchBar";
import { FilterDrawer } from "../../components/catalog/FilterDrawer";
import { HeroBanner } from "../../components/catalog/HeroBanner";
import { genreLabel } from "../../lib/genreLabel";
import { ActiveFilters, FiltersButton, GenreTiles, LoadMore } from "../../components/catalog/Results";
import { LoadFailed } from "../../components/LoadFailed";
import { Shelf } from "../../components/catalog/Shelf";
import { useCatalogFilters, type CatalogFilterMemory } from "../../components/catalog/useCatalogFilters";
import { SortSelect } from "../../components/filters";
import { PosterCard } from "../../components/PosterCard";
import { SearchField } from "../../components/SearchField";
import { PosterGridSkeleton } from "../../components/Skeletons";
import { useT } from "../../i18n";
import { catalogView } from "../../components/catalog/catalogView";
import { useSelection } from "../../lib/useSelection";
import { SelectToggle } from "../../components/SelectToggle";
import { BackLevel, useBackLayer } from "../../lib/backStack";
import { createFilterCache } from "../../lib/createFilterCache";
import { fuzzyDate, mangaFormatText, mangaMetaLine } from "../../lib/mangaCard";
import { mergePage, RAILS, type RailId } from "../../lib/mangaDiscover";
import { startSeriesSequentially, summarizeStart } from "../../lib/startWatchingQueue";
import { useWebCacheRefresh } from "../../lib/useWebCacheRefresh";
import type { CatalogFilterState } from "../catalog/browse";
import "../../styles/filters.css";
import "../../styles/catalog.css";

const cache = createFilterCache<CatalogFilterMemory>();
const HERO_SIZE = 5;

/** What "Ver todo" of each shelf narrows the results to. */
const RAIL_FILTER: Record<RailId, Partial<CatalogFilterState>> = {
  popular: { sort: "popular_all" },
  trending: { sort: "trending" },
  manhwa: { format: "manhwa", status: "RELEASING" },
  manhua: { format: "manhua", status: "RELEASING" },
  new: { status: "RELEASING", sort: "newest" },
  novel: { format: "novel" },
};

const STATUSES = [
  ["RELEASING", "mangaCat.releasing"],
  ["FINISHED", "filters.statusFinished"],
  ["NOT_YET_RELEASED", "filters.statusNotYetReleased"],
  ["HIATUS", "filters.statusHiatus"],
  ["CANCELLED", "filters.statusCancelled"],
] as const;

const FORMATS = ["manga", "manhwa", "manhua", "novel", "oneshot"] as const;

function toRequest(f: CatalogFilterState): MangaCatalogFilter {
  return {
    search: f.search || null,
    genres: f.selectedGenres,
    format: f.format || null,
    status: f.status || null,
    min_score: f.minScore,
    max_score: f.maxScore,
    from_date: fuzzyDate(f.minStartDate),
    to_date: fuzzyDate(f.maxStartDate),
    sort: f.sort || null,
  };
}

const FILTER_WAIT_MS = 400;

export function MangaCatalogView({
  version,
  onOpen,
  onChanged,
}: {
  /** Bumped when following changed elsewhere, e.g. on the detail screen above. */
  version: number;
  onOpen: (anilistId: number) => void;
  onChanged: () => void;
}) {
  const t = useT();
  const sortOptions = useMemo(
    () => [
      { value: "popularity", label: t("filters.sortPopularity") },
      { value: "trending", label: t("filters.sortTrending") },
      { value: "score_desc", label: t("filters.sortScoreDesc") },
      { value: "score_asc", label: t("filters.sortScoreAsc") },
      { value: "newest", label: t("filters.sortNewest") },
      { value: "oldest", label: t("filters.sortOldest") },
      { value: "title", label: t("filters.sortTitle") },
    ],
    [t]
  );
  const statusText = (s: string) => {
    const key = STATUSES.find(([value]) => value === s)?.[1];
    return key ? t(key) : s;
  };
  const filter = useCatalogFilters(cache, {
    genre: (g) => genreLabel(t, g),
    format: (f) => t(`manga.format.${f as (typeof FORMATS)[number]}`),
    status: statusText,
    sort: (s) =>
      t("catalog.sortChip", {
        sort: sortOptions.find((o) => o.value === s)?.label ?? t("filters.sortPopularity"),
      }),
    hideWatched: t("mangaCat.hideFollowed"),
  });
  const { filters, patch, browse } = filter;

  const [genres, setGenres] = useState<string[]>([]);
  const [rails, setRails] = useState<Partial<Record<RailId, CatalogManga[] | "error">>>({});
  // Null until known: following again would reset a title's reading status.
  const [followed, setFollowed] = useState<Set<number> | null>(null);
  const [busy, setBusy] = useState(false);
  const pageRef = useRef<HTMLDivElement>(null);
  const selection = useSelection<CatalogManga>(busy, pageRef);
  const { selecting: selectMode, selected, clear: clearSelected, end: endSelection } = selection;
  const [message, setMessage] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    mangaListFollowed().then(
      (list) => alive && setFollowed(new Set(list.map((m) => m.anilist_id))),
      (err) => console.error("manga followed failed", err)
    );
    return () => {
      alive = false;
    };
  }, [version]);

  const loadRail = useCallback((rail: RailId) => {
    setRails((prev) => ({ ...prev, [rail]: undefined }));
    mangaBrowse(rail, 1).then(
      (items) => setRails((prev) => ({ ...prev, [rail]: items })),
      (err) => {
        console.error("manga rail failed", rail, err);
        setRails((prev) => ({ ...prev, [rail]: "error" }));
      }
    );
  }, []);
  const noRails = RAILS.every((rail) => rails[rail] === "error");
  // Stored rails come at once; missing ones share a single AniList request in the backend.
  const loadHome = useCallback(() => {
    RAILS.forEach(loadRail);
    mangaGenres().then(setGenres, (err) => console.error("manga genres failed", err));
  }, [loadRail]);
  useEffect(loadHome, [loadHome]);
  // An old rail is shown first and refreshed behind: swap it in when the new one arrives.
  useWebCacheRefresh((key) => {
    const rail = RAILS.find((r) => key === `manga:rail2:${r}::1`);
    if (rail) mangaBrowse(rail, 1).then((items) => setRails((prev) => ({ ...prev, [rail]: items })), () => {});
  });

  // ---- results ----
  const [items, setItems] = useState<CatalogManga[]>([]);
  // The request the rows on screen answer ("" for the browse screen).
  const [answered, setAnswered] = useState<string | null>(null);
  const [failedFor, setFailedFor] = useState<string | null>(null);
  const [page, setPage] = useState(0);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = useRef(0);
  // Hiding followed titles happens here, not in the request.
  const requestKey = JSON.stringify(toRequest(filters));
  const load = useCallback(
    (next: number) => {
      const mine = ++run.current;
      setLoading(true);
      setError(null);
      if (next === 1) setFailedFor(null);
      mangaCatalogPage(JSON.parse(requestKey) as MangaCatalogFilter, next).then(
        (res) => {
          if (mine !== run.current) return;
          setItems((prev) => mergePage(next === 1 ? [] : prev, res.items));
          setPage(next);
          setAnswered(requestKey);
          setHasMore(res.has_next_page && res.items.length > 0);
          setLoading(false);
        },
        (err) => {
          if (mine !== run.current) return;
          console.error("manga results failed", err);
          setError(t(/rate-limited/i.test(String(err)) ? "manga.busy" : "manga.searchFailed"));
          if (next === 1) setFailedFor(requestKey);
          setLoading(false);
        }
      );
    },
    [requestKey, t]
  );
  useEffect(() => {
    if (browse) {
      endSelection();
      setAnswered("");
      return;
    }
    clearSelected();
    setFailedFor(null);
    setError(null);
    setLoading(true);
    // Every answer is a request to AniList, which limits them: a few filters picked in a row are one.
    const timer = setTimeout(() => load(1), FILTER_WAIT_MS);
    return () => {
      clearTimeout(timer);
      run.current++;
    };
  }, [browse, load, clearSelected, endSelection]);
  const view = catalogView({
    browse,
    answered: answered === null ? null : answered === "" ? "browse" : "results",
    current: browse || answered === requestKey,
    failed: failedFor === requestKey,
  });
  const shown = filters.hideWatched ? items.filter((m) => !followed?.has(m.id)) : items;

  // Back leaves the results; the detail screen's overlay layer stays above this one.
  useBackLayer(!browse, filter.clear, BackLevel.tab);

  // One at a time: following also asks the chapter sources. Followed titles are left alone.
  async function follow(list: CatalogManga[], status: "reading" | "planned") {
    const fresh = list.filter((m) => !followed?.has(m.id));
    setBusy(true);
    try {
      const counts = await startSeriesSequentially(
        fresh,
        async (m) => {
          try {
            await mangaFollow(m.id, null, status, m);
            return "started" as const;
          } catch (err) {
            console.error("manga follow failed", m.id, err);
            return "failed" as const;
          }
        },
        (current, total) => setMessage(t("mangaCat.adding", { current, total }))
      );
      endSelection();
      const { started, problems } = summarizeStart(counts);
      setMessage(
        problems
          ? t("mangaCat.addedWithProblems", { count: started, problems })
          : list.length === 1 && started === 1
            ? t("mlib.statusChanged", { title: list[0].title, status: t(`manga.status.${status}`) })
            : t("mangaCat.added", { count: started })
      );
      if (started) onChanged();
    } finally {
      setBusy(false);
    }
  }

  function toggleSelect(m: CatalogManga) {
    selection.toggle(m.id, m);
    if (!busy) setMessage(null);
  }

  function seeAll(next: Partial<CatalogFilterState>) {
    patch(next);
    pageRef.current?.scrollIntoView({ block: "start" });
  }

  const trending = Array.isArray(rails.trending) ? rails.trending.slice(0, HERO_SIZE) : [];

  return (
    <div className="page cat-page" ref={pageRef}>
      <div className="page-head cat-head">
        <h2 className="page-title">{t("nav.catalog")}</h2>
        <div className="cat-head-tools">
          <SearchField
            id="manga-catalog-search"
            className="cat-search"
            label={t("catalog.searchAria")}
            placeholder={t("catalog.searchPlaceholder")}
            value={filter.searchInput}
            onChange={filter.setSearchInput}
          />
          <FiltersButton open={filter.drawerOpen} count={filter.chips.length} onToggle={filter.toggleDrawer} />
        </div>
      </div>

      <div className={`cat-layout${filter.drawerOpen ? " with-drawer" : ""}`}>
        <div className="cat-main">
          {!browse && !(view.stale && view.show === "browse") && (
            <ActiveFilters chips={filter.chips} onClear={filter.clear}>
              <SortSelect
                value={filters.sort === "popular_all" ? "popularity" : filters.sort}
                onChange={(sort) => patch({ sort })}
                options={sortOptions}
              />
              {(selectMode || (view.show === "results" && shown.length > 0)) && (
                <SelectToggle selection={selection} busy={busy} className="btn btn-ghost btn-sm" />
              )}
            </ActiveFilters>
          )}
          {message && (
            <p className="muted catalog-count" role="status">
              {message}
            </p>
          )}

          {view.show === "browse" ? (
            <div className={`cat-browse${view.stale ? " cat-stale" : ""}`} aria-busy={view.stale || undefined}>
              {trending.length > 0 && (
                <HeroBanner
                  label={t("mangaCat.featured")}
                  liveText={t("mangaCat.featured")}
                  railTitle={t("mangaCat.rail.trending")}
                  items={trending.map((m) => ({
                    id: m.id,
                    title: m.title,
                    coverUrl: m.cover_url,
                    bannerUrl: m.banner_url ?? null,
                    facts: [mangaFormatText(t, m), m.start_year, mangaMetaLine(t, m)].filter(Boolean).join(" · "),
                    genres: m.genres ?? [],
                    railText: [mangaFormatText(t, m), m.average_score ? `${m.average_score}%` : ""]
                      .filter(Boolean)
                      .join(" · "),
                  }))}
                  actions={(id) => {
                    const m = trending.find((x) => x.id === id)!;
                    const has = followed?.has(id);
                    return (
                      <>
                        <button
                          type="button"
                          className="btn btn-primary"
                          disabled={busy || has !== false}
                          onClick={() => follow([m], "reading")}
                        >
                          {t(has ? "mangaCat.following" : "mangaCat.startReading")}
                        </button>
                        {!has && (
                          <button
                            type="button"
                            className="btn cat-hero-btn"
                            disabled={busy || followed === null}
                            onClick={() => follow([m], "planned")}
                          >
                            {t("mangaCat.want")}
                          </button>
                        )}
                        <button type="button" className="btn btn-ghost cat-hero-btn-ghost" onClick={() => onOpen(id)}>
                          {t("mangaCat.openDetail")}
                        </button>
                      </>
                    );
                  }}
                />
              )}
              {/* They share one request: when it fails they all do, and once is enough to say it. */}
              {noRails && <LoadFailed onRetry={loadHome} />}
              {!noRails && RAILS.map((rail) => {
                const state = rails[rail];
                if (Array.isArray(state) && !state.length) return null;
                const title = t(`mangaCat.rail.${rail}`);
                return (
                  <Shelf
                    key={rail}
                    title={title}
                    onSeeAll={() => seeAll(RAIL_FILTER[rail])}
                    error={
                      state === "error" && (
                        <>
                          {t("mangaCat.railFailed", { rail: title })}{" "}
                          <button type="button" className="btn btn-sm" onClick={() => loadRail(rail)}>
                            {t("reader.retry")}
                          </button>
                        </>
                      )
                    }
                  >
                    {Array.isArray(state)
                      ? state.map((m) => (
                          <PosterCard
                            key={m.id}
                            title={m.title}
                            coverUrl={m.cover_url}
                            formatText={mangaFormatText(t, m)}
                            genres={m.genres ?? []}
                            meta={mangaMetaLine(t, m)}
                            onActivate={() => onOpen(m.id)}
                          />
                        ))
                      : null}
                  </Shelf>
                );
              })}
              <GenreTiles genres={genres} onPick={(g) => seeAll({ selectedGenres: [g] })} />
            </div>
          ) : view.show === "skeleton" || (view.stale && items.length === 0) ? (
            <PosterGridSkeleton />
          ) : view.show === "failed" ? (
            <div className="empty" role="alert">
              {error}
              <div className="empty-actions">
                <button type="button" className="btn btn-primary" onClick={() => load(1)}>
                  {t("reader.retry")}
                </button>
              </div>
            </div>
          ) : items.length === 0 || (shown.length === 0 && !hasMore) ? (
            <div className="empty">{t("catalog.noResultsFiltered")}</div>
          ) : (
            <div className={view.stale ? "cat-stale" : undefined} aria-busy={view.stale || undefined}>
              <div className="select-stack">
                {selectMode && (
                  <BatchBar label={t("catalog.selectedCount", { count: selected.size })}>
                    <button
                      className="btn btn-primary"
                      onClick={() => follow([...selected.values()], "reading")}
                      disabled={busy || selected.size === 0}
                    >
                      {t("mangaCat.startReading")}
                    </button>
                    <button
                      className="btn"
                      onClick={() => follow([...selected.values()], "planned")}
                      disabled={busy || selected.size === 0}
                    >
                      {t("mangaCat.want")}
                    </button>
                    <button className="btn btn-ghost" onClick={endSelection} disabled={busy || selected.size === 0}>
                      {t("catalog.deselectAll")}
                    </button>
                  </BatchBar>
                )}
                <div className="grid">
                  {shown.map((m) => (
                    <PosterCard
                      key={m.id}
                      title={m.title}
                      coverUrl={m.cover_url}
                      formatText={mangaFormatText(t, m)}
                      genres={m.genres ?? []}
                      meta={mangaMetaLine(t, m)}
                      selectable={selectMode}
                      selected={selected.has(m.id)}
                      onActivate={() => (selectMode ? toggleSelect(m) : onOpen(m.id))}
                      onCheck={() => toggleSelect(m)}
                    />
                  ))}
                </div>
              </div>
              {error && !view.stale && (
                <p className="muted cat-shelf-note" role="alert">
                  {error}
                </p>
              )}
              {!view.stale && (
                <LoadMore
                  hasMore={hasMore}
                  loading={loading}
                  failed={error !== null}
                  shown={shown.length}
                  onMore={() => load(page + 1)}
                />
              )}
            </div>
          )}
        </div>

        {filter.drawerOpen && (
          <FilterDrawer
            statuses={STATUSES}
            status={filters.status}
            setStatus={(status) => patch({ status })}
            genres={genres}
            selectedGenres={filters.selectedGenres}
            toggleGenre={filter.toggleGenre}
            selects={[
              {
                label: t("catalog.format"),
                any: t("catalog.anyFormat"),
                options: FORMATS.map((f) => ({ value: f, label: t(`manga.format.${f}`) })),
                value: filters.format,
                onChange: (format) => patch({ format }),
              },
            ]}
            minScore={filters.minScore}
            maxScore={filters.maxScore}
            onScoreChange={(minScore, maxScore) => patch({ minScore, maxScore })}
            minStartDate={filters.minStartDate}
            maxStartDate={filters.maxStartDate}
            onDateChange={(minStartDate, maxStartDate) => patch({ minStartDate, maxStartDate })}
            hide={{
              label: t("mangaCat.hideFollowed"),
              title: t("mangaCat.hideFollowedTooltip"),
              value: filters.hideWatched,
              onChange: (hideWatched) => patch({ hideWatched }),
            }}
            autoFocus={filter.drawerFocus}
            onClose={filter.closeDrawer}
          />
        )}
      </div>
    </div>
  );
}
