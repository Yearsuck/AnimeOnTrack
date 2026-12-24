import { describe, it, expect, vi } from "vitest";
import { catchUp } from "./catchUp";

const ep = (n: number, series_id = 7) => ({ id: n, series_id, number: String(n) });
const mkApi = (failOn?: number) => {
  const calls: unknown[][] = [];
  const setSeenCascade = vi.fn(async (sid: number, number: string, seen: boolean, fromPending = false, joins?: number) => {
    calls.push([sid, number, seen, fromPending, joins]);
    if (calls.length === failOn) throw new Error("boom");
    return { undo: joins ?? 41 };
  });
  const undoSeen = vi.fn(async (undo: number) => void calls.push(["undo", undo]));
  return { calls, setSeenCascade, undoSeen };
};

describe("catchUp", () => {
  it("marks up to the second-to-last without origin, then only the latest from Pending, as one undo", async () => {
    const api = mkApi();
    expect(await catchUp([ep(3), ep(4), ep(5)], api.setSeenCascade, api.undoSeen)).toBe(41);
    expect(api.calls).toEqual([
      [7, "4", true, false, undefined],
      [7, "5", true, true, 41],
    ]);
  });

  it("does nothing for fewer than two episodes", async () => {
    const api = mkApi();
    await catchUp([ep(3)], api.setSeenCascade, api.undoSeen);
    expect(api.calls).toEqual([]);
  });

  it("takes the first step back when the second fails", async () => {
    const api = mkApi(2);
    await expect(catchUp([ep(3), ep(4), ep(5)], api.setSeenCascade, api.undoSeen)).rejects.toThrow("boom");
    expect(api.calls[api.calls.length - 1]).toEqual(["undo", 41]);
  });

  it("leaves everything alone when the first step fails", async () => {
    const api = mkApi(1);
    await expect(catchUp([ep(3), ep(4), ep(5)], api.setSeenCascade, api.undoSeen)).rejects.toThrow("boom");
    expect(api.calls).toEqual([[7, "4", true, false, undefined]]);
  });
});
