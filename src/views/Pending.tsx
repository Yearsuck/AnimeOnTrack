import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { cancelAllDownloads, cancelDownload, deleteDownload, downloadAllPending, downloadEpisode, episodeSources, findEpisodeSources, getActiveSite, listPending, setSeenCascade, undoSeen } from "../api";
import { launchEpisode } from "../lib/launchEpisode";
import { openingEpisode, playLocal, playLocalError } from "../lib/playLocal";
import { useBackLayer } from "../lib/backStack";
import { useT } from "../i18n";
import type { Episode, EpisodeSource, PendingGroup, Series } from "../types";
import { resolveCoverUrl } from "../lib/posterFallback";
import { useDownloadsActive, useDownloadsLeft } from "../lib/episodeDownloads";
import { episodeTarget } from "../lib/episodeTarget";
import { DownloadIcon, EpisodeDownloadTag } from "../components/downloads/DownloadControl";
import { ChevronIcon, DownloadMark, HostMark } from "../components/HostMark";
import { Menu } from "../components/Menu";
import { PendingBlock, PendingList, PendingSort, pendingPlace } from "../components/PendingBlock";
import { PendingSkeleton } from "../components/Skeletons";
import { CheckMark } from "../components/CheckMark";
import { ContinueWatching } from "../components/ContinueWatching";
import { LibraryLookup } from "../components/LibraryLookup";
import { WatchPlan, dropWatchPlan, hasWatchPlan } from "../components/WatchPlan";
import { WatchedUpTo } from "../components/WatchedUpTo";
import { readWatchPositions } from "../lib/watchPositions";
import { watchTarget } from "../lib/watchTarget";
import { isDownloadOver, isDownloading, type DownloadEvent } from "../lib/downloadEvents";
import { fadeAway } from "../lib/fadeAway";
import { catchUp } from "../lib/catchUp";
import { UndoToast, type ToastContent } from "../components/UndoToast";
import { Icon } from "../components/Icon";
import { LoadFailed } from "../components/LoadFailed";

const REMOVE_MS = 220;
type PendingSort = "remaining_asc" | "remaining_desc";

