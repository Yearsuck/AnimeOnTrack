// The script the viewer windows run in the pages of the sites, with a video in the page itself.
import { describe, expect, it } from "vitest";
import script from "../../src-tauri/src/watch_progress.js?raw";

const PAGE = "https://a.example/ep/9";
const OPENING = { kind: "op", start: 0, end: 90, length: 1400 };

type Fn = (e: unknown) => void;
type Segment = typeof OPENING & { mixed?: boolean };

function openPage(saved: { url: string; t: number; d: number } | null, stored: Record<string, string> = {}) {
  let now = 1e9;
  const timers: { every: number; next: number; run: () => void }[] = [];
  const listeners: Record<string, Fn[]> = {};
  const video = { currentTime: 0, duration: 1400, paused: false, seeking: false, isConnected: true, currentSrc: "one", src: "" };
  const videos = [video];
  const button = {
    isConnected: false,
    textContent: "",
    look: {} as Record<string, string>,
    style: { setProperty: (k: string, v: string) => void (button.look[k] = v) },
    remove: () => void (button.isConnected = false),
  };
  const location = { href: PAGE, hostname: "a.example" };
  const win = {
    location,
    addEventListener: (type: string, f: Fn) => void (listeners[type] ??= []).push(f),
    postMessage: (data: unknown) => listeners.message.forEach((f) => f({ data, source: win })),
  } as Record<string, unknown>;
  win.window = win.top = win;
  const document = {
    getElementsByTagName: () => videos,
    addEventListener: () => {},
    createElement: () => button,
    documentElement: { appendChild: () => void (button.isConnected = true) },
  };
  const sessionStorage = {
    getItem: (k: string) => stored[k] ?? null,
    setItem: (k: string, v: string) => void (stored[k] = v),
  };
  const setInterval = (run: () => void, every: number) => void timers.push({ every, next: now + every, run });
  new Function("window", "document", "location", "sessionStorage", "setInterval", "Date", script.replace("__SAVED__", JSON.stringify(saved)))(
    win, document, location, sessionStorage, setInterval, { now: () => now },
  );
  const progress = win.__aotProgress as {
    read: () => { url: string; t: number } | null;
    skip: (shown: string, times: unknown) => void;
  };
  return {
    video,
    videos,
    button,
    location,
    stored,
    listeners,
    progress,
    offer: (auto: boolean, segments: Segment[] = [OPENING], checked = true) =>
      progress.skip(location.href, {
        auto,
        segments,
        checked,
        labels: { op: "Skip intro", ed: "Skip credits", recap: "", back: "Go back", jump: "Jump" },
      }),
    run(seconds: number) {
      for (const end = now + seconds * 1000; now < end; ) {
        now += 500;
        if (!video.paused) video.currentTime += 0.5;
        for (const t of timers) if (now >= t.next) (t.next += t.every), t.run();
      }
    },
    key(target: unknown = {}) {
      const e = { key: "s", target, preventDefault: () => {}, stopImmediatePropagation: () => {} };
      (listeners.keydown ?? []).forEach((f) => f(e));
    },
    click() {
      const e = { composedPath: () => [button], stopImmediatePropagation: () => {} };
      for (const type of ["pointerdown", "click"]) listeners[type].forEach((f) => f(e));
    },
  };
}

