import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useT } from "../i18n";
import {
  DONE_HOLD_MS,
  INITIAL_WIDGET_STATE,
  REFRESH_INACTIVITY_MS,
  reduceRefreshDismissError,
  reduceRefreshError,
  reduceRefreshInactivity,
  reduceRefreshProgress,
  reduceRefreshTimeout,
  refreshTitle,
  type RefreshProgressPayload,
  type RefreshWidgetState,
} from "../lib/progress";
import { usePresence } from "../lib/usePresence";
import { useSmoothedProgress } from "../lib/useSmoothedProgress";

const RING_SIZE = 36;
const RING_STROKE = RING_SIZE / 12;
const RING_R = (RING_SIZE - RING_STROKE) / 2;
const RING_C = 2 * Math.PI * RING_R;
const WAITING_ARC = Math.round(RING_C * 0.25);
const WAITING_GAP = Math.round(RING_C - WAITING_ARC);
const LABEL_THROTTLE_MS = 250;
const ERROR_STAYS_MS = 20_000;

interface LabelSnapshot {
  current: number;
  total: number;
  title: string;
  stage: string | null;
}

export interface ProgressBarProps {
  error?: boolean;
  onDismissError?: () => void;
  /** For a screen that reports a failed run itself: the widget does not repeat it. */
  quietErrors?: boolean;
}

