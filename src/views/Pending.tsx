import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { downloadAllPending, downloadEpisode, episodeSources, findEpisodeSources, getActiveSite, listEpisodes, listPending, playDownload, setSeenCascade } from "../api";
import { launchEpisode } from "../lib/launchEpisode";
import { useT } from "../i18n";
import type { Episode, EpisodeSource, PendingGroup, Series } from "../types";
import { initials, resolveCoverUrl, useCoverFailure } from "../lib/posterFallback";
import { Menu } from "../components/Menu";
import { CheckMark } from "../components/CheckMark";
import { watchTarget } from "../lib/watchTarget";
import { collapseAway } from "../lib/collapseAway";
import { catchUp, undoCatchUp } from "../lib/catchUp";
import { UndoToast, type ToastContent } from "../components/UndoToast";

// A series' cover_url on the Pendientes list can be a remote URL still waiting
// for its first cover-cache download — the app's CSP blocks such URLs silently,
// so without this component the browser would show its broken-image icon.
// Mirrors AiringGrid's AiringPoster: tracks a per-image failed state and falls
// back to the same initials tile (poster-fallback CSS class) used everywhere else.
function PendingPoster({ title, coverUrl }: { title: string; coverUrl: string | null }) {
  const [failed, markFailed] = useCoverFailure(coverUrl);
  const src = resolveCoverUrl(coverUrl);
  if (!src || failed) {
    return (
      <div className="poster-fallback" aria-hidden="true">
        {initials(title)}
      </div>
    );
  }
  return <img src={src} alt="" width={120} height={180} loading="lazy" decoding="async" onError={markFailed} />;
}


const REMOVE_MS = 220;
const COLLAPSED_EPS = 8;
type PendingSort = "remaining_asc" | "remaining_desc";

