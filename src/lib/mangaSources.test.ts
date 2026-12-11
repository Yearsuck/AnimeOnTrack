import { describe, expect, it } from "vitest";
import type { MangaSourceState } from "../api";
import { sourceLabel } from "./mangaSources";

const base: MangaSourceState = {
  source: "atsumaru",
  found: false,
  blocked: false,
  failed: false,
  searched: true,
  serves: true,
  manual: false,
};

describe("sourceLabel", () => {
  it("says not found only for a source that was asked and missed", () => {
    expect(sourceLabel(base)).toBe("notFound");
  });

  it("does not call a source never asked a miss", () => {
    expect(sourceLabel({ ...base, searched: false })).toBe("notSearched");
    expect(sourceLabel({ ...base, searched: false, serves: false })).toBe("notForLanguages");
    expect(sourceLabel({ ...base, serves: false })).toBe("notForLanguages");
  });

  it("keeps unlinked, failed and found first", () => {
    expect(sourceLabel({ ...base, blocked: true, failed: true })).toBe("unlinked");
    expect(sourceLabel({ ...base, failed: true, found: true })).toBe("failed");
    expect(sourceLabel({ ...base, found: true, serves: false })).toBe("found");
  });
});
