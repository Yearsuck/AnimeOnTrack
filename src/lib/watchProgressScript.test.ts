// The script the viewer windows run in the pages of the sites, with a video in the page itself.
import { describe, expect, it } from "vitest";
import script from "../../src-tauri/src/watch_progress.js?raw";

const PAGE = "https://a.example/ep/9";
const OPENING = { kind: "op", start: 0, end: 90, length: 1400 };

type Fn = (e: unknown) => void;
interface Fake {
  tag: string;
  isConnected: boolean;
  textContent: string;
  look: Record<string, string>;
  children: Fake[];
  style: { setProperty: (k: string, v: string) => void };
  setAttribute: (k: string, v: string) => void;
  addEventListener: () => void;
  animate: () => { cancel: () => void };
  filling: boolean;
  appendChild: (child: Fake) => void;
  remove: () => void;
  parentNode: unknown;
  offsetWidth: number;
  getBoundingClientRect: () => { left: number; right: number; top: number; bottom: number };
}
type Segment = typeof OPENING & { mixed?: boolean };

function openPage(saved: { url: string; t: number; d: number } | null, stored: Record<string, string> = {}, play = false) {
  let now = 1e9;
  const timers: { every: number; next: number; run: () => void }[] = [];
  const listeners: Record<string, Fn[]> = {};
  const video = { currentTime: 0, duration: 1400, paused: false, seeking: false, isConnected: true, currentSrc: "one", src: "", ended: false, pause: () => void (video.paused = true), play: () => void (video.paused = false) };
  const videos = [video];
  const buttons: { offsetWidth: number; click: () => void }[] = [];
  const made: Fake[] = [];
  function element(tag = "button"): Fake {
    const el: Fake = {
      tag,
      isConnected: false,
      textContent: "",
      look: {},
      children: [],
      style: { setProperty: (k, v) => void (el.look[k] = v) },
      setAttribute: () => {},
      addEventListener: () => {},
      filling: false,
      animate: () => ((el.filling = true), { cancel: () => void (el.filling = false) }),
      appendChild: (child) => void el.children.push(child),
      remove: () => void ((el.isConnected = false), (el.parentNode = null)),
      parentNode: null,
      get offsetWidth() {
        return el.isConnected && !(el.parentNode as { drawsNothing?: boolean }).drawsNothing ? 100 : 0;
      },
      getBoundingClientRect: () => ({ left: 100, right: 200, top: 100, bottom: 140 }),
    };
    return el;
  }
  const nothing = element();
  const location = { href: PAGE, hostname: "a.example" };
  const win = {
    location,
    addEventListener: (type: string, f: Fn) => void (listeners[type] ??= []).push(f),
    postMessage: (data: unknown) => listeners.message.forEach((f) => f({ data, source: win })),
  } as Record<string, unknown>;
  win.window = win.top = win;
  const container = (drawsNothing = false) => {
    const el = { drawsNothing, appendChild: (child: Fake) => void ((child.isConnected = true), (child.parentNode = el)) };
    return el;
  };
  const document = {
    fullscreenElement: null as null | ReturnType<typeof container>,
    getElementsByTagName: () => videos,
    querySelectorAll: () => buttons,
    addEventListener: (type: string, f: Fn) => void (listeners[type] ??= []).push(f),
    createElement: (tag: string) => {
      const el = element(tag);
      made.push(el);
      return el;
    },
    createElementNS: (_: string, tag: string) => element(tag),
    documentElement: container(),
  };
  const sessionStorage = {
    getItem: (k: string) => stored[k] ?? null,
    setItem: (k: string, v: string) => void (stored[k] = v),
  };
  const setInterval = (run: () => void, every: number) => void timers.push({ every, next: now + every, run });
  new Function("window", "document", "location", "sessionStorage", "setInterval", "Date", script.replace("__SAVED__", JSON.stringify(saved)).replace("__PLAY__", String(play)))(
    win, document, location, sessionStorage, setInterval, { now: () => now },
  );
  const progress = win.__aotProgress as {
    read: () => { url: string; t: number; choice: string | null } | null;
    end: (shown: string, question: unknown) => void;
    skip: (shown: string, times: unknown) => void;
  };
  return {
    video,
    videos,
    /** The big play buttons of the player. */
    buttons,
    /** The skip button: the first one, outside the card. */
    get button() {
      const inCard = new Set(made.flatMap((el) => el.children));
      return made.find((el) => el.tag === "button" && !inCard.has(el)) ?? nothing;
    },
    /** The question at the end, while it shows. */
    get card() {
      return made.find((el) => el.tag === "div" && el.isConnected);
    },
    get answers() {
      return this.card!.children.filter((el) => el.tag === "button");
    },
    /** Whether the outline of the card is on its way. */
    get counting() {
      return this.card!.children.find((el) => el.tag === "svg")!.children[1].filling;
    },
    ending: (autoFrom: number | null, next: string | null = "10") =>
      progress.end(location.href, {
        number: "9",
        next,
        from: 1300,
        autoFrom,
        labels: { title: "End of {number}", next: "Next episode", seen: "Seen", no: "Not yet" },
      }),
    location,
    stored,
    listeners,
    progress,
    offer: (auto: boolean, segments: Segment[] = [OPENING], checked = true, verified = checked) =>
      progress.skip(location.href, {
        auto,
        segments,
        checked,
        verified,
        labels: { op: "Skip intro", ed: "Skip credits", recap: "", back: "Go back", jump: "Jump" },
      }),
    run(seconds: number) {
      for (const end = now + seconds * 1000; now < end; ) {
        now += 500;
        if (!video.paused) video.currentTime += 0.5;
        for (const t of timers) if (now >= t.next) (t.next += t.every), t.run();
      }
    },
    /** The timers once, with no time in between. */
    tick: () => timers.forEach((t) => t.run()),
    key(target: unknown = {}) {
      const e = { key: "s", target, preventDefault: () => {}, stopImmediatePropagation: () => {} };
      (listeners.keydown ?? []).forEach((f) => f(e));
    },
    click(target?: Fake) {
      this.pointer(target ? [target, this.card] : [this.button], 150);
    },
    /** A click at `x` on what is under the pointer there. Whether the player hears it. */
    pointer(path: unknown[], x: number, held = 0) {
      let heard = false;
      const e = { composedPath: () => path, clientX: x, clientY: 120, preventDefault: () => {}, detail: 0, stopImmediatePropagation: () => void (stopped = true) };
      let stopped = false;
      for (const type of ["pointerdown", "mousedown", "pointerup", "mouseup", "click", "dblclick"]) {
        stopped = false;
        // Only the mouse events count the clicks.
        e.detail = type.startsWith("pointer") ? 0 : 1;
        listeners[type].forEach((f) => f(e));
        if (!stopped) heard = true;
        if (type === "mousedown") now += held;
      }
      return heard;
    },
    fullScreen(drawsNothing = false) {
      document.fullscreenElement = container(drawsNothing);
      listeners.fullscreenchange.forEach((f) => f({}));
      return document.fullscreenElement;
    },
    root: document.documentElement,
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

  it("waits for the times of a video like this one, and offers the rest of what both agree on", () => {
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
    page.run(1);
    expect(page.button.isConnected, "there may be some left").toBe(true);
    page.click();
    expect(page.video.currentTime).toBe(210);
    page.run(1);
    expect(page.button.isConnected).toBe(false);
  });

  it("skips alone only the part that is the opening either way", () => {
    const longer = [{ kind: "op", start: 100, end: 190, length: 1380 }];
    const page = openPage(null);
    page.offer(true, longer);
    page.run(4);
    page.video.currentTime = 105;
    page.run(5);
    expect(page.video.currentTime, "it may still be the story").toBeLessThan(115);
    page.run(12);
    expect(page.video.currentTime).toBeGreaterThanOrEqual(190);
    expect([page.button.textContent, page.button.look.opacity], "what may be left, in sight again").toEqual(["Skip intro (S)", "1"]);
    page.click();
    expect(page.video.currentTime).toBe(210);
    page.run(1);
    expect(page.button.isConnected, "nothing to go back to once the viewer skipped").toBe(false);
  });

  it("goes back after an automatic skip once nothing is left to offer", () => {
    // 5 s longer: 100-190 or 105-195.
    const page = openPage(null);
    page.offer(true, [{ kind: "op", start: 100, end: 190, length: 1395 }]);
    page.run(4);
    page.video.currentTime = 106;
    page.run(4);
    expect(page.video.currentTime).toBeGreaterThanOrEqual(192);
    expect(page.button.textContent).toBe("Go back (S)");
    page.click();
    expect(page.video.currentTime).toBeLessThan(110);
  });

  it("does not skip alone with times that may be of another cut", () => {
    const longer = [{ kind: "op", start: 100, end: 190, length: 1380 }];
    const page = openPage(null);
    page.offer(true, longer, true, false);
    page.run(4);
    page.video.currentTime = 125;
    page.run(5);
    expect(page.video.currentTime).toBeLessThan(140);
    expect(page.button.textContent).toBe("Skip intro (S)");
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

  it("asks over the video at the end, and the app reads the answer", () => {
    const page = openPage(null);
    page.run(4);
    page.ending(null);
    page.run(4);
    expect(page.card, "not the end yet").toBeUndefined();
    page.video.currentTime = 1305;
    page.run(2);
    expect(page.answers.map((b) => b.textContent)).toEqual(["Next episode", "✕"]);
    page.run(30);
    expect([page.counting, page.progress.read()?.choice], "never by itself").toEqual([false, null]);
    page.click(page.answers[0]);
    expect(page.progress.read()).toMatchObject({ choice: "next" });
    expect(page.video.paused).toBe(true);
    page.ending(null);
    page.run(2);
    expect(page.card, "answered").toBeUndefined();
  });

  it("lets the credits with a scene after them be skipped before it asks", () => {
    const credits = [{ kind: "ed", start: 1300, end: 1380, length: 1400 }];
    const open = (auto: boolean, segments = credits) => {
      const page = openPage(null);
      page.run(4);
      page.offer(auto, segments);
      page.ending(null);
      page.video.currentTime = 1305;
      page.run(3);
      return page;
    };
    const byHand = open(false);
    expect([byHand.card, byHand.button.textContent, byHand.button.look.opacity]).toEqual([undefined, "Skip credits (S)", "1"]);
    byHand.click();
    byHand.run(1);
    expect(byHand.video.currentTime).toBeGreaterThanOrEqual(1380);
    expect(byHand.card, "asks over the scene").toBeDefined();
    const alone = open(true);
    expect(alone.video.currentTime).toBeGreaterThanOrEqual(1380);
    expect(alone.card).toBeDefined();
    const last = open(true, [{ ...credits[0], end: 1400 }]);
    expect(last.card, "nothing follows them").toBeDefined();
    expect(open(false, [{ ...credits[0], end: 1393 }]).card, "seven seconds are no scene").toBeDefined();
  });

  it("goes to the next one by itself after a countdown, unless the viewer stops it", () => {
    const page = openPage(null);
    page.run(4);
    page.ending(1330, null);
    page.video.currentTime = 1325;
    page.run(4);
    expect(page.answers.map((b) => b.textContent)).toEqual(["Seen", "✕"]);
    expect(page.counting).toBe(false);
    page.run(4);
    expect([page.counting, page.progress.read()?.choice]).toEqual([true, null]);
    page.run(4);
    expect(page.progress.read()?.choice).toBe("seen");

    const paused = openPage(null);
    paused.run(4);
    paused.ending(1330);
    paused.video.currentTime = 1331;
    paused.run(3);
    paused.video.paused = true;
    paused.run(3);
    paused.video.paused = false;
    paused.run(20);
    expect(paused.progress.read()?.choice).toBeNull();
    expect(paused.counting).toBe(false);
    paused.click(paused.answers[1]);
    expect(paused.progress.read()?.choice).toBe("no");
  });

  it("starts the next episode by itself once, and not after a reload", () => {
    const open = (stored: Record<string, string>, play = true) => {
      const page = openPage(null, stored, play);
      page.video.paused = true;
      page.run(4);
      return page;
    };
    const stored = {};
    const page = open(stored);
    expect(page.video.paused).toBe(false);
    page.run(5);
    page.video.paused = true;
    page.run(10);
    expect(page.video.paused, "paused by the viewer").toBe(true);
    expect(open(stored).video.paused, "loaded again").toBe(true);
    expect(open({}, false).video.paused, "opened by hand").toBe(true);
  });

  it("presses the play button on screen when the video only comes with it", () => {
    const page = openPage(null, {}, true);
    page.videos.length = 0;
    page.video.paused = true;
    const pressed: string[] = [];
    const shown = { offsetWidth: 80, click: () => {
      pressed.push("shown");
      shown.offsetWidth = 0;
      page.videos.push(page.video);
      page.video.paused = false;
    } };
    page.buttons.push({ offsetWidth: 0, click: () => void pressed.push("hidden") }, shown);
    page.run(10);
    expect(pressed).toEqual(["shown"]);
    expect(page.video.paused).toBe(false);
  });

  // Chromium makes what is outside the full screen element inert: clicks go through it.
  it("puts the button and the card inside what is in full screen", () => {
    const page = openPage(null);
    page.offer(false);
    page.run(5);
    expect(page.button.parentNode).toBe(page.root);
    const player = page.fullScreen();
    expect(page.button.parentNode).toBe(player);
    page.click();
    expect(page.video.currentTime).toBeGreaterThanOrEqual(90);
    page.video.currentTime = 1310;
    page.ending(null);
    page.run(3);
    expect(page.card!.parentNode).toBe(player);
  });

  it("takes the click by its place when the video itself is in full screen", () => {
    const page = openPage(null);
    page.offer(false);
    page.run(5);
    page.fullScreen(true);
    expect(page.button.parentNode).toBe(page.root);
    expect(page.pointer([page.video], 300), "beside the button").toBe(true);
    expect(page.video.currentTime).toBeLessThan(90);
    expect(page.pointer([page.video], 150)).toBe(false);
    expect(page.video.currentTime).toBeGreaterThanOrEqual(90);
  });

  it("keeps the second click of a double one from the player", () => {
    const page = openPage(null);
    page.offer(false);
    page.run(5);
    page.click();
    expect(page.button.isConnected).toBe(false);
    expect(page.pointer([page.video], 150)).toBe(false);
    expect(page.pointer([page.video], 300), "somewhere else").toBe(true);
    page.run(1);
    expect(page.pointer([page.video], 150), "later").toBe(true);
  });

  it("swallows a second click that ends late", () => {
    const page = openPage(null);
    page.offer(false);
    page.run(5);
    page.click();
    expect(page.pointer([page.video], 150, 700)).toBe(false);
  });

  it("does not press with a double click the button that comes in its place", () => {
    const page = openPage(null);
    page.offer(true);
    page.run(8);
    expect(page.button.textContent).toContain("Go back");
    page.click();
    page.tick();
    expect(page.button.textContent).toContain("Skip intro");
    page.click();
    expect(page.video.currentTime).toBeLessThan(90);
    page.run(1);
    page.click();
    expect(page.video.currentTime).toBeGreaterThanOrEqual(90);
  });

  it("does not take a click by its place once the button has faded", () => {
    const page = openPage(null);
    page.offer(false);
    page.run(5);
    page.fullScreen(true);
    page.run(14);
    expect(page.button.look["pointer-events"]).toBe("none");
    expect(page.pointer([page.video], 150)).toBe(true);
  });

  it("answers the card by its place over a bare video, and puts it back on leaving", () => {
    const page = openPage(null);
    page.offer(false);
    page.run(5);
    page.video.currentTime = 1310;
    page.ending(null);
    const player = page.fullScreen();
    page.run(3);
    expect(page.card!.parentNode).toBe(player);
    page.fullScreen(true);
    expect(page.card!.parentNode).toBe(page.root);
    expect(page.pointer([page.video], 150)).toBe(false);
    expect(page.progress.read()?.choice).toBe("next");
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