export function Pending({
  onOpenSeries,
  onChanged,
  refreshSignal,
  onGoDiscover,
}: {
  onOpenSeries: (s: Series) => void;
  onChanged: () => void;
  // Bumped by App.tsx whenever something outside this component changed the
  // pending set — a finished refresh() (including the one on startup, which
  // lands after this view has already mounted and fetched), the topbar
  // "Actualizar" button, a site switch, or the SeriesDetail overlay marking
  // episodes seen on top of this list. Without it the list silently
  // contradicted its own tab badge, which App.tsx *did* keep up to date.
  // Same pattern as AiringGrid's identically-named prop.
  refreshSignal?: number;
  onGoDiscover?: () => void;
}) {
  const t = useT();
  const [groups, setGroups] = useState<PendingGroup[]>([]);
  // False until the first listPending settles, so the empty state (and its
  // CTA) never flashes before data arrives.
  const [loaded, setLoaded] = useState(false);
  const [removing, setRemoving] = useState<Set<number>>(new Set());
  const [sort, setSort] = useState<PendingSort>("remaining_asc");
  const [expanded, setExpanded] = useState<Set<number>>(new Set());
  const [sourcesCache, setSourcesCache] = useState<Map<number, EpisodeSource[]>>(new Map());
  const [playError, setPlayError] = useState<string | null>(null);
  const [activeSiteId, setActiveSiteId] = useState<string | null>(null);
  // Once per mount: the only site switch is in Settings, and this view is unmounted
  // while Settings is showing.
  useEffect(() => {
    getActiveSite()
      .then((site) => setActiveSiteId(site.id))
      .catch(() => setActiveSiteId(null));
  }, []);
  const [queueing, setQueueing] = useState(false);
  const [queueMsg, setQueueMsg] = useState<string | null>(null);

  async function downloadAll() {
    setQueueing(true);
    setQueueMsg(null);
    try {
      const res = await downloadAllPending();
      let msg = t("download.batchQueued", { count: res.queued });
      if (res.unsupported > 0) msg += ` ${t("download.batchUnsupported", { count: res.unsupported })}`;
      setQueueMsg(msg);
      await load();
    } catch (e) {
      console.error("downloadAllPending failed", e);
      setQueueMsg(String(e).includes("METERED_DATA_DISABLED") ? t("download.meteredBlocked") : t("download.batchError"));
    } finally {
      setQueueing(false);
    }
  }
  const catchingUp = useRef(new Set<number>());
  const [toast, setToast] = useState<ToastContent | null>(null);
  const toastId = useRef(0);
  const [failedSources, setFailedSources] = useState<Set<number>>(new Set());
  // Episodes whose show is being looked up on the other sites.
  const [searching, setSearching] = useState<Set<number>>(new Set());
  const asked = useRef(new Set<number>());

  function toggleExpanded(seriesId: number) {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (!next.delete(seriesId)) next.add(seriesId);
      return next;
    });
  }

  // Asked on every open (a local query): a refresh may have added a site. What
  // was fetched before stays on screen meanwhile.
  function loadSources(episodeId: number) {
    setFailedSources((prev) => {
      const next = new Set(prev);
      next.delete(episodeId);
      return next;
    });
    episodeSources(episodeId)
      .then((sources) => {
        setSourcesCache((prev) => new Map(prev).set(episodeId, sources));
        if (sources.length <= 1) askOtherSites(episodeId);
      })
      .catch((e) => {
        console.error("episodeSources failed:", e);
        setFailedSources((prev) => new Set(prev).add(episodeId));
      });
  }

  // Only one site known: ask the rest, once per visit to this screen.
  function askOtherSites(episodeId: number) {
    if (asked.current.has(episodeId)) return;
    asked.current.add(episodeId);
    setSearching((prev) => new Set(prev).add(episodeId));
    findEpisodeSources(episodeId)
      .then((sources) => setSourcesCache((prev) => new Map(prev).set(episodeId, sources)))
      .catch((e) => console.error("findEpisodeSources failed:", e))
      .finally(() =>
        setSearching((prev) => {
          const next = new Set(prev);
          next.delete(episodeId);
          return next;
        })
      );
  }

  useEffect(() => {
    const unlisten = listen<number>("episode-sources", ({ payload: id }) => {
      episodeSources(id)
        .then((sources) => setSourcesCache((prev) => new Map(prev).set(id, sources)))
        .catch(() => {});
    });
    return () => void unlisten.then((off) => off()).catch(() => {});
  }, []);

  async function download(series: Series, episode: Episode) {
    setPlayError(null);
    try {
      await downloadEpisode(episode.id);
      setQueueMsg(t("pending.downloading", { title: series.title, number: episode.number }));
      await load();
    } catch (e) {
      console.error("downloadEpisode failed", e);
      setPlayError(String(e).includes("METERED_DATA_DISABLED") ? t("download.meteredBlocked") : t("download.batchError"));
    }
  }

  const load = useCallback(async () => {
    try {
      setGroups(await listPending(sort));
    } finally {
      setLoaded(true);
    }
  }, [sort]);

  useEffect(() => {
    load();
    // `refreshSignal` isn't read in the body — it's a bump counter whose only
    // job is to be a dependency, same as in AiringGrid.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [load, refreshSignal]);

  async function watch(series: Series, episode: Episode, origin: Element) {
    setPlayError(null);
    if (watchTarget(episode) === "download") {
      try {
        await playDownload(episode.id);
        return;
      } catch (e) {
        console.error("playDownload failed, opening site:", e);
        setPlayError(t("download.openPlayerFailed", { error: String(e) }));
      }
    }
    let targetUrl = episode.url;
    try {
      const sources = await episodeSources(episode.id);
      if (sources && sources.length > 0 && sources[0].url) {
        targetUrl = sources[0].url;
      }
    } catch {
      // on failure or empty list fall back to episode.url
    }
    await launchEpisode({
      url: targetUrl,
      origin,
      title: series.title,
      episode: episode.number,
      cover: resolveCoverUrl(series.cover_url),
    });
  }

  async function markSeen(episode: Episode) {
    if (removing.has(episode.id)) return;
    setRemoving((r) => new Set(r).add(episode.id));
    // The cascade also marks every earlier one: if this is the series' last
    // pending episode, its whole block leaves, so fold it too.
    // Found by episode: a show merged across sites holds rows of other series ids.
    const group = groups.find((g) => g.episodes.some((e) => e.id === episode.id));
    const block =
      group && group.episodes[group.episodes.length - 1]?.id === episode.id
        ? document.querySelector<HTMLElement>(`[data-series="${group.series.id}"]`)
        : null;
    const fold = block ? collapseAway(block, REMOVE_MS) : null;
    try {
      // Start the write immediately; keep the row mounted until its collapse
      // finishes, then reload the persisted list.
      await Promise.all([
        setSeenCascade(episode.series_id, episode.number, true, true),
        new Promise((resolve) => setTimeout(resolve, REMOVE_MS)),
      ]);
      await load();
      onChanged();
      // A refresh may have added an episode meanwhile: the block then stays and
      // must be unfolded, after React has committed the new list.
      if (fold) requestAnimationFrame(() => requestAnimationFrame(() => fold.cancel()));
    } catch (e) {
      console.error("markSeen failed:", e);
      fold?.cancel();
    } finally {
      // A failed cascade leaves the row visible, and an episode that comes
      // back through a refresh must not retain its removing state.
      setRemoving((r) => {
        const next = new Set(r);
        next.delete(episode.id);
        return next;
      });
    }
  }

  // Marks every pending episode of a series seen in one go; Undo restores the
  // previous highest-seen episode.
  async function catchUpSeries(series: Series, eps: Episode[]) {
    if (eps.length < 2 || catchingUp.current.has(series.id)) return;
    catchingUp.current.add(series.id);
    try {
      await catchUp(eps, setSeenCascade);
      await load();
      onChanged();
      setToast({
        id: ++toastId.current,
        message: t("pending.caughtUp", { title: series.title, count: eps.length }),
        actionLabel: t("pending.undo"),
        onAction: () => {
          undoCatchUp(eps, setSeenCascade, listEpisodes)
            .then((done) => {
              if (!done) {
                setToast({
                  id: ++toastId.current,
                  message: t("pending.undoUnavailable", { title: series.title }),
                  actionLabel: t("pending.dismiss"),
                  onAction: () => {},
                });
              }
            })
            .catch((e) => console.error("catch-up undo failed:", e))
            .finally(() => {
              void load();
              onChanged();
            });
        },
      });
    } catch (e) {
      console.error("catchUp failed:", e);
      setToast({
        id: ++toastId.current,
        message: t("pending.catchUpFailed", { title: series.title }),
        actionLabel: t("reader.retry"),
        onAction: () => {
          // The pending list moved on since `eps` was read: retry on a fresh read.
          listPending(sort)
            .then((fresh) => {
              const g = fresh.find((x) => x.series.id === series.id);
              if (g) void catchUpSeries(series, g.episodes);
              else void load();
            })
            .catch((err) => console.error("catchUp retry failed:", err));
        },
      });
      await load();
    } finally {
      catchingUp.current.delete(series.id);
    }
  }

  const episodeCount = groups.reduce((n, g) => n + g.episodes.length, 0);

  return (
    <div className="page">
      <div className="page-head">
        <h2 className="page-title">{t("nav.pending")}</h2>
        <span className="muted pending-head-count">{loaded ? t("pending.episodesToWatch", { count: episodeCount }) : ""}</span>
        <div className="spacer" />
        {groups.length > 0 && (
          <button type="button" className="btn" disabled={queueing} onClick={() => void downloadAll()}>
            {t("download.downloadAllPending", { count: episodeCount })}
          </button>
        )}
        {groups.length > 0 && (
          <div className="lib-filter-bar">
            <span className="muted text-sm">
              {t("pending.sortLabel")}
            </span>
            <div className="seg">
              <button
                type="button"
                className={`seg-btn${sort === "remaining_asc" ? " active" : ""}`}
                onClick={() => setSort("remaining_asc")}
              >
                {t("pending.sortFewest")}
              </button>
              <button
                type="button"
                className={`seg-btn${sort === "remaining_desc" ? " active" : ""}`}
                onClick={() => setSort("remaining_desc")}
              >
                {t("pending.sortMost")}
              </button>
            </div>
          </div>
        )}
      </div>

      {queueMsg && (
        <p className="muted settings-msg" role="status">
          {queueMsg}
        </p>
      )}

      {playError && (
        <p className="settings-error" role="alert">
          {playError}
        </p>
      )}

      {!loaded ? (
        <div role="status" aria-label={t("common.loading")}>
          {[0, 1, 2].map((i) => (
            <div className="series-block pending-block" key={i} aria-hidden="true">
              <div className="skeleton pending-skeleton-thumb" />
              <div className="pending-skeleton-body">
                <div className="skeleton skeleton-title" />
                <div className="skeleton skeleton-text" />
                <div className="skeleton skeleton-text" />
              </div>
            </div>
          ))}
        </div>
      ) : groups.length === 0 ? (
        <div className="empty">
          {t("pending.empty")}
          <br />
          {t("pending.emptyHint")}
          {onGoDiscover && (
            <div className="empty-actions">
              <button
                type="button"
                className="btn btn-primary"
                onClick={onGoDiscover}
              >
                {t("continue.discover")}
              </button>
            </div>
          )}
        </div>
      ) : (
        // Keyed by series id, not by title: two distinct `series` rows can carry the same title.
        groups.map(({ series, episodes: eps }) => {
          const seriesId = series.id;
          // Poster on the left, title + a grid of episode tiles beside it.
          const isOpen = expanded.has(seriesId);
          const canFold = eps.length > COLLAPSED_EPS;
          const shown = canFold && !isOpen ? eps.slice(0, COLLAPSED_EPS) : eps;
          return (
            <div key={seriesId} data-series={seriesId} className="series-block pending-block">
              {/* Mouse shortcut only; the title button is the keyboard path to
                  the same action, so the thumbnail stays out of the tab order. */}
              <div
                className="pending-thumb clickable"
                aria-hidden="true"
                onClick={() => onOpenSeries(series)}
              >
                <PendingPoster title={series.title} coverUrl={series.cover_url} />
              </div>
              <div className="pending-main">
                <button
                  type="button"
                  className="pending-head"
                  onClick={() => onOpenSeries(series)}
                >
                  <span className="pending-title">{series.title}</span>
                  <span className="pending-count">
                    {t(eps.length === 1 ? "pending.new" : "pending.newPlural", { count: eps.length })}
                  </span>
                </button>
                <div className="pending-eps">
                {shown.map((episode, index) => {
                  const epSources = sourcesCache.get(episode.id);
                  return (
                    <div
                      key={episode.id}
                      className={`ep-item ${removing.has(episode.id) ? "removing" : ""} ${index >= COLLAPSED_EPS ? "revealed" : ""}`}
                      style={
                        index >= COLLAPSED_EPS
                          ? ({ "--reveal-delay": `${Math.min(index - COLLAPSED_EPS, 8) * 25}ms` } as React.CSSProperties)
                          : undefined
                      }
                    >
                      <div className="ep-item-content">
                        <div className="ep-row">
                          <span className="ep-label">{t("common.episodeNumber", { number: episode.number })}</span>
                          <div className="ep-actions">
                            <div className="split">
                              <button type="button" className="btn btn-sm split-main" data-ep={episode.id} onClick={(e) => watch(series, episode, e.currentTarget)}>
                                {t("common.watch")}
                              </button>
                              <Menu
                                className="btn btn-sm split-toggle"
                                label={`${t("pending.chooseSite")}: ${t("common.episodeNumber", { number: episode.number })}`}
                                trigger={<ChevronIcon />}
                                onOpen={() => loadSources(episode.id)}
                                note={
                                  failedSources.has(episode.id)
                                    ? t("pending.sourcesError")
                                    : !epSources
                                      ? t("common.loading")
                                      : searching.has(episode.id)
                                      ? t("pending.searchingSites")
                                      : epSources.length <= 1
                                      ? t("pending.noSources")
                                      : undefined
                                }
                                items={[
                                  // First: the list of sites grows while it is open.
                                  ...(episode.download_status == null
                                    ? [
                                        {
                                          id: "download",
                                          label: t("pending.download"),
                                          icon: (
                                            <span className="ep-host-mark ep-download-mark" aria-hidden="true">
                                              ⬇
                                            </span>
                                          ),
                                          onSelect: () => void download(series, episode),
                                        },
                                      ]
                                    : []),
                                  ...(epSources ?? []).map((s) => ({
                                  label: s.site_name,
                                  hint: s.site_id === activeSiteId ? t("pending.mainSite") : undefined,
                                  icon: (
                                    <span
                                      className="ep-host-mark"
                                      aria-hidden="true"
                                      style={{ "--host-hue": siteHue(s.site_id) } as React.CSSProperties}
                                    >
                                      {siteMonogram(s.site_name)}
                                    </span>
                                  ),
                                  // The menu item is gone by the time the launch overlay
                                  // starts, so it grows from the row's Watch button.
                                  onSelect: () =>
                                    launchEpisode({
                                      url: s.url,
                                      origin: document.querySelector(`[data-ep="${episode.id}"]`) ?? document.body,
                                      title: series.title,
                                      episode: episode.number,
                                      cover: resolveCoverUrl(series.cover_url),
                                    }),
                                  })),
                                ]}
                              />
                            </div>
                            <button
                              className={`check ${removing.has(episode.id) ? "on" : ""}`}
                              title={t("common.markSeen")}
                              aria-label={t("common.markSeen")}
                              onClick={() => markSeen(episode)}
                            >
                              <CheckMark />
                            </button>
                          </div>
                        </div>
                      </div>
                    </div>
                  );
                })}
                </div>
                {eps.length >= 2 && (
                  <button
                    type="button"
                    className="btn btn-sm pending-catchup"
                    aria-label={t("pending.catchUpLabel", { title: series.title, count: eps.length })}
                    onClick={() => void catchUpSeries(series, eps)}
                  >
                    {t("pending.catchUp")}
                  </button>
                )}
                {canFold && (
                  <button
                    type="button"
                    className="btn btn-sm pending-more"
                    aria-expanded={isOpen}
                    onClick={() => toggleExpanded(seriesId)}
                  >
                    {isOpen
                      ? t("pending.showLess")
                      : t("pending.showMore", { count: eps.length - COLLAPSED_EPS })}
                  </button>
                )}
              </div>
            </div>
          );
        })
      )}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </div>
  );
}

function ChevronIcon() {
  return (
    <svg className="split-chevron" viewBox="0 0 12 12" aria-hidden="true">
      <path d="M3 4.5 6 7.5 9 4.5" />
    </svg>
  );
}

/** Hue per supported site, spaced around the wheel so two hosts never look alike. */
const SITE_HUES: Record<string, number> = {
  animeflv: 210,
  tioanime: 28,
  jkanime: 140,
  animeyt: 265,
  monoschinos: 300,
  animefenix: 48,
  gogoanime: 95,
  animeland: 330,
  animoratv: 180,
  aniwaves: 240,
  animeytx: 0,
};

/** Stable hue per site so each host keeps its colour across episodes and sessions. */
function siteHue(siteId: string): number {
  const known = SITE_HUES[siteId];
  if (known !== undefined) return known;
  let h = 0;
  for (let i = 0; i < siteId.length; i++) h = (h * 31 + siteId.charCodeAt(i)) >>> 0;
  return Math.round((h * 137.508) % 360);
}

/** Two letters from the site name: capitals when it has them (AnimeFLV -> AF), else the first two. */
function siteMonogram(name: string): string {
  const caps = name.replace(/[^A-Z]/g, "");
  return (caps.length >= 2 ? caps.slice(0, 2) : name.slice(0, 2)).toUpperCase();
}
