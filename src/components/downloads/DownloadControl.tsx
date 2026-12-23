import { useT } from "../../i18n";

export type DownloadState = "none" | "queued" | "downloading" | "downloaded" | "failed";

/** The download buttons of one episode or chapter row. */
export function DownloadControl({
  state,
  percent = null,
  error,
  deleteHint,
  onDownload,
  onCancel,
  onDelete,
}: {
  state: DownloadState;
  percent?: number | null;
  error?: string | null;
  deleteHint: string;
  onDownload: () => void;
  onCancel: () => void;
  onDelete: () => void;
}) {
  const t = useT();
  if (state === "downloaded") {
    return (
      <button type="button" className="btn btn-sm btn-ghost" title={deleteHint} aria-label={t("download.delete")} onClick={onDelete}>
        🗑
      </button>
    );
  }
  if (state === "queued" || state === "downloading") {
    return (
      <>
        <span className="dl-badge dl-active">
          {percent === null ? t("download.queued") : t("download.downloading", { percent })}
        </span>
        <button type="button" className="btn btn-sm" title={t("download.cancel")} aria-label={t("download.cancel")} onClick={onCancel}>
          ✕
        </button>
      </>
    );
  }
  if (state === "failed") {
    return (
      <button type="button" className="btn btn-sm" title={`${t("download.failed")}${error ? `: ${error}` : ""}`} onClick={onDownload}>
        ⚠ {t("download.retry")}
      </button>
    );
  }
  return (
    <button type="button" className="btn btn-sm" title={t("download.download")} aria-label={t("download.download")} onClick={onDownload}>
      ⬇
    </button>
  );
}

/** The bar under a row that is downloading. */
export function DownloadBar({ percent }: { percent: number }) {
  return (
    <div className="dl-progress">
      <div className="dl-progress-fill" style={{ transform: `scaleX(${percent / 100})` }} />
    </div>
  );
}

/** What a row looks like in each state. */
export const downloadRowClass = (state: DownloadState): string =>
  state === "downloaded" ? " dl-row-done" : state === "queued" || state === "downloading" ? " dl-row-active" : "";

/** The state of a tile of Pendientes, next to its label. */
export function DownloadTag({ state, percent = null }: { state: DownloadState; percent?: number | null }) {
  const t = useT();
  if (state === "none") return null;
  const text = {
    queued: t("download.queued"),
    downloading: percent === null ? t("download.queued") : `${percent}%`,
    downloaded: t("download.downloaded"),
    failed: t("download.failed"),
  }[state];
  return <span className={`dl-tag ${state}`}>{text}</span>;
}