// Fixed bottom-right 36px progress ring that expands into a details pill on
// hover/focus. Enters with @starting-style and exits through usePresence.
export function ProgressBar({ error = false, onDismissError, quietErrors = false }: ProgressBarProps) {
  const t = useT();
  // The listeners stay the whole session, and the language may change meanwhile.
  const tRef = useRef(t);
  tRef.current = t;
  const STAGE_LABEL: Record<string, string> = useMemo(
    () => ({
      opening: t("progress.stageOpening"),
      verifying: t("progress.stageVerifying"),
      extracting: t("progress.stageExtracting"),
      episodes: t("progress.stageEpisodes"),
      covers: t("progress.stageCovers"),
    }),
    [t]
  );

  const [widget, setWidget] = useState<RefreshWidgetState>(INITIAL_WIDGET_STATE);
  const [labelState, setLabelState] = useState<LabelSnapshot>({
    current: 0,
    total: 0,
    title: "",
    stage: null,
  });

  const stageRef = useRef<string | null>(null);
  const hideTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const inactivityTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const throttleTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastLabelCommit = useRef(0);
  const pendingLabel = useRef<LabelSnapshot | null>(null);
  const widgetVisibleRef = useRef(false);
  widgetVisibleRef.current = widget.visible;
  const widgetStatusRef = useRef(widget.status);
  widgetStatusRef.current = widget.status;

  const arcRef = useRef<SVGCircleElement | null>(null);
  const progressRef = useRef<HTMLDivElement | null>(null);
  const pctRef = useRef<HTMLSpanElement | null>(null);
  const prevErrorRef = useRef(error);

  const widgetRef = useRef<HTMLDivElement | null>(null);
  const dismissRef = useRef(() => {});
  // The news of a failure lies over the cards: it goes by itself unless somebody is on it.
  useEffect(() => {
    if (widget.status !== "error" || !widget.visible) return;
    const timer = setInterval(() => {
      if (!widgetRef.current?.matches(":hover, :focus-within")) dismissRef.current();
    }, ERROR_STAYS_MS);
    return () => clearInterval(timer);
  }, [widget.status, widget.visible]);

  const presence = usePresence(widget.visible);

  const commitLabel = useCallback((snap: LabelSnapshot, immediate: boolean) => {
    pendingLabel.current = snap;
    const now = Date.now();
    const elapsed = now - lastLabelCommit.current;

    if (immediate || lastLabelCommit.current === 0 || elapsed >= LABEL_THROTTLE_MS) {
      if (throttleTimer.current) {
        clearTimeout(throttleTimer.current);
        throttleTimer.current = null;
      }
      lastLabelCommit.current = now;
      setLabelState(snap);
      return;
    }

    if (throttleTimer.current === null) {
      throttleTimer.current = setTimeout(() => {
        throttleTimer.current = null;
        lastLabelCommit.current = Date.now();
        if (pendingLabel.current) {
          setLabelState(pendingLabel.current);
        }
      }, LABEL_THROTTLE_MS - elapsed);
    }
  }, []);

  useEffect(() => {
    const clearInactivityTimer = () => {
      if (inactivityTimer.current) {
        clearTimeout(inactivityTimer.current);
        inactivityTimer.current = null;
      }
    };
    const restartInactivityTimer = () => {
      clearInactivityTimer();
      if (widgetStatusRef.current !== "running") return;
      inactivityTimer.current = setTimeout(() => {
        inactivityTimer.current = null;
        setWidget((prev) => {
          const next = reduceRefreshInactivity(prev);
          widgetVisibleRef.current = next.visible;
          widgetStatusRef.current = next.status;
          return next;
        });
      }, REFRESH_INACTIVITY_MS);
    };

    const un1 = listen<RefreshProgressPayload>("refresh-progress", (e) => {
      clearInactivityTimer();
      if (hideTimer.current) {
        clearTimeout(hideTimer.current);
        hideTimer.current = null;
      }
      const payload = e.payload;
      if (payload.done === true) {
        stageRef.current = null;
      }

      const wasVisible = widgetVisibleRef.current;
      widgetVisibleRef.current = true;
      const nextStatus =
        payload.error === true ? "error" : payload.done === true ? "done" : "running";
      widgetStatusRef.current = nextStatus;
      setWidget((prev) => reduceRefreshProgress(prev, payload, stageRef.current));
      commitLabel(
        {
          current: payload.current,
          total: payload.total,
          title: refreshTitle(payload, tRef.current),
          stage: payload.done === true ? null : stageRef.current,
        },
        !wasVisible || payload.done === true || payload.error === true
      );

      if (payload.done === true) {
        hideTimer.current = setTimeout(() => {
          setWidget((prev) => reduceRefreshTimeout(prev));
        }, DONE_HOLD_MS);
      } else if (payload.error !== true) {
        restartInactivityTimer();
      }
    });

    const un2 = listen<string>("scrape-stage", (e) => {
      clearInactivityTimer();
      stageRef.current = e.payload;
      if (!widgetVisibleRef.current) return;

      setWidget((prev) => {
        if (prev.status !== "running") return prev;
        if (e.payload === "covers") {
          const baseSnap = pendingLabel.current;
          return reduceRefreshProgress(
            prev,
            {
              current: 0,
              total: 0,
              title: baseSnap?.title ?? "",
              done: false,
            },
            e.payload
          );
        }
        const waiting = e.payload === "opening" || e.payload === "verifying";
        return prev.waiting === waiting ? prev : { ...prev, waiting };
      });

      if (pendingLabel.current) {
        commitLabel({ ...pendingLabel.current, stage: e.payload }, false);
      }
      restartInactivityTimer();
    });

    return () => {
      un1.then((f) => f());
      un2.then((f) => f());
      if (hideTimer.current) {
        clearTimeout(hideTimer.current);
        hideTimer.current = null;
      }
      clearInactivityTimer();
      if (throttleTimer.current) {
        clearTimeout(throttleTimer.current);
        throttleTimer.current = null;
      }
    };
  }, [commitLabel]);

  useEffect(() => {
    if (error && !prevErrorRef.current) {
      if (inactivityTimer.current) {
        clearTimeout(inactivityTimer.current);
        inactivityTimer.current = null;
      }
      if (hideTimer.current) {
        clearTimeout(hideTimer.current);
        hideTimer.current = null;
      }
      stageRef.current = null;
      widgetStatusRef.current = "error";
      widgetVisibleRef.current = true;
      setWidget((prev) => reduceRefreshError(prev));
    } else if (!error && prevErrorRef.current) {
      widgetStatusRef.current = "idle";
      widgetVisibleRef.current = false;
      setWidget((prev) => reduceRefreshDismissError(prev));
    }
    prevErrorRef.current = error;
  }, [error]);

  const applyRatioToDom = useCallback(
    (ratio: number) => {
      const arc = arcRef.current;
      if (arc) {
        if (widget.status === "error") {
          arc.style.strokeDasharray = String(RING_C);
          arc.style.strokeDashoffset = "0";
        } else if (widget.waiting) {
          arc.style.strokeDasharray = `${WAITING_ARC} ${WAITING_GAP}`;
          arc.style.strokeDashoffset = "0";
        } else {
          arc.style.strokeDasharray = String(RING_C);
          arc.style.strokeDashoffset = String(RING_C * (1 - ratio));
        }
      }
      if (pctRef.current) {
        pctRef.current.textContent = `${Math.round(ratio * 100)}%`;
      }
      if (progressRef.current) {
        const val = widget.status === "error" ? 0 : Math.round(ratio * 100);
        progressRef.current.setAttribute("aria-valuenow", String(val));
      }
    },
    [widget.status, widget.waiting]
  );

  const displayedRatio = useSmoothedProgress({
    target: widget.phase.ratio,
    runKey: widget.runKey,
    onUpdate: applyRatioToDom,
  });

  useLayoutEffect(() => {
    if (presence === "hidden") return;
    applyRatioToDom(displayedRatio);
  }, [presence, applyRatioToDom, displayedRatio]);

  const handleDismiss = () => {
    if (widget.status !== "error") return;
    widgetVisibleRef.current = false;
    setWidget((prev) => reduceRefreshDismissError(prev));
    onDismissError?.();
  };
  dismissRef.current = handleDismiss;

  if (presence === "hidden" || (quietErrors && widget.status === "error")) return null;

  const isDone = widget.status === "done";
  const isError = widget.status === "error";
  const ariaPercent = isError ? 0 : Math.round(displayedRatio * 100);
  const ariaLabel = isError
    ? t("progress.error")
    : isDone
      ? t("progress.completed")
      : labelState.total > 0
        ? t("progress.aria", { current: labelState.current, total: labelState.total })
        : t("common.refreshing");

  const pillTitle = isError
    ? t("progress.error")
    : isDone
      ? t("progress.completed")
      : labelState.title;
  const pillStage = isError
    ? t("progress.errorHint")
    : !isDone && labelState.stage
      ? STAGE_LABEL[labelState.stage] ?? labelState.stage
      : null;
  const showCount = !isError && labelState.total > 0;

  return (
    <div
      ref={widgetRef}
      className="scan-widget presence"
      data-state={widget.status}
      data-waiting={widget.waiting ? "true" : undefined}
      data-leaving={presence === "leaving" ? "" : undefined}
    >
      {/* Keep announcements stable during a run; series titles stay visual only. */}
      <span className="sr-only" aria-live="polite">
        {isError ? `${t("progress.error")}. ${t("progress.errorHint")}` : isDone ? t("progress.completed") : t("common.refreshing")}
      </span>
      <div className="scan-widget-pill" aria-hidden="true">
        <div className="scan-widget-text">
          <span className="scan-widget-title">{pillTitle}</span>
          {pillStage && <span className="scan-widget-stage">{pillStage}</span>}
        </div>
        {showCount && (
          <span className="scan-widget-count tabular">
            {isDone ? labelState.total : Math.min(labelState.current, labelState.total)}/{labelState.total}
          </span>
        )}
      </div>
      <div
        ref={progressRef}
        className="scan-widget-ring"
        role="progressbar"
        aria-label={ariaLabel}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={ariaPercent}
      >
        <svg className="scan-widget-svg" viewBox="0 0 36 36" aria-hidden="true">
          <circle className="scan-widget-track" cx={18} cy={18} r={RING_R} />
          <circle ref={arcRef} className="scan-widget-arc" cx={18} cy={18} r={RING_R} />
        </svg>
        {isDone ? (
          <span className="scan-widget-center" aria-hidden="true">
            <svg className="scan-widget-check" viewBox="0 0 24 24">
              <polyline points="20 6 9 17 4 12" />
            </svg>
          </span>
        ) : isError ? (
          null
        ) : (
          <span ref={pctRef} className="scan-widget-center tabular" aria-hidden="true">
            0%
          </span>
        )}
      </div>
      {isError && (
        <button
          type="button"
          className="scan-widget-dismiss"
          onClick={handleDismiss}
          aria-label={t("progress.dismissError")}
        >
          !
        </button>
      )}
    </div>
  );
}
