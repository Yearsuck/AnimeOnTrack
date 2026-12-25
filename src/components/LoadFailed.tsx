import { useT } from "../i18n";

/** Instead of a list that could not be read. Never the empty state: that says there is nothing. */
export function LoadFailed({ onRetry }: { onRetry: () => void }) {
  const t = useT();
  return (
    <div className="empty" role="alert">
      {t("common.loadFailed")}
      <div className="empty-actions">
        <button type="button" className="btn btn-primary" onClick={onRetry}>
          {t("common.retry")}
        </button>
      </div>
    </div>
  );
}
