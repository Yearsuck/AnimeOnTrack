import { describe, expect, it } from "vitest";
import { parseWatchStatus, watchStatusKey } from "./watchStatus";

describe("watchStatus", () => {
  it("accepts the five states and nothing else", () => {
    expect(parseWatchStatus("paused")).toBe("paused");
    expect(parseWatchStatus("reading")).toBeNull();
    expect(parseWatchStatus(null)).toBeNull();
  });
  it("reuses the manga wording except for Watching", () => {
    expect(watchStatusKey("watching")).toBe("watch.status.watching");
    expect(watchStatusKey("dropped")).toBe("manga.status.dropped");
  });
});
