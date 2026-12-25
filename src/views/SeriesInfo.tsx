import { useEffect, useMemo, useState } from "react";
import { RelatedRow, type RelatedItem } from "../components/detail/RelatedRow";
import { useLang, useT } from "../i18n";
import {
  hasSpoilers,
  initialSynopsisSource,
  parseDescription,
  type DescParagraph,
  type SynopsisSource,
} from "../lib/anilistDescription";
import type { CatalogTag, RelatedAnime, Series } from "../types";

// The series detail view's "about" panel (synopsis + tags) and its
// "Relacionados" row. Everything here is rendered as text nodes: AniList
// markup goes through parseDescription, never dangerouslySetInnerHTML.

const MIN_TAG_RANK = 60;
const MAX_TAGS = 8;

/** Length (or paragraph count) past which the text is clamped behind "Leer más". */
const CLAMP_CHARS = 420;

export function SeriesAbout({
  siteSynopsis,
  siteName,
  anilistDescription,
  anilistLoading,
  tags,
  anilistUnavailable,
  onRetry,
}: {
  siteSynopsis: string | null;
  siteName: string | null;
  anilistDescription: string | null;
  anilistLoading: boolean;
  tags: CatalogTag[];
  anilistUnavailable: boolean;
  onRetry: () => void;
}) {
  const t = useT();
  const { lang } = useLang();
  const siteParas = useMemo(() => parseDescription(siteSynopsis), [siteSynopsis]);
  const anilistParas = useMemo(() => parseDescription(anilistDescription), [anilistDescription]);
  const hasSite = siteParas.length > 0;
  const hasAnilist = anilistParas.length > 0;

  // `null` = follow the language default; set once the user picks a source.
  const [picked, setPicked] = useState<SynopsisSource | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [showSpoilers, setShowSpoilers] = useState(false);

  const fallback = initialSynopsisSource(lang, hasSite, hasAnilist);
  const source: SynopsisSource | null =
    picked === "site" && hasSite ? "site" : picked === "anilist" && hasAnilist ? "anilist" : fallback;
  const paras: DescParagraph[] = source === "site" ? siteParas : source === "anilist" ? anilistParas : [];

  useEffect(() => {
    setExpanded(false);
    setShowSpoilers(false);
  }, [source, siteSynopsis, anilistDescription]);

  const length = paras.reduce((n, p) => n + p.reduce((m, s) => m + s.text.length, 0), 0);
  const clampable = length > CLAMP_CHARS || paras.length > 3;
  const spoilers = hasSpoilers(paras);

  const topTags = tags.filter((tag) => tag.rank >= MIN_TAG_RANK).slice(0, MAX_TAGS);

  const siteLabel = siteName
    ? t("seriesDetail.source.site", { site: siteName })
    : t("seriesDetail.source.siteGeneric");

  return (
    <section className="detail-about" aria-labelledby="detail-about-title">
      <div className="detail-about-head">
        <h3 id="detail-about-title" className="section-title">
          {t("seriesDetail.synopsis")}
        </h3>
        {hasSite && hasAnilist && (
          <div className="seg" role="group" aria-label={t("seriesDetail.synopsisSourceAria")}>
            <button
              type="button"
              className={`seg-btn${source === "site" ? " active" : ""}`}
              aria-pressed={source === "site"}
              onClick={() => setPicked("site")}
            >
              {siteLabel}
            </button>
            <button
              type="button"
              className={`seg-btn${source === "anilist" ? " active" : ""}`}
              aria-pressed={source === "anilist"}
              onClick={() => setPicked("anilist")}
            >
              {t("seriesDetail.source.anilist")}
            </button>
          </div>
        )}
      </div>

      {anilistUnavailable && (
        <p className="muted detail-about-empty" role="status">
          {t("seriesDetail.anilistUnavailable")}{" "}
          <button type="button" className="btn-text" onClick={onRetry}>
            {t("seriesDetail.anilistRetry")}
          </button>
        </p>
      )}

      {paras.length === 0 ? (
        !anilistUnavailable &&
        (anilistLoading ? (
          <div className="detail-synopsis" role="status" aria-label={t("seriesDetail.loadingSynopsis")}>
            {[0, 1, 2, 3, 4].map((i) => (
              <div key={i} className="skeleton skeleton-text" aria-hidden="true" />
            ))}
          </div>
        ) : (
          <p className="muted detail-about-empty">{t("seriesDetail.noSynopsis")}</p>
        ))
      ) : (
        <div
          className={`detail-synopsis${clampable && !expanded ? " clamped" : ""}`}
          lang={source === "site" ? "es" : "en"}
        >
          {paras.map((p, i) => (
            <p key={i}>
              {p.map((seg, j) =>
                seg.spoiler && !showSpoilers ? (
                  <span key={j} className="spoiler-hidden">
                    {t("seriesDetail.spoilerHidden")}
                  </span>
                ) : (
                  <span key={j} className={seg.spoiler ? "spoiler-shown" : undefined}>
                    {seg.text}
                  </span>
                )
              )}
            </p>
          ))}
        </div>
      )}

      {(clampable || spoilers) && paras.length > 0 && (
        <div className="detail-about-actions">
          {clampable && (
            <button type="button" className="btn-text" aria-expanded={expanded} onClick={() => setExpanded((v) => !v)}>
              {expanded ? t("seriesDetail.readLess") : t("seriesDetail.readMore")}
            </button>
          )}
          {spoilers && (
            <button
              type="button"
              className="btn-text"
              aria-pressed={showSpoilers}
              onClick={() => setShowSpoilers((v) => !v)}
            >
              {showSpoilers ? t("seriesDetail.hideSpoilers") : t("seriesDetail.showSpoilers")}
            </button>
          )}
        </div>
      )}

      {topTags.length > 0 && (
        <ul className="detail-tags" aria-label={t("seriesDetail.tagsAria")}>
          {topTags.map((tag) => (
            <li key={tag.name} className="tag tag-quiet">
              {tag.name}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** The related titles of an anime as cards; a title the user has a row for opens that row. */
export function relatedAnimeItems(
  t: ReturnType<typeof useT>,
  items: RelatedAnime[],
  onOpenRelated: (item: RelatedAnime) => void,
  onOpenSeries?: (s: Series) => void
): RelatedItem[] {
  return items.map((item) => ({
    key: String(item.anilist_id),
    title: item.title,
    coverUrl: item.cover_url,
    relation: item.relation_type,
    meta: [item.format, item.year].filter((v) => v != null && v !== "").join(" "),
    badge: item.watched
      ? { text: t("seriesDetail.related.watched"), done: true }
      : item.followed
        ? { text: t("seriesDetail.related.followed") }
        : null,
    onOpen: () => (item.series && onOpenSeries ? onOpenSeries(item.series) : onOpenRelated(item)),
  }));
}

/** The saga of a title in the order it came out, with the first one still to watch pointed at. */
export function SagaRow({
  saga,
  currentId,
  onOpenRelated,
  onOpenSeries,
}: {
  saga: RelatedAnime[];
  currentId: number | undefined;
  onOpenRelated: (item: RelatedAnime) => void;
  onOpenSeries?: (s: Series) => void;
}) {
  const t = useT();
  const watched = saga.filter((i) => i.watched).length;
  const next = watched > 0 ? saga.findIndex((i) => i.released && !i.watched) : -1;
  const items = relatedAnimeItems(t, saga, onOpenRelated, onOpenSeries).map((item, i) => ({
    ...item,
    label: String(i + 1),
    current: saga[i].anilist_id === currentId,
    badge: i === next ? { text: t("seriesDetail.saga.next") } : item.badge,
  }));
  return (
    <RelatedRow
      items={items}
      title={t("seriesDetail.saga")}
      note={watched > 0 ? t("seriesDetail.saga.watched", { count: watched, total: saga.filter((i) => i.released || i.watched).length }) : undefined}
    />
  );
}
