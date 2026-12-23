import { describe, expect, it } from "vitest";
import { es } from "../i18n/catalog/es";
import { en } from "../i18n/catalog/en";
import { ca } from "../i18n/catalog/ca";
import {
  TUTORIAL_SEEN_KEY,
  TUTORIAL_STEPS,
  clampStep,
  missingPlace,
  placeCard,
  readTutorialSeen,
  shouldAutoShowTutorial,
  writeTutorialSeen,
  type Box,
  type KeyValueStore,
  type TourState,
} from "./tutorial";

function memoryStore(): KeyValueStore & { data: Map<string, string> } {
  const data = new Map<string, string>();
  return { data, getItem: (k) => data.get(k) ?? null, setItem: (k, v) => void data.set(k, v) };
}

const throwingStore: KeyValueStore = {
  getItem() {
    throw new Error("blocked");
  },
  setItem() {
    throw new Error("blocked");
  },
};

const at = (view: string, openSeriesId: number | null = null, practiceId: number | null = null): TourState => ({
  view,
  openSeriesId,
  practiceId,
});
const step = (id: string) => TUTORIAL_STEPS.find((s) => s.id === id)!;

describe("TUTORIAL_STEPS", () => {
  it("has unique ids and its texts in es, en and ca", () => {
    expect(new Set(TUTORIAL_STEPS.map((s) => s.id)).size).toBe(TUTORIAL_STEPS.length);
    for (const s of TUTORIAL_STEPS) {
      for (const key of [s.titleKey, s.bodyKey]) {
        for (const cat of [es, en, ca] as Record<string, string>[]) expect(cat[key], key).toBeTruthy();
      }
    }
  });

  it("goes from following to leaving a show", () => {
    expect(TUTORIAL_STEPS.map((s) => s.id)).toEqual([
      "welcome", "follow", "pendingTab", "episodes", "sites", "download", "seen", "openDetail", "drop", "unfollow",
      "library", "catalog", "finish",
    ]);
  });

  it("advances only on the real action", () => {
    const s = at("airing");
    expect(step("follow").doneOn!({ kind: "follow", seriesId: 1, followed: true }, s)).toBe(true);
    expect(step("follow").doneOn!({ kind: "follow", seriesId: 1, followed: false }, s)).toBe(false);
    expect(step("seen").doneOn!({ kind: "seen", seriesId: 1, seen: false }, s)).toBe(false);
    expect(step("drop").doneOn!({ kind: "status", seriesId: 1, status: "dropped" }, s)).toBe(true);
    expect(step("drop").doneOn!({ kind: "status", seriesId: 1, status: "watching" }, s)).toBe(false);
    expect(step("unfollow").doneOn!({ kind: "follow", seriesId: 1, followed: false }, s)).toBe(true);
    expect(step("pendingTab").doneWhen!(at("pending"))).toBe(true);
    expect(step("pendingTab").doneWhen!(at("pending", 4))).toBe(false);
    expect(step("openDetail").doneWhen!(at("pending", 4))).toBe(true);
  });

  it("rings the followed show first, and any show without one", () => {
    expect(step("seen").targets!(at("pending", null, 7))).toEqual(['[data-series="7"] .check', "[data-series] .check"]);
    expect(step("episodes").targets!(at("pending"))).toEqual(["[data-series]"]);
  });
});

describe("missingPlace", () => {
  it("notices that the user went elsewhere", () => {
    expect(missingPlace(step("seen"), at("library"))).toBe("view");
    expect(missingPlace(step("seen"), at("pending", 3))).toBe("view");
    expect(missingPlace(step("seen"), at("pending"))).toBeNull();
    expect(missingPlace(step("drop"), at("pending"))).toBe("detail");
    expect(missingPlace(step("drop"), at("library", 3))).toBeNull();
    expect(missingPlace(step("finish"), at("stats"))).toBeNull();
  });
});

describe("placeCard", () => {
  const screen = { w: 1000, h: 700 };
  const card = { w: 340, h: 200 };
  const overlaps = (t: Box, p: { x: number; y: number }) =>
    p.x < t.x + t.w && p.x + card.w > t.x && p.y < t.y + t.h && p.y + card.h > t.y;

  it("never covers what has to be pressed", () => {
    const targets: Box[] = [
      { x: 60, y: 5, w: 120, h: 40 },
      { x: 900, y: 640, w: 80, h: 40 },
      { x: 20, y: 60, w: 400, h: 620 },
      { x: 600, y: 60, w: 380, h: 620 },
    ];
    for (const t of targets) {
      const p = placeCard(t, card, screen);
      expect(overlaps(t, p)).toBe(false);
      expect(p.x).toBeGreaterThanOrEqual(0);
      expect(p.x + card.w).toBeLessThanOrEqual(screen.w);
      expect(p.y).toBeGreaterThanOrEqual(0);
      expect(p.y + card.h).toBeLessThanOrEqual(screen.h);
    }
  });

  it("goes to the centre without a target and to the corner when it fills the screen", () => {
    expect(placeCard(null, card, screen)).toEqual({ x: 330, y: 250 });
    expect(placeCard({ x: 0, y: 0, w: 1000, h: 700 }, card, screen)).toEqual({ x: 648, y: 488 });
  });
});

describe("tutorial persistence", () => {
  it("round-trips the marker", () => {
    const s = memoryStore();
    expect(readTutorialSeen(s)).toBe(false);
    writeTutorialSeen(s);
    expect(s.data.get(TUTORIAL_SEEN_KEY)).toBe("1");
    expect(readTutorialSeen(s)).toBe(true);
  });

  it("survives a failing or missing storage", () => {
    expect(readTutorialSeen(throwingStore)).toBe(false);
    expect(() => writeTutorialSeen(throwingStore)).not.toThrow();
    expect(readTutorialSeen(null)).toBe(false);
    expect(() => writeTutorialSeen(null)).not.toThrow();
  });
});

describe("shouldAutoShowTutorial", () => {
  it("shows to anyone who has not seen it, existing users included", () => {
    expect(shouldAutoShowTutorial({ seen: false })).toBe(true);
  });
  it("never shows twice", () => {
    expect(shouldAutoShowTutorial({ seen: true })).toBe(false);
  });
});

describe("clampStep", () => {
  it("stays in range", () => {
    expect(clampStep(-3)).toBe(0);
    expect(clampStep(99)).toBe(TUTORIAL_STEPS.length - 1);
  });
});
