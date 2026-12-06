import { useEffect, useLayoutEffect, useRef } from "react";
import { prefersReducedMotion } from "./motion";

/** Exponential approach time constant (~250ms) for smooth ring animation. */
export const SMOOTH_TAU_MS = 250;
const SETTLE_EPSILON = 0.0005;

function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

export interface StepSmoothedOptions {
  tauMs?: number;
  reducedMotion?: boolean;
}

/**
 * Pure exponential approach step towards `target` with time constant `tauMs`.
 * Never overshoots or decreases, returns `current` unchanged for `dtMs <= 0`,
 * and snaps to the effective target
 * immediately when `reducedMotion` is true.
 */
export function stepSmoothedRatio(
  current: number,
  target: number,
  dtMs: number,
  options: StepSmoothedOptions = {}
): number {
  const c = clamp01(current);
  const rawTarget = clamp01(target);
  const effectiveTarget = Math.max(c, rawTarget);

  if (options.reducedMotion) {
    return effectiveTarget;
  }
  if (!Number.isFinite(dtMs) || dtMs <= 0) {
    return c;
  }

  const tau = options.tauMs ?? SMOOTH_TAU_MS;
  if (!Number.isFinite(tau) || tau <= 0) {
    return effectiveTarget;
  }

  const alpha = 1 - Math.exp(-dtMs / tau);
  const next = c + (effectiveTarget - c) * alpha;
  return Math.min(effectiveTarget, next);
}

export interface ProgressSmoother {
  setTarget(target: number, runKey: number | string, reducedMotion?: boolean): number;
  tick(dtMs: number, reducedMotion?: boolean): { displayed: number; settled: boolean };
  getDisplayed(): number;
  getTarget(): number;
}

/**
 * Stateful monotonic progress smoother shared between `useSmoothedProgress` and
 * unit tests. Enforces monotonicity within a `runKey`, resets on a new `runKey`,
 * and snaps immediately when `reducedMotion` is enabled.
 */
export function createProgressSmoother(tauMs = SMOOTH_TAU_MS): ProgressSmoother {
  let displayed = 0;
  let target = 0;
  let activeRunKey: number | string | null = null;

  return {
    setTarget(nextTarget: number, runKey: number | string, reducedMotion = false): number {
      const clamped = clamp01(nextTarget);
      if (activeRunKey === null || runKey !== activeRunKey) {
        activeRunKey = runKey;
        displayed = reducedMotion ? clamped : 0;
        target = clamped;
      } else {
        target = Math.max(target, clamped);
        if (reducedMotion) {
          displayed = target;
        }
      }
      return displayed;
    },
    tick(dtMs: number, reducedMotion = false): { displayed: number; settled: boolean } {
      if (reducedMotion) {
        displayed = target;
        return { displayed, settled: true };
      }
      const next = stepSmoothedRatio(displayed, target, dtMs, { tauMs, reducedMotion: false });
      if (Math.abs(target - next) <= SETTLE_EPSILON) {
        displayed = target;
      } else {
        displayed = next;
      }
      return { displayed, settled: displayed === target };
    },
    getDisplayed() {
      return displayed;
    },
    getTarget() {
      return target;
    },
  };
}

export interface UseSmoothedProgressOptions {
  target: number;
  runKey: number | string;
  onUpdate: (ratio: number) => void;
  tauMs?: number;
  reducedMotion?: boolean;
}

/**
 * Eases `target` in a `requestAnimationFrame` loop (~250ms exponential approach)
 * and writes directly to DOM refs via `onUpdate` with zero per-frame React state
 * updates. Returns the current displayed ratio snapshot.
 */
export function useSmoothedProgress({
  target,
  runKey,
  onUpdate,
  tauMs = SMOOTH_TAU_MS,
  reducedMotion,
}: UseSmoothedProgressOptions): number {
  const smootherRef = useRef<ProgressSmoother | null>(null);
  if (!smootherRef.current) {
    smootherRef.current = createProgressSmoother(tauMs);
  }
  const onUpdateRef = useRef(onUpdate);
  onUpdateRef.current = onUpdate;

  const isReduced =
    reducedMotion ?? (typeof window !== "undefined" ? prefersReducedMotion() : false);

  smootherRef.current.setTarget(target, runKey, isReduced);

  useLayoutEffect(() => {
    const smoother = smootherRef.current!;
    onUpdateRef.current(smoother.getDisplayed());
  }, [target, runKey, isReduced]);

  useEffect(() => {
    const smoother = smootherRef.current!;
    if (isReduced || smoother.getDisplayed() === smoother.getTarget()) {
      onUpdateRef.current(smoother.getDisplayed());
      return;
    }

    let rafId = 0;
    let lastTime: number | null = null;

    const frame = (now: number) => {
      const dt = lastTime === null ? 0 : Math.max(0, now - lastTime);
      lastTime = now;
      const { displayed, settled } = smoother.tick(dt, false);
      onUpdateRef.current(displayed);
      if (!settled) {
        rafId = requestAnimationFrame(frame);
      }
    };

    rafId = requestAnimationFrame(frame);
    return () => cancelAnimationFrame(rafId);
  }, [target, runKey, isReduced, tauMs]);

  return smootherRef.current.getDisplayed();
}
