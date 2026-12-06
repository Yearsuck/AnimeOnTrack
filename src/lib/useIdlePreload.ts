import { useEffect, useRef } from "react";

type Loader = () => unknown;
type IdlePreloader = ReturnType<typeof createIdlePreloader>;
type IdleRuntime = typeof globalThis & {
  requestIdleCallback?: (callback: () => void) => number;
  cancelIdleCallback?: (handle: number) => void;
};

export function createIdlePreloader(loaders: readonly Loader[], shouldPause: () => boolean) {
  const runtime = globalThis as IdleRuntime;
  let index = 0;
  let scheduled: "idle" | "timeout" | null = null;
  let idleHandle: number | null = null;
  let timeoutHandle: ReturnType<typeof setTimeout> | null = null;
  let cancelled = false;

  const schedule = () => {
    if (cancelled || scheduled || index >= loaders.length || shouldPause()) return;
    if (runtime.requestIdleCallback) {
      scheduled = "idle";
      idleHandle = runtime.requestIdleCallback(run);
    } else {
      scheduled = "timeout";
      timeoutHandle = setTimeout(run, 0);
    }
  };

  const run = () => {
    scheduled = null;
    idleHandle = null;
    timeoutHandle = null;
    if (cancelled || shouldPause() || index >= loaders.length) return;

    const loader = loaders[index++];
    Promise.resolve()
      .then(loader)
      .catch((error) => console.error("Idle view preload failed:", error))
      .finally(schedule);
  };

  return {
    start: schedule,
    resume: schedule,
    cancel() {
      cancelled = true;
      if (scheduled === "idle" && idleHandle != null) {
        runtime.cancelIdleCallback?.(idleHandle);
      } else if (scheduled === "timeout" && timeoutHandle != null) {
        clearTimeout(timeoutHandle);
      }
      scheduled = null;
      idleHandle = null;
      timeoutHandle = null;
    },
  };
}

export function useIdlePreload(loaders: readonly Loader[], paused: boolean): void {
  const pausedRef = useRef(paused);
  pausedRef.current = paused;
  const preloaderRef = useRef<IdlePreloader | null>(null);

  useEffect(() => {
    const preloader = createIdlePreloader(loaders, () => pausedRef.current);
    preloaderRef.current = preloader;
    preloader.start();
    return () => {
      preloader.cancel();
      preloaderRef.current = null;
    };
  }, [loaders]);

  useEffect(() => {
    if (!paused) preloaderRef.current?.resume();
  }, [paused]);
}
