import { describe, expect, it } from "vitest";
import { clock } from "./watchPositions";

describe("clock", () => {
  it("writes minutes and seconds, and hours only when there are any", () => {
    expect([0, 59.9, 754, 3600, 3754].map(clock)).toEqual(["0:00", "0:59", "12:34", "1:00:00", "1:02:34"]);
    expect(clock(-3)).toBe("0:00");
  });
});
