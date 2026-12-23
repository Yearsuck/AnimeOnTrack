import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { mangaBrowse, mangaFollow, mangaGenres, mangaListFollowed, mangaSearch, type CatalogManga } from "../../api";
import { PosterCard } from "../../components/PosterCard";
import { useT } from "../../i18n";
import { useWebCacheRefresh } from "../../lib/useWebCacheRefresh";
import { BackLevel, useBackLayer } from "../../lib/backStack";
import { rememberCover } from "../../lib/coverOrigin";
import { RAILS, hasMorePages, mergePage, scoreLabel, type RailId } from "../../lib/mangaDiscover";
import { mangaFormat } from "../../lib/mangaFormat";
import { MangaCover } from "./MangaCover";
// The anime shelf, card badge and skeleton rules live in catalog.css, which only the
// lazily loaded anime Catalog imports: load it here so a cold start into manga is styled.
import "../../styles/catalog.css";
import "../../styles/manga-catalog.css";
import "../../styles/parity-library.css";

type RailState = { items: CatalogManga[]; status: "idle" | "loading" | "ok" | "error" };
type Mode = { kind: "browse" } | { kind: "grid"; rail: RailId | "genre"; genre: string | null };

/** Poster card shared by shelves and grids (the anime catalog card, translated format). */
function CatalogCard({ manga, onOpen }: { manga: CatalogManga; onOpen: (id: number) => void }) {
  const t = useT();
  const score = scoreLabel(manga.average_score);
  const kind = mangaFormat(manga.country, manga.format);
  const meta = [score ? `★ ${score}` : "", manga.chapters ? t("mangaCat.chapters", { count: manga.chapters }) : ""]
    .filter(Boolean)
    .join(" · ");
  return (
    <PosterCard
      title={manga.title}
      coverUrl={manga.cover_url}
      formatText={kind ? t(`manga.format.${kind}`) : undefined}
      meta={meta}
      onActivate={(poster) => {
        rememberCover(poster);
        onOpen(manga.id);
      }}
    />
  );
}

/** Loading placeholder for a paged grid or search results. */
function GridSkeleton({ label, count = 8 }: { label: string; count?: number }) {
  return (
    <div className="grid" role="status" aria-label={label} aria-busy="true">
      {Array.from({ length: count }, (_, i) => (
        <div key={i} className="skeleton skeleton-poster" aria-hidden="true" />
      ))}
    </div>
  );
}

/** One titled shelf: head with "see all" and arrows, then a horizontally scrolling track (anime CatalogShelf structure). */
function Shelf({
  title,
  loading,
  onSeeAll,
  children,
}: {
  title: string;
  loading?: boolean;
  /** Omitted while there is nothing to see. */
  onSeeAll?: () => void;
  children?: ReactNode;
}) {
  const t = useT();
  const trackRef = useRef<HTMLDivElement>(null);
  const [edges, setEdges] = useState({ start: true, end: false });
  const updateEdges = useCallback(() => {
    const el = trackRef.current;
    if (!el) return;
    setEdges({ start: el.scrollLeft <= 1, end: el.scrollLeft + el.clientWidth >= el.scrollWidth - 1 });
  }, []);
  useEffect(updateEdges, [children, loading, updateEdges]);
  function scrollPage(dir: 1 | -1) {
    const el = trackRef.current;
    if (!el) return;
    el.scrollBy({ left: dir * el.clientWidth * 0.85, behavior: "smooth" });
  }
  return (
    <section className="cat-shelf" aria-label={t("mangaCat.railAria", { rail: title })}>
      <div className="cat-shelf-head">
        <h2 className="cat-shelf-title">{title}</h2>
        <div className="spacer" />
        {onSeeAll && (
          <button type="button" className="btn btn-ghost btn-sm" onClick={onSeeAll}>
            {t("mangaCat.seeAll")}
          </button>
        )}
        <div className="cat-shelf-arrows">
          <button
            type="button"
            className="cat-shelf-arrow"
            onClick={() => scrollPage(-1)}
            disabled={loading || edges.start}
            aria-label={t("catalog.scrollPrev")}
          >
            ‹
          </button>
          <button
            type="button"
            className="cat-shelf-arrow"
            onClick={() => scrollPage(1)}
            disabled={loading || edges.end}
            aria-label={t("catalog.scrollNext")}
          >
            ›
          </button>
        </div>
      </div>
      {loading ? (
        <div className="cat-shelf-track" role="status" aria-label={t("common.loading")} aria-busy="true">
          {Array.from({ length: 7 }, (_, i) => (
            <div key={i} className="cat-shelf-skeleton" aria-hidden="true" />
          ))}
        </div>
      ) : (
        children && (
          <div ref={trackRef} className="cat-shelf-track" onScroll={updateEdges}>
            {children}
          </div>
        )
      )}
    </section>
  );
}

