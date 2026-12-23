import { useState } from "react";
import { useT, type MessageKey } from "../../i18n";
import { initials, resolveCoverUrl } from "../../lib/posterFallback";

export interface RelatedItem {
  key: string;
  title: string;
  coverUrl: string | null;
  /** AniList relation type (SEQUEL, ADAPTATION…). */
  relation: string;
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
    <li className="related-card">
      <button type="button" className="related-card-btn" onClick={item.onOpen} title={item.tooltip ?? item.title}>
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
        <span className="related-relation">{t(RELATION_KEYS[item.relation] ?? "seriesDetail.relation.OTHER")}</span>
        <span className="related-title">{item.title}</span>
        {item.meta && <span className="related-meta">{item.meta}</span>}
      </button>
    </li>
  );
}

/** "Relacionados": a horizontal row of cover cards. */
export function RelatedRow({ items }: { items: RelatedItem[] }) {
  const t = useT();
  if (items.length === 0) return null;
  return (
    <section className="detail-related" aria-labelledby="detail-related-title">
      <h3 id="detail-related-title" className="section-title">
        {t("seriesDetail.related")}
      </h3>
      <ul className="related-row">
        {items.map(({ key, ...item }) => (
          <RelatedCard key={key} item={{ key, ...item }} />
        ))}
      </ul>
    </section>
  );
}
