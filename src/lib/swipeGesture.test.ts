import { describe, expect, it } from "vitest";
import {
  classifyRelease,
  createVelocityTracker,
  dragVisuals,
  shouldFinishDrag,
  shouldIgnorePointerMove,
  shouldSuppressClick,
} from "./swipeGesture";

describe("classifyRelease", () => {
  it("commits horizontal releases past the distance threshold", () => {
    expect(classifyRelease({ dx: 400, dy: 0, vx: 0, vy: 0, width: 1000 })).toBe("commit-right");
    expect(classifyRelease({ dx: -400, dy: 0, vx: 0, vy: 0, width: 1000 })).toBe("commit-left");
  });

  it("commits a short horizontal release when its velocity is high enough", () => {
    expect(classifyRelease({ dx: 50, dy: 0, vx: 0.7, vy: 0, width: 1000 })).toBe("commit-right");
  });

  it("cancels a short, slow release", () => {
    expect(classifyRelease({ dx: 100, dy: 0, vx: 0, vy: 0, width: 1000 })).toBe("cancel");
  });

  it("uses the 30 percent distance boundary", () => {
    expect(classifyRelease({ dx: 250, dy: 0, vx: 0, vy: 0, width: 1000 })).toBe("cancel");
    expect(classifyRelease({ dx: 350, dy: 0, vx: 0, vy: 0, width: 1000 })).toBe("commit-right");
  });

  it("supports the deck's upward Seen decision", () => {
    expect(classifyRelease({ dx: 0, dy: -400, vx: 0, vy: 0, width: 1000 })).toBe("commit-up");
  });

  it("commits an upward fling from velocity", () => {
    expect(classifyRelease({ dx: 0, dy: -20, vx: 0, vy: -0.8, width: 1000 })).toBe("commit-up");
  });

  it("commits a leftward fling from velocity", () => {
    expect(classifyRelease({ dx: -20, dy: 0, vx: -0.8, vy: 0, width: 1000 })).toBe("commit-left");
  });
});

describe("dragVisuals", () => {
  it("caps rotation and keeps decision tint opacity in range", () => {
    const visuals = dragVisuals(10_000, -10_000, 1000);
    expect(visuals.rotate).toBe(12);
    expect(dragVisuals(-10_000, 0, 1000).rotate).toBe(-12);
    expect(
      [visuals.discardOpacity, visuals.wantOpacity, visuals.seenOpacity].every((opacity) => opacity >= 0 && opacity <= 1)
    ).toBe(true);
  });
});

describe("pointer guards", () => {
  it("suppresses clicks after movement beyond the jitter threshold", () => {
    expect(shouldSuppressClick(4, 4)).toBe(false);
    expect(shouldSuppressClick(7, 0)).toBe(true);
  });

  it("rejects stale and busy drags", () => {
    expect(shouldFinishDrag(false, "card-a", "card-a")).toBe(true);
    expect(shouldFinishDrag(true, "card-a", "card-a")).toBe(false);
    expect(shouldFinishDrag(false, "card-a", "card-b")).toBe(false);
  });

  it("ignores mouse moves after all buttons are released", () => {
    expect(shouldIgnorePointerMove("mouse", 0)).toBe(true);
    expect(shouldIgnorePointerMove("mouse", 1)).toBe(false);
    expect(shouldIgnorePointerMove("touch", 0)).toBe(false);
  });
});

describe("createVelocityTracker", () => {
  it("ignores samples outside the time window", () => {
    const tracker = createVelocityTracker();
    tracker.add({ x: 0, y: 0, time: 0 });
    tracker.add({ x: 50, y: 0, time: 50 });
    expect(tracker.velocity(150)).toEqual({ vx: 0, vy: 0 });
  });

  it("returns zero velocity with only one sample in the window", () => {
    const tracker = createVelocityTracker();
    tracker.add({ x: 0, y: 0, time: 10 });
    expect(tracker.velocity(10)).toEqual({ vx: 0, vy: 0 });
  });

  it("tracks velocity across two samples", () => {
    const tracker = createVelocityTracker();
    tracker.add({ x: 10, y: 20, time: 10 });
    tracker.add({ x: 40, y: 60, time: 40 });
    expect(tracker.velocity(40)).toEqual({ vx: 1, vy: 4 / 3 });
  });

  it("uses the recent near-zero velocity after deceleration", () => {
    const tracker = createVelocityTracker();
    tracker.add({ x: 0, y: 0, time: 0 });
    tracker.add({ x: 50, y: 0, time: 50 });
    tracker.add({ x: 51, y: 0, time: 90 });
    tracker.add({ x: 51, y: 0, time: 100 });
    expect(tracker.velocity(100)).toEqual({ vx: 0, vy: 0 });
  });
});
