import { afterEach, describe, expect, it, vi } from "vitest";
import { createIdlePreloader } from "./useIdlePreload";

describe("createIdlePreloader", () => {
  function installIdleSlots() {
    const callbacks: Array<() => void> = [];
    vi.stubGlobal("requestIdleCallback", (callback: () => void) => {
      callbacks.push(callback);
      return callbacks.length;
    });
    vi.stubGlobal("cancelIdleCallback", vi.fn());
    return async () => {
      callbacks.shift()?.();
      await Promise.resolve();
      await Promise.resolve();
    };
  }

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("calls loaders in order, one per idle slot", async () => {
    vi.useFakeTimers();
    const runIdleSlot = installIdleSlots();
    const loaders = [vi.fn(), vi.fn(), vi.fn()];
    const preloader = createIdlePreloader(loaders, () => false);

    preloader.start();
    expect(loaders[0]).not.toHaveBeenCalled();

    await runIdleSlot();
    expect(loaders.map((loader) => loader.mock.calls.length)).toEqual([1, 0, 0]);

    await runIdleSlot();
    expect(loaders.map((loader) => loader.mock.calls.length)).toEqual([1, 1, 0]);

    await runIdleSlot();
    expect(loaders.map((loader) => loader.mock.calls.length)).toEqual([1, 1, 1]);
    preloader.cancel();
  });

  it("stops while paused and resumes without repeating a loader", async () => {
    vi.useFakeTimers();
    const runIdleSlot = installIdleSlots();
    let paused = true;
    const loaders = [vi.fn(), vi.fn()];
    const preloader = createIdlePreloader(loaders, () => paused);

    preloader.start();
    await runIdleSlot();
    expect(loaders[0]).not.toHaveBeenCalled();

    paused = false;
    preloader.resume();
    await runIdleSlot();
    expect(loaders[0]).toHaveBeenCalledOnce();

    paused = true;
    await runIdleSlot();
    expect(loaders[1]).not.toHaveBeenCalled();

    paused = false;
    preloader.resume();
    await runIdleSlot();
    expect(loaders.map((loader) => loader.mock.calls.length)).toEqual([1, 1]);
    preloader.cancel();
  });

  it("never invokes a loader twice", async () => {
    vi.useFakeTimers();
    const runIdleSlot = installIdleSlots();
    const loaders = [vi.fn(), vi.fn()];
    const preloader = createIdlePreloader(loaders, () => false);

    preloader.start();
    await runIdleSlot();
    await runIdleSlot();
    await runIdleSlot();
    preloader.resume();
    await runIdleSlot();

    expect(loaders.map((loader) => loader.mock.calls.length)).toEqual([1, 1]);
    preloader.cancel();
  });

  it("uses a timer when requestIdleCallback is unavailable", async () => {
    vi.useFakeTimers();
    vi.stubGlobal("requestIdleCallback", undefined);
    const loader = vi.fn();
    const preloader = createIdlePreloader([loader], () => false);

    preloader.start();
    expect(loader).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(0);

    expect(loader).toHaveBeenCalledOnce();
    preloader.cancel();
  });
});
