import { describe, expect, it } from "vitest";
import type { YearRecap } from "../types";
import { bestMonth, fitText, recapPages, recapYear, worthARecap } from "./recap";

const EMPTY: YearRecap = {
  year: 2026,
  episodes: 0,
  minutes: 0,
  shows: 0,
  noted: 0,
  active_days: 0,
  longest_streak: 0,
  months: Array(12).fill(0),
  busiest_day: null,
  top: [],
  genres: [],
  chapters: 0,
  top_manga: [],
};
const show = { title: "A", cover_url: null, count: 3, minutes: 72 };

describe("the year in review", () => {
  it("looks back on the year that ended until March", () => {
    expect([new Date(2026, 11, 24), new Date(2027, 1, 28), new Date(2027, 2, 1)].map(recapYear)).toEqual([2026, 2026, 2027]);
  });

  it("needs something to tell, of anime or manga", () => {
    expect([EMPTY, { ...EMPTY, episodes: 10 }, { ...EMPTY, chapters: 12 }].map(worthARecap)).toEqual([false, true, true]);
  });

  it("has only the pages with data", () => {
    expect(recapPages({ ...EMPTY, chapters: 12, top_manga: [show] })).toEqual(["intro", "manga", "end"]);
    const months = [...EMPTY.months];
    months[2] = months[5] = 5;
    const full = { ...EMPTY, episodes: 10, top: [show, show], months, genres: Array(3).fill({ genre: "g", episodes: 1 }) };
    expect(recapPages(full)).toEqual(["intro", "time", "shows", "months", "genres", "end"]);
    expect(bestMonth(months)).toBe(2);
  });

  it("cuts a long title to the room it has", () => {
    const width = (s: string) => s.length;
    expect(fitText("Short", 10, width)).toBe("Short");
    expect(fitText("A very long title", 8, width)).toBe("A very…");
  });
});
