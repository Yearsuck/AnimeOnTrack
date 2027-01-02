import { listen } from "@tauri-apps/api/event";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  cancelDownload,
  deleteDownload,
  deleteSeriesDownloads,
  downloadEpisode,
  downloadPending,
  getAnimeExtras,
  getCatalogInfoForSeries,
  getNextAir,
  getPlayerSettings,
  getSeriesReview,
  getSeriesSiteInfo,
  linkCatalogSeries,
  listEpisodes,
  loadSeriesEpisodes,
  openEpisode,
  reclassifySeries,
  setFollowed,
  setPlayerSettings,
  setSeenCascade,
  undoSeen,
  setSeriesNote,
  setSeriesScore,
} from "../api";
import { onUserAction } from "../lib/userActions";
import { UndoToast, type ToastContent } from "../components/UndoToast";
import { WatchedUpTo } from "../components/WatchedUpTo";
import { ScoreNote } from "../components/ScoreNote";
import { showDesktopOnlySettings } from "../lib/platform";

import { useT, type MessageKey } from "../i18n";
import { countdown, formatAired } from "../lib/airCountdown";
import { aniListTarget, seasonOf, sitePageUrl } from "../lib/anilistLinks";
import { isUnlinkedCatalogRow } from "../lib/catalogLink";
import { WatchStateChips } from "../components/WatchStateChips";
import { DownloadBar, DownloadControl, DownloadIcon, downloadRowClass } from "../components/downloads/DownloadControl";
import { onDownloadsEnd, type DownloadEvent } from "../lib/downloadEvents";
import { useEpisodeDownload } from "../lib/episodeDownloads";
import { DownloadPanel } from "../components/downloads/DownloadPanel";
import { summarizeDownloads } from "../lib/downloadSummary";
import { epNum, startsLate } from "../lib/episodeNumber";
import { episodeTarget } from "../lib/episodeTarget";
import { launchEpisode } from "../lib/launchEpisode";
import { openingEpisode, playLocal, playLocalError } from "../lib/playLocal";
import { formatLabel } from "../lib/formatLabel";
import { resolveCoverUrl } from "../lib/posterFallback";
import { arrivedViaMorph, pageSettled } from "../lib/viewTransition";
import type { AnimeExtras, CatalogAnime, Episode, NextAir, Series, SeriesSiteInfo } from "../types";
import { CheckMark } from "../components/CheckMark";
import { CoverGlow, DetailFacts, DetailGenres } from "../components/detail/DetailParts";
import { RelatedRow } from "../components/detail/RelatedRow";
import { ProgressTrack } from "../components/ProgressTrack";
import { TrailerBox } from "../components/TrailerBox";
import { relatedAnimeItems, SagaRow, SeriesAbout } from "./SeriesInfo";
import { relatedToSheet, useAnimeSheet } from "./AnimeSheet";
import { Icon } from "../components/Icon";
import { LoadFailed } from "../components/LoadFailed";
import { Chip } from "../components/Chip";
import { DetailFactsSkeleton, EpisodesSkeleton, RelatedRowSkeleton } from "../components/Skeletons";
import { useGradual } from "../lib/useGradual";

const STATUS_KEYS: Record<string, MessageKey> = {
  RELEASING: "seriesDetail.status.RELEASING",
  FINISHED: "seriesDetail.status.FINISHED",
  NOT_YET_RELEASED: "seriesDetail.status.NOT_YET_RELEASED",
  CANCELLED: "seriesDetail.status.CANCELLED",
  HIATUS: "seriesDetail.status.HIATUS",
};

const SEASON_KEYS: Record<"winter" | "spring" | "summer" | "fall", MessageKey> = {
  winter: "seriesDetail.season.winter",
  spring: "seriesDetail.season.spring",
  summer: "seriesDetail.season.summer",
  fall: "seriesDetail.season.fall",
};

/** The second reading, once per session, of the lists that did not start at the beginning. */
const readAgain = new Map<number, Promise<unknown>>();