function RailError({ rail, onRetry }: { rail: string; onRetry: () => void }) {
  const t = useT();
  return (
    <div className="mcat-rail-error" role="alert">
      <p className="manga-meta">{t("mangaCat.railFailed", { rail })}</p>
      <button type="button" className="btn" onClick={onRetry}>
        {t("reader.retry")}
      </button>
    </div>
  );
}

function Featured({
  manga,
  followed,
  onOpen,
  onChanged,
}: {
  manga: CatalogManga;
  /** Null until the followed list is known; following again would reset the reading status. */
  followed: boolean | null;
  onOpen: (id: number) => void;
  onChanged: () => void;
}) {
  const t = useT();
  const [state, setState] = useState<"idle" | "busy" | "done" | "error">("idle");
  const kind = mangaFormat(manga.country, manga.format);
  const score = scoreLabel(manga.average_score);
  async function follow() {
    setState("busy");
    try {
      await mangaFollow(manga.id, null, "reading");
      setState("done");
      onChanged();
    } catch (err) {
      console.error("manga follow failed", err);
      setState("error");
    }
  }
  return (
    <section className="mcat-feature" aria-label={t("mangaCat.featured")}>
      <div className="mcat-feature-cover">
        <MangaCover url={manga.cover_url} title={manga.title} country={manga.country} format={manga.format} />
      </div>
      <div className="mcat-feature-body">
        <span className="mcat-pill">{t("mangaCat.featured")}</span>
        <h2>{manga.title}</h2>
        <p className="manga-meta">
          {score && <span className="mcat-score">★ {score} </span>}
          {[
            kind ? t(`manga.format.${kind}`) : null,
            manga.start_year,
            manga.chapters ? t("mangaCat.chapters", { count: manga.chapters }) : null,
          ]
            .filter(Boolean)
            .join(" · ")}
        </p>
        <div className="mcat-feature-actions">
          <button
            type="button"
            className="btn btn-primary"
            disabled={followed !== false || state === "busy" || state === "done"}
            onClick={follow}
          >
            {followed || state === "done" ? t("mangaCat.following") : t("mangaCat.follow")}
          </button>
          <button type="button" className="btn" onClick={() => onOpen(manga.id)}>
            {t("mangaCat.openDetail")}
          </button>
        </div>
        {state === "error" && (
          <p className="manga-error" role="alert">
            {t("mangaCat.followFailed")}
          </p>
        )}
      </div>
    </section>
  );
}

/** Paged grid behind "Ver todo" and the genre chips. */
function RailGrid({
  rail,
  genre,
  onOpen,
}: {
  rail: RailId | "genre";
  genre: string | null;
  onOpen: (id: number) => void;
}) {
  const t = useT();
  const [items, setItems] = useState<CatalogManga[]>([]);
  const [page, setPage] = useState(0);
  const [more, setMore] = useState(true);
  const [busy, setBusy] = useState(true);
  const [failed, setFailed] = useState(false);
  const token = useRef(0);
  const shown = useRef<CatalogManga[]>([]);

  const load = useCallback(
    (next: number) => {
      const mine = ++token.current;
      setBusy(true);
      setFailed(false);
      mangaBrowse(rail, next, genre).then(
        (list) => {
          if (mine !== token.current) return;
          const prev = next === 1 ? [] : shown.current;
          shown.current = mergePage(prev, list);
          setItems(shown.current);
          setPage(next);
          setMore(hasMorePages(prev, list));
          setBusy(false);
        },
        (err) => {
          if (mine !== token.current) return;
          console.error("manga browse failed", err);
          setFailed(true);
          setBusy(false);
        }
      );
    },
    [rail, genre]
  );
  useEffect(() => {
    setItems([]);
    setPage(0);
    setMore(true);
    load(1);
    return () => {
      token.current++;
    };
  }, [load]);

  return (
    <>
      {!!items.length && (
        <div className="grid">
          {items.map((manga) => (
            <CatalogCard key={manga.id} manga={manga} onOpen={onOpen} />
          ))}
        </div>
      )}
      {busy && !items.length && <GridSkeleton label={t("common.loading")} />}
      {failed && (
        <RailError rail={genre ?? t(`mangaCat.rail.${rail === "genre" ? "popular" : rail}`)} onRetry={() => load(Math.max(1, page + 1))} />
      )}
      {!busy && !failed && !items.length && <p className="manga-meta">{t("mangaCat.empty")}</p>}
      {!failed && more && !!items.length && (
        <div className="mcat-more">
          <button type="button" className="btn" disabled={busy} aria-busy={busy} onClick={() => load(page + 1)}>
            {t("mangaCat.loadMore")}
          </button>
        </div>
      )}
    </>
  );
}

