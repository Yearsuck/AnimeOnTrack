import { describe, expect, it } from "vitest";
import { byScore, formatScore, noteLength, noteToSave, parseScoreInput } from "./userScore";

describe("userScore", () => {
  it("formats half steps", () => {
    expect(formatScore(8.5)).toBe("8.5");
    expect(formatScore(8)).toBe("8");
  });
  it("parses input", () => {
    expect(parseScoreInput("")).toBeNull();
    expect(parseScoreInput("8,5")).toBe(8.5);
    expect(parseScoreInput("7.3")).toBe(7.5);
    expect(parseScoreInput("11")).toBe("invalid");
    expect(parseScoreInput("abc")).toBe("invalid");
  });
  it("counts characters, not UTF-16 units", () => {
    expect(noteLength("a😀")).toBe(2);
    expect(noteToSave("  ")).toBeNull();
    expect(noteToSave("hi")).toBe("hi");
  });
  it("sorts unscored last", () => {
    const items = [
      { t: "b", s: null },
      { t: "a", s: 7 },
      { t: "c", s: 9.5 },
      { t: "a2", s: null },
    ];
    const sorted = [...items].sort(byScore((x) => x.s, (a, b) => a.t.localeCompare(b.t)));
    expect(sorted.map((x) => x.t)).toEqual(["c", "a", "a2", "b"]);
  });
});
