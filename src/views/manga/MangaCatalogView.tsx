import { useCallback, useEffect, useRef, useState } from "react";
import { mangaBrowse, mangaFollow, mangaGenres, mangaListFollowed, mangaSearch, type CatalogManga } from "../../api";
import { useT } from "../../i18n";
import { BackLevel, useBackLayer } from "../../lib/backStack";
import { rememberCover } from "../../lib/coverOrigin";
import { RAILS, hasMorePages, mergePage, scoreLabel, type RailId } from "../../lib/mangaDiscover";
import { mangaFormat } from "../../lib/mangaFormat";
import { MangaCover, MangaGridSkeleton } from "./MangaCover";
import "../../styles/manga-catalog.css";

const coverOf = (el: HTMLElement) => el.querySelector(".manga-cover");
const stagger = (i: number) => ({ "--i": Math.min(i, 8) }) as React.CSSProperties;

type RailState = { items: CatalogManga[]; status: "idle" | "loading" | "ok" | "error" };
type Mode = { kind: "browse" } | { kind: "grid"; rail: RailId | "genre"; genre: string | null };

/** Cover card shared by rails and grids. */
function CatalogCard({ manga, onOpen }: { manga: CatalogManga; onOpen: (id: number) => void }) {
  const t = useT();
  const score = scoreLabel(manga.average_score);
  return (
    <button
      type="button"
      className="manga-card mcat-card"
      onClick={(e) => {
        rememberCover(coverOf(e.currentTarget));
        onOpen(manga.id);
      }}
    >
      <MangaCover url={manga.cover_url} title={manga.title} country={manga.country} format={manga.format} />
      <span className="mcat-title">{manga.title}</span>
      <span className="manga-meta mcat-sub">
        {score && <span className="mcat-score">★ {score}</span>}
        {manga.chapters ? <span>{t("mangaCat.chapters", { count: manga.chapters })}</span> : null}
      </span>
    </button>
  );
}

function RailSkeleton({ label }: { label: string }) {
  return (
    <div className="mcat-rail" role="status" aria-label={label} aria-busy="true">
      {Array.from({ length: 7 }, (_, i) => (
        <div key={i} className="manga-card-skeleton mcat-card" aria-hidden="true">
          <div className="manga-cover loading" />
          <span className="manga-skeleton-line" />
        </div>
      ))}
    </div>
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
        <div className="manga-grid">
          {items.map((manga, i) => (
            <div key={manga.id} className="manga-enter" style={stagger(i % 24)}>
              <CatalogCard manga={manga} onOpen={onOpen} />
            </div>
          ))}
        </div>
      )}
      {busy && !items.length && <MangaGridSkeleton label={t("common.loading")} />}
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
      {busy && !results && <MangaGridSkeleton label={t("common.loading")} count={6} />}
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
      <div className="manga-grid">
        {results?.map((manga, i) => (
          <div key={manga.id} className="manga-enter" style={stagger(i)}>
            <CatalogCard manga={manga} onOpen={onOpen} />
          </div>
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

  // One rail after another: AniList's interactive requests do not wait on its rate limit.
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    let cancelled = false;
    (async () => {
      for (const rail of ["trending", ...RAILS.filter((r) => r !== "trending")] as RailId[]) {
        if (cancelled) return;
        await loadRail(rail);
      }
    })();
    mangaGenres().then(setGenres, (err) => console.error("manga genres failed", err));
    return () => {
      cancelled = true;
      started.current = false;
    };
  }, [loadRail]);

  const searching = query.trim().length >= 2;
  const featured = rails.trending.items[0];
  const activeGenre = mode.kind === "grid" && mode.rail === "genre" ? mode.genre : null;
  // Back leaves the grid; the detail screen's overlay layer stays above this one.
  useBackLayer(mode.kind === "grid" && !searching, () => setMode({ kind: "browse" }), BackLevel.tab);

  return (
    <div className="mcat">
      <input
        type="search"
        className="manga-search"
        data-shortcut-search
        value={query}
        onChange={(e) => onQuery(e.target.value)}
        placeholder={t("manga.searchPlaceholder")}
        aria-label={t("manga.searchPlaceholder")}
      />
      {searching ? (
        <SearchResults query={query} onQuery={onQuery} onOpen={onOpen} />
      ) : (
        <>
          <div className="mcat-chips" role="group" aria-label={t("mangaCat.genresAria")}>
            <button
              type="button"
              className={`mcat-chip${mode.kind === "browse" ? " active" : ""}`}
              aria-pressed={mode.kind === "browse"}
              onClick={() => setMode({ kind: "browse" })}
            >
              {t("mangaCat.all")}
            </button>
            {genres.map((genre) => (
              <button
                key={genre}
                type="button"
                className={`mcat-chip${activeGenre === genre ? " active" : ""}`}
                aria-pressed={activeGenre === genre}
                onClick={() => setMode({ kind: "grid", rail: "genre", genre })}
              >
                {genre}
              </button>
            ))}
          </div>

          {mode.kind === "grid" ? (
            <section className="mcat-section">
              <div className="mcat-head">
                <button type="button" className="btn" onClick={() => setMode({ kind: "browse" })}>
                  {t("mangaCat.back")}
                </button>
                <h2>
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
                return (
                  <section key={rail} className="mcat-section" aria-label={t("mangaCat.railAria", { rail: name })}>
                    <div className="mcat-head">
                      <h2>{name}</h2>
                      {state.status === "ok" && !!state.items.length && (
                        <button
                          type="button"
                          className="mcat-seeall"
                          onClick={() => setMode({ kind: "grid", rail, genre: null })}
                        >
                          {t("mangaCat.seeAll")}
                        </button>
                      )}
                    </div>
                    {state.status === "error" ? (
                      <RailError rail={name} onRetry={() => void loadRail(rail)} />
                    ) : state.status === "ok" ? (
                      state.items.length ? (
                        <div className="mcat-rail">
                          {state.items.map((manga) => (
                            <CatalogCard key={manga.id} manga={manga} onOpen={onOpen} />
                          ))}
                        </div>
                      ) : (
                        <p className="manga-meta">{t("mangaCat.empty")}</p>
                      )
                    ) : (
                      <RailSkeleton label={t("common.loading")} />
                    )}
                  </section>
                );
              })}
            </>
          )}
        </>
      )}
    </div>
  );
}
