import { describe, expect, it } from "vitest";
import type { PlayerTimes, SkipSegment } from "../types";
import { actionOf, cardShows, endOf, lacksDecoders, nextIn, rateAfter, resumeAt, skipAt, spanOf } from "./logic";

const seg = (kind: SkipSegment["kind"], start: number, end: number, length = 1420, mixed = false): SkipSegment => ({
  kind, start, end, length, mixed,
});
const times = (...segments: SkipSegment[]): PlayerTimes => ({ segments, verified: true, skip: "button", credits: null, next_from: 1408 });

describe("spanOf", () => {
  it("keeps only the part that is the opening whichever end the difference is at", () => {
    expect(spanOf(seg("op", 90, 180), 1421)).toEqual([90, 180]);
    expect(spanOf(seg("op", 90, 180), 1440)).toEqual([110, 180]);
    expect(spanOf(seg("op", 90, 180), 1400)).toEqual([90, 160]);
    expect(spanOf(seg("op", 90, 180), 1480), "another cut").toBeNull();
  });
});

describe("nextIn", () => {
  it("sends what this player cannot show to the computer's own", () => {
    expect(nextIn({ next_downloaded: true, next_outside: false })).toBe("here");
    expect(nextIn({ next_downloaded: true, next_outside: true })).toBe("outside");
    expect(nextIn({ next_downloaded: false, next_outside: false })).toBe("site");
  });
});

describe("lacksDecoders", () => {
  it("wants both the picture and the sound", () => {
    // What WebKitGTK answers: "" also when only one of the two is missing.
    expect(lacksDecoders((type) => (type.includes("avc1") && type.includes("mp4a") ? "probably" : ""))).toBe(false);
    expect(lacksDecoders((type) => (type.includes("avc1") ? "" : "probably"))).toBe(true);
    expect(lacksDecoders(() => "")).toBe(true);
  });
});

describe("skipAt", () => {
  it("offers a segment while it plays", () => {
    const t = times(seg("op", 90, 180));
    expect(skipAt(t, 1420, 60, false)).toBeNull();
    expect(skipAt(t, 1420, 100, false)).toEqual({ kind: "op", to: 180, mixed: false, sure: true, rest: false });
    expect(skipAt(t, 1420, 178, false), "nothing left to skip").toBeNull();
  });

  it("offers what may be the rest of the opening in a longer or shorter video", () => {
    const t = times(seg("op", 90, 180));
    // 15 s longer: 90-180 or 105-195.
    expect(skipAt(t, 1435, 95, false)).toMatchObject({ to: 180, sure: false });
    expect(skipAt(t, 1435, 110, false)).toMatchObject({ to: 180, sure: true });
    expect(skipAt(t, 1435, 180, false)).toMatchObject({ to: 195, sure: false, rest: true });
    expect(skipAt(t, 1435, 193, false)?.kind, "over").toBeUndefined();
    const unverified = { ...t, verified: false };
    expect(skipAt(unverified, 1435, 110, false), "could be of another cut").toMatchObject({ to: 180, sure: false });
    expect(skipAt(unverified, 1420, 110, false)?.sure).toBe(true);
    // 15 s shorter: 75-165 or 90-180.
    expect(skipAt(t, 1405, 80, false)).toMatchObject({ to: 165, sure: false });
    expect(skipAt(t, 1405, 165, false)).toMatchObject({ to: 180, rest: true });
  });

  it("leaves credits with nothing after them to the question at the end", () => {
    expect(skipAt(times(seg("op", 0, 90), seg("ed", 1330, 1420)), 1420, 1350, false)).toBeNull();
    expect(skipAt(times(seg("op", 0, 90), seg("ed", 1290, 1380)), 1420, 1300, false)?.to).toBe(1380);
  });

  it("offers one jump where nobody has timed the opening", () => {
    expect(skipAt(times(), 1420, 60, false)).toMatchObject({ kind: "jump", to: 145, sure: false });
    expect(skipAt(times(), 1420, 60, true)).toBeNull();
    expect(skipAt(times(), 1420, 700, false)).toBeNull();
    expect(skipAt({ ...times(), skip: "off" }, 1420, 60, false)).toBeNull();
    expect(skipAt(null, 1420, 60, false), "not known yet").toBeNull();
  });
});

describe("cardShows", () => {
  it("waits while credits with a scene after them can be skipped", () => {
    const followed = skipAt(times(seg("ed", 1300, 1380)), 1420, 1305, false);
    expect(cardShows(true, "button", followed, 1420)).toBe(false);
    const last = skipAt(times(seg("ed", 1330, 1420)), 1420, 1350, false);
    expect(cardShows(true, "button", last, 1420), "nothing follows them").toBe(true);
    const almostLast = skipAt(times(seg("ed", 1325, 1412)), 1420, 1330, false);
    expect(almostLast?.kind).toBe("ed");
    expect(cardShows(true, "auto", almostLast, 1420), "the countdown starts with these").toBe(true);
    expect([cardShows(true, "off", null, 1420), cardShows(false, "auto", null, 1420)]).toEqual([false, false]);
  });
});

describe("resumeAt", () => {
  it("goes back a little, and only in the same video", () => {
    expect(resumeAt([700, 1420], 1425)).toBe(695);
    expect(resumeAt([700, 1420], 1500)).toBeNull();
    expect(resumeAt([30, 1420], 1420)).toBeNull();
    expect(resumeAt(null, 1420)).toBeNull();
  });
});

describe("endOf", () => {
  it("is where the credits start, or near the end", () => {
    expect(endOf({ ...times(), credits: 1300 }, 1420)).toBe(1300);
    expect(endOf(null, 1000)).toBe(920);
  });
});

describe("keys", () => {
  const key = (key: string, more = {}) => actionOf({ key, ctrlKey: false, altKey: false, metaKey: false, repeat: false, ...more });
  it("does what players do", () => {
    expect(key(" ")).toEqual({ do: "toggle" });
    expect(key("F")).toEqual({ do: "full" });
    expect(key("5")).toEqual({ do: "go", share: 0.5 });
    expect(key("x")).toBeNull();
    expect(key("s", { ctrlKey: true })).toBeNull();
  });
  it("only goes on with the keys that make sense held down", () => {
    expect(key("ArrowRight", { repeat: true })).toEqual({ do: "seek", by: 5 });
    expect(key("f", { repeat: true })).toBeNull();
  });
  it("moves between the speeds and stops at the ends", () => {
    expect(rateAfter(1, 1)).toBe(1.25);
    expect(rateAfter(2, 1)).toBe(2);
    expect(rateAfter(0.5, -1)).toBe(0.5);
  });
});
