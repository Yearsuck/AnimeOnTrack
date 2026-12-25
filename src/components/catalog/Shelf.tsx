import { useCallback, useEffect, useRef, useState, type ReactNode, type Ref } from "react";
import { useT } from "../../i18n";
import { Icon } from "../Icon";

/**
 * One titled horizontal row of the catalogue: head with hint, "Ver todo" and arrows, then
 * the scrolling track (skeletons while `children` is null).
 */
export function Shelf({
  title,
  hint,
  error,
  onSeeAll,
  children,
  sectionRef,
}: {
  title: string;
  hint?: string;
  /** Shown instead of the track when the row could not load. */
  error?: ReactNode;
  onSeeAll?: () => void;
  /** The cards; null while they load. */
  children: ReactNode[] | null;
  sectionRef?: Ref<HTMLElement>;
}) {
  const t = useT();
  const trackRef = useRef<HTMLDivElement>(null);
  const [edges, setEdges] = useState({ start: true, end: false });
  const count = children?.length ?? 0;

  const updateEdges = useCallback(() => {
    const el = trackRef.current;
    if (!el) return;
    setEdges({ start: el.scrollLeft <= 1, end: el.scrollLeft + el.clientWidth >= el.scrollWidth - 1 });
  }, []);
  useEffect(updateEdges, [count, updateEdges]);

  function scrollPage(dir: 1 | -1) {
    const el = trackRef.current;
    if (!el) return;
    el.scrollBy({ left: dir * el.clientWidth * 0.85, behavior: "smooth" });
  }

  const idle = !!error || !children;
  return (
    <section ref={sectionRef} className="cat-shelf" aria-label={title}>
      <div className="cat-shelf-head">
        <h2 className="cat-shelf-title">{title}</h2>
        {hint && <span className="cat-shelf-hint">{hint}</span>}
        <div className="spacer" />
        {onSeeAll && (
          <button type="button" className="btn btn-ghost btn-sm" onClick={onSeeAll}>
            {t("catalog.seeAll")}
          </button>
        )}
        <div className="cat-shelf-arrows">
          <button
            type="button"
            className="cat-shelf-arrow"
            onClick={() => scrollPage(-1)}
            disabled={idle || edges.start}
            aria-label={t("catalog.scrollPrev")}
          >
            <Icon name="left" />
          </button>
          <button
            type="button"
            className="cat-shelf-arrow"
            onClick={() => scrollPage(1)}
            disabled={idle || edges.end}
            aria-label={t("catalog.scrollNext")}
          >
            <Icon name="right" />
          </button>
        </div>
      </div>
      {error ? (
        <div className="muted cat-shelf-note" role="alert">
          {error}
        </div>
      ) : !children ? (
        <div className="cat-shelf-track" role="status" aria-label={t("common.loading")} aria-busy="true">
          {Array.from({ length: 7 }, (_, i) => (
            <div key={i} className="cat-shelf-skeleton" aria-hidden="true" />
          ))}
        </div>
      ) : (
        <div ref={trackRef} className="cat-shelf-track" onScroll={updateEdges}>
          {children}
        </div>
      )}
    </section>
  );
}
