import { lazy, Suspense, useEffect, useState } from "react";
import { getYearRecap } from "../../api";
import { useT } from "../../i18n";
import { resolveCoverUrl, useCoverFailure } from "../../lib/posterFallback";
import { recapYear, worthARecap } from "../../lib/recap";
import type { RecapShow, YearRecap } from "../../types";
import "../../styles/recap-banner.css";

const YearRecapStory = lazy(() => import("./YearRecapStory").then((m) => ({ default: m.YearRecapStory })));

/** The way into the year in review, on top of the statistics. Nothing until the year has something
 *  to tell. */
export function RecapBanner({ active }: { active: boolean }) {
  const t = useT();
  const [recap, setRecap] = useState<YearRecap | null>(null);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (!active) return;
    getYearRecap(recapYear(new Date())).then(setRecap, (e) => console.error("getYearRecap failed", e));
  }, [active]);

  if (!recap || !worthARecap(recap)) return null;
  const covers = [...recap.top, ...recap.top_manga].slice(0, 5);
  return (
    <>
      <button type="button" className="recap-banner" onClick={() => setOpen(true)}>
        <span className="recap-banner-text">
          <strong>{t("recap.title", { year: recap.year })}</strong>
          <span>{t("recap.bannerText", { year: recap.year })}</span>
        </span>
        <span className="recap-banner-covers" aria-hidden="true">
          {covers.map((show, i) => (
            <BannerCover key={i} show={show} />
          ))}
        </span>
        <span className="recap-banner-go" aria-hidden="true">
          ›
        </span>
      </button>
      {open && (
        <Suspense fallback={null}>
          <YearRecapStory recap={recap} onClose={() => setOpen(false)} />
        </Suspense>
      )}
    </>
  );
}

function BannerCover({ show }: { show: RecapShow }) {
  const src = resolveCoverUrl(show.cover_url);
  const [failed, markFailed] = useCoverFailure(show.cover_url);
  return src && !failed ? <img src={src} alt="" onError={markFailed} /> : null;
}
