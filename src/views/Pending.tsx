import { useCallback, useEffect, useState } from "react";
import { episodeSources, getActiveSite, listPending, playDownload, setSeenCascade } from "../api";
import { launchEpisode } from "../lib/launchEpisode";
import { useT } from "../i18n";
import type { EpisodeSource, PendingItem, Series } from "../types";
import { initials, resolveCoverUrl, useCoverFailure } from "../lib/posterFallback";
import { CheckMark } from "../components/CheckMark";
import { watchTarget } from "../lib/watchTarget";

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
  const [items, setItems] = useState<PendingItem[]>([]);
  // False until the first listPending settles, so the empty state (and its
  // CTA) never flashes before data arrives.
  const [loaded, setLoaded] = useState(false);
  const [removing, setRemoving] = useState<Set<number>>(new Set());
  const [sort, setSort] = useState<PendingSort>("remaining_asc");
  const [expanded, setExpanded] = useState<Set<number>>(new Set());
  const [openSources, setOpenSources] = useState<Set<number>>(new Set());
  const [sourcesCache, setSourcesCache] = useState<Map<number, EpisodeSource[]>>(new Map());
  const [activeSiteId, setActiveSiteId] = useState<string | null>(null);
  // Once per mount: the only site switch is in Settings, and this view is unmounted
  // while Settings is showing.
  useEffect(() => {
    getActiveSite()
      .then((site) => setActiveSiteId(site.id))
      .catch(() => setActiveSiteId(null));
  }, []);
  const [loadingSources, setLoadingSources] = useState<Set<number>>(new Set());

  function toggleExpanded(seriesId: number) {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (!next.delete(seriesId)) next.add(seriesId);
      return next;
    });
  }

  function toggleSources(episodeId: number) {
    setOpenSources((prev) => {
      const next = new Set(prev);
      if (next.has(episodeId)) {
        next.delete(episodeId);
      } else {
        next.add(episodeId);
      }
      return next;
    });

    if (!sourcesCache.has(episodeId) && !loadingSources.has(episodeId)) {
      setLoadingSources((prev) => new Set(prev).add(episodeId));
      episodeSources(episodeId)
        .then((sources) => {
          setSourcesCache((prev) => new Map(prev).set(episodeId, sources));
        })
        .catch((e) => {
          // Not cached: toggling again retries.
          console.error("episodeSources failed:", e);
        })
        .finally(() => {
          setLoadingSources((prev) => {
            const next = new Set(prev);
            next.delete(episodeId);
            return next;
          });
        });
    }
  }

  const load = useCallback(async () => {
    try {
      setItems(await listPending(sort));
    } finally {
      setLoaded(true);
    }
    // A refresh can add an episode on another site: re-resolve on next open.
    setSourcesCache(new Map());
  }, [sort]);

  useEffect(() => {
    load();
    // `refreshSignal` isn't read in the body — it's a bump counter whose only
    // job is to be a dependency, same as in AiringGrid.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [load, refreshSignal]);

  async function watch(it: PendingItem, origin: Element) {
    if (watchTarget(it.episode) === "download") {
      try {
        await playDownload(it.episode.id);
        return;
      } catch (e) {
        console.error("playDownload failed, opening site:", e);
      }
    }
    let targetUrl = it.episode.url;
    try {
      const cached = sourcesCache.get(it.episode.id);
      const sources = cached ?? (await episodeSources(it.episode.id));
      if (!cached && sources) {
        setSourcesCache((prev) => new Map(prev).set(it.episode.id, sources));
      }
      if (sources && sources.length > 0 && sources[0].url) {
        targetUrl = sources[0].url;
      }
    } catch {
      // on failure or empty list fall back to it.episode.url
    }
    await launchEpisode({
      url: targetUrl,
      origin,
      title: it.series.title,
      episode: it.episode.number,
      cover: resolveCoverUrl(it.series.cover_url),
    });
  }

  function markSeen(it: PendingItem) {
    setRemoving((r) => new Set(r).add(it.episode.id));
    setOpenSources((prev) => {
      const next = new Set(prev);
      next.delete(it.episode.id);
      return next;
    });
    setTimeout(async () => {
      try {
        // A PendingItem's `series` is the representative row for the show,
        // but its `episode` can belong to another site's row (`episode.series_id`
        // differs). Target the owning series row so episode numbering aligns.
        await setSeenCascade(it.episode.series_id, it.episode.number, true);
        await load();
        onChanged();
      } catch (e) {
        console.error("markSeen failed:", e);
      } finally {
        // Release the fade-out marker. The set only ever grew before, so an
        // id that came BACK into the list — un-marked from the SeriesDetail
        // overlay while this view stays mounted, then reloaded through
        // `refreshSignal` — still matched `.ep-item.removing { opacity: 0 }`
        // and rendered invisible-but-present. In `finally` so a failed
        // cascade (where the row legitimately stays in the list) can't hide
        // it either.
        setRemoving((r) => {
          const next = new Set(r);
          next.delete(it.episode.id);
          return next;
        });
      }
    }, REMOVE_MS);
  }

  // Keyed by series id, not by title: two distinct `series` rows can carry
  // the same title (one show scraped under two slugs on a site, or two
  // unrelated shows named identically). Keying on the text merged them into
  // a single block whose header click-through opened `eps[0].series` — the
  // right show for the first group member and silently the wrong one for
  // every other.
  const groups = new Map<number, PendingItem[]>();
  for (const it of items) {
    const k = it.series.id;
    (groups.get(k) ?? groups.set(k, []).get(k)!).push(it);
  }

  return (
    <div className="page">
      <div className="page-head">
        <h2 className="page-title">{t("nav.pending")}</h2>
        <span className="muted pending-head-count">{loaded ? t("pending.episodesToWatch", { count: items.length }) : ""}</span>
        <div className="spacer" />
        {items.length > 0 && (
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
      ) : items.length === 0 ? (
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
        [...groups.entries()].map(([seriesId, eps]) => {
          const series = eps[0].series;
          // Poster on the left, title + a grid of episode tiles beside it.
          const isOpen = expanded.has(seriesId);
          const canFold = eps.length > COLLAPSED_EPS;
          const shown = canFold && !isOpen ? eps.slice(0, COLLAPSED_EPS) : eps;
          return (
            <div key={seriesId} className="series-block pending-block">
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
                {shown.map((it) => {
                  const isSourcesOpen = openSources.has(it.episode.id);
                  const epSources = sourcesCache.get(it.episode.id);
                  const isLoadingSources = loadingSources.has(it.episode.id);
                  return (
                    <div
                      key={it.episode.id}
                      className={`ep-item ${isSourcesOpen ? "is-open" : ""} ${removing.has(it.episode.id) ? "removing" : ""}`}
                    >
                    <div className="ep-row">
                      <span className="ep-num">{it.episode.number}</span>
                      <div className="ep-main">
                        <button
                          type="button"
                          className="ep-title"
                          aria-expanded={isSourcesOpen}
                          onClick={() => toggleSources(it.episode.id)}
                        >
                          {t("common.episodeNumber", { number: it.episode.number })}
                          <svg className="ep-title-chevron" viewBox="0 0 12 12" aria-hidden="true">
                            <path d="M3 4.5 6 7.5 9 4.5" />
                          </svg>
                        </button>
                      </div>
                      <div className="ep-actions">
                        <button type="button" className="btn btn-sm" onClick={(e) => watch(it, e.currentTarget)}>
                          {t("common.watch")}
                        </button>
                        <button
                          className={`check ${removing.has(it.episode.id) ? "on" : ""}`}
                          title={t("common.markSeen")}
                          aria-label={t("common.markSeen")}
                          onClick={() => markSeen(it)}
                        >
                          <CheckMark />
                        </button>
                      </div>
                    </div>
                    {isSourcesOpen && (
                      <div className="ep-sources">
                        {isLoadingSources && !epSources ? (
                          <span className="ep-sources-note">…</span>
                        ) : (
                          <>
                            <ul className="ep-hosts">
                              {epSources?.map((s) => (
                                <li key={s.site_id}>
                                  <button
                                    type="button"
                                    className="ep-host"
                                    style={{ "--host-hue": siteHue(s.site_id) } as React.CSSProperties}
                                    aria-label={
                                      s.site_id === activeSiteId
                                        ? `${t("pending.openOn", { site: s.site_name })} (${t("pending.mainSite")})`
                                        : t("pending.openOn", { site: s.site_name })
                                    }
                                    onClick={(e) =>
                                      launchEpisode({
                                        url: s.url,
                                        origin: e.currentTarget,
                                        title: it.series.title,
                                        episode: it.episode.number,
                                        cover: resolveCoverUrl(it.series.cover_url),
                                      })
                                    }
                                  >
                                    <span className="ep-host-mark" aria-hidden="true">
                                      {siteMonogram(s.site_name)}
                                    </span>
                                    <span className="ep-host-name">{s.site_name}</span>
                                    {s.site_id === activeSiteId && (
                                      <span className="ep-host-tag">{t("pending.mainSite")}</span>
                                    )}
                                  </button>
                                </li>
                              ))}
                            </ul>
                            {epSources && epSources.length <= 1 && (
                              <span className="ep-sources-note">{t("pending.noSources")}</span>
                            )}
                          </>
                        )}
                      </div>
                    )}
                    </div>
                  );
                })}
                </div>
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
    </div>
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
