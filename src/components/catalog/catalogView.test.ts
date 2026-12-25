import { describe, expect, it } from "vitest";
import { catalogView } from "./catalogView";

const view = (browse: boolean, answered: "browse" | "results" | null, current: boolean, failed = false) =>
  catalogView({ browse, answered, current, failed });

describe("catalogView", () => {
  it("shows what was asked once its answer is in", () => {
    expect(view(true, "browse", true)).toEqual({ show: "browse", stale: false });
    expect(view(false, "results", true)).toEqual({ show: "results", stale: false });
  });
  it("keeps the previous screen, marked stale, while a search is on its way", () => {
    expect(view(false, "browse", false)).toEqual({ show: "browse", stale: true });
    expect(view(false, "results", false)).toEqual({ show: "results", stale: true });
  });
  it("goes back to browse at once", () => {
    expect(view(true, "results", false)).toEqual({ show: "browse", stale: false });
  });
  it("has nothing to keep before the first answer", () => {
    expect(view(false, null, false)).toEqual({ show: "skeleton", stale: false });
    expect(view(true, null, false)).toEqual({ show: "skeleton", stale: false });
  });
  it("never leaves a failed request looking like it is loading", () => {
    expect(view(false, "results", false, true).show).toBe("failed");
    expect(view(true, null, false, true).show).toBe("failed");
  });
});
