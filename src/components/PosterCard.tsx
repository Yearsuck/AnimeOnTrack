import {
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactEventHandler,
  type ReactNode,
  type SyntheticEvent,
} from "react";
import { useT, type MessageKey } from "../i18n";
import { formatLabel } from "../lib/formatLabel";
import { initials, resolveCoverUrl, useCoverFailure } from "../lib/posterFallback";
import { genreLine } from "../lib/genreLabel";
import { Icon } from "./Icon";

/**
 * The meta line every Catálogo poster card shows: "25 episodios · 85%", or
 * "En emisión · 85%" when the episode count is still unknown on an airing
 * show. Unknown counts on finished shows are simply left out.
 */
export function posterMetaLine(
  t: (key: MessageKey, params?: Record<string, string | number>) => string,
  { episodes, airing, score }: { episodes: number | null | undefined; airing?: boolean; score: number | null | undefined }
): string {
  const parts: string[] = [];
  if (episodes != null && episodes > 0) {
    parts.push(episodes === 1 ? t("catalog.episodesOne") : t("catalog.episodesCount", { count: episodes }));
  }
  if (airing) parts.push(t("airing.airingNow"));
  if (score != null && score > 0) parts.push(`${score}%`);
  return parts.join(" · ");
}

/** Stops a nested control's click/keys from reaching the card's own handler. */
export function stopCardEvent(e: SyntheticEvent) {
  e.stopPropagation();
}

export function CoverImage({
  src,
  alt,
  onError,
}: {
  src: string;
  alt: string;
  onError: ReactEventHandler<HTMLImageElement>;
}) {
  const imageRef = useRef<HTMLImageElement>(null);
  const [loadedSrc, setLoadedSrc] = useState<string | null>(null);

  useLayoutEffect(() => {
    const image = imageRef.current;
    if (image?.complete && image.naturalWidth > 0) setLoadedSrc(src);
  }, [src]);

  return (
    <span className={`poster-cover${loadedSrc === src ? " loaded" : ""}`}>
      <img
        key={src}
        ref={imageRef}
        src={src}
        alt={alt}
        loading="lazy"
        decoding="async"
        onLoad={() => setLoadedSrc(src)}
        onError={onError}
      />
    </span>
  );
}

/**
 * One poster card for Catálogo (Explorar and Listas): format chip top-left,
 * a single control (info / overflow menu) top-right, an optional primary
 * action revealed on hover/focus at the poster's foot, and title + genres +
 * meta below. The whole card is keyboard-operable (Enter/Space).
 */
export function PosterCard({
  title,
  coverUrl,
  format,
  formatText,
  genres,
  meta,
  selected = false,
  selectable = false,
  onActivate,
  onCheck,
  corner,
  action,
  badge,
  footer,
}: {
  title: string;
  coverUrl: string | null | undefined;
  format?: string | null;
  /** Pre-translated format label (manga kinds); wins over `format`. */
  formatText?: string;
  /** Omit for no genres line (manga library cards carry none). */
  genres?: string[];
  meta: string;
  selected?: boolean;
  /** Clicking toggles selection (adds the pressed state for assistive tech). */
  selectable?: boolean;
  /** Receives the `.poster` element (cover-grow animation origin). */
  onActivate: (poster?: HTMLElement | null) => void;
  /** A check in the corner that selects, for a card whose click opens the title. */
  onCheck?: () => void;
  corner?: ReactNode;
  action?: ReactNode;
  /** A short label pinned to the poster's bottom-left (countdown, score). */
  badge?: ReactNode;
  footer?: ReactNode;
}) {
  const t = useT();
  const src = resolveCoverUrl(coverUrl ?? null);
  const [failed, markFailed] = useCoverFailure(coverUrl ?? null);
  const showFallback = !src || failed;

  function activate(card: HTMLElement) {
    onActivate(card.querySelector<HTMLElement>(".poster"));
  }

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (e.target !== e.currentTarget) return;
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      activate(e.currentTarget);
    }
  }

  return (
    <div
      className={`card poster-card${selectable ? " card-selectable" : ""}${selected ? " selected" : ""}`}
      role="button"
      tabIndex={0}
      aria-pressed={selectable ? selected : undefined}
      onClick={(e) => activate(e.currentTarget)}
      onKeyDown={onKeyDown}
      title={title}
    >
      <div className="poster">
        {(formatText || format) && <span className="chip">{formatText ?? formatLabel(t, format)}</span>}
        {corner}
        {showFallback ? (
          <div className="poster-fallback" aria-hidden="true">
            {initials(title)}
          </div>
        ) : (
          <CoverImage src={src!} alt="" onError={markFailed} />
        )}
        {badge && <span className="poster-badge">{badge}</span>}
        {onCheck ? (
          <button
            type="button"
            className="card-select-check"
            aria-label={`${t("library.selectMode")}: ${title}`}
            aria-pressed={selected}
            onClick={(e) => {
              e.stopPropagation();
              onCheck();
            }}
          >
            <Icon name="check" />
          </button>
        ) : (
          selected && (
            <span className="card-select-check" aria-hidden="true">
              <Icon name="check" />
            </span>
          )
        )}
        {action && !selectable && (
          <div className="poster-action" onClick={stopCardEvent} onKeyDown={stopCardEvent}>
            {action}
          </div>
        )}
      </div>
      <div className="card-body">
        <div className="card-title">{title}</div>
        {genres && <div className="muted card-sub">{genreLine(t, genres, 3) || "—"}</div>}
        {meta && <div className="muted card-sub">{meta}</div>}
        {footer}
      </div>
    </div>
  );
}