/** Debounced AniList search (moved here from MangaLists). */
function SearchResults({ query, onQuery, onOpen }: { query: string; onQuery: (q: string) => void; onOpen: (id: number) => void }) {
  const t = useT();
  const [results, setResults] = useState<CatalogManga[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    const text = query.trim();
    let cancelled = false;
    setError(null);
    if (text.length < 2) {
      setResults(null);
      setBusy(false);
      return;
    }
    setBusy(true);
    const timer = setTimeout(() => {
      mangaSearch(text)
        .then(
          (found) => !cancelled && setResults(found),
          (err) => !cancelled && setError(String(err))
        )
        .finally(() => !cancelled && setBusy(false));
    }, 450);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [query, attempt]);

  return (
    <>
      {error && (
        <div className="empty" role="alert">
          <p>{t(/rate-limited/i.test(error) ? "manga.busy" : "manga.searchFailed")}</p>
          <button type="button" className="btn btn-primary" onClick={() => setAttempt((n) => n + 1)}>
            {t("reader.retry")}
          </button>
        </div>
      )}
      {busy && !results && <GridSkeleton label={t("common.loading")} count={6} />}
      {busy && results && (
        <p className="manga-meta" role="status">
          {t("common.loading")}
        </p>
      )}
      {!busy && !error && results && !results.length && (
        <div className="empty">
          <p>{t("manga.noResults")}</p>
          <button type="button" className="btn btn-primary" onClick={() => onQuery("")}>
            {t("manga.clearSearch")}
          </button>
        </div>
      )}
      <div className="grid">
        {results?.map((manga) => (
          <CatalogCard key={manga.id} manga={manga} onOpen={onOpen} />
        ))}
      </div>
    </>
  );
}

