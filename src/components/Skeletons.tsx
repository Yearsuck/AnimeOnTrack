import { useT } from "../i18n";

/** Placeholder cards that hold a poster grid's space while it loads. */
export function PosterGridSkeleton({ count = 12 }: { count?: number }) {
  const t = useT();
  return (
    <div className="grid" role="status" aria-label={t("common.loading")} aria-busy="true">
      {Array.from({ length: count }, (_, i) => (
        <div className="skeleton skeleton-poster" key={i} aria-hidden="true" />
      ))}
    </div>
  );
}

/** Placeholder blocks of the Pendientes list. */
export function PendingSkeleton() {
  const t = useT();
  return (
    <div role="status" aria-label={t("common.loading")} aria-busy="true">
      {[0, 1, 2].map((i) => (
        <div className="series-block pending-block" key={i} aria-hidden="true">
          <div className="skeleton pending-skeleton-thumb" />
          <div className="pending-skeleton-body">
            <div className="skeleton skeleton-title" />
            <div className="skeleton skeleton-text" />
            <div className="skeleton skeleton-text" />
          </div>
        </div>
      ))}
    </div>
  );
}

/** The facts of a title page, in the size they will have. */
export function DetailFactsSkeleton() {
  return (
    <div className="detail-facts" aria-hidden="true">
      {[0, 1, 2, 3, 4, 5].map((i) => (
        <div className="detail-fact" key={i}>
          <div className="skeleton detail-fact-wait" />
        </div>
      ))}
    </div>
  );
}

/** The row of related titles: what is under it does not move when it comes. */
export function RelatedRowSkeleton() {
  return (
    <div className="detail-related" aria-hidden="true">
      <div className="skeleton detail-related-title-wait" />
      <div className="related-row">
        {[0, 1, 2, 3, 4, 5].map((i) => (
          <div className="related-card" key={i}>
            <div className="skeleton related-cover" />
            <div className="skeleton related-lines-wait" />
          </div>
        ))}
      </div>
    </div>
  );
}

/** The first episodes of a list still being read. */
export function EpisodesSkeleton() {
  const t = useT();
  return (
    <div className="series-block" role="status" aria-label={t("seriesDetail.loadingEpisodes")} aria-busy="true">
      {[0, 1, 2, 3, 4].map((i) => (
        <div className="ep-row" key={i} aria-hidden="true">
          <div className="skeleton ep-row-wait" />
        </div>
      ))}
    </div>
  );
}