export function Pending({
  onOpenSeries,
  onChanged,
  onCount,
  refreshSignal,
  onGoDiscover,
  onAddSeen,
}: {
  onOpenSeries: (s: Series) => void;
  onChanged: () => void;
  /** How many episodes the list just read has: the tab says the same number. */
  onCount: (episodes: number) => void;
  // Bumped by App.tsx whenever something outside this component changed the
  // pending set — a finished refresh() (including the one on startup, which
  // lands after this view has already mounted and fetched), the topbar
  // "Actualizar" button, a site switch, or the SeriesDetail overlay marking
  // episodes seen on top of this list. Without it the list silently
  // contradicted its own tab badge, which App.tsx *did* keep up to date.
  // Same pattern as AiringGrid's identically-named prop.
  refreshSignal?: number;
  onGoDiscover?: () => void;
  onAddSeen?: () => void;
}) {
  const t = useT();
  const [groups, setGroups] = useState<PendingGroup[]>([]);
  // False until the first listPending settles, so the empty state (and its
  // CTA) never flashes before data arrives.
  const [loaded, setLoaded] = useState(false);
  const [failed, setFailed] = useState(false);
  const [removing, setRemoving] = useState<Set<number>>(new Set());
  const [sort, setSort] = useState<PendingSort>("remaining_asc");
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
  const [planning, setPlanning] = useState(hasWatchPlan);
  useBackLayer(planning && groups.length > 0, () => {
    dropWatchPlan();
    setPlanning(false);
  });
  // Nothing left to plan, and an old plan must not come back with the next episode.
  useEffect(() => {
    if (!loaded || failed || groups.length > 0) return;
    dropWatchPlan();
    setPlanning(false);
  }, [loaded, failed, groups]);
  const [queueing, setQueueing] = useState(false);
  const [queueMsg, setQueueMsg] = useState<string | null>(null);

  async function stopDownloads() {
    try {
      await cancelAllDownloads();
      setQueueMsg(null);
      await load();
    } catch (e) {
      console.error("cancelAllDownloads failed", e);
      setQueueMsg(t("errors.generic", { detail: String(e) }));
    }
  }

  async function downloadAll() {
    setQueueing(true);
    setQueueMsg(null);
    try {
      const res = await downloadAllPending();
      setQueueMsg(t("download.batchQueued", { count: res.queued }));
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
  // The show the Undo on screen is about.
  const toastFor = useRef<number | null>(null);
  const [failedSources, setFailedSources] = useState<Set<number>>(new Set());
  // Episodes whose show is being looked up on the other sites.
  const [searching, setSearching] = useState<Set<number>>(new Set());
  const asked = useRef(new Set<number>());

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

  async function removeDownload(episode: Episode) {
    setPlayError(null);
    try {
      await deleteDownload(episode.id);
    } catch (e) {
      console.error("deleteDownload failed", e);
      setPlayError(t("download.deleteFailed"));
      return;
    }
    await load().catch((e) => console.error("listPending failed:", e));
  }

  // A slow answer for the sort or the state before must not replace a newer one.
  // Whoever waits for the slow one waits for the newer one too: it is what ends up on screen.
  const loadSeqRef = useRef(0);
  const newestLoad = useRef<Promise<PendingGroup[]> | null>(null);
  const load = useCallback(() => {
    const seq = ++loadSeqRef.current;
    const latest = () => seq === loadSeqRef.current;
    const read = async (): Promise<PendingGroup[]> => {
      try {
        // Together: "continue watching" goes above the list and would push it down later.
        const list = listPending(sort).then((groups) => {
          if (latest()) onCount(groups.reduce((n, g) => n + g.episodes.length, 0));
          return groups;
        });
        const [fresh] = await Promise.all([list, readWatchPositions()]);
        if (!latest()) return newestLoad.current!;
        setGroups(fresh);
        setFailed(false);
        return fresh;
      } catch (e) {
        if (!latest()) return newestLoad.current!;
        setFailed(true);
        throw e;
      } finally {
        if (latest()) setLoaded(true);
      }
    };
    return (newestLoad.current = read());
  }, [sort, onCount]);

  useEffect(() => {
    load().catch((e) => console.error("listPending failed:", e));
    // `refreshSignal` isn't read in the body — it's a bump counter whose only
    // job is to be a dependency, same as in AiringGrid.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [load, refreshSignal]);

  // A finished download changes what "Watch" does (the file instead of the site) and is
  // reported by the backend, not by anything done on this screen.
  useEffect(() => {
    let cancelled = false;
    // Stopping everything ends a hundred downloads at once: one reading is enough for them.
    let timer: number | undefined;
    const reload = () =>
      void load()
        .then((fresh) => {
          if (!cancelled && !isDownloading(fresh)) setQueueMsg(null);
        })
        .catch((e) => console.error("listPending failed after a download:", e));
    const unlisten = listen<DownloadEvent>("download-progress", ({ payload }) => {
      if (cancelled || !isDownloadOver(payload)) return;
      window.clearTimeout(timer);
      timer = window.setTimeout(reload, 150);
    });
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      void unlisten.then((off) => off()).catch(() => {});
    };
  }, [load]);

  function watch(series: Series, episode: Episode, origin: Element) {
    void openingEpisode(episode.id, () => openEpisodeFrom(series, episode, origin));
  }

  async function openEpisodeFrom(series: Series, episode: Episode, origin: Element) {
    setPlayError(null);
    if (watchTarget(episode) === "download") {
      try {
        await playLocal(episode.id);
        return;
      } catch (e) {
        console.error("playLocal failed, opening site:", e);
        setPlayError(playLocalError(t, e));
      }
    }
    const { url } = await episodeTarget(episode);
    await launchEpisode({
      url,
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
    const fold = block ? fadeAway(block, REMOVE_MS) : null;
    try {
      // Start the write immediately; keep the row mounted until its collapse
      // finishes, then reload the persisted list.
      const [{ changed, undo }] = await Promise.all([
        setSeenCascade(episode.series_id, episode.number, true, true),
        new Promise((resolve) => setTimeout(resolve, REMOVE_MS)),
      ]);
      await load();
      onChanged();
      if (changed <= 1) {
        // An Undo of this same show would fail now; one of another show still holds.
        if (toastFor.current === episode.series_id) setToast(null);
      } else {
        toastFor.current = episode.series_id;
        setToast({
          id: ++toastId.current,
          message: t("common.markedMany", { count: changed }),
          actionLabel: t("pending.undo"),
          onAction: () => {
            undoSeen(undo)
              .catch((e) => {
                console.error("undoSeen failed:", e);
                setToast({ id: ++toastId.current, message: t("watch.markFailed") });
              })
              .finally(() => {
                // The list first: a count that arrives before it reads as news and reads it again.
                void load().finally(onChanged);
              });
          },
        });
      }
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

  // Marks every pending episode of a series seen in one go; Undo leaves each one as it was.
  async function catchUpSeries(series: Series, eps: Episode[]) {
    if (eps.length < 2 || catchingUp.current.has(series.id)) return;
    catchingUp.current.add(series.id);
    try {
      const undo = await catchUp(eps, setSeenCascade, undoSeen);
      if (undo === null) return;
      await load();
      onChanged();
      toastFor.current = series.id;
      setToast({
        id: ++toastId.current,
        message: t("pending.caughtUp", { title: series.title, count: eps.length }),
        actionLabel: t("pending.undo"),
        onAction: () => {
          undoSeen(undo)
            .catch((e) => {
              console.error("catch-up undo failed:", e);
              setToast({
                id: ++toastId.current,
                message: t("pending.undoUnavailable", { title: series.title }),
                actionLabel: t("pending.dismiss"),
                onAction: () => {},
              });
            })
            .finally(() => {
              // The list first: a count that arrives before it reads as news and reads it again.
              void load().finally(onChanged);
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

  function tileActions(series: Series, episode: Episode) {
    const epSources = sourcesCache.get(episode.id);
    return (
      <>
        <div className="split">
          <button type="button" className="btn btn-sm split-main" data-ep={episode.id} onClick={(e) => watch(series, episode, e.currentTarget)}>
            <Icon name="play" /> {t("common.watch")}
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
              ...(episode.download_status === "downloading"
                ? [
                    {
                      id: "download",
                      label: t("download.cancel"),
                      icon: <DownloadMark name="close" />,
                      onSelect: () => void cancelDownload(episode.id).catch((e) => console.error("cancelDownload failed", e)),
                    },
                  ]
                : episode.download_status === "downloaded"
                ? [
                    {
                      id: "download",
                      label: t("download.delete"),
                      icon: <DownloadMark name="close" />,
                      onSelect: () => void removeDownload(episode),
                    },
                  ]
                : [
                    {
                      id: "download",
                      label: t(episode.download_status === "failed" ? "download.tryAgain" : "pending.download"),
                      icon: <DownloadMark />,
                      onSelect: () => void download(series, episode),
                    },
                  ]),
              ...(epSources ?? []).map((s) => ({
                label: s.site_name,
                hint: s.site_id === activeSiteId ? t("pending.mainSite") : undefined,
                icon: <HostMark id={s.site_id} name={s.site_name} />,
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
      </>
    );
  }

  const toDownload = useDownloadsLeft(groups);
  const downloading = useDownloadsActive();
  const episodeCount = groups.reduce((n, g) => n + g.episodes.length, 0);

  return (
    <div className="page">
      <div className="page-head pending-page-head">
        <h2 className="page-title">{t("nav.pending")}</h2>
        <span className="muted pending-head-count">{loaded && !(failed && groups.length === 0) ? t("pending.episodesToWatch", { count: episodeCount }) : ""}</span>
        <div className="spacer" />
        {groups.length > 0 && (
          <button
            type="button"
            className="btn"
            aria-expanded={planning}
            onClick={() => {
              if (planning) dropWatchPlan();
              setPlanning(!planning);
            }}
          >
            {t(planning ? "plan.close" : "plan.open")}
          </button>
        )}
        {downloading > 1 && (
          <button type="button" className="btn" onClick={() => void stopDownloads()}>
            {t("download.stopAll", { count: downloading })}
          </button>
        )}
        {toDownload > 0 && (
          <button type="button" className="btn" disabled={queueing} onClick={() => void downloadAll()}>
            <DownloadIcon /> {t("download.downloadAllPending", { count: toDownload })}
          </button>
        )}
        {groups.length > 0 && (
          <PendingSort
            value={sort === "remaining_asc" ? "asc" : "desc"}
            onChange={(order) => setSort(`remaining_${order}`)}
            fewest={t("pending.sortFewest")}
            most={t("pending.sortMost")}
          />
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

      <LibraryLookup />

      {!loaded ? (
        <PendingSkeleton />
      ) : failed && groups.length === 0 ? (
        <LoadFailed
          onRetry={() => {
            setLoaded(false);
            load().catch((e) => console.error("listPending failed:", e));
          }}
        />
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
              {onAddSeen && (
                <button type="button" className="btn" onClick={onAddSeen}>
                  {t("starter.open")}
                </button>
              )}
            </div>
          )}
        </div>
      ) : (
        <>
        {planning && <WatchPlan groups={groups} onWatch={watch} />}
        <ContinueWatching groups={groups} onWatch={watch} />
        {/* Keyed by series id, not by title: two distinct `series` rows can carry the same title. */}
        <PendingList
          order={groups.map((g) => pendingPlace(g.series.id, g.episodes.length))}
          count={groups.reduce((sum, g) => sum + g.episodes.length, 0)}
        >
          {groups.map(({ series, episodes: eps }) => (
            <PendingBlock
              key={series.id}
              id={series.id}
              title={series.title}
              coverUrl={series.cover_url}
              count={t(eps.length === 1 ? "pending.new" : "pending.newPlural", { count: eps.length })}
              onOpen={() => onOpenSeries(series)}
              tiles={eps.map((episode) => ({
                key: episode.id,
                label: t("common.episodeNumber", { number: episode.number }),
                removing: removing.has(episode.id),
                tag: (
                  <>
                    <EpisodeDownloadTag episode={episode} />
                    <WatchedUpTo episodeId={episode.id} />
                  </>
                ),
                actions: tileActions(series, episode),
              }))}
              catchUp={{
                label: t("pending.catchUp"),
                aria: t("pending.catchUpLabel", { title: series.title, count: eps.length }),
                onClick: () => void catchUpSeries(series, eps),
              }}
            />
          ))}
        </PendingList>
        </>
      )}
      <UndoToast toast={toast} duration={10_000} onClose={() => setToast(null)} />
    </div>
  );
}