describe("the script of the viewer windows", () => {
  it("goes on from the saved minute, and from the newer one after a reload", () => {
    const first = openPage({ url: PAGE, t: 700, d: 1400 });
    first.run(6);
    expect(first.video.currentTime).toBeGreaterThan(694);
    first.run(100);
    const again = openPage({ url: PAGE, t: 700, d: 1400 }, first.stored);
    again.run(6);
    expect(again.video.currentTime).toBeGreaterThan(790);
  });

  it("waits for the play button, which takes some players back to the start", () => {
    const page = openPage({ url: PAGE, t: 700, d: 1400 });
    page.video.paused = true;
    page.run(10);
    expect(page.video.currentTime).toBe(0);
    page.video.paused = false;
    page.run(4);
    expect(page.video.currentTime).toBeGreaterThan(694);
  });

  it("goes on during the credits after a reload, and starts a finished episode over", () => {
    const credits = openPage(null);
    credits.run(4);
    credits.video.currentTime = 1330; // 95 %
    credits.run(10);
    const reload = openPage(null, { ...credits.stored });
    reload.run(6);
    expect(reload.video.currentTime).toBeGreaterThan(1325);
    // Another episode in between: this one was finished.
    const other = openPage(null, { ...credits.stored });
    other.location.href = "https://a.example/ep/10";
    other.progress.read(); // opened, and left before its video played
    const back = openPage(null, { ...other.stored });
    back.run(6);
    expect(back.video.currentTime).toBeLessThan(10);
    // To the very end, and loaded again.
    credits.video.currentTime = 1385;
    credits.run(6);
    const over = openPage(null, credits.stored);
    over.run(6);
    expect(over.video.currentTime).toBeLessThan(10);
  });

  it("does not take the minute of another episode", () => {
    const page = openPage({ url: PAGE, t: 700, d: 1400 });
    page.location.href = "https://a.example/ep/10";
    page.run(6);
    expect(page.video.currentTime).toBeLessThan(10);
    expect(page.progress.read()?.url).toBe("https://a.example/ep/10");
  });

  it("offers to skip the opening and goes to its end on a click", () => {
    const page = openPage(null);
    page.run(3);
    page.offer(false);
    page.run(3);
    expect([page.button.isConnected, page.button.textContent, page.button.look.opacity]).toEqual([true, "Skip intro (S)", "1"]);
    page.run(12);
    expect(page.button.look["pointer-events"], "out of the way after a while").toBe("none");
    page.click();
    expect(page.video.currentTime).toBe(90);
    page.run(1);
    expect(page.button.isConnected).toBe(false);
  });

  it("skips alone once, after going on from the saved minute", () => {
    const resumed = openPage({ url: PAGE, t: 700, d: 1400 });
    resumed.offer(true);
    resumed.run(12);
    expect(resumed.video.currentTime).toBeGreaterThan(694);

    const page = openPage(null);
    page.offer(true);
    page.run(6);
    expect(page.video.currentTime).toBeGreaterThan(90);
    expect(page.button.textContent).toBe("Go back (S)");
    page.click();
    expect(page.video.currentTime, "undone").toBeLessThan(10);
    page.run(12);
    expect(page.video.currentTime, "and not skipped again").toBeLessThan(25);
    page.video.currentTime = 10;
    page.run(4);
    expect(page.video.currentTime, "the viewer went back to see it").toBeLessThan(20);
  });

  it("ignores times of another cut, of the video before, and credits with nothing after them", () => {
    const page = openPage(null);
    page.offer(true, [{ ...OPENING, length: 1500 }]);
    page.run(12);
    expect(page.video.currentTime).toBeLessThan(20);

    const changed = openPage(null);
    changed.offer(false);
    changed.run(5);
    expect(changed.button.isConnected).toBe(true);
    changed.video.currentSrc = "two";
    changed.video.duration = NaN;
    changed.run(1);
    expect(changed.button.isConnected).toBe(false);

    const credits = openPage(null);
    credits.offer(false, [{ kind: "ed", start: 0, end: 1400, length: 1400 }]);
    credits.run(6);
    expect(credits.button.look.opacity, "at most the jump, hidden").toBe("0");
  });

  it("waits for the times of a video like this one, and only skips what both agree on", () => {
    // 20 s longer: the opening is at 100-190 or at 120-210.
    const longer = [{ kind: "op", start: 100, end: 190, length: 1380 }];
    const page = openPage(null);
    page.offer(false, longer, false);
    page.video.currentTime = 125;
    page.run(4);
    expect(page.button.isConnected, "not checked yet").toBe(false);
    page.offer(false, longer);
    page.run(1);
    expect(page.button.isConnected).toBe(true);
    page.click();
    expect(page.video.currentTime).toBe(190);
    page.video.currentTime = 105;
    page.run(1);
    expect(page.button.isConnected, "it may still be the story").toBe(false);
  });

  it("never skips alone an opening with a scene under it", () => {
    const page = openPage(null);
    page.offer(true, [{ ...OPENING, mixed: true }]);
    page.run(10);
    expect(page.video.currentTime).toBeLessThan(20);
    expect(page.button.textContent).toBe("Skip intro (S)");
  });

  it("offers a jump in an episode nobody has timed, only while the pointer moves", () => {
    const page = openPage(null);
    page.offer(true, []);
    page.run(8);
    expect(page.button.look.opacity).toBe("0");
    page.listeners.pointermove.forEach((f) => f({}));
    page.run(1);
    expect([page.button.textContent, page.button.look.opacity]).toEqual(["Jump (S)", "1"]);
    const before = page.video.currentTime;
    page.click();
    expect(page.video.currentTime).toBe(before + 85);
    page.run(2);
    expect(page.button.isConnected, "once").toBe(false);
  });

  it("has a key, which writing does not trigger", () => {
    const page = openPage(null);
    page.offer(false);
    page.run(5);
    page.key({ tagName: "INPUT" });
    expect(page.video.currentTime).toBeLessThan(20);
    page.key();
    expect(page.video.currentTime).toBe(90);
  });

  it("takes the button away with the video, and listens to the pointer once", () => {
    const page = openPage(null);
    page.offer(false);
    page.run(5);
    for (const source of ["two", "three"]) {
      page.video.currentSrc = source;
      page.run(5);
    }
    expect(page.listeners.pointermove).toHaveLength(1);
    page.video.isConnected = false;
    page.videos.length = 0;
    page.run(1);
    expect(page.button.isConnected).toBe(false);
  });
});
