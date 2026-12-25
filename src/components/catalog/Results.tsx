import { useEffect, useRef, type ReactNode } from "react";
import { useT } from "../../i18n";
import { genreLabel, genresByLabel } from "../../lib/genreLabel";
import { useFormatNumber } from "../../lib/formatNumber";
import { Icon } from "../Icon";

/** What narrows the results: a count (when known), one removable chip per filter, "clear all". */
export function ActiveFilters({
  count,
  chips,
  onClear,
  children,
}: {
  /** What orders or picks from the results, at the end of the row. */
  children?: ReactNode;
  count?: string | null;
  chips: { id: string; label: string; onRemove: () => void }[];
  onClear: () => void;
}) {
  const t = useT();
  return (
    <div className="cat-active">
      {count && <span className="cat-count">{count}</span>}
      {chips.map((c) => (
        <button
          key={c.id}
          type="button"
          className="cat-chip"
          onClick={c.onRemove}
          aria-label={t("catalog.removeFilter", { label: c.label })}
        >
          {c.label}
          <span aria-hidden="true" className="cat-chip-x">
            <Icon name="close" />
          </span>
        </button>
      ))}
      <button type="button" className="btn btn-ghost btn-sm" onClick={onClear}>
        {t("catalog.backToBrowse")}
      </button>
      {children && <div className="cat-active-tools">{children}</div>}
    </div>
  );
}

/**
 * The end of a paged grid: pulls the next page as it nears the viewport. The button stays as
 * the fallback (after an error, and for keyboard users).
 */
export function LoadMore({
  hasMore,
  loading,
  failed,
  shown,
  onMore,
}: {
  hasMore: boolean;
  loading: boolean;
  /** The last page failed: only the button retries, never the scroll. */
  failed: boolean;
  shown: number;
  onMore: () => void;
}) {
  const t = useT();
  const formatNumber = useFormatNumber();
  const sentinelRef = useRef<HTMLDivElement>(null);
  const more = useRef(onMore);
  more.current = onMore;
  const armed = hasMore && !loading && !failed;
  useEffect(() => {
    const el = sentinelRef.current;
    if (!el || !armed) return;
    const io = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && more.current(), {
      rootMargin: "600px 0px",
    });
    io.observe(el);
    return () => io.disconnect();
  }, [armed]);
  return (
    <>
      <div ref={sentinelRef} className="cat-sentinel" aria-hidden="true" />
      {hasMore ? (
        <div className="catalog-more">
          <button type="button" className="btn btn-ghost" onClick={onMore} disabled={loading}>
            {loading ? t("common.loading") : t("catalog.loadMore")}
          </button>
        </div>
      ) : (
        <p className="muted cat-end">{t("catalog.allLoaded", { count: formatNumber(shown) })}</p>
      )}
    </>
  );
}

/** "Explorar por género": one tile per genre at the foot of the browse screen. */
export function GenreTiles({ genres, onPick }: { genres: string[]; onPick: (genre: string) => void }) {
  const t = useT();
  if (genres.length === 0) return null;
  return (
    <section className="cat-genres" aria-labelledby="cat-genres-title">
      <h2 id="cat-genres-title" className="cat-shelf-title">
        {t("catalog.byGenre")}
      </h2>
      <div className="cat-genre-grid">
        {genresByLabel(t, genres).map((g) => (
          <button key={g} type="button" className="cat-genre" onClick={() => onPick(g)}>
            {genreLabel(t, g)}
          </button>
        ))}
      </div>
    </section>
  );
}

/** The catalogue's head tools: search, sort (results only), filters button and extras. */
export function FiltersButton({
  open,
  count,
  onToggle,
}: {
  open: boolean;
  count: number;
  onToggle: () => void;
}): ReactNode {
  const t = useT();
  return (
    <button
      type="button"
      className={`btn cat-filter-btn${open ? " active" : ""}`}
      onClick={onToggle}
      aria-expanded={open}
      aria-controls="cat-filter-drawer"
    >
      {t("catalog.filters")}
      {count > 0 && <span className="filter-active-badge">{count}</span>}
    </button>
  );
}
