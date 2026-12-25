// Pure progress/presence logic shared by the scan bar, the catalog sync block and
// ProgressTrack. The motion itself is CSS (styles.css, "Progress track").

import type { MessageKey } from "../i18n";

export type ProgressMode = "determinate" | "indeterminate";
export type Presence = "hidden" | "shown" | "leaving";
export type PresenceEvent = "show" | "hide" | "exit";

/** What a refresh is doing (`RefreshPhase` in commands.rs). */
export type RefreshStep = "listing" | "listed" | "series" | "covers" | "done" | "failed";

export interface RefreshProgressPayload {
  phase?: RefreshStep;
  current: number;
  total: number;
  /** The page of the airing list, from the second on. */
  page?: number | null;
  /** The show, in the phases that go show by show. */
  title: string;
  done?: boolean;
  error?: boolean;
}

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** What to say about a step, in the language of the app. */
export function refreshTitle(payload: RefreshProgressPayload, t: Translate): string {
  switch (payload.phase) {
    case "listing":
      return payload.page ? t("progress.listingPage", { page: payload.page }) : t("progress.listing");
    case "listed":
      return t("progress.listed");
    case "covers":
      return t("progress.coverOf", { title: payload.title });
    default:
      return payload.title;
  }
}

/** How long a leaving element stays mounted: its exit transition is --dur-fast (120ms). */
export const EXIT_MS = 150;

/** How long the corner widget shows "completed" before it leaves. */
export const DONE_HOLD_MS = 900;
// Above the longest single wait of the scraper (a Cloudflare challenge or a slow
// WebView2 cover fetch), so a run that is only waiting is not hidden and then restarted.
export const REFRESH_INACTIVITY_MS = 90_000;

/** value/max clamped to 0..1; 0 when either is unusable. */
export function clampRatio(value: number | undefined, max: number): number {
  if (!Number.isFinite(max) || max <= 0) return 0;
  if (value === undefined || Number.isNaN(value)) return 0;
  return Math.min(1, Math.max(0, value / max));
}

/** Legacy progress-track mode: indeterminate while nothing has finished yet or while the current
 *  series is in a wait of unknown length (page opening, Cloudflare check).
 *  When total <= 0, it is determinate to avoid an indeterminate sweep. */
export function scanMode(current: number, total: number, stage: string | null): ProgressMode {
  if (total <= 0) return "determinate";
  if (current >= total) return "determinate";
  if (current <= 0) return "indeterminate";
  if (stage === "opening" || stage === "verifying") return "indeterminate";
  return "determinate";
}

/** Step pure presence state machine:
 *  - "show": immediately transitions to "shown" from any state.
 *  - "hide": transitions "shown" -> "leaving"; stays "leaving" or "hidden".
 *  - "exit": when exit timer completes, transitions "leaving" -> "hidden".
 */
export function stepPresence(current: Presence, event: PresenceEvent): Presence {
  switch (event) {
    case "show":
      return "shown";
    case "hide":
      return current === "shown" ? "leaving" : current;
    case "exit":
      return current === "leaving" ? "hidden" : current;
  }
}

/** Presence transition helper: hiding something that is shown goes through "leaving" (still
 *  mounted, exit transition running) instead of unmounting at once. */
export function nextPresence(current: Presence, show: boolean): Presence {
  return stepPresence(current, show ? "show" : "hide");
}

/** Exit transition helper for when the exit timer expires. */
export function exitPresence(current: Presence): Presence {
  return stepPresence(current, "exit");
}

/** Whether the progress payload represents completion. */
export function isProgressDone(payload: { done?: boolean } | null | undefined): boolean {
  return payload?.done === true;
}

/** Formats the display label for progress based on completion and current stage. */
export function formatProgressLabel(
  payload: RefreshProgressPayload,
  stage: string | null,
  stageLabels?: Record<string, string>,
  completedLabel = "Completado"
): string {
  if (payload.done === true) return completedLabel;
  const stageSuffix = stage ? ` — ${(stageLabels && stageLabels[stage]) ?? stage}` : "";
  return `${payload.title}${stageSuffix}`;
}

/** Phases of a refresh cycle mapped onto one continuous 0..1 progress range:
 *  listing 0..0.10, per-series 0.10..0.80, covers 0.80..1.00. */
export type RefreshPhase = "idle" | "listing" | "series" | "covers" | "done";

export interface PhaseTrackerState {
  phase: RefreshPhase;
  ratio: number;
}

export const INITIAL_PHASE_STATE: PhaseTrackerState = {
  phase: "idle",
  ratio: 0,
};

const PHASE_RANK: Record<RefreshPhase, number> = {
  idle: 0,
  listing: 1,
  series: 2,
  covers: 3,
  done: 4,
};

