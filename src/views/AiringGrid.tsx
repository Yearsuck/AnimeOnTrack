import { useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { listAiringSeason, setFollowed } from "../api";
import { useT } from "../i18n";
import { initials, resolveCoverUrl, useCoverFailure } from "../lib/posterFallback";
import { countdown } from "../lib/airCountdown";
import type { AiringItem, CatalogSyncProgress, Series } from "../types";
import { isMobile } from "../lib/platform";
import { GradualGrid } from "../components/GradualGrid";
import { CoverImage } from "../components/PosterCard";
import { UndoToast, type ToastContent } from "../components/UndoToast";
import { AiringSpotlight } from "./AiringSpotlight";
import { Icon } from "../components/Icon";
import { LoadFailed } from "../components/LoadFailed";
import { PosterGridSkeleton } from "../components/Skeletons";

// A series' cover_url is a data: URI (fetched via webview), a cached local file:
// path (served via asset protocol), or an AniList CDN URL. Unfetched series still
// carry the site's raw remote thumbnail, which CSP blocks.
function AiringPoster({ title, coverUrl }: { title: string; coverUrl: string | null }) {
  const [failed, markFailed] = useCoverFailure(coverUrl);
  const src = resolveCoverUrl(coverUrl);
  if (!src || failed) {
    return (
      <div className="poster-fallback" aria-hidden="true">
        {initials(title)}
      </div>
    );
  }
  return <CoverImage src={src} alt={title} onError={markFailed} />;
}

// Human label for the next-episode countdown the backend sorting is based
// on — makes the newest-first ordering legible instead of mysterious.
// Computed once per render (no ticking timer): "in 2h" / "in 3d" for a
// future release, "5h ago" for one that already aired but whose card
// hasn't rolled over yet. Null when the series carries no countdown.
export function countdownLabel(
  nextEpisodeAt: number | null,
  t: ReturnType<typeof useT>,
  estimated?: boolean
): string | null {
  if (nextEpisodeAt == null) return null;
  return countdown(nextEpisodeAt, Math.floor(Date.now() / 1000), { t, estimated });
}

// "Esta temporada" cutoff: the series' first scraped episode aired within
// the last 3 calendar months. Computed frontend-side (see the design spec)
// so "now" is the user's own clock and a day-rollover never needs a re-query.
export function isWithinLastThreeMonths(firstEpisodeAt: number): boolean {
  const now = new Date();
  // Clamp the day to the target month's length so May 31 -> Feb 28, not Mar 3.
  const lastDay = new Date(now.getFullYear(), now.getMonth() - 3 + 1, 0).getDate();
  const cutoff = new Date(now);
  cutoff.setDate(1);
  cutoff.setMonth(now.getMonth() - 3);
  cutoff.setDate(Math.min(now.getDate(), lastDay));
  return firstEpisodeAt * 1000 >= cutoff.getTime();
}

/** The week view goes by weekday, so a date further off (a show on break) would read as this
 *  week's. Timestamps in seconds. */
export function airsThisWeek(nextEpisodeAt: number | null, now: number): boolean {
  return nextEpisodeAt != null && nextEpisodeAt <= now + 7 * 86_400;
}

// Weekday grouping for "week" mode. Returns 0-6 (Sun-Sat) in user's local time.
// next_episode_at is a Unix timestamp (seconds) — multiply by 1000 for JS Date.
function getWeekday(nextEpisodeAt: number | null): number | null {
  if (nextEpisodeAt == null) return null;
  return new Date(nextEpisodeAt * 1000).getDay();
}

// Localized short weekday name (e.g. "Lun", "Mon", "Dl"), from the app's own
// i18n catalog rather than the browser's native Intl locale data — WebView2's
// bundled ICU data doesn't reliably cover every locale the app supports
// (Catalan in particular), silently falling back to the system locale
// instead of respecting the language picked in Ajustes.
const WEEKDAY_KEYS = [
  "airing.daySun",
  "airing.dayMon",
  "airing.dayTue",
  "airing.dayWed",
  "airing.dayThu",
  "airing.dayFri",
  "airing.daySat",
] as const;
function getWeekdayName(day: number, t: ReturnType<typeof useT>): string {
  return t(WEEKDAY_KEYS[day]);
}

// One poster card, shared by the grid and the week schedule. A div with
// role=button (not a <button>) because it holds the real follow <button>;
// Enter/Space open the series like Biblioteca's cards do, and the follow
// button stops its own keydown so Enter on it does not also open the detail.
function AiringCard({
  series: s,
  estimated,
  score,
  onOpen,
  onToggle,
}: {
  series: Series;
  estimated?: boolean;
  /** AniList average score (0-100), shown so the "best rated" order reads at a glance. */
  score?: number | null;
  onOpen: (s: Series) => void;
  onToggle: (e: React.SyntheticEvent, s: Series) => void;
}) {
  const t = useT();
  const isEstimated = estimated ?? s.next_episode_estimated;
  const label = countdown(s.next_episode_at, Math.floor(Date.now() / 1000), {
    t,
    estimated: isEstimated,
  });
  return (
    <div
      className="card card-clickable"
      data-card={s.id}
      role="button"
      tabIndex={0}
      title={s.title}
      onClick={() => onOpen(s)}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onOpen(s);
        }
      }}
    >
      <div className="poster">
        {s.followed && <span className="chip">{t("airing.followingChip")}</span>}
        {label && (
          <span
            className="chip chip-countdown"
            title={isEstimated ? t("airing.estimatedTooltip") : undefined}
            aria-label={isEstimated ? `${label}, ${t("airing.estimatedTooltip")}` : undefined}
          >
            {label}
          </span>
        )}
        {score != null && score > 0 && (
          <span className="chip chip-score" title={t("airing.scoreTooltip")}>
            <Icon name="star" /> {Math.round(score)}%
          </span>
        )}
        <AiringPoster title={s.title} coverUrl={s.cover_url} />
      </div>
      <div className="card-body">
        <div className="card-title">{s.title}</div>
        <button
          type="button"
          className={`btn follow-btn ${s.followed ? "on" : ""}`}
          aria-pressed={s.followed}
          onClick={(e) => onToggle(e, s)}
          onKeyDown={(e) => e.stopPropagation()}
        >
          {s.followed && <Icon name="check" />} {t(s.followed ? "airing.followingBtn" : "airing.followBtn")}
        </button>
      </div>
    </div>
  );
}

