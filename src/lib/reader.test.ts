import { describe, expect, it, vi } from "vitest";
import {
  keepPlace,
  clampPage,
  clampPan,
  createFinishTracker,
  reachedEnd,
  createPageCache,
  isStripPage,
  leftPlace,
  samePlace,
  keyStep,
  nearPages,
  preloadIndices,
  readerMode,
  swipeStep,
  tapZone,
  visiblePage,
} from "./reader";

describe("readerMode", () => {
  it("reads JP and unknown countries paged right to left", () => {
    expect(readerMode("JP")).toBe("paged-rtl");
    expect(readerMode(null)).toBe("paged-rtl");
  });

  it("reads KR and CN as a vertical strip", () => {
    expect(readerMode("KR")).toBe("strip");
    expect(readerMode("CN")).toBe("strip");
  });
});

describe("paged right-to-left input", () => {
  it("maps keys to page steps", () => {
    expect(keyStep("ArrowLeft")).toBe(1);
    expect(keyStep("ArrowRight")).toBe(-1);
    expect(keyStep(" ")).toBe(1);
    expect(keyStep("PageDown")).toBe(1);
    expect(keyStep("PageUp")).toBe(-1);
    expect(keyStep("a")).toBeNull();
  });

  it("turns pages from the outer thirds and opens the controls from the middle", () => {
    expect(tapZone(10, 390)).toBe(1);
    expect(tapZone(380, 390)).toBe(-1);
    expect(tapZone(195, 390)).toBe("menu");
    expect(tapZone(10, 390, "ltr")).toBe(-1);
    expect(tapZone(380, 390, "ltr")).toBe(1);
  });

  it("mirrors keys and swipes for left-to-right reading", () => {
    expect(keyStep("ArrowRight", "ltr")).toBe(1);
    expect(keyStep("ArrowLeft", "ltr")).toBe(-1);
    expect(swipeStep(-80, 5, "ltr")).toBe(1);
  });

  it("accepts a short quick flick but not a short slow drag", () => {
    expect(swipeStep(30, 2, "rtl", 50)).toBe(1);
    expect(swipeStep(30, 2, "rtl", 400)).toBeNull();
  });

  it("goes forward when the finger moves right and back when it moves left", () => {
    expect(swipeStep(80, 5)).toBe(1);
    expect(swipeStep(-80, 5)).toBe(-1);
  });

  it("ignores short and mostly vertical swipes", () => {
    expect(swipeStep(20, 0)).toBeNull();
    expect(swipeStep(80, 120)).toBeNull();
  });
});

describe("clampPage", () => {
  it("keeps the index inside the chapter", () => {
    expect(clampPage(-3, 10)).toBe(0);
    expect(clampPage(99, 10)).toBe(9);
    expect(clampPage(4, 10)).toBe(4);
    expect(clampPage(5, 0)).toBe(0);
    expect(clampPage(-1, 0)).toBe(0);
  });
});

describe("pages that are strips", () => {
  it("are told by their shape", () => {
    expect(isStripPage(720, 4000)).toBe(true);
    expect(isStripPage(800, 1200)).toBe(false);
    expect(isStripPage(0, 0)).toBe(false);
  });
});

describe("keepPlace", () => {
  it("holds what is on screen while the pages above load", () => {
    // Opened at the third page, all of them still empty; then the first one arrives.
    expect(keepPlace([0, 600, 1200], [0, 3000, 3600], 1200)).toBe(3600);
    expect(keepPlace([0, 600, 1200], [0, 3000, 3600], 1450)).toBe(3850);
  });
  it("does not move for the pages below, nor without a measure from before", () => {
    expect(keepPlace([0, 600, 1200], [0, 600, 3600], 700)).toBe(700);
    expect(keepPlace([], [], 700)).toBe(700);
    expect(keepPlace([40, 600], [40, 900], 10)).toBe(10);
  });
});

describe("samePlace", () => {
  it("keeps about the same distance into the chapter", () => {
    expect(samePlace(0, 20, 40)).toBe(0);
    expect(samePlace(19, 20, 40)).toBe(39);
    expect(samePlace(10, 21, 41)).toBe(20);
    expect(samePlace(3, 1, 9)).toBe(0);
  });
});

describe("preloadIndices", () => {
  it("returns the next two pages that exist", () => {
    expect(preloadIndices(8, 10)).toEqual([9]);
    expect(preloadIndices(0, 10)).toEqual([1, 2, 3, 4]);
    expect(preloadIndices(9, 10)).toEqual([]);
  });
});

