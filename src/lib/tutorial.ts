import type { MessageKey } from "../i18n";
import type { Media, UserAction } from "./userActions";

export type TourView = "airing" | "pending" | "library" | "catalog";

export interface TourState {
  view: string;
  /** Mode the app is in. */
  media: Media;
  /** Title whose detail page is open. */
  openId: number | null;
  /** The manga reader is open. */
  reading: boolean;
  /** The title followed during the tour; every later step uses it. */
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
  /** It happens on the title's detail page. */
  detail?: boolean;
  /** Asks how to play the episodes, which only the desktop windows do. */
  playback?: boolean;
  /** Fine in either mode (it is where the mode gets changed). */
  anyMedia?: boolean;
  /** Only to read: "Next" goes on, even when `doneWhen` could do it too. */
  reads?: boolean;
  /** What to ring, best first: the first selector found on screen wins. */
  targets?: (state: TourState) => string[];
  /** The real action that completes the step. Without `doneOn` / `doneWhen`, "Next" does. */
  doneOn?: (action: UserAction, state: TourState) => boolean;
  doneWhen?: (state: TourState) => boolean;
}

/** Selectors inside the practice title' block, else inside the first block of the list. */
const inBlock = (inner: string) => (s: TourState) => [
  ...(s.practiceId === null ? [] : [`[data-series="${s.practiceId}"] ${inner}`.trim()]),
  `[data-series] ${inner}`.trim(),
];
const atPending = (s: TourState) => s.view === "pending" && s.openId === null;
export const OPEN_MENU = ".menu-list[data-state=open]";

