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
  asking: false,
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

  it("says searching while the source is being asked, whatever it answered before", () => {
    expect(sourceLabel({ ...base, asking: true, failed: true })).toBe("searching");
    expect(sourceLabel({ ...base, asking: true, blocked: true })).toBe("unlinked");
  });

  it("keeps unlinked, failed and found first", () => {
    expect(sourceLabel({ ...base, blocked: true, failed: true })).toBe("unlinked");
    expect(sourceLabel({ ...base, failed: true, found: true })).toBe("failed");
    expect(sourceLabel({ ...base, found: true, serves: false })).toBe("found");
  });
});

describe("a source that has the title and no chapter of it", () => {
  const found = { blocked: false, failed: false, found: true, serves: true, searched: true };

  it("is not said to have it", () => {
    expect(sourceLabel({ ...found, chapters: 0 })).toBe("noChapters");
    expect(sourceLabel({ ...found, chapters: 3 })).toBe("found");
    expect(sourceLabel(found)).toBe("found");
  });
});