export function SeriesDetail({
  series,
  onBack,
  onChanged,
  onOpenSeries,
  refreshSignal,
}: {
  series: Series;
  onBack: () => void;
  onChanged: () => void;
  /** Open another series (a related title the user already has a row for). */
  onOpenSeries?: (series: Series) => void;
  /** Goes up when a refresh ends with this page open: it may have brought episodes. */
  refreshSignal: number;
}) {
  const t = useT();
  // Arrived through the poster morph: the cover skips its own entrance.
  const [viaMorph] = useState(arrivedViaMorph);
  const [episodes, setEpisodes] = useState<Episode[]>([]);
  const [loading, setLoading] = useState(true);
  const [linking, setLinking] = useState(false);
  const [reading, setReading] = useState(false);
  // The row the page was opened with does not change under it.
  const [followed, setFollowedHere] = useState(series.followed);
  useEffect(() => setFollowedHere(series.followed), [series.id, series.followed]);
  const [stateVersion, setStateVersion] = useState(0);
  // The card at the end of a show also takes the score: this one is read again.
  const [scoredElsewhere, setScoredElsewhere] = useState(0);
  useEffect(() => onUserAction((a) => a.kind === "score" && setScoredElsewhere((n) => n + 1)), []);
  const [sagaVersion, setSagaVersion] = useState(0);
  // Anime metadata (genres/studio/format/episodes/score/cover/AniList url)
  // comes from AniList, not the scraped site — the site only still supplies
  // episode links and the "is it airing" signal (see `listEpisodes` below).
  const [catalogInfo, setCatalogInfo] = useState<CatalogAnime | null>(null);
  const [catalogLoaded, setCatalogLoaded] = useState(false);
  // A related title without a row of the user's opens in the app's sheet, not on AniList.
  const relatedSheet = useAnimeSheet({ onOpenSeries });
  const [siteInfo, setSiteInfo] = useState<SeriesSiteInfo | null>(null);
  const [extras, setExtras] = useState<AnimeExtras | null>(null);
  // The title the user asked to retry: another title must not skip the throttle.
  const [extrasRetry, setExtrasRetry] = useState<{ id: number } | null>(null);
  const [bannerFailed, setBannerFailed] = useState<string | null>(null);
  const topRef = useRef<HTMLDivElement>(null);
  const [nextAir, setNextAir] = useState<NextAir | null>(null);
  const [batchRunning, setBatchRunning] = useState(false);
  const [panelMsg, setPanelMsg] = useState<string | null>(null);
  const [toast, setToast] = useState<ToastContent | null>(null);

  const sayDownloadError = (err: unknown) => {
    console.error("download failed", err);
    setPanelMsg(t(String(err).includes("METERED_DATA_DISABLED") ? "download.meteredBlocked" : "download.batchError"));
  };

  useEffect(() => {
    setPanelMsg(null);
  }, [series.id]);

  // AniList's CDN cover wins; otherwise the series' own (possibly a cached
  // local `file:` path, which the raw <img> would be blocked from loading).
  const detailCover = resolveCoverUrl(catalogInfo?.cover_url ?? series.cover_url);
  const rowRefs = useRef<Map<number, HTMLDivElement>>(new Map());
  // Guards the link-on-open trigger against React StrictMode's dev-only
  // double-invoke (same pattern as App.tsx's startup effect) — otherwise
  // opening an unlinked catalog row would fire two scrapes.
  const linkTriedRef = useRef<number | null>(null);

  const [playerFullscreen, setPlayerFullscreen] = useState(false);
  const [playerClean, setPlayerClean] = useState(true);

  useEffect(() => {
    getPlayerSettings()
      .then((s) => {
        setPlayerFullscreen(s.fullscreen);
        setPlayerClean(s.clean);
      })
      .catch(() => {});
  }, []);

  const togglePlayerFullscreen = async () => {
    const next = !playerFullscreen;
    setPlayerFullscreen(next);
    try {
      const current = await getPlayerSettings();
      await setPlayerSettings(current.monitor, next, current.clean);
    } catch (err) {
      console.error("Failed to update player fullscreen:", err);
    }
  };

  const togglePlayerClean = async () => {
    const next = !playerClean;
    setPlayerClean(next);
    try {
      const current = await getPlayerSettings();
      await setPlayerSettings(current.monitor, current.fullscreen, next);
    } catch (err) {
      console.error("Failed to update clean player:", err);
    }
  };


  // The title on screen: another one can open in this same page, and what was asked for the one
  // before can still arrive.
  const shownId = useRef(series.id);
  shownId.current = series.id;
  /** The episodes could not be read, which is not "no episodes". */
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);

  async function load(): Promise<Episode[]> {
    const shown = () => shownId.current === series.id;
    setLoading(true);
    try {
      const eps = await listEpisodes(series.id);
      if (shown()) {
        setEpisodes(eps);
        setFailed(false);
      }
      return eps;
    } catch (err) {
      console.error("listEpisodes failed for", series.id, err);
      if (shown()) setFailed(true);
      throw err;
    } finally {
      if (shown()) setLoading(false);
    }
  }
  const signalRead = useRef(refreshSignal);
  useEffect(() => {
    if (signalRead.current === refreshSignal) return;
    signalRead.current = refreshSignal;
    // Quietly: what is on screen, an error included, stays until there is something to show.
    const id = series.id;
    listEpisodes(id)
      .then((eps) => {
        if (shownId.current !== id || eps.length === 0) return;
        setEpisodes(eps);
        setFailed(false);
      })
      .catch((err) => console.error("listEpisodes failed for", id, err));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [refreshSignal]);
  // Marked from the question at the end of an episode, with this screen open.
  useEffect(
    () =>
      onUserAction((action) => {
        if (action.media === "anime" && action.kind === "seen")
          void load().catch(() => {});
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [series.id],
  );
  // `catalogLoaded` gates the AniList link: until the lookup answers there is
  // no AniList URL to open, and the series' own (site) URL must never stand in
  // for it under an AniList label.
  useEffect(() => {
    let cancelled = false;
    setCatalogInfo(null);
    setCatalogLoaded(false);
    getCatalogInfoForSeries(series.id)
      .then((info) => {
        if (!cancelled) setCatalogInfo(info);
      })
      .catch(() => {
        if (!cancelled) setCatalogInfo(null);
      })
      .finally(() => {
        if (!cancelled) setCatalogLoaded(true);
      });
    return () => {
      cancelled = true;
    };
  }, [series.id]);

  useEffect(() => {
    let cancelled = false;
    setSiteInfo(null);
    // Opening a related title swaps the series in place: start at the top.
    topRef.current?.scrollIntoView({ block: "start" });
    getSeriesSiteInfo(series.id)
      .then((info) => {
        if (!cancelled) setSiteInfo(info);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [series.id]);

  // AniList description + relations: cached in the DB, fetched once on demand.
  useEffect(() => {
    let cancelled = false;
    setExtras(null);
    if (!catalogInfo?.id) return;
    getAnimeExtras(catalogInfo.id, extrasRetry?.id === catalogInfo.id)
      .then((res) => {
        if (!cancelled) setExtras(res);
      })
      .catch((err) => {
        console.error("getAnimeExtras failed", err);
        if (!cancelled) setExtras({ description: null, relations: [], saga: [], trailer: null, unavailable: true });
      });
    return () => {
      cancelled = true;
    };
  }, [catalogInfo?.id, extrasRetry]);

  // The saga says what has been watched, this title included.
  const seenHere = episodes.filter((e) => e.seen).length;
  const hasSaga = (extras?.saga.length ?? 0) > 0;
  useEffect(() => {
    if (!hasSaga || !catalogInfo?.id) return;
    let cancelled = false;
    const timer = setTimeout(() => {
      getAnimeExtras(catalogInfo.id)
        .then(({ saga }) => {
          if (!cancelled) setExtras((prev) => prev && { ...prev, saga });
        })
        .catch((err) => console.error("getAnimeExtras failed", err));
    }, 400);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [hasSaga, catalogInfo?.id, seenHere, stateVersion, sagaVersion]);

  useEffect(() => {
    let cancelled = false;
    if (!catalogInfo?.id) {
      setNextAir(null);
      return;
    }
    getNextAir(catalogInfo.id)
      .then((res) => {
        if (!cancelled) setNextAir(res);
      })
      .catch(() => {
        if (!cancelled) setNextAir(null);
      });
    return () => {
      cancelled = true;
    };
  }, [catalogInfo?.id]);

  // Each episode shows how its own download goes; the list is read again when one ends.
  useEffect(() => {
    let cancelled = false;
    const ends = onDownloadsEnd(() => load().catch(() => {}));
    const unlisten = listen<DownloadEvent>("download-progress", ({ payload }) => {
      if (!cancelled) ends.event(payload);
    });
    return () => {
      cancelled = true;
      ends.stop();
      unlisten.then((off) => off()).catch(() => {});
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [series.id]);

  useEffect(() => {
    linkTriedRef.current = null;
    let left = false;
    // Another title opened in this same page: its episodes are not these.
    setEpisodes([]);
    setLinking(false);
    setReading(false);
    (async () => {
      const eps = await load();
      if (left) return;
      // Opening the detail view of an unlinked catalog row (synthetic
      // `anilist-{id}` slug, no episodes yet) is one of the three explicit
      // link triggers in the design spec: the user asked to see episode
      // titles, so scrape the site for this one title, then reload. Only
      // when there are genuinely no episodes and it's still an unlinked
      // catalog row — a real site series with no episodes must not scrape.
      if (eps.length === 0 && isUnlinkedCatalogRow(series) && linkTriedRef.current !== series.id) {
        linkTriedRef.current = series.id;
        setLinking(true);
        let asked = true;
        try {
          await linkCatalogSeries(series.id);
        } catch (err) {
          asked = false;
          console.error("linkCatalogSeries failed for", series.id, err);
        } finally {
          if (!left) setLinking(false);
        }
        onChanged();
        if (!left) {
          // "No episodes" would be a statement about the show, and no site has answered.
          if (asked) await load();
          else setFailed(true);
        }
      } else if (eps.length === 0 && !isUnlinkedCatalogRow(series) && linkTriedRef.current !== series.id) {
        // Never scanned (not followed yet): read its page now.
        linkTriedRef.current = series.id;
        setReading(true);
        try {
          await loadSeriesEpisodes(series.id);
          if (!left) await load();
        } catch (err) {
          console.error("loadSeriesEpisodes failed for", series.id, err);
          // "No episodes" would be a statement about the show, and nobody has read its page.
          if (!left) setFailed(true);
        } finally {
          if (!left) setReading(false);
        }
      } else if (startsLate(eps) && !isUnlinkedCatalogRow(series)) {
        // The first episodes are not here: until 1.2.0 only the last ones of AnimeYT were read.
        const again = readAgain.get(series.id) ?? loadSeriesEpisodes(series.id);
        readAgain.set(series.id, again);
        try {
          await again;
          const whole = await listEpisodes(series.id);
          if (!left) setEpisodes(whole);
        } catch (err) {
          console.error("loadSeriesEpisodes failed for", series.id, err);
        }
      }
    })().catch(() => {});
    return () => {
      left = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [series.id, attempt]);

  // Cascading + optimistic: update local state immediately (no reload, so
  // scroll position never jumps), then persist in the background. Marking an
  // episode seen also marks every earlier one seen; marking unseen also
  // un-marks every later one — watching stays gap-free.
  async function watchEpisode(ep: Episode, origin: Element) {
    const { url, site } = await episodeTarget(ep);
    await launchEpisode({
      url,
      origin,
      title: series.title,
      episode: ep.number,
      cover: detailCover,
      site: site ?? siteInfo?.site_name ?? null,
    });
  }

  function playOffline(ep: Episode, onError?: () => void) {
    void openingEpisode(ep.id, () => {
      setPanelMsg(null);
      return playLocal(ep.id).catch((err) => {
        setPanelMsg(playLocalError(t, err));
        onError?.();
      });
    });
  }

  // The message of the title before goes with it.
  useEffect(() => setToast(null), [series.id]);

  function offerUndo(seen: boolean, count: number, undo: number) {
    setToast({
      id: Date.now(),
      message: t(seen ? "common.markedMany" : "common.unmarkedMany", { count }),
      actionLabel: t("pending.undo"),
      onAction: () => {
        undoSeen(undo)
          .catch((err) => {
            console.error("undoSeen failed", err);
            setToast({ id: Date.now(), message: t("watch.markFailed") });
          })
          .finally(() => {
            void load().catch(() => {});
            onChanged();
          });
      },
    });
  }

  function toggleSeen(ep: Episode) {
    const n = epNum(ep.number);
    const nextSeen = !ep.seen;
    setEpisodes((prev) =>
      prev.map((e) => {
        if (n === null) return e.number === ep.number ? { ...e, seen: nextSeen } : e;
        const en = epNum(e.number);
        if (en === null) return e;
        if (nextSeen && en <= n) return { ...e, seen: true };
        if (!nextSeen && en >= n) return { ...e, seen: false };
        return e;
      })
    );
    setSeenCascade(series.id, ep.number, nextSeen)
      .then(({ changed, undo }) => {
        if (shownId.current !== series.id) return;
        // One click takes every earlier episode with it, or the mark and the date of every later one.
        if (changed > 1) offerUndo(nextSeen, changed, undo);
        else setToast(null);
      })
      .catch((err) => {
        console.error("setSeenCascade failed for episode", ep.number, err);
        return load().catch(() => {});
      })
      .finally(onChanged);
  }

  // Local/instant, no scrape — the universal reclassify inverse (see
  // docs/superpowers/specs/2026-07-11-reversibility-classifications-design.md).
  // Re-following later goes through the existing Airing "+ Seguir" toggle,
  // which still finds the episode rows intact (reclassify never touches
  // episodes/seen).
  async function follow() {
    await setFollowed(series.id, true);
    setFollowedHere(true);
    setStateVersion((n) => n + 1);
    onChanged();
  }

  async function unfollow() {
    await reclassifySeries(series.id, "None");
    onChanged();
    onBack();
  }

  function jumpToCurrent() {
    const firstUnseen = episodes.find((e) => !e.seen);
    const target = firstUnseen ?? episodes[episodes.length - 1];
    if (!target) return;
    // A long list is still being mounted for some frames after opening.
    const go = (tries: number) => {
      const row = rowRefs.current.get(target.id);
      if (row) row.scrollIntoView({ behavior: "smooth", block: "center" });
      else if (tries > 0) requestAnimationFrame(() => go(tries - 1));
    };
    go(60);
  }

  /** Nothing read yet, which is not the same as nothing to show. */
  const firstLoad = loading && episodes.length === 0;
  // The page is as it will stay: the transition that opens it can show it.
  const settled = !loading && catalogLoaded && (extras !== null || !catalogInfo);
  useLayoutEffect(() => {
    if (settled) pageSettled();
  }, [settled]);

  const seenCount = episodes.filter((e) => e.seen).length;
  const nextUp = episodes.find((e) => !e.seen);
  const when =
    nextAir != null
      ? countdown(nextAir.air_at, Math.floor(Date.now() / 1000), {
          t,
          estimated: nextAir.estimated,
        }) ?? ""
      : "";

  const aniList = aniListTarget(catalogLoaded, catalogInfo?.url, series.title);
  const sitePage = sitePageUrl(series.url);
  const banner =
    catalogInfo?.banner_url && catalogInfo.banner_url !== bannerFailed ? catalogInfo.banner_url : null;
  // The site's own title when it differs from AniList's (often the Spanish
  // or romaji name the user knows the show by).
  const altTitle =
    catalogInfo && catalogInfo.title.trim().toLowerCase() !== series.title.trim().toLowerCase()
      ? series.title
      : null;

  const facts = useMemo(() => {
    if (!catalogInfo) return [];
    const out: { label: string; value: string }[] = [];
    const statusKey = catalogInfo.status ? STATUS_KEYS[catalogInfo.status] : undefined;
    if (statusKey) out.push({ label: t("seriesDetail.info.status"), value: t(statusKey) });
    const season = seasonOf(catalogInfo.start_date);
    if (season) {
      out.push({
        label: t("seriesDetail.info.season"),
        value: t(SEASON_KEYS[season.season], { year: season.year }),
      });
    }
    if (catalogInfo.format) out.push({ label: t("seriesDetail.info.format"), value: formatLabel(t, catalogInfo.format) });
    if (catalogInfo.episodes != null) {
      out.push({ label: t("seriesDetail.info.episodes"), value: String(catalogInfo.episodes) });
    }
    if (catalogInfo.duration != null && catalogInfo.duration > 0) {
      const isMovie = catalogInfo.format?.toUpperCase() === "MOVIE";
      out.push({
        label: t("seriesDetail.info.duration"),
        value: isMovie
          ? t("seriesDetail.info.durationMovie", { n: catalogInfo.duration })
          : t("seriesDetail.info.durationValue", { n: catalogInfo.duration }),
      });
    }
    if (catalogInfo.studio) out.push({ label: t("seriesDetail.info.studio"), value: catalogInfo.studio });
    if (catalogInfo.average_score != null) {
      out.push({ label: t("seriesDetail.info.score"), value: `${catalogInfo.average_score}/100` });
    }
    return out;
  }, [catalogInfo, t]);

  // Opens inside an app-owned WebView2 window instead of the system browser.
  function openExternal(e: React.MouseEvent, url: string) {
    e.preventDefault();
    openEpisode(url).catch((err) => console.error("openEpisode failed for", url, err));
  }

  const summary = useMemo(() => summarizeDownloads(episodes), [episodes]);

  function download(ep: Episode) {
    setPanelMsg(null);
    downloadEpisode(ep.id)
      .then(() => load())
      .catch(sayDownloadError);
  }

  const sayDeleteError = (err: unknown) => {
    console.error("delete download failed", err);
    setPanelMsg(t("download.deleteFailed"));
  };

  function removeDownload(ep: Episode) {
    setPanelMsg(null);
    deleteDownload(ep.id).then(() => load().catch(() => {}), sayDeleteError);
  }

  async function handleDownloadPending() {
    setBatchRunning(true);
    setPanelMsg(null);
    try {
      const res = await downloadPending(series.id);
      await load();
      setPanelMsg(t("download.batchQueued", { count: res.queued }));
    } catch (err) {
      sayDownloadError(err);
    } finally {
      setBatchRunning(false);
    }
  }

  async function handleDeleteAll() {
    setPanelMsg(null);
    try {
      const count = await deleteSeriesDownloads(series.id);
      // A file another program holds is skipped without an error: it is still listed.
      const left = await load().catch(() => []);
      if (left.some((e) => e.download_status === "downloaded")) setPanelMsg(t("download.deleteFailed"));
      else setPanelMsg(t("download.deleteAllDone", { count }));
    } catch (err) {
      sayDeleteError(err);
      // Some may be gone all the same.
      await load().catch(() => {});
    }
  }

  // What a row does, always with the latest state: the rows themselves are kept between two draws.
  const act = useRef({ watchEpisode, playOffline, toggleSeen, download, removeDownload });
  act.current = { watchEpisode, playOffline, toggleSeen, download, removeDownload };
  const rows = useMemo(
    () =>
      episodes.map((ep) => (
        <EpisodeRow
          key={ep.id}
          episode={ep}
          refer={(el) => {
            if (el) rowRefs.current.set(ep.id, el);
            else rowRefs.current.delete(ep.id);
          }}
        >
          <span className="ep-num">{ep.number}</span>
          <div className="ep-main">
            <button
              type="button"
              className="ep-title"
              onClick={(e) => act.current.watchEpisode(ep, e.currentTarget)}
            >
              {t("common.episodeNumber", { number: ep.number })}
            </button>
            <WatchedUpTo episodeId={ep.id} />
          </div>
          <div className="ep-actions">
            {ep.download_status === "downloaded" && (
              <button
                type="button"
                className="btn btn-sm btn-primary"
                title={t("download.downloaded")}
                onClick={() => act.current.playOffline(ep)}
              >
                <Icon name="play" /> {t("download.playOffline")}
              </button>
            )}
            <EpisodeDownload
              episode={ep}
              onDownload={() => act.current.download(ep)}
              onDelete={() => act.current.removeDownload(ep)}
            />
            <button type="button" className="btn" onClick={(e) => act.current.watchEpisode(ep, e.currentTarget)}>
              <Icon name="play" /> {t("common.watch")}
            </button>
            <button
              type="button"
              className={`check ${ep.seen ? "on" : ""}`}
              title={ep.seen ? t("common.markUnseen") : t("common.markSeen")}
              onClick={() => act.current.toggleSeen(ep)}
            >
              <CheckMark />
            </button>
            <EpisodeDownloadBar episode={ep} />
          </div>
        </EpisodeRow>
      )),
    [episodes, t]
  );
  // One Piece has over a thousand.
  const mounted = useGradual(rows.length, String(series.id), 60, 120);

  return (
    <div className="page" ref={topRef}>
      <button className="btn btn-ghost detail-back" onClick={onBack}>
        <Icon name="back" /> {t("common.back")}
      </button>

      <header className={`detail-hero${banner ? " has-banner" : ""}`}>
        <CoverGlow src={detailCover} />
        {banner && (
          <img
            className="detail-banner"
            src={banner}
            alt=""
            aria-hidden="true"
            onError={() => setBannerFailed(banner)}
          />
        )}
        <div className="detail-hero-grid">
          {detailCover && (
            <img className="detail-cover" src={detailCover} alt="" data-morph={viaMorph ? "" : undefined} />
          )}
          <div className="detail-main">
            <h2 className="page-title detail-title">{catalogInfo?.title ?? series.title}</h2>
            {altTitle && <p className="muted detail-alt-title">{altTitle}</p>}
            <div className="detail-links">
              {/* Only ever anilist.co under an AniList label; nothing while the
                  catalog lookup is still running. */}
              {aniList.kind === "open" && (
                <a href={aniList.url} onClick={(e) => openExternal(e, aniList.url)}>
                  {t("seriesDetail.openPage")} <Icon name="external" />
                </a>
              )}
              {aniList.kind === "search" && (
                <a
                  href={aniList.url}
                  title={t("seriesDetail.searchAniListHint")}
                  onClick={(e) => openExternal(e, aniList.url)}
                >
                  {t("seriesDetail.searchAniList")} <Icon name="external" />
                </a>
              )}
              {sitePage && (
                <a className="detail-site-link" href={sitePage} onClick={(e) => openExternal(e, sitePage)}>
                  {siteInfo?.site_name
                    ? t("seriesDetail.openSite", { site: siteInfo.site_name })
                    : t("seriesDetail.openSiteGeneric")}{" "}
                  <Icon name="external" />
                </a>
              )}
            </div>
            <WatchStateChips
              seriesId={series.id}
              version={stateVersion}
              onChanged={(status) => {
                // Any state but Planned follows the show.
                if (status !== "planned") setFollowedHere(true);
                setSagaVersion((v) => v + 1);
                onChanged();
              }}
            />
            <div className="detail-actions">
              {!followed && !isUnlinkedCatalogRow(series) && (
                <button className="btn btn-primary" onClick={() => void follow()}>
                  {t("airing.followBtn")}
                </button>
              )}
              {firstLoad && <span className="skeleton detail-action-wait" />}
              {nextUp && (
                <button
                  className={`btn ${followed ? "btn-primary" : ""}`}
                  onClick={(e) =>
                    // The error is written in the episode's row, further down: show it.
                    nextUp.download_status === "downloaded" ? playOffline(nextUp, jumpToCurrent) : watchEpisode(nextUp, e.currentTarget)
                  }
                >
                  <Icon name="play" /> {t("library.playNext", { number: nextUp.number })}
                </button>
              )}
              {episodes.length > 0 && (
                <button className="btn btn-ghost" onClick={jumpToCurrent}>
                  <Icon name="down" /> {t("seriesDetail.jumpToCurrent")}
                </button>
              )}
              {followed && (
                <button className="btn btn-ghost" data-tour="unfollow" onClick={unfollow}>
                  {t("seriesDetail.unfollow")}
                </button>
              )}
            </div>
            {firstLoad ? <div className="skeleton detail-progress-wait" /> : episodes.length > 0 && <div className="detail-progress">
              <div className="muted detail-progress-label">
                {t("seriesDetail.seenCount", {
                  seen: seenCount,
                  total: formatAired(episodes.length, catalogInfo?.episodes),
                })}
              </div>
              <ProgressTrack
                label={t("seriesDetail.seenCount", {
                  seen: seenCount,
                  total: formatAired(episodes.length, catalogInfo?.episodes),
                })}
                value={seenCount}
                max={episodes.length}
              />
            </div>}
            {nextAir && when && (
              <p
                className="detail-next-air"
                title={nextAir.estimated ? t("airing.estimatedTooltip") : undefined}
              >
                {t("seriesDetail.nextAir", { episode: nextAir.episode, when })}
              </p>
            )}
            {catalogInfo ? (
              <DetailFacts facts={facts} />
            ) : (
              catalogLoaded ? <div className="muted detail-meta">{t("seriesDetail.info.notSynced")}</div> : <DetailFactsSkeleton />
            )}
            <DetailGenres genres={catalogInfo?.genres ?? []} />
            <ScoreNote
              key={`${series.id}:${scoredElsewhere}`}
              load={() => getSeriesReview(series.id)}
              saveScore={(score) => setSeriesScore(series.id, score)}
              saveNote={(note) => setSeriesNote(series.id, note)}
              onSaved={onChanged}
            />
          </div>
          <div className="detail-side">
            <SeriesAbout
              key={series.id}
              siteSynopsis={siteInfo?.synopsis ?? null}
              siteName={siteInfo?.site_name ?? null}
              anilistDescription={extras?.description ?? null}
              anilistLoading={!catalogLoaded || (catalogInfo != null && extras == null)}
              tags={catalogInfo?.tags ?? []}
              anilistUnavailable={extras?.unavailable ?? false}
              onRetry={() => catalogInfo && setExtrasRetry({ id: catalogInfo.id })}
            />
            {extras?.trailer && <TrailerBox key={extras.trailer.id} trailer={extras.trailer} title={series.title} />}
          </div>
        </div>
      </header>

      {!extras && (catalogInfo || !catalogLoaded) && <RelatedRowSkeleton />}
      <SagaRow
        saga={extras?.saga ?? []}
        currentId={catalogInfo?.id}
        onOpenRelated={(item) => void relatedToSheet(item).then((a) => relatedSheet.open(a))}
        onOpenSeries={onOpenSeries}
      />
      <RelatedRow
        items={relatedAnimeItems(
          t,
          extras?.relations ?? [],
          (item) => void relatedToSheet(item).then((a) => relatedSheet.open(a)),
          onOpenSeries
        )}
      />
      {relatedSheet.element}

      {episodes.length > 0 && (
        <DownloadPanel
          downloaded={summary.downloaded}
          active={summary.active}
          failed={summary.failed}
          hint={summary.downloaded > 0 ? t("download.keepWatchedHint") : undefined}
          message={panelMsg}
          onDeleteAll={handleDeleteAll}
        >
          <button
            type="button"
            className="btn"
            disabled={batchRunning || summary.pending === 0}
            title={summary.pending === 0 ? t("download.nothingPending") : undefined}
            onClick={handleDownloadPending}
          >
            <DownloadIcon /> {t("download.downloadPending", { count: summary.pending })}
          </button>
        </DownloadPanel>
      )}

      {linking ? (
        <div className="empty">{t("seriesDetail.linking")}</div>
      ) : reading ? (
        <div className="empty" role="status">
          {t("seriesDetail.readingEpisodes")}
        </div>
      ) : firstLoad ? (
        <EpisodesSkeleton />
      ) : episodes.length === 0 ? (
        failed ? (
          <LoadFailed onRetry={() => setAttempt((n) => n + 1)} />
        ) : (
          <div className="empty">{t("seriesDetail.noEpisodes")}</div>
        )
      ) : (
        <section aria-labelledby="detail-episodes-title">
          <div className="detail-eps-head">
            <h3 id="detail-episodes-title" className="section-title">
              {t("seriesDetail.info.episodes")}
            </h3>
            {/* Window and player mode only exist on desktop: a phone opens the system browser. */}
            {showDesktopOnlySettings() && (
              <div className="detail-eps-tools">
                <Chip active={playerFullscreen} aria-pressed={playerFullscreen} onClick={togglePlayerFullscreen} title={t("settings.playerHelp")}>
                  <Icon name="fullscreen" /> {t("settings.playerFullscreen")}
                </Chip>
                <Chip active={playerClean} aria-pressed={playerClean} onClick={togglePlayerClean} title={t("settings.playerCleanHelp")}>
                  <Icon name="window" /> {t("settings.playerClean")}
                </Chip>
              </div>
            )}
          </div>
          <div className="series-block">{rows.slice(0, mounted)}</div>
        </section>
      )}
      <UndoToast toast={toast} duration={10_000} onClose={() => setToast(null)} />
    </div>
  );
}

type RowEpisode = Pick<Episode, "id" | "download_status">;

/** A row of the list: only the ones on their way are drawn again as the bytes come. */
function EpisodeRow({ episode, refer, children }: { episode: Episode; refer: (el: HTMLDivElement | null) => void; children: ReactNode }) {
  const { state } = useEpisodeDownload(episode);
  return (
    <div ref={refer} className={`ep-row${episode.seen ? " seen" : ""}${downloadRowClass(state)}`}>
      {children}
    </div>
  );
}

function EpisodeDownload({ episode, onDownload, onDelete }: { episode: RowEpisode; onDownload: () => void; onDelete: () => void }) {
  const t = useT();
  const { state, percent } = useEpisodeDownload(episode);
  return (
    <DownloadControl
      state={state}
      percent={percent}
      deleteHint={t("download.deleteKeepsWatched")}
      onDownload={onDownload}
      onCancel={() => void cancelDownload(episode.id).catch((e) => console.error("cancelDownload failed", e))}
      onDelete={onDelete}
    />
  );
}

function EpisodeDownloadBar({ episode }: { episode: RowEpisode }) {
  const { percent } = useEpisodeDownload(episode);
  return percent === null ? null : <DownloadBar percent={percent} />;
}
