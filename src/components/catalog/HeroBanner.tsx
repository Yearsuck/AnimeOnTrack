import { useState, type ReactNode } from "react";
import { resolveCoverUrl } from "../../lib/posterFallback";
import { isMobile } from "../../lib/platform";
import { useT } from "../../i18n";
import { genreLine } from "../../lib/genreLabel";

export interface HeroItem {
  id: number;
  title: string;
  coverUrl: string | null;
  bannerUrl: string | null;
  /** "TV · 12 episodios · 85%" */
  facts: string;
  genres: string[];
  /** Second line in the rail beside the hero. */
  railText: string;
  countdown?: { label: string; value: string } | null;
}

/**
 * The catalogue's marquee: the featured title gets the banner and the primary actions; the
 * rail beside it lists the rest and picking one features it.
 */
export function HeroBanner({
  items,
  label,
  liveText,
  railTitle,
  actions,
}: {
  items: HeroItem[];
  /** Accessible name of the section. */
  label: string;
  liveText: string;
  railTitle: string;
  /** Buttons for the featured title. */
  actions: (id: number) => ReactNode;
}) {
  const t = useT();
  const [pickedId, setPickedId] = useState<number | null>(null);
  // Banner being replaced: kept underneath until the new one has faded in.
  const [outgoing, setOutgoing] = useState<string | null>(null);
  // Cover/text swap class stays on once the rail was used (it only matters when
  // the keyed elements remount); the new banner only fades in once it loaded.
  const [swapped, setSwapped] = useState(false);
  const [readyId, setReadyId] = useState<number | null>(null);
  const hero = items.find((a) => a.id === pickedId) ?? items[0];
  if (!hero) return null;

  const banner = hero.bannerUrl || hero.coverUrl;
  const bannerSrc = banner ? resolveCoverUrl(banner) : null;
  const coverSrc = hero.coverUrl ? resolveCoverUrl(hero.coverUrl) : null;

  const railItems = items.map((a) => {
    const src = a.coverUrl ? resolveCoverUrl(a.coverUrl) : null;
    return (
      <button
        key={a.id}
        type="button"
        className={`cat-hero-rail-item${a.id === hero.id ? " active" : ""}`}
        aria-pressed={a.id === hero.id}
        onClick={() => {
          if (a.id === hero.id) return;
          const next = a.bannerUrl || a.coverUrl;
          setOutgoing(next && bannerSrc ? bannerSrc : null);
          setSwapped(true);
          setPickedId(a.id);
        }}
      >
        {src ? <img src={src} alt="" /> : <span className="cat-hero-rail-ph" aria-hidden="true" />}
        <span className="cat-hero-rail-text">
          <span className="cat-hero-rail-name">{a.title}</span>
          <span className="cat-hero-rail-when">{a.railText}</span>
        </span>
      </button>
    );
  });

  return (
    <section className="cat-hero" aria-label={label}>
      {bannerSrc && outgoing && outgoing !== bannerSrc && (
        <img className="cat-hero-banner" src={outgoing} alt="" aria-hidden="true" />
      )}
      {bannerSrc && (
        <img
          key={`banner-${hero.id}`}
          className={`cat-hero-banner${
            outgoing === null ? "" : readyId === hero.id ? " cat-hero-banner-in" : " cat-hero-banner-wait"
          }`}
          src={bannerSrc}
          alt=""
          onLoad={() => setReadyId(hero.id)}
          onError={() => setOutgoing(null)}
          onAnimationEnd={() => setOutgoing(null)}
        />
      )}
      <div className="cat-hero-scrim" aria-hidden="true" />
      <div className="cat-hero-main">
        {coverSrc && (
          <img
            key={`cover-${hero.id}`}
            className={`cat-hero-cover${swapped ? " cat-hero-swap" : ""}`}
            src={coverSrc}
            alt=""
          />
        )}
        <div key={`text-${hero.id}`} className={`cat-hero-text${swapped ? " cat-hero-swap" : ""}`}>
          <p className="cat-hero-live">
            <span className="cat-hero-dot" aria-hidden="true" />
            {liveText}
          </p>
          <h2 className="cat-hero-title">{hero.title}</h2>
          {hero.facts && <p className="cat-hero-facts">{hero.facts}</p>}
          {hero.genres.length > 0 && <p className="cat-hero-genres">{genreLine(t, hero.genres, 4)}</p>}
          {hero.countdown && (
            <p className="cat-hero-countdown">
              <span className="cat-hero-countdown-label">{hero.countdown.label}</span>
              <span className="cat-hero-countdown-value">{hero.countdown.value}</span>
            </p>
          )}
          <div className="cat-hero-actions">{actions(hero.id)}</div>
        </div>
      </div>
      {items.length > 1 && (
        <aside className="cat-hero-rail" aria-label={railTitle}>
          <h3 className="cat-hero-rail-title">{railTitle}</h3>
          {isMobile ? <div className="cat-hero-rail-track">{railItems}</div> : railItems}
        </aside>
      )}
    </section>
  );
}
