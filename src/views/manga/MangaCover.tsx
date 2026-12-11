import { useLayoutEffect, useRef, useState } from "react";
import { useT } from "../../i18n";
import { mangaFormat } from "../../lib/mangaFormat";

/**
 * Cover from AniList's CDN: a shimmering 2/3 placeholder until the image has
 * loaded (then it fades in), the initial letter when there is none, and a
 * small format tag (Manga / Manhwa / Manhua / Novel) from `format` and `country`.
 */
export function MangaCover({
  url,
  title,
  country,
  format,
  coverRef,
}: {
  url: string | null;
  title: string;
  country?: string | null;
  format?: string | null;
  coverRef?: React.Ref<HTMLDivElement>;
}) {
  const t = useT();
  const [failed, setFailed] = useState<string | null>(null);
  const [loaded, setLoaded] = useState<string | null>(null);
  const imageRef = useRef<HTMLImageElement>(null);
  const showImage = url && failed !== url;
  // A cached image can already be complete before React attaches onLoad, so
  // check it directly (same approach as PosterCard's CoverImage).
  useLayoutEffect(() => {
    const image = imageRef.current;
    if (url && image?.complete && image.naturalWidth > 0) setLoaded(url);
  }, [url, showImage]);
  const kind = mangaFormat(country, format);
  return (
    <div className={`manga-cover${showImage && loaded !== url ? " loading" : ""}`} ref={coverRef}>
      {showImage ? (
        <img
          key={url}
          ref={imageRef}
          src={url}
          alt=""
          loading="lazy"
          decoding="async"
          className={loaded === url ? "ready" : undefined}
          onLoad={() => setLoaded(url)}
          onError={() => setFailed(url)}
        />
      ) : (
        <span aria-hidden="true">{title.slice(0, 1)}</span>
      )}
      {kind && <span className="manga-tag">{t(`manga.format.${kind}`)}</span>}
    </div>
  );
}

/** Placeholder card while a grid loads. */
export function MangaGridSkeleton({ label, count = 8 }: { label: string; count?: number }) {
  return (
    <div className="manga-grid" role="status" aria-label={label} aria-busy="true">
      {Array.from({ length: count }, (_, i) => (
        <div key={i} className="manga-card-skeleton" aria-hidden="true">
          <div className="manga-cover loading" />
          <span className="manga-skeleton-line" />
        </div>
      ))}
    </div>
  );
}

/** Placeholder rows while the pending list loads. */
export function MangaRowsSkeleton({ label, count = 4 }: { label: string; count?: number }) {
  return (
    <ul className="manga-rows" role="status" aria-label={label} aria-busy="true">
      {Array.from({ length: count }, (_, i) => (
        <li key={i} aria-hidden="true">
          <div className="manga-row">
            <div className="manga-cover loading" />
            <span className="manga-row-text">
              <span className="manga-skeleton-line" />
              <span className="manga-skeleton-line short" />
            </span>
          </div>
        </li>
      ))}
    </ul>
  );
}
