import { describe, expect, it } from "vitest";
import { es } from "../i18n/catalog/es";
import { en } from "../i18n/catalog/en";
import { ca } from "../i18n/catalog/ca";
import {
  TOURS,
  missingPlace,
  placeCard,
  readTutorialSeen,
  shouldAutoShowTutorial,
  stepBefore,
  stepsOf,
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

const at = (view: string, openId: number | null = null, practiceId: number | null = null): TourState => ({
  view,
  media: "anime",
  openId,
  reading: false,
  practiceId,
});
const step = (id: string) => TOURS.anime.find((s) => s.id === id)!;
const mangaStep = (id: string) => TOURS.manga.find((s) => s.id === id)!;
const inManga = (view: string, more: Partial<TourState> = {}): TourState => ({ ...at(view), media: "manga", ...more });

describe("TOURS", () => {
  it.each(["anime", "manga"] as const)("%s has unique ids and its texts in es, en and ca", (tour) => {
    const steps = TOURS[tour];
    expect(new Set(steps.map((s) => s.id)).size).toBe(steps.length);
    for (const s of steps) {
      for (const key of [s.titleKey, s.bodyKey]) {
        for (const cat of [es, en, ca] as Record<string, string>[]) expect(cat[key], key).toBeTruthy();
      }
    }
  });

  it("goes from following to leaving a show", () => {
    expect(TOURS.anime.map((s) => s.id)).toEqual([
      "welcome", "follow", "pendingTab", "episodes", "sites", "playback", "download", "seen", "openDetail", "drop", "unfollow",
      "library", "catalog", "finish",
    ]);
    expect(TOURS.manga.map((s) => s.id)).toEqual([
      "welcome", "mode", "follow", "pendingTab", "episodes", "read", "reader", "closeReader", "download", "seen", "openDetail",
      "sources", "drop", "unfollow", "finish",
    ]);
  });

  it("asks how to play only where the app has a player", () => {
    expect(stepsOf("anime", true).some((s) => s.playback)).toBe(true);
    expect(stepsOf("anime", false).some((s) => s.playback)).toBe(false);
  });

  it("advances only on the real action", () => {
    const s = at("airing");
    expect(step("follow").doneOn!({ media: "anime", kind: "follow", id: 1, followed: true }, s)).toBe(true);
    expect(step("follow").doneOn!({ media: "anime", kind: "follow", id: 1, followed: false }, s)).toBe(false);
    expect(step("seen").doneOn!({ media: "anime", kind: "seen", id: 1, seen: false }, s)).toBe(false);
    expect(step("drop").doneOn!({ media: "anime", kind: "status", id: 1, status: "dropped" }, s)).toBe(true);
    expect(step("drop").doneOn!({ media: "anime", kind: "status", id: 1, status: "watching" }, s)).toBe(false);
    expect(step("unfollow").doneOn!({ media: "anime", kind: "follow", id: 1, followed: false }, s)).toBe(true);
    expect(step("pendingTab").doneWhen!(at("pending"))).toBe(true);
    expect(step("pendingTab").doneWhen!(at("pending", 4))).toBe(false);
    expect(step("openDetail").doneWhen!(at("pending", 4))).toBe(true);
    expect(mangaStep("mode").doneWhen!(at("catalog"))).toBe(false);
    expect(mangaStep("mode").doneWhen!(inManga("catalog"))).toBe(true);
    expect(mangaStep("read").doneWhen!(inManga("pending", { reading: true }))).toBe(true);
    expect(mangaStep("closeReader").doneWhen!(inManga("pending"))).toBe(true);
    expect(mangaStep("drop").doneOn!({ media: "manga", kind: "status", id: 1, status: "reading" }, at("library"))).toBe(false);
  });

  it("goes back past the steps that are already done", () => {
    const steps = TOURS.anime;
    const index = (id: string) => steps.findIndex((s) => s.id === id);
    expect(stepBefore(steps, index("episodes"), at("pending"))).toBe(index("follow"));
    expect(stepBefore(steps, index("sites"), at("pending"))).toBe(index("episodes"));
    expect(stepBefore(steps, 0, at("pending"))).toBe(0);
  });

  it("rings the followed show first, and any show without one", () => {
    expect(step("seen").targets!(at("pending", null, 7))).toEqual(['[data-series="7"] .check', "[data-series] .check"]);
    expect(step("episodes").targets!(at("pending"))).toEqual(["[data-series]"]);
  });
});

describe("missingPlace", () => {
  it("notices that the user went elsewhere", () => {
    expect(missingPlace(step("seen"), at("library"), "anime")).toBe("view");
    expect(missingPlace(step("seen"), at("pending", 3), "anime")).toBe("view");
    expect(missingPlace(step("seen"), at("pending"), "anime")).toBeNull();
    expect(missingPlace(step("drop"), at("pending"), "anime")).toBe("detail");
    expect(missingPlace(step("drop"), at("library", 3), "anime")).toBeNull();
    expect(missingPlace(step("finish"), at("stats"), "anime")).toBeNull();
  });

  it("notices the other mode, except where it gets changed", () => {
    expect(missingPlace(mangaStep("follow"), at("catalog"), "manga")).toBe("view");
    expect(missingPlace(mangaStep("follow"), inManga("catalog"), "manga")).toBeNull();
    expect(missingPlace(mangaStep("mode"), at("catalog"), "manga")).toBeNull();
    expect(missingPlace(step("seen"), inManga("pending"), "anime")).toBe("view");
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

  it("stays on screen when the element is scrolled out of it", () => {
    for (const y of [-400, 900]) {
      const p = placeCard({ x: 20, y, w: 900, h: 80 }, card, screen);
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
    expect(readTutorialSeen("anime", s)).toBe(false);
    writeTutorialSeen("anime", s);
    expect(s.data.get("aot.tutorial.seen")).toBe("1");
    expect(readTutorialSeen("anime", s)).toBe(true);
    expect(readTutorialSeen("manga", s), "each tour has its own").toBe(false);
  });

  it("survives a failing or missing storage", () => {
    expect(readTutorialSeen("anime", throwingStore)).toBe(false);
    expect(() => writeTutorialSeen("anime", throwingStore)).not.toThrow();
    expect(readTutorialSeen("anime", null)).toBe(false);
    expect(() => writeTutorialSeen("anime", null)).not.toThrow();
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
