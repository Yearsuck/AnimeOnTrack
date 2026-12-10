import { describe, expect, it } from "vitest";
import { mangaFormat } from "./mangaFormat";

describe("mangaFormat", () => {
  it("maps the country of origin", () => {
    expect(mangaFormat("JP")).toBe("manga");
    expect(mangaFormat("KR")).toBe("manhwa");
    expect(mangaFormat("CN")).toBe("manhua");
    expect(mangaFormat("TW")).toBe("manhua");
    expect(mangaFormat("kr")).toBe("manhwa");
  });
  it("puts the novel format before the country", () => {
    expect(mangaFormat("JP", "NOVEL")).toBe("novel");
    expect(mangaFormat(null, "novel")).toBe("novel");
    expect(mangaFormat("KR", "MANGA")).toBe("manhwa");
    expect(mangaFormat("JP", null)).toBe("manga");
  });
  it("gives no tag for unknown or missing countries", () => {
    expect(mangaFormat("US")).toBeNull();
    expect(mangaFormat(null)).toBeNull();
    expect(mangaFormat(undefined)).toBeNull();
  });
});
