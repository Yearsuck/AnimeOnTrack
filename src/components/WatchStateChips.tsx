import { useEffect, useState } from "react";
import { getWatchState, setWatchStatus } from "../api";
import { sheetForAnilistId, useAnimeSheet } from "../views/AnimeSheet";
import { useT } from "../i18n";
import { WATCH_STATUSES, parseWatchStatus, watchStatusKey, type WatchStatus } from "../lib/watchStatus";

/** State chips of an anime (same look as the manga detail) plus the "new season airing" chip. */
export function WatchStateChips({
  seriesId,
  onChanged,
  version,
}: {
  seriesId: number;
  onChanged?: (status: WatchStatus) => void;
  /** Reads the state again when it changes. */
  version?: number;
}) {
  const t = useT();
  const [status, setStatus] = useState<WatchStatus | null>(null);
  const [newSeason, setNewSeason] = useState<number | null>(null);
  // The airing sequel opens in the app's anime sheet, not on AniList.
  const sheet = useAnimeSheet();

  useEffect(() => {
    let alive = true;
    getWatchState(seriesId)
      .then((s) => {
        if (!alive) return;
        setStatus(parseWatchStatus(s.status));
        setNewSeason(s.new_season_anilist_id);
      })
      .catch((err) => console.error("getWatchState failed", err));
    return () => {
      alive = false;
    };
  }, [seriesId, version]);

  function change(next: WatchStatus) {
    if (next === status) return;
    const before = status;
    setStatus(next);
    setWatchStatus(seriesId, next).then(
      () => onChanged?.(next),
      (err) => {
        console.error("setWatchStatus failed", err);
        setStatus(before);
      }
    );
  }

  return (
    <>
      <div className="md-status" role="group" aria-label={t("watch.status.label")}>
        {WATCH_STATUSES.map((value) => (
          <button
            key={value}
            type="button"
            aria-pressed={status === value}
            className={`md-chip${status === value ? " on" : ""}`}
            onClick={() => change(value)}
          >
            {t(watchStatusKey(value))}
          </button>
        ))}
      </div>
      {newSeason != null && (
        <div className="md-status">
          <button
            type="button"
            className="md-chip on"
            onClick={() => {
              const fallback = {
                id: newSeason,
                title: t("watch.newSeasonAiring"),
                cover_url: "",
                url: `https://anilist.co/anime/${newSeason}`,
              };
              void sheetForAnilistId(newSeason, fallback).then((a) => sheet.open(a));
            }}
          >
            {t("watch.newSeasonAiring")}
          </button>
        </div>
      )}
      {sheet.element}
    </>
  );
}
