import { describe, expect, it } from "vitest";
import type { NovelSourceState } from "../api";
import { novelSourceLabel } from "./novelSources";

const base: NovelSourceState = {
  source: "readnovelfull",
  language: "en",
  found: false,
  blocked: false,
  failed: false,
  searched: true,
  serves: true,
  manual: false,
};

describe("novelSourceLabel", () => {
  it("separates not found, not searched and not for your languages", () => {
    expect(novelSourceLabel(base)).toBe("notFound");
    expect(novelSourceLabel({ ...base, searched: false })).toBe("notSearched");
    expect(novelSourceLabel({ ...base, serves: false, searched: false })).toBe("notForLanguages");
  });
  it("unlinked and failed beat found; found beats the rest", () => {
    expect(novelSourceLabel({ ...base, blocked: true, found: true })).toBe("unlinked");
    expect(novelSourceLabel({ ...base, failed: true, found: true })).toBe("failed");
    expect(novelSourceLabel({ ...base, found: true })).toBe("found");
  });
});