const ANIME_STEPS: readonly TutorialStep[] = [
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
    doneWhen: atPending,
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
  { id: "playback", titleKey: "tutorial.playback.title", bodyKey: "tutorial.playback.body", playback: true },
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
    doneWhen: (s) => s.openId !== null,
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

const MANGA_STEPS: readonly TutorialStep[] = [
  { id: "welcome", titleKey: "tutorial.manga.welcome.title", bodyKey: "tutorial.manga.welcome.body" },
  {
    id: "mode",
    titleKey: "tutorial.manga.mode.title",
    bodyKey: "tutorial.manga.mode.body",
    view: "catalog",
    goes: true,
    anyMedia: true,
    targets: () => ['[data-tour="kind-manga"]'],
    doneWhen: (s) => s.media === "manga",
  },
  {
    id: "follow",
    titleKey: "tutorial.manga.follow.title",
    bodyKey: "tutorial.manga.follow.body",
    view: "catalog",
    goes: true,
    // Already following the featured one: ring the list to pick another from.
    targets: () => [".cat-hero-actions .btn-primary:not(:disabled)", ".cat-hero-rail"],
    doneOn: (a) => a.kind === "follow" && a.followed,
  },
  {
    id: "pendingTab",
    titleKey: "tutorial.manga.pendingTab.title",
    bodyKey: "tutorial.manga.pendingTab.body",
    targets: () => ['[data-tour="pending"]'],
    doneWhen: atPending,
  },
  {
    id: "episodes",
    titleKey: "tutorial.manga.episodes.title",
    bodyKey: "tutorial.manga.episodes.body",
    view: "pending",
    targets: inBlock(""),
  },
  {
    id: "read",
    titleKey: "tutorial.manga.read.title",
    bodyKey: "tutorial.manga.read.body",
    view: "pending",
    targets: inBlock(".ep-actions .btn"),
    doneWhen: (s) => s.reading,
  },
  {
    id: "reader",
    titleKey: "tutorial.manga.reader.title",
    bodyKey: "tutorial.manga.reader.body",
    targets: () => [".reader-top:not(.reader-hidden) [aria-expanded]"],
    reads: true,
    doneWhen: (s) => !s.reading,
  },
  {
    id: "closeReader",
    titleKey: "tutorial.manga.closeReader.title",
    bodyKey: "tutorial.manga.closeReader.body",
    targets: () => [".reader-top:not(.reader-hidden) .btn"],
    doneWhen: (s) => !s.reading,
  },
  {
    id: "download",
    titleKey: "tutorial.download.title",
    bodyKey: "tutorial.manga.download.body",
    view: "pending",
    targets: (s) => [`${OPEN_MENU} [data-item="download"]`, ...inBlock(".split-toggle")(s)],
    doneOn: (a) => a.kind === "download",
  },
  {
    id: "seen",
    titleKey: "tutorial.manga.seen.title",
    bodyKey: "tutorial.manga.seen.body",
    view: "pending",
    targets: inBlock(".check"),
    doneOn: (a) => a.kind === "seen" && a.seen,
  },
  {
    id: "openDetail",
    titleKey: "tutorial.openDetail.title",
    bodyKey: "tutorial.manga.openDetail.body",
    view: "pending",
    targets: inBlock(".pending-head"),
    doneWhen: (s) => s.openId !== null,
  },
  {
    id: "sources",
    titleKey: "tutorial.manga.sources.title",
    bodyKey: "tutorial.manga.sources.body",
    detail: true,
    targets: () => ['[data-tour="manga-sources"]'],
  },
  {
    id: "drop",
    titleKey: "tutorial.drop.title",
    bodyKey: "tutorial.manga.drop.body",
    detail: true,
    targets: () => [".detail-hero .md-status"],
    doneOn: (a) => a.kind === "status" && a.status !== "reading",
  },
  {
    id: "unfollow",
    titleKey: "tutorial.manga.unfollow.title",
    bodyKey: "tutorial.manga.unfollow.body",
    detail: true,
    targets: () => ['[data-tour="unfollow"]'],
    doneOn: (a) => a.kind === "follow" && !a.followed,
  },
  { id: "finish", titleKey: "tutorial.finish.title", bodyKey: "tutorial.manga.finish.body" },
];

export const TOURS: Record<Media, readonly TutorialStep[]> = { anime: ANIME_STEPS, manga: MANGA_STEPS };

/** The steps of a tour on this kind of device. */
export function stepsOf(tour: Media, desktop: boolean): readonly TutorialStep[] {
  return desktop ? TOURS[tour] : TOURS[tour].filter((s) => !s.playback);
}

/** Where the user has to be for `step`, when they are somewhere else. */
export function missingPlace(step: TutorialStep, s: TourState, tour: Media): "view" | "detail" | null {
  if (step.detail) return s.openId === null ? "detail" : null;
  if (!step.view) return null;
  if (s.view !== step.view || s.openId !== null || (s.media !== tour && !step.anyMedia)) return "view";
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
  if (below <= maxY) return { x, y: Math.max(EDGE, below) };
  const above = target.y - GAP - card.h;
  if (above >= EDGE) return { x, y: Math.min(above, maxY) };
  const right = target.x + target.w + GAP;
  if (right <= maxX) return { x: right, y };
  const left = target.x - GAP - card.w;
  if (left >= EDGE) return { x: left, y };
  return { x: maxX, y: maxY };
}

/** The step before `index`, past those that would complete themselves right away. */
export function stepBefore(steps: readonly TutorialStep[], index: number, s: TourState): number {
  let i = index - 1;
  while (i > 0 && steps[i].doneWhen?.(s)) i--;
  return Math.max(0, i);
}

const SEEN_KEYS: Record<Media, string> = { anime: "aot.tutorial.seen", manga: "aot.tutorial.manga.seen" };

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

export function readTutorialSeen(tour: Media, store: KeyValueStore | null = defaultStore()): boolean {
  try {
    return store?.getItem(SEEN_KEYS[tour]) === "1";
  } catch {
    return false;
  }
}

export function writeTutorialSeen(tour: Media, store: KeyValueStore | null = defaultStore()): void {
  try {
    store?.setItem(SEEN_KEYS[tour], "1");
  } catch {
    /* storage unavailable: the tutorial just may show again next first-run */
  }
}

/**
 * Auto-show rule: everyone who has not seen the tutorial yet gets it once,
 * including users who update from a build that predates it. The marker is
 * written when it closes; Ajustes can replay it any time. The manga tour follows
 * the same rule the first time the user switches to manga.
 */
export function shouldAutoShowTutorial(opts: { seen: boolean }): boolean {
  return !opts.seen;
}

/** Wait this long after launch so the tutorial never opens over the splash. */
export const TUTORIAL_AFTER_SPLASH_MS = 1700;
