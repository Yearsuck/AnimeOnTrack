import { describe, expect, it } from "vitest";
import type { YearRecap } from "../types";
import { biggest, calendarOf, comparedToBefore, dayAfter, fitText, monthColumns, recapPages, recapType, recapYear, worthARecap } from "./recap";

const EMPTY: YearRecap = {
  year: 2026,
  episodes: 0,
  minutes: 0,
  shows: 0,
  noted: 0,
  active_days: 0,
  longest_streak: 0,
  streak_start: null,
  months: Array(12).fill(0),
  days: Array(365).fill(0),
  weekdays: Array(7).fill(0),
  hours: [],
  busiest_day: null,
  marathon: null,
  top: [],
  favourite: null,
  genres: [],
  genre_count: 0,
  studio: null,
  finished: 0,
  started: 0,
  oldest: null,
  gem: null,
  best_scored: [],
  previous: null,
  covers: [],
  chapters: 0,
  manga_titles: 0,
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
    expect(recapPages({ ...EMPTY, chapters: 12, top_manga: [show] })).toEqual(["intro", "manga", "type", "end"]);
    const find = { title: "A", cover_url: null, value: 1 };
    const full: YearRecap = {
      ...EMPTY,
      episodes: 20,
      active_days: 9,
      weekdays: [20, 0, 0, 0, 0, 0, 0],
      marathon: { title: "A", cover_url: null, day: "2026-05-01", episodes: 6 },
      top: [{ ...show, count: 12 }, show],
      favourite: { banner_url: null, first_day: "2026-05-01", last_day: "2026-05-09", days: 4 },
      genres: Array(3).fill({ genre: "g", episodes: 1 }),
      best_scored: [{ title: "A", cover_url: null, score: 9 }],
      oldest: find,
      gem: find,
    };
    expect(recapPages(full)).toEqual([
      "intro", "time", "calendar", "rhythm", "marathon", "shows", "favourite", "genres", "scored", "finds", "type", "end",
    ]);
    expect(recapPages({ ...full, gem: null })).not.toContain("finds");
  });

  it("names the year after what stands out most", () => {
    const base = { ...EMPTY, episodes: 100, active_days: 40, shows: 12, top: [{ ...show, count: 12 }] };
    const hours = Array(24).fill(1);
    expect([
      recapType({ ...base, hours: hours.map((n, h) => (h < 5 ? 9 : n)) }),
      recapType({ ...base, marathon: { title: "A", cover_url: null, day: "2026-05-01", episodes: 14 } }),
      recapType({ ...base, active_days: 250 }),
      recapType({ ...base, top: [{ ...show, count: 60 }] }),
      recapType({ ...base, shows: 60 }),
      recapType({ ...base, chapters: 900 }),
    ]).toEqual(["night", "marathon", "constant", "loyal", "explorer", "reader"]);
  });

  it("compares with the year before only when it was a year", () => {
    const of = (episodes: number) => comparedToBefore({ ...EMPTY, episodes: 90, previous: { episodes, minutes: 0 } });
    expect([of(60), of(120), of(90), of(4), comparedToBefore(EMPTY)]).toEqual([50, -25, 0, null, null]);
  });

  it("puts the days in weeks that start on Monday", () => {
    // 1 January 2026 was a Thursday.
    const days = Array(365).fill(0);
    days[1] = 1;
    days[2] = 8;
    expect(calendarOf(2026, days)).toMatchObject({ empty: 3, levels: expect.arrayContaining([0, 1, 4]) });
    expect(calendarOf(2026, days).levels.slice(0, 4)).toEqual([0, 1, 4, 0]);
    const columns = monthColumns(2026, 3);
    expect([columns[0], columns[1], columns[11]]).toEqual([0, 4, 48]);
    expect(dayAfter("2026-02-27", 3)).toBe("2026-03-02");
    expect(biggest([1, 5, 5])).toBe(1);
  });

  it("cuts a long title to the room it has", () => {
    const width = (s: string) => s.length;
    expect(fitText("Short", 10, width)).toBe("Short");
    expect(fitText("A very long title", 8, width)).toBe("A very…");
  });
});
