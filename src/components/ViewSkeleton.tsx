export function ViewSkeleton({ label }: { label: string }) {
  return (
    <div className="view-skeleton" role="status" aria-label={label} aria-busy="true">
      <div className="view-skeleton-header" aria-hidden="true" />
      <div className="view-skeleton-grid" aria-hidden="true">
        <div className="view-skeleton-card" />
        <div className="view-skeleton-card" />
        <div className="view-skeleton-card" />
        <div className="view-skeleton-card" />
      </div>
    </div>
  );
}