describe("reachedEnd", () => {
  const read = { readFrom: 0, beyond: false };

  it("counts the last page when it was reached by reading", () => {
    expect(reachedEnd(8, 10, read)).toBe(false);
    expect(reachedEnd(9, 10, read)).toBe(true);
  });

  it("does not count a last page reached by the scrubber or opened on", () => {
    expect(reachedEnd(9, 10, { readFrom: null, beyond: false })).toBe(false);
  });

  it("does not count it for a gesture made on the last page itself", () => {
    expect(reachedEnd(9, 10, { readFrom: 9, beyond: false })).toBe(false);
  });

  it("counts reading back and forward to it again", () => {
    expect(reachedEnd(9, 10, { readFrom: 8, beyond: false })).toBe(true);
  });

  it("does not count a one-page chapter just because it is shown", () => {
    expect(reachedEnd(0, 1, read)).toBe(false);
  });

  it("counts anything once the reader goes past the end", () => {
    expect(reachedEnd(0, 1, { readFrom: null, beyond: true })).toBe(true);
    expect(reachedEnd(9, 10, { readFrom: null, beyond: true })).toBe(true);
  });

  it("counts only while the last page is the one on screen", () => {
    expect(reachedEnd(3, 10, { readFrom: 0, beyond: true })).toBe(false);
  });

  it("never counts an empty chapter", () => {
    expect(reachedEnd(0, 0, { readFrom: 0, beyond: true })).toBe(false);
  });
});

describe("createFinishTracker", () => {
  it("reports the end only the first time", () => {
    const finished = createFinishTracker();
    expect(finished(false)).toBe(false);
    expect(finished(true)).toBe(true);
    expect(finished(true)).toBe(false);
  });
});

describe("createPageCache", () => {
  it("requests each index once while cached", async () => {
    const load = vi.fn(async (i: number) => `src-${i}`);
    const cache = createPageCache(load);
    const first = cache.get(2);
    expect(cache.get(2)).toBe(first);
    expect(cache.has(2)).toBe(true);
    await expect(first).resolves.toBe("src-2");
    await cache.get(2);
    expect(load).toHaveBeenCalledTimes(1);
  });

  it("requests again only after the index is evicted", async () => {
    const load = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValue("ok");
    const cache = createPageCache(load);
    await expect(cache.get(0)).rejects.toThrow("offline");
    cache.evict(0);
    expect(cache.has(0)).toBe(false);
    await expect(cache.get(0)).resolves.toBe("ok");
    expect(load).toHaveBeenCalledTimes(2);
  });

  it("turns a synchronous throw into a rejection", async () => {
    const cache = createPageCache(() => {
      throw new Error("boom");
    });
    await expect(cache.get(0)).rejects.toThrow("boom");
  });
});

describe("strip geometry", () => {
  const boxes = [0, 1, 2, 3, 4].map((i) => ({ top: i * 1000, height: 1000 }));

  it("takes the page under the middle of the viewport", () => {
    expect(visiblePage(boxes, 0, 800, 5000)).toBe(0);
    expect(visiblePage(boxes, 700, 800, 5000)).toBe(1);
    expect(visiblePage(boxes, 2000, 800, 5000)).toBe(2);
  });

  it("takes the last page at the bottom, even when it is short", () => {
    const short = [
      { top: 0, height: 1000 },
      { top: 1000, height: 100 },
    ];
    expect(visiblePage(short, 300, 800, 1100)).toBe(1);
  });

  it("selects the pages within one viewport above and below", () => {
    expect(nearPages(boxes, 0, 800)).toEqual([0, 1]);
    expect(nearPages(boxes, 2500, 800)).toEqual([1, 2, 3, 4]);
  });
});

describe("clampPan", () => {
  it("stops at the edges of the scaled page", () => {
    expect(clampPan(999, -999, 2, 400, 800)).toEqual({ x: 200, y: -400 });
    expect(clampPan(50, 50, 2, 400, 800)).toEqual({ x: 50, y: 50 });
    expect(clampPan(50, 50, 1, 400, 800)).toEqual({ x: 0, y: 0 });
  });
});

describe("leftPlace", () => {
  it("keeps the place of the copy being left, its first page too", () => {
    expect(leftPlace(null, 29, 40)).toEqual({ page: 29, count: 40 });
    expect(leftPlace({ page: 29, count: 40 }, 0, 40)).toEqual({ page: 0, count: 40 });
  });

  it("keeps the earlier place when the copy never loaded", () => {
    expect(leftPlace({ page: 29, count: 40 }, 0, 0)).toEqual({ page: 29, count: 40 });
    expect(leftPlace(null, 0, 0)).toBeNull();
  });
});
