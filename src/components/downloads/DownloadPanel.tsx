import { useState, type ReactNode } from "react";
import { useT } from "../../i18n";
import { Icon } from "../Icon";

/** "Descargas offline" of a title, anime or manga: what there is, what to add, and clear it all. */
export function DownloadPanel({
  downloaded,
  active,
  failed,
  children,
  hint,
  message,
  onDeleteAll,
  onStop,
  onRetry,
}: {
  downloaded: number;
  active: number;
  failed: number;
  /** The buttons that download. */
  children: ReactNode;
  /** What deleting does, once there is something to delete. */
  hint?: string;
  message?: string | null;
  onDeleteAll: () => Promise<unknown>;
  /** With it, the queue is stopped apart and deleting is only about what is finished. */
  onStop?: () => void;
  onRetry?: () => void;
}) {
  const t = useT();
  const [confirming, setConfirming] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const status = [
    downloaded > 0 && t("download.statusDownloaded", { count: downloaded }),
    active > 0 && t("download.statusActive", { count: active }),
    failed > 0 && t("download.statusFailed", { count: failed }),
  ].filter(Boolean);

  const deletable = downloaded + failed + (onStop ? 0 : active);

  async function deleteAll() {
    setDeleting(true);
    try {
      await onDeleteAll();
    } finally {
      setDeleting(false);
      setConfirming(false);
    }
  }

  return (
    <section className="dl-panel" data-tour="downloads">
      <div className="dl-panel-head">
        <h3 className="section-title">{t("download.panelTitle")}</h3>
        <span className="dl-panel-status">{status.length ? status.join(" · ") : t("download.panelEmpty")}</span>
      </div>
      <div className="dl-panel-actions">
        {children}
        {onStop && active > 0 && (
          <button type="button" className="btn" onClick={onStop}>
            {t("download.stopAll", { count: active })}
          </button>
        )}
        {onRetry && failed > 0 && (
          <button type="button" className="btn" onClick={onRetry}>
            {t("download.retryFailed", { count: failed })}
          </button>
        )}
        {deletable > 0 &&
          (confirming ? (
            <>
              <button type="button" className="btn btn-danger" disabled={deleting} onClick={() => void deleteAll()}>
                {t("download.deleteAllYes")}
              </button>
              <button type="button" className="btn btn-ghost" disabled={deleting} onClick={() => setConfirming(false)}>
                {t("download.deleteAllNo")}
              </button>
            </>
          ) : (
            <button type="button" className="btn" onClick={() => setConfirming(true)}>
              <Icon name="trash" /> {t("download.deleteAll", { count: deletable })}
            </button>
          ))}
      </div>
      {hint && <p className="dl-panel-hint">{hint}</p>}
      {message && (
        <p className="dl-panel-msg" role="status">
          {message}
        </p>
      )}
    </section>
  );
}
