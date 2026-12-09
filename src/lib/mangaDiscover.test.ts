import { describe, expect, it } from "vitest";
import type { CatalogManga } from "../api";
import { hasMorePages, heatCells, heatLevel, mergePage, rangeDays, scoreLabel } from "./mangaDiscover";

const m = (id: number) => ({ id }) as CatalogManga;

describe("mergePage", () => {
  it("drops ids already shown", () => {
    expect(mergePage([m(1), m(2)], [m(2), m(3)]).map((x) => x.id)).toEqual([1, 2, 3]);
  });
});

describe("hasMorePages", () => {
  it("needs a full page", () => {
    expect(hasMorePages(24)).toBe(true);
    expect(hasMorePages(23)).toBe(false);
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

describe("rangeDays", () => {
  it("maps the selector to the command argument", () => {
    expect(rangeDays("7d")).toBe(7);
    expect(rangeDays("30d")).toBe(30);
    expect(rangeDays("year")).toBe(365);
    expect(rangeDays("all")).toBeNull();
  });
});

describe("heatLevel", () => {
  it("is 0 only for nothing and scales to 4", () => {
    expect(heatLevel(0, 10)).toBe(0);
    expect(heatLevel(1, 10)).toBe(1);
    expect(heatLevel(5, 10)).toBe(2);
    expect(heatLevel(10, 10)).toBe(4);
    expect(heatLevel(3, 0)).toBe(0);
  });
});

describe("heatCells", () => {
  it("pads the first week so rows are weekdays (Monday first)", () => {
    // 2026-12-09 is a Wednesday: two blanks (Mon, Tue).
    const cells = heatCells([
      { date: "2026-12-09", count: 4 },
      { date: "2026-12-10", count: 0 },
    ]);
    expect(cells.map((c) => c.date)).toEqual([null, null, "2026-12-09", "2026-12-10"]);
    expect(cells[2].level).toBe(4);
    expect(cells[3].level).toBe(0);
  });
  it("is empty without days", () => {
    expect(heatCells([])).toEqual([]);
  });
});
