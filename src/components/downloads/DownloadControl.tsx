import { useT } from "../../i18n";
import type { Episode } from "../../types";
import { useEpisodeDownload } from "../../lib/episodeDownloads";
import { Icon } from "../Icon";

export type DownloadState = "none" | "queued" | "searching" | "downloading" | "downloaded" | "failed";

/** An arrow into a tray. With `missed`, a dot on its corner: it was tried and could not be. */
export function DownloadIcon({ missed = false }: { missed?: boolean }) {
  return (
    <svg className={missed ? "dl-icon missed" : "dl-icon"} viewBox="0 0 16 16" aria-hidden="true">
      <path d="M8 2.5v7M5 6.8 8 9.8l3-3M3 12.8h10" />
      {missed && <circle cx="13" cy="3" r="2.4" />}
    </svg>
  );
}

/** What an episode or chapter on its way says: percentage, or what it is waiting for. */
function useProgressText() {
  const t = useT();
  return (state: DownloadState, percent: number | null) => {
    if (state === "queued") return t("download.queued");
    if (state === "searching") return t("download.searching");
    return percent === null ? t("download.receiving") : `${percent} %`;
  };
}

const isOnItsWay = (state: DownloadState) => state === "queued" || state === "searching" || state === "downloading";

/** The download buttons of one episode or chapter row. */
export function DownloadControl({
  state,
  percent = null,
  deleteHint,
  onDownload,
  onCancel,
  onDelete,
}: {
  state: DownloadState;
  percent?: number | null;
  deleteHint: string;
  onDownload: () => void;
  onCancel: () => void;
  onDelete: () => void;
}) {
  const t = useT();
  const progressText = useProgressText();
  if (state === "downloaded") {
    return (
      <button type="button" className="btn btn-sm btn-ghost" title={deleteHint} aria-label={t("download.delete")} onClick={onDelete}>
        <Icon name="trash" />
      </button>
    );
  }
  if (isOnItsWay(state)) {
    return (
      <>
        <span className={state === "queued" ? "dl-badge" : "dl-badge dl-active"}>{progressText(state, percent)}</span>
        <button type="button" className="btn btn-sm" title={t("download.cancel")} aria-label={t("download.cancel")} onClick={onCancel}>
          <Icon name="close" />
        </button>
      </>
    );
  }
  const label = t(state === "failed" ? "download.tryAgain" : "download.download");
  return (
    <button type="button" className="btn btn-sm" title={label} aria-label={label} onClick={onDownload}>
      <DownloadIcon missed={state === "failed"} />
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
  state === "downloaded" ? " dl-row-done" : isOnItsWay(state) ? " dl-row-active" : "";

/** The download of a tile of Pendientes, drawn on the tile itself: it fills up while the file
 *  arrives and keeps a line on its edge once it is here (a dot: it could not be). The words are in its tooltip. */
export function DownloadTag({ state, percent = null }: { state: DownloadState; percent?: number | null }) {
  const t = useT();
  const progressText = useProgressText();
  if (state === "none") return null;
  const text =
    state === "downloaded" ? t("download.onDisk") : state === "failed" ? t("download.missed") : progressText(state, percent);
  return (
    <span className={`dl-tile ${state}`} role="img" title={text} aria-label={text}>
      {percent !== null && <span className="dl-tile-fill" style={{ transform: `scaleX(${percent / 100})` }} />}
    </span>
  );
}

/** `DownloadTag` of an anime episode, live from the queue. */
export function EpisodeDownloadTag({ episode }: { episode: Pick<Episode, "id" | "download_status"> }) {
  return <DownloadTag {...useEpisodeDownload(episode)} />;
}
