import { lazy, Suspense, useEffect, useState } from "react";
import { getActivityYears, getYearRecap, mangaActivityYears } from "../../api";
import { useT } from "../../i18n";
import { resolveCoverUrl, useCoverFailure } from "../../lib/posterFallback";
import { recapYear, worthARecap } from "../../lib/recap";
import type { YearRecap } from "../../types";
import { Icon } from "../../components/Icon";
import "../../styles/recap-banner.css";

const YearRecapStory = lazy(() => import("./YearRecapStory").then((m) => ({ default: m.YearRecapStory })));

/** Years before the last one that are offered too. */
const EARLIER = 4;

async function loadRecaps(): Promise<YearRecap[]> {
  const last = recapYear(new Date());
  const active = await Promise.all([getActivityYears(), mangaActivityYears()]);
  const earlier = [...new Set(active.flat())].filter((y) => y < last).sort((a, b) => b - a);
  const recaps = await Promise.all([last, ...earlier.slice(0, EARLIER)].map(getYearRecap));
  return recaps.filter(worthARecap);
}

/** The way into the year in review, on top of the statistics, and into the ones before. Nothing
 *  until a year has something to tell. */
export function RecapBanner({ active }: { active: boolean }) {
  const t = useT();
  const [recaps, setRecaps] = useState<YearRecap[]>([]);
  const [open, setOpen] = useState<YearRecap | null>(null);
  useEffect(() => {
    if (!active) return;
    loadRecaps().then(setRecaps, (e) => console.error("loading the year in review failed", e));
  }, [active]);

  if (recaps.length === 0) return null;
  const [last, ...earlier] = recaps;
  return (
    <div className="recap-entry">
      <button type="button" className="recap-banner" onClick={() => setOpen(last)}>
        <span className="recap-banner-text">
          <strong>{t("recap.title", { year: last.year })}</strong>
          <span>{t("recap.bannerText", { year: last.year })}</span>
        </span>
        <span className="recap-banner-covers" aria-hidden="true">
          {last.covers.slice(0, 7).map((url) => (
            <BannerCover key={url} url={url} />
          ))}
        </span>
        <span className="recap-banner-go" aria-hidden="true">
          <Icon name="right" />
        </span>
      </button>
      {earlier.length > 0 && (
        <div className="recap-years">
          {earlier.map((recap) => (
            <button key={recap.year} type="button" className="btn btn-sm" onClick={() => setOpen(recap)}>
              {t("recap.year", { year: recap.year })}
            </button>
          ))}
        </div>
      )}
      {open && (
        <Suspense fallback={null}>
          <YearRecapStory recap={open} onClose={() => setOpen(null)} />
        </Suspense>
      )}
    </div>
  );
}

function BannerCover({ url }: { url: string }) {
  const src = resolveCoverUrl(url);
  const [failed, markFailed] = useCoverFailure(url);
  return src && !failed ? <img src={src} alt="" onError={markFailed} /> : null;
}
