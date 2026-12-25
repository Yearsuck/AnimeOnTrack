import { useEffect, useId, useState } from "react";
import { openEpisode, trailerPage } from "../api";
import { useT } from "../i18n";
import type { Trailer } from "../types";
import { Icon } from "./Icon";
import "../styles/trailer.css";

// `site` and `id` are validated by the backend ([A-Za-z0-9_-], <= 64 chars)
// and the CSP frame-src only allows these two hosts.
function trailerEmbedUrl(tr: Trailer): string {
  return tr.site === "dailymotion"
    ? `https://www.dailymotion.com/embed/video/${tr.id}?autoplay=1`
    : `https://www.youtube-nocookie.com/embed/${tr.id}?autoplay=1&rel=0`;
}

/** What goes in the frame. YouTube only plays inside a page that says who it is (error 153), and
 *  `tauri://` (the installed app on Linux and macOS) does not: there, a page of this computer. */
function useTrailerFrame(trailer: Trailer, playing: boolean): string | null {
  const [page, setPage] = useState<string | null>(null);
  const { site, id } = trailer;
  useEffect(() => {
    if (!playing) return;
    let gone = false;
    const direct = trailerEmbedUrl({ site, id });
    const wanted = window.location.protocol.startsWith("http") ? Promise.resolve(direct) : trailerPage(site, id);
    wanted
      .catch((e) => {
        console.error("trailerPage failed", e);
        return direct;
      })
      .then((url) => !gone && setPage(url));
    return () => {
      gone = true;
    };
  }, [site, id, playing]);
  return page;
}

function trailerWatchUrl(tr: Trailer): string {
  return tr.site === "dailymotion"
    ? `https://www.dailymotion.com/video/${tr.id}`
    : `https://www.youtube.com/watch?v=${tr.id}`;
}

export function TrailerBox({ trailer, title }: { trailer: Trailer; title: string }) {
  const t = useT();
  const titleId = useId();
  const [playing, setPlaying] = useState(false);
  const [thumbFailed, setThumbFailed] = useState(false);
  const youtube = trailer.site === "youtube";
  const watchUrl = trailerWatchUrl(trailer);
  const frame = useTrailerFrame(trailer, playing);

  return (
    <section className={`sheet-trailer${playing ? " playing" : ""}`} aria-labelledby={titleId}>
      <div className="sheet-trailer-head">
        <h3 id={titleId} className="section-title">
          {t("animeSheet.trailer")}
        </h3>
        <button
          type="button"
          className="btn-text"
          onClick={() => openEpisode(watchUrl).catch((err) => console.error("openEpisode failed for", watchUrl, err))}
        >
          {t(youtube ? "animeSheet.watchYoutube" : "animeSheet.watchDailymotion")} <Icon name="external" />
        </button>
      </div>
      <div className="sheet-trailer-frame">
        {playing && frame ? (
          <iframe
            src={frame}
            title={t("animeSheet.trailerFrame", { title })}
            allow="autoplay; encrypted-media; picture-in-picture; fullscreen"
            allowFullScreen
            referrerPolicy="strict-origin-when-cross-origin"
          />
        ) : (
          <button type="button" className="sheet-trailer-play" onClick={() => setPlaying(true)}>
            {youtube && !thumbFailed && (
              <img
                src={`https://i.ytimg.com/vi/${trailer.id}/hqdefault.jpg`}
                alt=""
                loading="lazy"
                onError={() => setThumbFailed(true)}
              />
            )}
            <span className="sheet-trailer-icon" aria-hidden="true">
              <Icon name="play" />
            </span>
            <span className="sr-only">{t("animeSheet.playTrailer")}</span>
          </button>
        )}
      </div>
    </section>
  );
}
