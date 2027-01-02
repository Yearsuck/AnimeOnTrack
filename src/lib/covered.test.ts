import { describe, expect, it } from "vitest";
import { isCovered } from "./covered";

// No DOM in these tests: an element that answers `closest` from its own attributes.
const inside = (...attributes: string[]) =>
  ({
    closest: (selector: string) => (attributes.some((a) => selector.includes(`[${a}]`)) ? {} : null),
  }) as unknown as Element;

describe("isCovered", () => {
  it("is true under a screen that covers this one, or in a hidden tab", () => {
    expect(isCovered(inside("inert"))).toBe(true);
    expect(isCovered(inside("hidden"))).toBe(true);
  });

  it("is false on screen, and before the element is there", () => {
    expect(isCovered(inside())).toBe(false);
    expect(isCovered(null)).toBe(false);
  });
});
