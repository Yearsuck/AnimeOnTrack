import { useEffect, useRef, useState } from "react";
import { saveRecapImage } from "../../../api";
import { useT } from "../../../i18n";
import { useFormatNumber } from "../../../lib/formatNumber";
import { MANGA_WORTH, recapType } from "../../../lib/recap";
import type { YearRecap } from "../../../types";
import { drawRecap, pngOf, type RecapFormat } from "../recapImage";
import { step } from "./parts";

const FORMATS: RecapFormat[] = ["post", "story"];

/** The last page: the picture of the year, to keep or to share. */
export function RecapEnd({ recap }: { recap: YearRecap }) {
  const t = useT();
  const format = useFormatNumber();
  const canvas = useRef<HTMLCanvasElement>(null);
  const [shape, setShape] = useState<RecapFormat>("post");
  const [drawn, setDrawn] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const anime = recap.top.length > 0;
  const figures: [string, string][] = [];
  if (recap.episodes > 0) {
    figures.push([format(recap.episodes), t("recap.imageEpisodes", { count: recap.episodes })]);
    figures.push([`${format(Math.round(recap.minutes / 60))} h`, t("recap.imageHours")]);
    figures.push([format(recap.shows), t("recap.imageShows", { count: recap.shows })]);
  }
  if (recap.chapters >= MANGA_WORTH) figures.push([format(recap.chapters), t("recap.imageChapters", { count: recap.chapters })]);
  else figures.push([format(recap.longest_streak), t("recap.imageStreak", { count: recap.longest_streak })]);

  useEffect(() => {
    if (!canvas.current) return;
    const stop = new AbortController();
    setDrawn(false);
    drawRecap(
      canvas.current,
      recap,
      shape,
      {
        heading: t("recap.imageHeading"),
        type: t(`recap.type.${recapType(recap)}`),
        figures,
        topHeading: t(anime ? "recap.imageShowsLead" : "recap.imageManga"),
        counts: (anime ? recap.top : recap.top_manga).map((s) =>
          t(anime ? "recap.episodes" : "recap.chapters", { count: s.count }),
        ),
      },
      stop.signal,
    ).then(
      () => !stop.signal.aborted && setDrawn(true),
      (e) => {
        console.error("drawing the recap failed", e);
        setSaved(t("recap.drawFailed"));
      },
    );
    return () => stop.abort();
    // The words and figures only change with the recap or the language.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [recap, shape, t]);

  async function save() {
    if (!canvas.current || !drawn || saving) return;
    setSaving(true);
    try {
      const path = await saveRecapImage(recap.year, pngOf(canvas.current));
      setSaved(t("recap.saved", { path }));
    } catch (e) {
      console.error("saving the recap failed", e);
      setSaved(t("recap.saveFailed"));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="recap-share">
      <canvas ref={canvas} className="recap-image" role="img" aria-label={t("recap.title", { year: recap.year })} style={step(0)} />
      <div className="recap-share-side">
        <p className="recap-big" style={step(1)}>
          {t("recap.endLead", { year: recap.year })}
        </p>
        <p className="recap-text" style={step(2)}>
          {t("recap.endText")}
        </p>
        <div className="recap-reveal recap-formats" style={step(3)}>
          {FORMATS.map((f) => (
            <button key={f} type="button" aria-pressed={f === shape} onClick={() => setShape(f)}>
              {t(`recap.format.${f}`)}
            </button>
          ))}
        </div>
        <div className="recap-reveal" style={step(4)}>
          <button type="button" className="btn btn-primary" aria-disabled={!drawn || saving} onClick={() => void save()}>
            {t("recap.save")}
          </button>
        </div>
        <p className="recap-note" role="status">
          {saved}
        </p>
      </div>
    </div>
  );
}
