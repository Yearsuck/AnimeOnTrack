import { useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useT } from "../i18n";
import { useFlipList } from "../lib/flipList";
import { useGradual } from "../lib/useGradual";
import { initials, resolveCoverUrl, useCoverFailure } from "../lib/posterFallback";

const COLLAPSED = 8;
/** Titles with this many left or fewer share a row where two fit. */
const COMPACT = 2;
/** A long-running manga can have a thousand chapters left: never mount them all at once. */
const STEP = 100;

export interface PendingTile {
  key: string | number;
  label: string;
  actions: ReactNode;
  /** Its download, next to the label. */
  tag?: ReactNode;
  /** Folds away while it is being marked. */
  removing?: boolean;
}

// A stored cover can still be a remote URL the CSP blocks silently: fall back to initials.
function PendingPoster({ title, coverUrl }: { title: string; coverUrl: string | null }) {
  const [failed, markFailed] = useCoverFailure(coverUrl);
  const src = resolveCoverUrl(coverUrl);
  if (!src || failed) {
    return (
      <div className="poster-fallback" aria-hidden="true">
        {initials(title)}
      </div>
    );
  }
  return <img src={src} alt="" width={120} height={180} loading="lazy" decoding="async" onError={markFailed} />;
}

export type PendingOrder = "asc" | "desc";

/** "Ordenar por": fewest or most left first. */
export function PendingSort({
  value,
  onChange,
  fewest,
  most,
}: {
  value: PendingOrder;
  onChange: (order: PendingOrder) => void;
  fewest: string;
  most: string;
}) {
  const t = useT();
  return (
    <div className="lib-filter-bar">
      <span className="muted text-sm">{t("pending.sortLabel")}</span>
      <div className="seg" role="group" aria-label={t("pending.sortLabel")}>
        {(["asc", "desc"] as const).map((order) => (
          <button
            key={order}
            type="button"
            className={`seg-btn${value === order ? " active" : ""}`}
            aria-pressed={value === order}
            onClick={() => onChange(order)}
          >
            {order === "asc" ? fewest : most}
          </button>
        ))}
      </div>
    </div>
  );
}

/** One title in the `order` of `PendingList`: it also moves when it starts to fit two to a row. */
export function pendingPlace(id: number, left: number): string {
  return left <= COMPACT ? `${id}c` : String(id);
}

/** The blocks of Pendientes, the first ones at once and the rest over the next frames. `order`
 *  names them (`pendingPlace`) in the order shown: when it changes they slide to their new place.
 *  `count` is for a page where something above the list can leave with an episode. */
export function PendingList({ order, count, children }: { order: string[]; count?: number; children: ReactNode[] }) {
  const ref = useRef<HTMLDivElement>(null);
  const shown = useGradual(children.length, "", 12, 8);
  useFlipList(ref, `${order.join()}#${shown}#${count ?? 0}`);
  return (
    <div className="pending-list" ref={ref}>
      {children.slice(0, shown)}
    </div>
  );
}

/** One title of Pendientes: poster on the left, title and count, and a grid of what is left. */
export function PendingBlock({
  id,
  title,
  coverUrl,
  count,
  tiles,
  onOpen,
  catchUp,
}: {
  /** `data-series`, for the caller's fold-away animation. */
  id: number;
  title: string;
  coverUrl: string | null;
  count: string;
  tiles: PendingTile[];
  onOpen: () => void;
  /** Marks everything at once; offered from two on. */
  catchUp?: { label: string; aria: string; onClick: () => void };
}) {
  const t = useT();
  const [limit, setLimit] = useState(COLLAPSED);
  const open = limit > COLLAPSED;
  const shown = tiles.slice(0, limit);
  const hidden = tiles.length - shown.length;
  return (
    <div data-series={id} className={`series-block pending-block${tiles.length <= COMPACT ? " compact" : ""}`}>
      {/* Mouse shortcut only; the title button is the keyboard path to the same action. */}
      <div className="pending-thumb clickable" aria-hidden="true" onClick={onOpen}>
        <PendingPoster title={title} coverUrl={coverUrl} />
      </div>
      <div className="pending-main">
        <button type="button" className="pending-head" onClick={onOpen}>
          <span className="pending-title">{title}</span>
          <span className="pending-count">{count}</span>
        </button>
        <div className="pending-eps">
          {shown.map((tile, index) => (
            <div
              key={tile.key}
              className={`ep-item ${tile.removing ? "removing" : ""} ${index >= COLLAPSED ? "revealed" : ""}`}
              style={
                index >= COLLAPSED
                  ? ({ "--reveal-delay": `${Math.min(index - COLLAPSED, 8) * 25}ms` } as CSSProperties)
                  : undefined
              }
            >
              <div className="ep-item-content">
                <div className="ep-row">
                  <span className="ep-label">
                    <span className="ep-name">{tile.label}</span>
                    {tile.tag}
                  </span>
                  <div className="ep-actions">{tile.actions}</div>
                </div>
              </div>
            </div>
          ))}
        </div>
        {catchUp && tiles.length >= 2 && (
          <button type="button" className="btn btn-sm pending-catchup" aria-label={catchUp.aria} onClick={catchUp.onClick}>
            {catchUp.label}
          </button>
        )}
        {hidden > 0 && (
          <button
            type="button"
            className="btn btn-sm pending-more"
            aria-expanded={open}
            onClick={() => setLimit((n) => (n === COLLAPSED ? STEP : n + STEP))}
          >
            {t("pending.showMore", { count: hidden })}
          </button>
        )}
        {open && tiles.length > COLLAPSED && (
          <button type="button" className="btn btn-sm pending-more" onClick={() => setLimit(COLLAPSED)}>
            {t("pending.showLess")}
          </button>
        )}
      </div>
    </div>
  );
}
