import type { MessageKey } from "../i18n";
import type { UserAction } from "./userActions";

export type TourView = "airing" | "pending" | "library" | "catalog";

export interface TourState {
  view: string;
  /** Series whose detail page is open. */
  openSeriesId: number | null;
  /** The series followed during the tour; every later step uses it. */
  practiceId: number | null;
}

export interface TutorialStep {
  id: string;
  titleKey: MessageKey;
  bodyKey: MessageKey;
  /** Screen the step happens on. */
  view?: TourView;
  /** The step takes the user to `view` itself instead of asking for the click. */
  goes?: boolean;
  /** It happens on the series' detail page. */
  detail?: boolean;
  /** What to ring, best first: the first selector found on screen wins. */
  targets?: (state: TourState) => string[];
  /** The real action that completes the step. Without `doneOn` / `doneWhen`, "Next" does. */
  doneOn?: (action: UserAction, state: TourState) => boolean;
  doneWhen?: (state: TourState) => boolean;
}

/** Selectors inside the practice series' block, else inside the first block of the list. */
const inBlock = (inner: string) => (s: TourState) => [
  ...(s.practiceId === null ? [] : [`[data-series="${s.practiceId}"] ${inner}`.trim()]),
  `[data-series] ${inner}`.trim(),
];
export const OPEN_MENU = ".menu-list[data-state=open]";

export const TUTORIAL_STEPS: readonly TutorialStep[] = [
  { id: "welcome", titleKey: "tutorial.welcome.title", bodyKey: "tutorial.welcome.body" },
  {
    id: "follow",
    titleKey: "tutorial.follow.title",
    bodyKey: "tutorial.follow.body",
    view: "airing",
    goes: true,
    targets: () => [".card .follow-btn:not(.on)"],
    doneOn: (a) => a.kind === "follow" && a.followed,
  },
  {
    id: "pendingTab",
    titleKey: "tutorial.pendingTab.title",
    bodyKey: "tutorial.pendingTab.body",
    targets: () => ['[data-tour="pending"]'],
    doneWhen: (s) => s.view === "pending" && s.openSeriesId === null,
  },
  {
    id: "episodes",
    titleKey: "tutorial.episodes.title",
    bodyKey: "tutorial.episodes.body",
    view: "pending",
    targets: inBlock(""),
  },
  {
    id: "sites",
    titleKey: "tutorial.sites.title",
    bodyKey: "tutorial.sites.body",
    view: "pending",
    targets: (s) => [OPEN_MENU, ...inBlock(".split")(s)],
  },
  {
    id: "download",
    titleKey: "tutorial.download.title",
    bodyKey: "tutorial.download.body",
    view: "pending",
    targets: (s) => [`${OPEN_MENU} [data-item="download"]`, ...inBlock(".split-toggle")(s)],
    doneOn: (a) => a.kind === "download",
  },
  {
    id: "seen",
    titleKey: "tutorial.seen.title",
    bodyKey: "tutorial.seen.body",
    view: "pending",
    targets: inBlock(".check"),
    doneOn: (a) => a.kind === "seen" && a.seen,
  },
  {
    id: "openDetail",
    titleKey: "tutorial.openDetail.title",
    bodyKey: "tutorial.openDetail.body",
    view: "pending",
    targets: inBlock(".pending-head"),
    doneWhen: (s) => s.openSeriesId !== null,
  },
  {
    id: "drop",
    titleKey: "tutorial.drop.title",
    bodyKey: "tutorial.drop.body",
    detail: true,
    targets: () => [".detail-hero .md-status"],
    doneOn: (a) => a.kind === "status" && a.status !== "watching",
  },
  {
    id: "unfollow",
    titleKey: "tutorial.unfollow.title",
    bodyKey: "tutorial.unfollow.body",
    detail: true,
    targets: () => ['[data-tour="unfollow"]'],
    doneOn: (a) => a.kind === "follow" && !a.followed,
  },
  {
    id: "library",
    titleKey: "tutorial.library.title",
    bodyKey: "tutorial.library.body",
    view: "library",
    goes: true,
    targets: () => ['[data-tour="library"]'],
  },
  {
    id: "catalog",
    titleKey: "tutorial.catalog.title",
    bodyKey: "tutorial.catalog.body",
    view: "catalog",
    goes: true,
    targets: () => ['[data-tour="catalog"]'],
  },
  { id: "finish", titleKey: "tutorial.finish.title", bodyKey: "tutorial.finish.body" },
];

/** Where the user has to be for `step`, when they are somewhere else. */
export function missingPlace(step: TutorialStep, s: TourState): "view" | "detail" | null {
  if (step.detail) return s.openSeriesId === null ? "detail" : null;
  if (step.view && (s.view !== step.view || s.openSeriesId !== null)) return "view";
  return null;
}

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

const GAP = 14;
const EDGE = 12;

/**
 * Corner of the card: below the ringed element, else above it, else beside it, and in the
 * bottom right corner when the element fills the screen. Never over what the user must press.
 */
export function placeCard(
  target: Box | null,
  card: { w: number; h: number },
  screen: { w: number; h: number }
): { x: number; y: number } {
  const maxX = Math.max(EDGE, screen.w - card.w - EDGE);
  const maxY = Math.max(EDGE, screen.h - card.h - EDGE);
  if (!target) return { x: Math.max(EDGE, (screen.w - card.w) / 2), y: Math.max(EDGE, (screen.h - card.h) / 2) };
  const x = Math.min(Math.max(EDGE, target.x + target.w / 2 - card.w / 2), maxX);
  const y = Math.min(Math.max(EDGE, target.y), maxY);
  const below = target.y + target.h + GAP;
  if (below <= maxY) return { x, y: below };
  const above = target.y - GAP - card.h;
  if (above >= EDGE) return { x, y: above };
  const right = target.x + target.w + GAP;
  if (right <= maxX) return { x: right, y };
  const left = target.x - GAP - card.w;
  if (left >= EDGE) return { x: left, y };
  return { x: maxX, y: maxY };
}

export const TUTORIAL_SEEN_KEY = "aot.tutorial.seen";

/** Minimal Storage surface so tests can pass a fake (or a throwing one). */
export interface KeyValueStore {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

function defaultStore(): KeyValueStore | null {
  try {
    return localStorage;
  } catch {
    return null;
  }
}

export function readTutorialSeen(store: KeyValueStore | null = defaultStore()): boolean {
  try {
    return store?.getItem(TUTORIAL_SEEN_KEY) === "1";
  } catch {
    return false;
  }
}

export function writeTutorialSeen(store: KeyValueStore | null = defaultStore()): void {
  try {
    store?.setItem(TUTORIAL_SEEN_KEY, "1");
  } catch {
    /* storage unavailable: the tutorial just may show again next first-run */
  }
}

/**
 * Auto-show rule: everyone who has not seen the tutorial yet gets it once,
 * including users who update from a build that predates it. The marker is
 * written when it closes; Ajustes can replay it any time.
 */
export function shouldAutoShowTutorial(opts: { seen: boolean }): boolean {
  return !opts.seen;
}

/** Wait this long after launch so the tutorial never opens over the splash. */
export const TUTORIAL_AFTER_SPLASH_MS = 1700;

export function clampStep(index: number): number {
  return Math.min(Math.max(0, index), TUTORIAL_STEPS.length - 1);
}