export function MangaCatalogView({
  version,
  query,
  onQuery,
  onOpen,
  onChanged,
}: {
  /** Bumped when following changed elsewhere, e.g. on the detail screen above. */
  version: number;
  query: string;
  onQuery: (query: string) => void;
  onOpen: (anilistId: number) => void;
  onChanged: () => void;
}) {
  const t = useT();
  const [mode, setMode] = useState<Mode>({ kind: "browse" });
  const [genres, setGenres] = useState<string[]>([]);
  const [rails, setRails] = useState<Record<RailId, RailState>>(() => {
    const idle: RailState = { items: [], status: "idle" };
    return { popular: idle, trending: idle, manhwa: idle, manhua: idle, new: idle, novel: idle };
  });
  const [followedIds, setFollowedIds] = useState<Set<number> | null>(null);
  const started = useRef(false);

  useEffect(() => {
    let cancelled = false;
    mangaListFollowed().then(
      (list) => !cancelled && setFollowedIds(new Set(list.map((m) => m.anilist_id))),
      (err) => console.error("manga followed failed", err)
    );
    return () => {
      cancelled = true;
    };
  }, [version]);

  const loadRail = useCallback((rail: RailId) => {
    setRails((prev) => ({ ...prev, [rail]: { items: prev[rail].items, status: "loading" } }));
    return mangaBrowse(rail, 1, null).then(
      (items) => setRails((prev) => ({ ...prev, [rail]: { items, status: "ok" } })),
      (err) => {
        console.error("manga rail failed", rail, err);
        setRails((prev) => ({ ...prev, [rail]: { items: prev[rail].items, status: "error" } }));
      }
    );
  }, []);

  // Stored rails come at once; missing ones share a single AniList request in the backend.
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    for (const rail of RAILS) void loadRail(rail);
    mangaGenres().then(setGenres, (err) => console.error("manga genres failed", err));
  }, [loadRail]);

  // An old rail is shown first and refreshed behind: swap it in when the new one arrives.
  useWebCacheRefresh((key) => {
    const rail = RAILS.find((r) => key === `manga:rail:${r}::1`);
    if (rail) mangaBrowse(rail, 1, null).then((items) => setRails((prev) => ({ ...prev, [rail]: { items, status: "ok" } })), () => {});
  });

  const searching = query.trim().length >= 2;
  const featured = rails.trending.items[0];
  const activeGenre = mode.kind === "grid" && mode.rail === "genre" ? mode.genre : null;
  // Back leaves the grid; the detail screen's overlay layer stays above this one.
  useBackLayer(mode.kind === "grid" && !searching, () => setMode({ kind: "browse" }), BackLevel.tab);

  const body = searching ? (
    <SearchResults query={query} onQuery={onQuery} onOpen={onOpen} />
  ) : (
    <>
      <div className="chip-row" role="group" aria-label={t("mangaCat.genresAria")}>
        <button
          type="button"
          className={`chip-toggle${mode.kind === "browse" ? " active" : ""}`}
          aria-pressed={mode.kind === "browse"}
          onClick={() => setMode({ kind: "browse" })}
        >
          {t("mangaCat.all")}
        </button>
        {genres.map((genre) => (
          <button
            key={genre}
            type="button"
            className={`chip-toggle${activeGenre === genre ? " active" : ""}`}
            aria-pressed={activeGenre === genre}
            onClick={() => setMode({ kind: "grid", rail: "genre", genre })}
          >
            {genre}
          </button>
        ))}
      </div>

      {mode.kind === "grid" ? (
        <section className="cat-shelf" aria-labelledby="mcat-grid-title">
          <div className="cat-shelf-head">
            <button type="button" className="btn btn-ghost btn-sm" onClick={() => setMode({ kind: "browse" })}>
              {t("mangaCat.back")}
            </button>
            <h2 id="mcat-grid-title" className="cat-shelf-title">
              {mode.rail === "genre"
                ? t("mangaCat.genreTitle", { genre: mode.genre ?? "" })
                : t(`mangaCat.rail.${mode.rail}`)}
            </h2>
          </div>
          <RailGrid key={`${mode.rail}:${mode.genre}`} rail={mode.rail} genre={mode.genre} onOpen={onOpen} />
        </section>
      ) : (
        <>
          {featured && (
            <Featured
              key={featured.id}
              manga={featured}
              followed={followedIds ? followedIds.has(featured.id) : null}
              onOpen={onOpen}
              onChanged={onChanged}
            />
          )}
          {RAILS.map((rail) => {
            const state = rails[rail];
            const name = t(`mangaCat.rail.${rail}`);
            if (state.status === "error") {
              return (
                <section key={rail} className="cat-shelf" aria-label={t("mangaCat.railAria", { rail: name })}>
                  <div className="cat-shelf-head">
                    <h2 className="cat-shelf-title">{name}</h2>
                  </div>
                  <RailError rail={name} onRetry={() => void loadRail(rail)} />
                </section>
              );
            }
            if (state.status === "ok" && !state.items.length) {
              return (
                <section key={rail} className="cat-shelf" aria-label={t("mangaCat.railAria", { rail: name })}>
                  <div className="cat-shelf-head">
                    <h2 className="cat-shelf-title">{name}</h2>
                  </div>
                  <p className="manga-meta">{t("mangaCat.empty")}</p>
                </section>
              );
            }
            return (
              <Shelf
                key={rail}
                title={name}
                loading={state.status !== "ok"}
                onSeeAll={state.status === "ok" ? () => setMode({ kind: "grid", rail, genre: null }) : undefined}
              >
                {state.items.map((manga) => (
                  <CatalogCard key={manga.id} manga={manga} onOpen={onOpen} />
                ))}
              </Shelf>
            );
          })}
        </>
      )}
    </>
  );

  return (
    <div className="page manga-catalog-page">
      <div className="page-head">
        <h2 className="page-title">{t("nav.catalog")}</h2>
        <div className="spacer" />
        <div className="search">
          <span className="icon" aria-hidden="true">
            ⌕
          </span>
          <label htmlFor="manga-catalog-search" className="sr-only">
            {t("manga.searchPlaceholder")}
          </label>
          <input
            id="manga-catalog-search"
            type="search"
            className="input"
            data-shortcut-search
            value={query}
            onChange={(e) => onQuery(e.target.value)}
            placeholder={t("manga.searchPlaceholder")}
          />
        </div>
      </div>
      <div className="mcat-body">{body}</div>
    </div>
  );
}
