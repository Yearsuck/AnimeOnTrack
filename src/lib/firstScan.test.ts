import { describe, expect, it, vi } from "vitest";
import { openFirst } from "./firstScan";

describe("openFirst", () => {
  it("tells every attempt but the last that another site follows, and stops at the one that opens", async () => {
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    const calls: [string, boolean][] = [];
    const open = (works: string) => async (site: string, hasFallback: boolean) => {
      calls.push([site, hasFallback]);
      if (site !== works) throw new Error("down");
    };

    expect(await openFirst(["a", "b", "c"], open("b"))).toBe(true);
    expect(calls).toEqual([["a", true], ["b", true]]);

    calls.length = 0;
    expect(await openFirst(["a", "b"], open("none"))).toBe(false);
    expect(calls).toEqual([["a", true], ["b", false]]);
    log.mockRestore();
  });
});
