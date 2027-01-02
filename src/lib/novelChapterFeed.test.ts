import { describe, expect, it } from "vitest";
import { followNovelChapters, reloadAsks } from "./novelChapterFeed";

/**
 * The backend with a novel no source has: a round gets no answer, so it keeps no
 * throttle stamp, and it still announces its end.
 */
function unansweredTitle() {
  let listener: ((id: number) => void) | null = null;
  let running = false;
  const backend = {
    rounds: 0,
    load(refresh: boolean) {
      // Capped so that a loop fails the test instead of hanging it.
      if (!refresh || running || backend.rounds >= 20) return;
      running = true;
      backend.rounds++;
      setTimeout(() => {
        running = false;
        listener?.(7);
      });
    },
    listen(on: (id: number) => void) {
      return Promise.resolve().then(() => {
        listener = on;
        return () => void (listener = null);
      });
    },
  };
  return backend;
}

const settle = () => new Promise((done) => setTimeout(done, 100));

describe("followNovelChapters", () => {
  it("starts one round on opening and one per manual load, never one per event", async () => {
    const backend = unansweredTitle();
    const stop = followNovelChapters(7, backend.load, backend.listen);
    await settle();
    expect(backend.rounds).toBe(1);
    backend.load(true);
    await settle();
    expect(backend.rounds).toBe(2);
    stop();
  });

  it("hears the end of a round that finishes at once, and nothing after it is stopped", async () => {
    let listener: ((id: number) => void) | null = null;
    const loads: boolean[] = [];
    const stop = followNovelChapters(
      7,
      (refresh) => {
        loads.push(refresh);
        if (refresh) listener?.(7);
      },
      (on) => Promise.resolve().then(() => ((listener = on), () => void (listener = null)))
    );
    await settle();
    expect(loads).toEqual([true, false]);
    stop();

    const late: boolean[] = [];
    followNovelChapters(7, (refresh) => late.push(refresh), () => Promise.resolve(() => {}))();
    await settle();
    expect(late).toEqual([]);
  });
});

describe("reloadAsks", () => {
  const seen = { version: 1, read: 3 };

  it("asks the sources on a version bump, which the app's Refresh makes", () => {
    expect(reloadAsks(seen, { version: 2, read: 3 })).toBe(true);
    expect(reloadAsks(seen, { version: 2, read: 4 })).toBe(true);
  });

  it("only reads when the counter alone moved, and does nothing when nothing did", () => {
    expect(reloadAsks(seen, { version: 1, read: 4 })).toBe(false);
    expect(reloadAsks(seen, { version: 1, read: 3 })).toBeNull();
  });
});
