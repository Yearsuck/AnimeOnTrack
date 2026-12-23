import { useEffect, useState } from "react";
import { HeroBanner } from "../../components/catalog/HeroBanner";
import { useT } from "../../i18n";
import { formatLabel } from "../../lib/formatLabel";
import type { CatalogAnime } from "../../types";
import { countdown } from "../../lib/airCountdown";

const TICK_MS = 30_000;

/** Unix seconds now, refreshed every 30 s so the countdowns stay honest. */
export function useNowSecs(): number {
  const [now, setNow] = useState(() => Math.floor(Date.now() / 1000));
  useEffect(() => {
    const id = setInterval(() => setNow(Math.floor(Date.now() / 1000)), TICK_MS);
    return () => clearInterval(id);
  }, []);
  return now;
}

export function useCountdownText() {
  const t = useT();
  return (airAt: number | null | undefined, now: number): string | null => {
    return countdown(airAt, now, { t });
  };
}

/** Explorar's marquee: the week's airing schedule among popular titles, with countdowns. */
export function CatalogHero({
  items,
  busy,
  onStart,
  onWant,
  onInfo,
}: {
  items: CatalogAnime[];
  busy: boolean;
  onStart: (a: CatalogAnime) => void;
  onWant: (a: CatalogAnime) => void;
  onInfo: (a: CatalogAnime, origin?: Element) => void;
}) {
  const t = useT();
  const now = useNowSecs();
  const countdownText = useCountdownText();
  return (
    <HeroBanner
      label={t("catalog.heroAria")}
      liveText={t("catalog.heroAiring")}
      railTitle={t("catalog.thisWeek")}
      items={items.map((a) => {
        const when = countdownText(a.next_airing_at, now);
        const next = a.next_episode != null && when ? { ep: a.next_episode, when } : null;
        return {
          id: a.id,
          title: a.title,
          coverUrl: a.cover_url,
          bannerUrl: a.banner_url ?? null,
          facts: [
            a.format ? formatLabel(t, a.format) : null,
            a.episodes ? t("catalog.episodesCount", { count: a.episodes }) : null,
            a.studio,
            a.average_score ? `${a.average_score}%` : null,
          ]
            .filter(Boolean)
            .join(" · "),
          genres: a.genres,
          railText: next ? t("catalog.railEpisodeIn", next) : t("catalog.heroAiring"),
          countdown: next && { label: t("catalog.heroEpisodeIn", { ep: next.ep }), value: next.when },
        };
      })}
      actions={(id) => {
        const hero = items.find((a) => a.id === id)!;
        return (
          <>
            <button type="button" className="btn btn-primary" disabled={busy} onClick={() => onStart(hero)}>
              {t("catalog.batchStart")}
            </button>
            <button type="button" className="btn cat-hero-btn" disabled={busy} onClick={() => onWant(hero)}>
              {t("catalog.heroWant")}
            </button>
            <button
              type="button"
              className="btn btn-ghost cat-hero-btn-ghost"
              onClick={(e) => onInfo(hero, e.currentTarget)}
            >
              {t("catalog.heroInfo")}
            </button>
          </>
        );
      }}
    />
  );
}
