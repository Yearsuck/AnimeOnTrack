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