/** The phase an event belongs to: the backend's, or what the stage and the total tell. */
export function detectRefreshPhase(
  payload: RefreshProgressPayload,
  stage: string | null,
  currentPhase: RefreshPhase = "idle"
): RefreshPhase {
  if (payload.done === true) return "done";
  if (stage === "covers" || payload.phase === "covers") return "covers";
  if (payload.phase === "listing" || payload.phase === "listed") return "listing";
  if (stage === "episodes") {
    return currentPhase === "covers" ? "covers" : "series";
  }
  if (payload.total > 0) {
    return currentPhase === "covers" ? "covers" : "series";
  }
  return currentPhase === "idle" ? "listing" : currentPhase;
}

/**
 * Advance the monotonic 0..1 phase ratio from a `refresh-progress` payload and
 * current `scrape-stage`. Tolerates out-of-order phase events and `total <= 0`
 * without ever moving backwards within a run.
 */
export function stepPhaseProgress(
  prev: PhaseTrackerState,
  payload: RefreshProgressPayload,
  stage: string | null
): PhaseTrackerState {
  if (payload.done === true) {
    return { phase: "done", ratio: 1 };
  }

  const base: PhaseTrackerState = prev.phase === "done" ? INITIAL_PHASE_STATE : prev;
  const detected = detectRefreshPhase(payload, stage, base.phase);

  // Out-of-order event from an earlier phase: hold current phase and ratio.
  if (PHASE_RANK[detected] < PHASE_RANK[base.phase]) {
    return base;
  }

  let rawRatio = base.ratio;
  switch (detected) {
    case "listing": {
      if (payload.phase === "listed") {
        rawRatio = 0.1;
      } else if (payload.total > 0) {
        rawRatio = 0.1 * clampRatio(payload.current, payload.total);
      } else if (payload.current > 0) {
        rawRatio = 0.1 * (1 - 1 / (payload.current + 1));
      } else {
        rawRatio = 0;
      }
      break;
    }
    case "series": {
      rawRatio =
        payload.total > 0
          ? 0.1 + 0.7 * clampRatio(payload.current, payload.total)
          : Math.max(0.1, base.ratio);
      break;
    }
    case "covers": {
      rawRatio =
        payload.total > 0
          ? Math.min(0.99, 0.8 + 0.2 * clampRatio(payload.current, payload.total))
          : Math.max(0.8, base.ratio);
      break;
    }
    case "idle":
    case "done":
      break;
  }

  return {
    phase: detected,
    ratio: Math.max(base.ratio, rawRatio),
  };
}

export type RefreshWidgetStatus = "idle" | "running" | "done" | "error";

export interface RefreshWidgetState {
  visible: boolean;
  status: RefreshWidgetStatus;
  phase: PhaseTrackerState;
  runKey: number;
  waiting: boolean;
}

export const INITIAL_WIDGET_STATE: RefreshWidgetState = {
  visible: false,
  status: "idle",
  phase: INITIAL_PHASE_STATE,
  runKey: 0,
  waiting: false,
};

/** Apply an incoming `refresh-progress` payload to the corner widget state. */
export function reduceRefreshProgress(
  state: RefreshWidgetState,
  payload: RefreshProgressPayload,
  stage: string | null
): RefreshWidgetState {
  if (payload.error === true) {
    return {
      ...state,
      visible: true,
      status: "error",
      waiting: false,
    };
  }

  const startingNewRun = state.status !== "running" && payload.done !== true;
  const runKey = startingNewRun ? state.runKey + 1 : state.runKey;
  const prevPhase = startingNewRun ? INITIAL_PHASE_STATE : state.phase;
  const phase = stepPhaseProgress(prevPhase, payload, stage);

  if (payload.done === true) {
    return {
      visible: true,
      status: "done",
      phase,
      runKey: state.status === "idle" ? state.runKey + 1 : state.runKey,
      waiting: false,
    };
  }

  return {
    visible: true,
    status: "running",
    phase,
    runKey,
    waiting: phase.ratio <= 0 || stage === "opening" || stage === "verifying",
  };
}

/** Hide the widget when the `DONE_HOLD_MS` hold expires in `done` state. */
export function reduceRefreshTimeout(state: RefreshWidgetState): RefreshWidgetState {
  if (state.status !== "done") return state;
  return { ...state, visible: false };
}

/** Hide a running widget after a stalled refresh stops emitting progress events. */
export function reduceRefreshInactivity(state: RefreshWidgetState): RefreshWidgetState {
  if (state.status !== "running") return state;
  return {
    ...state,
    visible: false,
    status: "idle",
    waiting: false,
  };
}

/** Transition the widget into `error` state when `refresh()` fails. */
export function reduceRefreshError(state: RefreshWidgetState): RefreshWidgetState {
  return {
    ...state,
    visible: true,
    status: "error",
    waiting: false,
  };
}

/** Dismiss an active `error` state on user click. */
export function reduceRefreshDismissError(state: RefreshWidgetState): RefreshWidgetState {
  if (state.status !== "error") return state;
  return {
    ...state,
    visible: false,
    status: "idle",
  };
}
