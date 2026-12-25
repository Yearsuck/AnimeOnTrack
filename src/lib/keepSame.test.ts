import { describe, expect, it } from "vitest";
import { keepSame } from "./keepSame";

const row = (id: number, seen: number) => ({ id, seen, genres: ["Action"] });
const key = (r: { id: number }) => r.id;

describe("keepSame", () => {
  it("returns the old list when nothing changed", () => {
    const old = [row(1, 0), row(2, 3)];
    expect(keepSame(old, [row(1, 0), row(2, 3)], key)).toBe(old);
  });
  it("keeps the objects that did not change and takes the new ones", () => {
    const old = [row(1, 0), row(2, 3)];
    const next = [row(1, 0), row(2, 4), row(3, 0)];
    const out = keepSame(old, next, key);
    expect(out[0]).toBe(old[0]);
    expect(out[1]).toBe(next[1]);
    expect(out[2]).toBe(next[2]);
  });
  it("follows the new order and drops what is gone", () => {
    const old = [row(1, 0), row(2, 3), row(3, 1)];
    const out = keepSame(old, [row(3, 1), row(1, 0)], key);
    expect(out).toEqual([row(3, 1), row(1, 0)]);
    expect(out[0]).toBe(old[2]);
    expect(out[1]).toBe(old[0]);
  });
});
