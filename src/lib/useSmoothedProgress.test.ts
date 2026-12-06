import { describe, it, expect } from "vitest";
import {
  SMOOTH_TAU_MS,
  createProgressSmoother,
  stepSmoothedRatio,
} from "./useSmoothedProgress";

describe("stepSmoothedRatio", () => {
  it("approaches the target and never overshoots", () => {
    let value = 0;
    for (let i = 0; i < 60; i++) {
      const next = stepSmoothedRatio(value, 0.75, 16);
      expect(next).toBeGreaterThanOrEqual(value);
      expect(next).toBeLessThanOrEqual(0.75);
      value = next;
    }
    expect(value).toBeGreaterThan(0.7);
    expect(value).toBeLessThanOrEqual(0.75);
  });

  it("uses ~250ms exponential time constant (1 - 1/e after tau)", () => {
    const next = stepSmoothedRatio(0, 1, SMOOTH_TAU_MS);
    expect(next).toBeCloseTo(1 - Math.exp(-1), 6);
  });

  it("returns the exact same value when dt is 0", () => {
    expect(stepSmoothedRatio(0.42, 0.9, 0)).toBe(0.42);
    expect(stepSmoothedRatio(0.42, 0.9, -10)).toBe(0.42);
  });

  it("is monotonic within a run: feeding a lower ratio keeps the higher value", () => {
    const atHalf = stepSmoothedRatio(0.5, 0.3, 16);
    expect(atHalf).toBe(0.5);
  });

  it("returns the target immediately when reducedMotion is true", () => {
    expect(stepSmoothedRatio(0.1, 0.85, 0, { reducedMotion: true })).toBe(0.85);
    expect(stepSmoothedRatio(0, 0.4, 16, { reducedMotion: true })).toBe(0.4);
  });

  it("still preserves monotonicity under reducedMotion when target drops mid-run", () => {
    expect(stepSmoothedRatio(0.5, 0.3, 16, { reducedMotion: true })).toBe(0.5);
  });
});

describe("createProgressSmoother", () => {
  it("keeps displayed ratio at 0.5 when target drops from 0.5 to 0.3 in the same run", () => {
    const smoother = createProgressSmoother();
    smoother.setTarget(0.5, 1, true);
    expect(smoother.getDisplayed()).toBe(0.5);

    smoother.setTarget(0.3, 1);
    const { displayed } = smoother.tick(100);
    expect(displayed).toBe(0.5);
    expect(smoother.getTarget()).toBe(0.5);
  });

  it("resets when a new runKey starts", () => {
    const smoother = createProgressSmoother();
    smoother.setTarget(0.8, 1, true);
    expect(smoother.getDisplayed()).toBe(0.8);

    smoother.setTarget(0.1, 2);
    expect(smoother.getDisplayed()).toBe(0);
    expect(smoother.getTarget()).toBe(0.1);
  });

  it("snaps immediately to target on reducedMotion", () => {
    const smoother = createProgressSmoother();
    smoother.setTarget(0.65, 1, true);
    expect(smoother.getDisplayed()).toBe(0.65);
    expect(smoother.tick(0, true)).toEqual({ displayed: 0.65, settled: true });
  });
});