type AiringViewMode = "all" | "season" | "week";

export type AiringSort = "release" | "score";
const NO_ITEMS: AiringItem[] = [];
const SORT_KEY = "aot.airingSort";

function loadSort(): AiringSort {
  try {
    return localStorage.getItem(SORT_KEY) === "score" ? "score" : "release";
  } catch {
    return "release";
  }
}

// "release" keeps the backend order (newest next-episode first); "score" sorts by
// AniList average score, highest first. Unscored shows go last; ties keep order.
export function sortAiringItems(items: AiringItem[], sort: AiringSort): AiringItem[] {
  if (sort !== "score") return items;
  return [...items].sort((a, b) => {
    const sa = a.score ?? null;
    const sb = b.score ?? null;
    if (sa == null || sb == null) return (sa == null ? 1 : 0) - (sb == null ? 1 : 0);
    return sb - sa;
  });
}

export function AiringGrid({
  onOpenSeries,
  refreshSignal,
  onChanged,
  onGoPending,
}: {
  onOpenSeries: (s: Series) => void;
  refreshSignal?: number;
  onChanged?: () => void;
  onGoPending?: () => void;
}) {
  const t = useT();
  // Null until the first read: nothing read yet is not the same as nothing airing.
  const [read, setItems] = useState<AiringItem[] | null>(null);
  const items = read ?? NO_ITEMS;
  const [failed, setFailed] = useState(false);
  const [query, setQuery] = useState("");
  const [debouncedQuery, setDebouncedQuery] = useState("");

  // Typing is debounced so each keystroke does not re-filter every card;
  // clearing the search applies at once.
  useEffect(() => {
    if (!query) {
      setDebouncedQuery("");
      return;
    }
    const timer = setTimeout(() => {
      setDebouncedQuery(query);
    }, 150);
    return () => clearTimeout(timer);
  }, [query]);

  const [onlyFollowed, setOnlyFollowed] = useState(false);
  const [viewMode, setViewMode] = useState<AiringViewMode>("all");
  const [sort, setSortState] = useState<AiringSort>(loadSort);
  const setSort = (s: AiringSort) => {
    setSortState(s);
    try {
      localStorage.setItem(SORT_KEY, s);
    } catch {
      /* preference just won't persist */
    }
  };
  const [syncing, setSyncing] = useState(false);
  const throttleTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const syncTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastRunRef = useRef<number>(0);
  const trailingPendingRef = useRef<boolean>(false);
  const loadSeqRef = useRef<number>(0);

  async function load() {
    const seq = ++loadSeqRef.current;
    try {
      const data = await listAiringSeason();
      if (seq !== loadSeqRef.current) return;
      setItems(data);
      setFailed(false);
    } catch (e) {
      console.error("listAiringSeason failed:", e);
      if (seq === loadSeqRef.current) setFailed(true);
    }
  }

  const loadRef = useRef(load);
  loadRef.current = load;

  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [refreshSignal]);

  // Re-run load() while AniList catalog sync events arrive (throttled to at
  // most once every ~4 s with a trailing call, and once more when sync finishes)
  // so "Esta temporada" populates live during the first-run crawl.
  useEffect(() => {
    const THROTTLE_MS = 4000;
    const INACTIVITY_MS = 8000;

    const triggerThrottledLoad = () => {
      const now = Date.now();
      const elapsed = now - lastRunRef.current;
      if (elapsed >= THROTTLE_MS) {
        if (throttleTimerRef.current) {
          clearTimeout(throttleTimerRef.current);
          throttleTimerRef.current = null;
        }
        trailingPendingRef.current = false;
        lastRunRef.current = now;
        loadRef.current();
      } else {
        trailingPendingRef.current = true;
        if (!throttleTimerRef.current) {
          const wait = THROTTLE_MS - elapsed;
          throttleTimerRef.current = setTimeout(() => {
            throttleTimerRef.current = null;
            lastRunRef.current = Date.now();
            trailingPendingRef.current = false;
            loadRef.current();
          }, wait);
        }
      }
    };

    let cancelled = false;
    const un = listen<CatalogSyncProgress>("catalog-sync-progress", (e) => {
      if (cancelled) return;
      setSyncing(true);

      if (syncTimeoutRef.current) {
        clearTimeout(syncTimeoutRef.current);
      }
      syncTimeoutRef.current = setTimeout(() => {
        setSyncing(false);
        syncTimeoutRef.current = null;
      }, INACTIVITY_MS);

      // The backend has no explicit 'finished' event: its last emit carries synced === total
      // (the in-flight estimate is max(21000, synced), so this only holds once it is really over).
      const isDone = e.payload.total > 0 && e.payload.synced >= e.payload.total;

      if (isDone) {
        if (syncTimeoutRef.current) {
          clearTimeout(syncTimeoutRef.current);
          syncTimeoutRef.current = null;
        }
        setSyncing(false);

        if (throttleTimerRef.current) {
          clearTimeout(throttleTimerRef.current);
          throttleTimerRef.current = null;
        }
        trailingPendingRef.current = false;
        lastRunRef.current = Date.now();
        loadRef.current();
      } else {
        triggerThrottledLoad();
      }
    });

    return () => {
      cancelled = true;
      un.then((f) => f());
      if (throttleTimerRef.current) {
        clearTimeout(throttleTimerRef.current);
        throttleTimerRef.current = null;
      }
      if (syncTimeoutRef.current) {
        clearTimeout(syncTimeoutRef.current);
        syncTimeoutRef.current = null;
      }
    };
  }, []);

  async function toggle(e: React.SyntheticEvent, s: Series) {
    e.stopPropagation();
    await follow(s, !s.followed);
  }

  const [toast, setToast] = useState<ToastContent | null>(null);
  const toastId = useRef(0);
  // Followed on this screen and still waiting for their episodes: id -> title.
  const awaited = useRef(new Map<number, string>());
  const goPendingRef = useRef(onGoPending);
  goPendingRef.current = onGoPending;

  async function follow(s: Series, followed: boolean) {
    if (followed) awaited.current.set(s.id, s.title);
    else awaited.current.delete(s.id);
    await setFollowed(s.id, followed);
    setToast({
      id: ++toastId.current,
      message: t(followed ? "airing.followedToast" : "airing.unfollowedToast", { title: s.title }),
      actionLabel: t("pending.undo"),
      onAction: () => void follow(s, !followed),
    });
    await load();
    onChanged?.();
  }

  useEffect(() => {
    const unlisten = listen<{ series_id: number; episodes: number | null }>("series-episodes", ({ payload }) => {
      const title = awaited.current.get(payload.series_id);
      if (title === undefined) return;
      awaited.current.delete(payload.series_id);
      const count = payload.episodes ?? 0;
      setToast({
        id: ++toastId.current,
        message: t(count > 0 ? "airing.episodesToast" : "airing.noEpisodesToast", { title, count }),
        actionLabel: t(count > 0 ? "airing.seePending" : "pending.dismiss"),
        onAction: () => {
          if (count > 0) goPendingRef.current?.();
        },
      });
    });
    return () => void unlisten.then((off) => off()).catch(() => {});
  }, [t]);

  const filtered = useMemo(() => {
    const q = debouncedQuery.trim().toLowerCase();
    let base = items.filter(
      (it) =>
        (!onlyFollowed || it.series.followed) &&
        (!q || it.series.title.toLowerCase().includes(q))
    );
    if (viewMode === "season") {
      base = base.filter(
        (it) => it.first_episode_at != null && isWithinLastThreeMonths(it.first_episode_at)
      );
    } else if (viewMode === "week") {
      const now = Date.now() / 1000;
      base = base.filter((it) => airsThisWeek(it.series.next_episode_at, now));
    }
    return sortAiringItems(base, sort);
  }, [items, debouncedQuery, onlyFollowed, viewMode, sort]);

  const followedCount = items.filter((it) => it.series.followed).length;

  // Spotlight: in "esta temporada" the banner should only feature season
  // items, same scope as the grid below it — otherwise it contradicts the
  // filter the user just picked.
  const spotlightItems = useMemo(() => {
    if (viewMode !== "season") return items;
    return items.filter(
      (it) => it.first_episode_at != null && isWithinLastThreeMonths(it.first_episode_at)
    );
  }, [items, viewMode]);

  return (
    <div className="page">
      <div className="page-head airing-toolbar">
        <div className="airing-toolbar-top">
          <h2 className="page-title">{t("nav.airing")}</h2>
          {isMobile && read && <span className="muted airing-count">{t("common.seriesCount", { count: filtered.length })}</span>}
        </div>
        <div className="search">
          <span className="icon"><Icon name="search" /></span>
          <input
            className="input"
            placeholder={t("common.searchPlaceholder")}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </div>
        <div className="seg" role="tablist" aria-label={t("nav.airing")}>
          <button
            type="button"
            role="tab"
            aria-selected={viewMode === "all"}
            className={`seg-btn${viewMode === "all" ? " active" : ""}`}
            onClick={() => setViewMode("all")}
          >
            {t("airing.filterAll")}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={viewMode === "season"}
            className={`seg-btn${viewMode === "season" ? " active" : ""}`}
            onClick={() => setViewMode("season")}
          >
            {t("airing.filterSeason")}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={viewMode === "week"}
            className={`seg-btn${viewMode === "week" ? " active" : ""}`}
            onClick={() => setViewMode("week")}
          >
            {t("airing.filterWeek")}
          </button>
        </div>
        <button
          type="button"
          className={`btn ${onlyFollowed ? "btn-toggle-on" : "btn-ghost"}`}
          aria-pressed={onlyFollowed}
          onClick={() => setOnlyFollowed((v) => !v)}
        >
          <Icon name="star" /> {t("airing.followingFilter")}
          <span className={`seg-count${read ? "" : " waiting"}`}>{followedCount}</span>
        </button>
        <div className="airing-sort">
          <span className="muted text-sm">{t("airing.sortLabel")}</span>
          <div className="seg">
            <button
              type="button"
              className={`seg-btn${sort === "release" ? " active" : ""}`}
              aria-pressed={sort === "release"}
              onClick={() => setSort("release")}
            >
              {t("airing.sortRelease")}
            </button>
            <button
              type="button"
              className={`seg-btn${sort === "score" ? " active" : ""}`}
              aria-pressed={sort === "score"}
              onClick={() => setSort("score")}
            >
              {t("airing.sortScore")}
            </button>
          </div>
        </div>
        <div className="spacer" />
        {!isMobile && read && <span className="muted">{t("common.seriesCount", { count: filtered.length })}</span>}
      </div>

      {viewMode === "season" && (
        <p className="muted airing-note">
          {t("airing.seasonHint")}
        </p>
      )}

      {viewMode !== "week" && (
        <AiringSpotlight items={spotlightItems} onOpenSeries={onOpenSeries} />
      )}

      {read === null ? (
        failed ? (
          <LoadFailed
            onRetry={() => {
              setFailed(false);
              void load();
            }}
          />
        ) : (
          <>
            {viewMode !== "week" && <div className="skeleton spotlight" aria-hidden="true" />}
            <PosterGridSkeleton />
          </>
        )
      ) : filtered.length === 0 ? (
        <div className="empty">
          {viewMode === "week"
            ? t("airing.weekEmpty")
            : viewMode === "season" && syncing
              ? t("airing.seasonSyncing")
              : t("common.noResults")}
        </div>
      ) : viewMode === "week" ? (
        <div className="week-schedule">
          {(() => {
            const today = new Date().getDay();
            const days = Array.from({ length: 7 }, (_, i) => i);
            // Order: today first, then the rest of the week
            const orderedDays = [...days.slice(today), ...days.slice(0, today)];
            return orderedDays.map((day) => {
              const dayItems = filtered.filter(
                (it) => getWeekday(it.series.next_episode_at) === day
              );
              if (dayItems.length === 0) return null;
              return (
                <div key={day} className={`week-day${day === today ? " today" : ""}`}>
                  <h3 className="week-day-header">{getWeekdayName(day, t)}</h3>
                  <div className="week-day-grid">
                    {dayItems.map((it) => (
                      <AiringCard
                        key={it.series.id}
                        series={it.series}
                        estimated={it.next_episode_estimated}
                        score={it.score}
                        onOpen={onOpenSeries}
                        onToggle={toggle}
                      />
                    ))}
                  </div>
                </div>
              );
            });
          })()}
        </div>
      ) : (
        <GradualGrid resetKey={[viewMode, sort, debouncedQuery, onlyFollowed].join("|")}>
          {filtered.map((it) => (
            <AiringCard
              key={it.series.id}
              series={it.series}
              estimated={it.next_episode_estimated}
              score={it.score}
              onOpen={onOpenSeries}
              onToggle={toggle}
            />
          ))}
        </GradualGrid>
      )}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
    </div>
  );
}
