import { describe, expect, it, vi } from "vitest";
import { oneAtATime } from "./oneAtATime";

describe("oneAtATime", () => {
  it("drops a repeat while the first is running, and only for that key", async () => {
    const guard = oneAtATime<number>();
    let done!: () => void;
    const first = vi.fn(() => new Promise<void>((resolve) => (done = resolve)));
    const other = vi.fn(async () => {});
    const running = guard(1, first);
    await guard(1, first);
    await guard(2, other);
    expect(first).toHaveBeenCalledTimes(1);
    expect(other).toHaveBeenCalledTimes(1);
    done();
    await running;
  });

  it("runs again once the first ended, even in failure", async () => {
    const guard = oneAtATime<number>();
    await expect(guard(1, async () => Promise.reject(new Error("no")))).rejects.toThrow("no");
    const again = vi.fn(async () => {});
    await guard(1, again);
    expect(again).toHaveBeenCalledTimes(1);
  });
});
