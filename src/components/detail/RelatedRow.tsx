import { useId, useLayoutEffect, useRef, useState } from "react";
import { useT, type MessageKey } from "../../i18n";
import { initials, resolveCoverUrl } from "../../lib/posterFallback";

export interface RelatedItem {
  key: string;
  title: string;
  coverUrl: string | null;
  /** AniList relation type (SEQUEL, ADAPTATION…). */
  relation: string;
  /** Said instead of the relation. */
  label?: string;
  /** The title whose page this is. */
  current?: boolean;
  meta: string;
  badge?: { text: string; done?: boolean } | null;
  tooltip?: string;
  onOpen: () => void;
}

const RELATION_KEYS: Record<string, MessageKey> = {
  PREQUEL: "seriesDetail.relation.PREQUEL",
  SEQUEL: "seriesDetail.relation.SEQUEL",
  PARENT: "seriesDetail.relation.PARENT",
  SIDE_STORY: "seriesDetail.relation.SIDE_STORY",
  SPIN_OFF: "seriesDetail.relation.SPIN_OFF",
  ALTERNATIVE: "seriesDetail.relation.ALTERNATIVE",
  SUMMARY: "seriesDetail.relation.SUMMARY",
  COMPILATION: "seriesDetail.relation.COMPILATION",
  CONTAINS: "seriesDetail.relation.CONTAINS",
  CHARACTER: "seriesDetail.relation.CHARACTER",
  ADAPTATION: "seriesDetail.relation.ADAPTATION",
  SOURCE: "seriesDetail.relation.SOURCE",
};

function RelatedCard({ item }: { item: RelatedItem }) {
  const t = useT();
  const cover = resolveCoverUrl(item.coverUrl);
  const [failed, setFailed] = useState<string | null>(null);
  return (
    <li className={`related-card${item.current ? " current" : ""}`}>
      <button
        type="button"
        className="related-card-btn"
        aria-current={item.current ? "true" : undefined}
        aria-disabled={item.current}
        onClick={item.current ? undefined : item.onOpen}
        title={item.tooltip ?? item.title}
      >
        <span className="related-cover">
          {cover && failed !== cover ? (
            <img src={cover} alt="" loading="lazy" onError={() => setFailed(cover)} />
          ) : (
            <span className="related-cover-fallback" aria-hidden="true">
              {initials(item.title)}
            </span>
          )}
          {item.badge && (
            <span className={`related-badge${item.badge.done ? " watched" : ""}`}>{item.badge.text}</span>
          )}
        </span>
        <span className="related-relation">{item.label ?? t(RELATION_KEYS[item.relation] ?? "seriesDetail.relation.OTHER")}</span>
        <span className="related-title">{item.title}</span>
        {item.meta && <span className="related-meta">{item.meta}</span>}
      </button>
    </li>
  );
}

/** "Relacionados": a horizontal row of cover cards. */
export function RelatedRow({ items, title, note }: { items: RelatedItem[]; title?: string; note?: string }) {
  const t = useT();
  const id = useId();
  const row = useRef<HTMLUListElement>(null);
  const current = items.find((i) => i.current)?.key;
  // The page's own title in the middle of a long row.
  useLayoutEffect(() => {
    const [list, card] = [row.current, row.current?.querySelector<HTMLElement>(".related-card.current")];
    if (!list || !card) return;
    // Not the rectangles: the sheet is still growing when this runs.
    list.scrollLeft = card.offsetLeft - list.offsetLeft - (list.clientWidth - card.offsetWidth) / 2;
  }, [current]);
  if (items.length === 0) return null;
  return (
    <section className="detail-related" aria-labelledby={id}>
      <h3 id={id} className="section-title">
        {title ?? t("seriesDetail.related")}
        {note && <span className="muted related-note">{note}</span>}
      </h3>
      <ul ref={row} className="related-row">
        {items.map(({ key, ...item }) => (
          <RelatedCard key={key} item={{ key, ...item }} />
        ))}
      </ul>
    </section>
  );
}
