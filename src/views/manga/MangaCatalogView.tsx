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
import { Shelf } from "../../components/catalog/Shelf";
import { useCatalogFilters, type CatalogFilterMemory } from "../../components/catalog/useCatalogFilters";
import { SortSelect } from "../../components/filters";
import { PosterCard, stopCardEvent } from "../../components/PosterCard";
import { SearchField } from "../../components/SearchField";
import { PosterGridSkeleton } from "../../components/Skeletons";
import { useT } from "../../i18n";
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
  const [selected, setSelected] = useState<Map<number, CatalogManga>>(new Map());
  const [busy, setBusy] = useState(false);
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
  // Stored rails come at once; missing ones share a single AniList request in the backend.
  useEffect(() => {
    RAILS.forEach(loadRail);
    mangaGenres().then(setGenres, (err) => console.error("manga genres failed", err));
  }, [loadRail]);
  // An old rail is shown first and refreshed behind: swap it in when the new one arrives.
  useWebCacheRefresh((key) => {
    const rail = RAILS.find((r) => key === `manga:rail2:${r}::1`);
    if (rail) mangaBrowse(rail, 1).then((items) => setRails((prev) => ({ ...prev, [rail]: items })), () => {});
  });

  // ---- results ----
  const [items, setItems] = useState<CatalogManga[]>([]);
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
      mangaCatalogPage(JSON.parse(requestKey) as MangaCatalogFilter, next).then(
        (res) => {
          if (mine !== run.current) return;
          setItems((prev) => mergePage(next === 1 ? [] : prev, res.items));
          setPage(next);
          setHasMore(res.has_next_page && res.items.length > 0);
          setLoading(false);
        },
        (err) => {
          if (mine !== run.current) return;
          console.error("manga results failed", err);
          setError(t(/rate-limited/i.test(String(err)) ? "manga.busy" : "manga.searchFailed"));
          setLoading(false);
        }
      );
    },
    [requestKey, t]
  );
  useEffect(() => {
    if (browse) {
      setSelected(new Map());
      return;
    }
    setItems([]);
    setHasMore(false);
    setLoading(true);
    // Every answer is a request to AniList, which limits them: a few filters picked in a row are one.
    const timer = setTimeout(() => load(1), FILTER_WAIT_MS);
    return () => {
      clearTimeout(timer);
      run.current++;
    };
  }, [browse, load]);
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
      setSelected(new Map());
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
    setSelected((prev) => {
      const next = new Map(prev);
      if (!next.delete(m.id)) next.set(m.id, m);
      return next;
    });
    setMessage(null);
  }

  const topRef = useRef<HTMLDivElement>(null);
  function seeAll(next: Partial<CatalogFilterState>) {
    patch(next);
    topRef.current?.scrollIntoView({ block: "start" });
  }

  const trending = Array.isArray(rails.trending) ? rails.trending.slice(0, HERO_SIZE) : [];

  return (
    <div className="page cat-page" ref={topRef}>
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
          {!browse && (
            <SortSelect
              value={filters.sort === "popular_all" ? "popularity" : filters.sort}
              onChange={(sort) => patch({ sort })}
              options={sortOptions}
            />
          )}
          <FiltersButton open={filter.drawerOpen} count={filter.chips.length} onToggle={filter.toggleDrawer} />
        </div>
      </div>

      <div className={`cat-layout${filter.drawerOpen ? " with-drawer" : ""}`}>
        <div className="cat-main">
          {!browse && <ActiveFilters chips={filter.chips} onClear={filter.clear} />}
          {message && (
            <p className="muted catalog-count" role="status">
              {message}
            </p>
          )}

          {browse ? (
            <div className="cat-browse">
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
              {RAILS.map((rail) => {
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
          ) : items.length === 0 && loading ? (
            <PosterGridSkeleton />
          ) : error && items.length === 0 ? (
            <div className="empty" role="alert">
              {error}
              <div className="empty-actions">
                <button type="button" className="btn btn-primary" onClick={() => load(1)}>
                  {t("reader.retry")}
                </button>
              </div>
            </div>
          ) : items.length === 0 ? (
            <div className="empty">{t("catalog.noResultsFiltered")}</div>
          ) : (
            <>
              {selected.size > 0 && (
                <BatchBar label={t("catalog.selectedCount", { count: selected.size })}>
                  <button className="btn btn-primary" onClick={() => follow([...selected.values()], "reading")} disabled={busy}>
                    {t("mangaCat.startReading")}
                  </button>
                  <button className="btn" onClick={() => follow([...selected.values()], "planned")} disabled={busy}>
                    {t("mangaCat.want")}
                  </button>
                  <button className="btn btn-ghost" onClick={() => setSelected(new Map())} disabled={busy}>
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
                    selectable
                    selected={selected.has(m.id)}
                    onActivate={() => toggleSelect(m)}
                    corner={
                      <button
                        type="button"
                        className="card-info-btn"
                        title={t("mangaCat.openDetail")}
                        aria-label={t("mangaCat.openDetail")}
                        onClick={(e) => {
                          e.stopPropagation();
                          onOpen(m.id);
                        }}
                        onKeyDown={stopCardEvent}
                      >
                        ℹ
                      </button>
                    }
                  />
                ))}
              </div>
              {error && (
                <p className="muted cat-shelf-note" role="alert">
                  {error}
                </p>
              )}
              <LoadMore
                hasMore={hasMore}
                loading={loading}
                failed={error !== null}
                shown={shown.length}
                onMore={() => load(page + 1)}
              />
            </>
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
