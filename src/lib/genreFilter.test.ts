import { describe, expect, it } from "vitest";
import { cycleGenre, genreFilterCount, genreKey, genreMark, matchesGenres, NO_GENRES, visibleGenres } from "./genreFilter";

describe("genre filter", () => {
  it("cycles off, include, exclude, off", () => {
    const one = cycleGenre(NO_GENRES, "Action");
    expect(genreMark(one, "Action")).toBe("include");
    const two = cycleGenre(one, "Action");
    expect(genreMark(two, "Action")).toBe("exclude");
    expect(genreFilterCount(two)).toBe(1);
    expect(genreFilterCount(cycleGenre(two, "Action"))).toBe(0);
    expect(genreFilterCount(NO_GENRES)).toBe(0);
  });

  it("needs every included genre and none of the excluded", () => {
    const state = { included: new Set(["Action", "Drama"]), excluded: new Set(["Horror"]) };
    expect(matchesGenres(state, ["Action", "Drama", "Comedy"])).toBe(true);
    expect(matchesGenres(state, ["Action"])).toBe(false);
    expect(matchesGenres(state, ["Action", "Drama", "Horror"])).toBe(false);
    expect(matchesGenres(NO_GENRES, [])).toBe(true);
  });

  it("caps the row but never hides a genre in use", () => {
    const all = ["A", "B", "C", "D"];
    const state = { included: new Set(["D"]), excluded: new Set<string>() };
    expect(visibleGenres(all, state, false, 2)).toEqual(["D", "A"]);
    expect(visibleGenres(all, state, true, 2)).toEqual(all);
  });
});

describe("genreKey", () => {
  it("changes with every change of the filter", () => {
    const keys = [
      NO_GENRES,
      { included: new Set(["Drama"]), excluded: new Set<string>() },
      { included: new Set<string>(), excluded: new Set(["Drama"]) },
    ].map(genreKey);
    expect(new Set(keys).size).toBe(3);
  });
});
