import { describe, expect, it } from "vitest";
import { slideFrom } from "./flipList";

const at = (left: number, top: number) => ({ left, top });

describe("slideFrom", () => {
  it("starts from the old place", () => {
    expect(slideFrom(at(0, 200), at(400, 0), 0, 800)).toEqual({ left: -400, top: 200 });
  });

  it("skips new items and items that did not move", () => {
    expect(slideFrom(undefined, at(0, 0), 0, 800)).toBeNull();
    expect(slideFrom(at(10, 10), at(10, 10.4), 0, 800)).toBeNull();
  });

  it("skips items far from the visible part", () => {
    expect(slideFrom(at(0, 5000), at(0, 4800), 0, 800)).toBeNull();
    expect(slideFrom(at(0, 5000), at(0, 4800), 4700, 800)).not.toBeNull();
  });
});
