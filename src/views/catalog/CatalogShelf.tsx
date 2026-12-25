import { useEffect, useRef, useState, type ReactNode } from "react";
import { getAnimeCatalog } from "../../api";
import { Shelf } from "../../components/catalog/Shelf";
import { useT } from "../../i18n";
import { PosterCard, posterMetaLine } from "../../components/PosterCard";
import type { CatalogAnime, CatalogFilter } from "../../types";

// Fetched rows per filter, kept across browse/results trips so returning to
// browse does not replay every shelf's skeleton. Cleared after a sync.
const shelfCache = new Map<string, CatalogAnime[]>();
export function clearShelfCache() {
  shelfCache.clear();
}

/**
 * One horizontal row of Explorar's browse mode. Fetches page 1 of `filter`
 * only once the row comes near the viewport (rows further down cost nothing
 * until scrolled to), unless the caller already holds the rows (`items`).
 * Clicking a card opens its info; "Ver todo" hands the same filter to the
 * results grid.
 */
export function CatalogShelf({
  title,
  hint,
  filter,
  items: given,
  badgeFor,
  onOpen,
  onSeeAll,
}: {
  title: string;
  hint?: string;
  filter: CatalogFilter;
  /** Rows already fetched by the caller; skips the shelf's own fetch. */
  items?: CatalogAnime[] | null;
  badgeFor?: (a: CatalogAnime) => ReactNode;
  onOpen: (a: CatalogAnime) => void;
  onSeeAll: () => void;
}) {
  const t = useT();
  const sectionRef = useRef<HTMLElement>(null);
  const filterKey = JSON.stringify(filter);
  const [near, setNear] = useState(false);
  const [fetched, setFetched] = useState<CatalogAnime[] | null>(() => shelfCache.get(filterKey) ?? null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    const el = sectionRef.current;
    if (!el || near) return;
    const io = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) setNear(true);
      },
      { rootMargin: "400px 0px" }
    );
    io.observe(el);
    return () => io.disconnect();
  }, [near]);

  // Keyed on the filter's content so a re-render with an equal object does
  // not refetch.
  useEffect(() => {
    if (given !== undefined || !near || fetched !== null) return;
    let alive = true;
    setFailed(false);
    getAnimeCatalog(1, filter)
      .then((page) => {
        shelfCache.set(filterKey, page.items);
        if (alive) setFetched(page.items);
      })
      .catch((e) => {
        console.error("catalog shelf load failed", e);
        if (alive) setFailed(true);
      });
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filterKey, near, given, attempt]);

  const items = given !== undefined ? given : fetched;

  if (items && items.length === 0) return null;

  return (
    <Shelf
      sectionRef={sectionRef}
      title={title}
      hint={hint}
      onSeeAll={onSeeAll}
      error={
        failed && (
          <>
            {t("catalog.shelfError")}{" "}
            <button type="button" className="btn btn-sm" onClick={() => setAttempt((n) => n + 1)}>
              {t("common.retry")}
            </button>
          </>
        )
      }
    >
      {items
        ? items.map((a) => (
            <PosterCard
              key={a.id}
              title={a.title}
              coverUrl={a.cover_url}
              format={a.format}
              genres={a.genres}
              meta={posterMetaLine(t, { episodes: a.episodes, score: a.average_score })}
              badge={badgeFor?.(a)}
              onActivate={() => onOpen(a)}
            />
          ))
        : null}
    </Shelf>
  );
}
