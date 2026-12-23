import { describe, expect, it } from "vitest";
import type { CatalogManga } from "../api";
import { hasMorePages, mergePage, scoreLabel } from "./mangaDiscover";

const m = (id: number) => ({ id }) as CatalogManga;

describe("mergePage", () => {
  it("drops ids already shown", () => {
    expect(mergePage([m(1), m(2)], [m(2), m(3)]).map((x) => x.id)).toEqual([1, 2, 3]);
  });
});

describe("hasMorePages", () => {
  it("goes on while a page brings something new, whatever its size", () => {
    expect(hasMorePages([], [m(1)])).toBe(true);
    expect(hasMorePages([m(1)], [m(1), m(2)])).toBe(true);
  });
  it("stops on an empty page or one with only known ids", () => {
    expect(hasMorePages([m(1)], [])).toBe(false);
    expect(hasMorePages([m(1)], [m(1)])).toBe(false);
  });
});

describe("scoreLabel", () => {
  it("scales to one decimal and hides empty scores", () => {
    expect(scoreLabel(86)).toBe("8.6");
    expect(scoreLabel(0)).toBeNull();
    expect(scoreLabel(null)).toBeNull();
    expect(scoreLabel(undefined)).toBeNull();
  });
});
