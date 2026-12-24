import { describe, expect, it } from "vitest";
import type { MessageKey } from "../i18n";
import { ca } from "../i18n/catalog/ca";
import { es } from "../i18n/catalog/es";
import { genreLabel, genreLine, genresByLabel } from "./genreLabel";

const inCatalan = (key: MessageKey) => ca[key];
const inSpanish = (key: MessageKey) => es[key];

describe("genreLabel", () => {
  it("translates AniList's genres and leaves other names alone", () => {
    expect(genreLabel(inSpanish, "Slice of Life")).toBe("Vida cotidiana");
    expect(genreLabel(inCatalan, "Sports")).toBe("Esports");
    expect(genreLabel(inCatalan, "Time Travel")).toBe("Viatges en el temps");
    expect(genreLabel(inCatalan, "Male Protagonist")).toBe("Male Protagonist");
  });

  it("writes only the first ones in a line", () => {
    expect(genreLine(inSpanish, ["Action", "Comedy", "Drama"], 2)).toBe("Acción, Comedia");
    expect(genreLine(inSpanish, [])).toBe("");
  });

  it("sorts by the name that is read, without touching the list it gets", () => {
    const genres = ["Fantasy", "Horror", "Sci-Fi"];
    expect(genresByLabel(inSpanish, genres)).toEqual(["Sci-Fi", "Fantasy", "Horror"]);
    expect(genres).toEqual(["Fantasy", "Horror", "Sci-Fi"]);
  });
});
