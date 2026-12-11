import { describe, it, expect, vi } from "vitest";
import { catchUp, undoCatchUp } from "./catchUp";

const ep = (n: number, series_id = 7) => ({ id: n, series_id, number: String(n) });
const mkApi = (failOn?: number) => {
  const calls: [number, string, boolean, boolean][] = [];
  const setSeenCascade = vi.fn(async (sid: number, number: string, seen: boolean, fromPending = false) => {
    calls.push([sid, number, seen, fromPending]);
    if (failOn !== undefined && calls.length === failOn) throw new Error("boom");
  });
  return { calls, setSeenCascade };
};

describe("catchUp", () => {
  it("marks up to the second-to-last without origin, then only the latest from Pending", async () => {
    const api = mkApi();
    await catchUp([ep(3), ep(4), ep(5)], api.setSeenCascade);
    expect(api.calls).toEqual([
      [7, "4", true, false],
      [7, "5", true, true],
    ]);
  });

  it("does nothing for fewer than two episodes", async () => {
    const api = mkApi();
    await catchUp([ep(3)], api.setSeenCascade);
    expect(api.calls).toEqual([]);
  });

  it("rolls the first step back when the second fails", async () => {
    const api = mkApi(2);
    await expect(catchUp([ep(3), ep(4), ep(5)], api.setSeenCascade)).rejects.toThrow("boom");
    expect(api.calls[api.calls.length - 1]).toEqual([7, "3", false, false]);
  });
});

describe("catchUp step 1 failure", () => {
  it("rolls back when the first step itself fails", async () => {
    const api = mkApi(1);
    await expect(catchUp([ep(3), ep(4), ep(5)], api.setSeenCascade)).rejects.toThrow("boom");
    expect(api.calls).toEqual([
      [7, "4", true, false],
      [7, "3", false, false],
    ]);
  });
});

describe("undoCatchUp", () => {
  const rows = (...seen: number[]) => async () => [1, 2, 3, 4, 5, 6].map((n) => ({ number: String(n), seen: seen.includes(n) }));

  it("unmarks the first pending episode when the catch-up's last is still the highest seen", async () => {
    const api = mkApi();
    const ok = await undoCatchUp([ep(3), ep(4), ep(5)], api.setSeenCascade, rows(1, 2, 3, 4, 5));
    expect(ok).toBe(true);
    expect(api.calls).toEqual([[7, "3", false, false]]);
  });

  it("refuses when a newer episode was marked seen meanwhile", async () => {
    const api = mkApi();
    const ok = await undoCatchUp([ep(3), ep(4), ep(5)], api.setSeenCascade, rows(1, 2, 3, 4, 5, 6));
    expect(ok).toBe(false);
    expect(api.calls).toEqual([]);
  });

  it("checks every series row of a merged group", async () => {
    const api = mkApi();
    const list = vi.fn(async (sid: number) => (sid === 8 ? [{ number: "9", seen: true }] : []));
    const ok = await undoCatchUp([ep(3, 7), ep(4, 8), ep(5, 7)], api.setSeenCascade, list);
    expect(ok).toBe(false);
    expect(list).toHaveBeenCalledTimes(2);
  });
});
