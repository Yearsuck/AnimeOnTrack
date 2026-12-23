/** How the novel reader shows text, and where each chapter was left. Both live in localStorage. */

export interface NovelPrefs {
  /** px */
  fontSize: number;
  /** unitless multiplier */
  lineHeight: number;
  /** characters per line */
  width: number;
}

export const DEFAULT_NOVEL_PREFS: NovelPrefs = { fontSize: 18, lineHeight: 1.7, width: 64 };
export const NOVEL_LIMITS = {
  fontSize: { min: 12, max: 32, step: 1 },
  lineHeight: { min: 1.3, max: 2.2, step: 0.1 },
  width: { min: 40, max: 90, step: 2 },
} as const;

const PREFS_KEY = "aot.novelReaderPrefs";
const SCROLL_KEY = "aot.novelScroll";
const SCROLL_KEEP = 200;

type Store = Pick<Storage, "getItem" | "setItem">;

export function clampPref<K extends keyof NovelPrefs>(key: K, raw: number): number {
  const { min, max, step } = NOVEL_LIMITS[key];
  if (!Number.isFinite(raw)) return DEFAULT_NOVEL_PREFS[key];
  const snapped = Math.round(raw / step) * step;
  return Math.round(Math.min(max, Math.max(min, snapped)) * 100) / 100;
}

function json(store: Store, key: string): Record<string, unknown> {
  try {
    const parsed: unknown = JSON.parse(store.getItem(key) ?? "{}");
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? (parsed as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

export function loadNovelPrefs(store: Store): NovelPrefs {
  const raw = json(store, PREFS_KEY);
  const pick = <K extends keyof NovelPrefs>(key: K): number =>
    typeof raw[key] === "number" ? clampPref(key, raw[key] as number) : DEFAULT_NOVEL_PREFS[key];
  return { fontSize: pick("fontSize"), lineHeight: pick("lineHeight"), width: pick("width") };
}

export function saveNovelPrefs(store: Store, prefs: NovelPrefs): void {
  try {
    store.setItem(PREFS_KEY, JSON.stringify(prefs));
  } catch {
    /* private mode or full storage: the choice lasts for this session only */
  }
}

const LANGUAGE_KEY = "aot.novelLanguage";

/** The language a novel is read in, when the reader picked one. */
export function loadNovelLanguage(store: Store, mangaId: number): string | null {
  const v = json(store, LANGUAGE_KEY)[String(mangaId)];
  return typeof v === "string" ? v : null;
}

export function saveNovelLanguage(store: Store, mangaId: number, language: string): void {
  try {
    store.setItem(LANGUAGE_KEY, JSON.stringify({ ...json(store, LANGUAGE_KEY), [mangaId]: language }));
  } catch {
    /* as above */
  }
}

const scrollKey = (mangaId: number, number: string) => `${mangaId}:${number}`;

/** Where the chapter was left, as a fraction of its scrollable length (stable across font changes). */
export function loadScroll(store: Store, mangaId: number, number: string): number {
  const v = json(store, SCROLL_KEY)[scrollKey(mangaId, number)];
  return typeof v === "number" && Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0;
}

export function saveScroll(store: Store, mangaId: number, number: string, fraction: number): void {
  try {
    const all = json(store, SCROLL_KEY);
    const key = scrollKey(mangaId, number);
    delete all[key]; // re-insert last: insertion order is the recency order
    all[key] = Math.min(1, Math.max(0, Number.isFinite(fraction) ? fraction : 0));
    const keys = Object.keys(all);
    for (const old of keys.slice(0, Math.max(0, keys.length - SCROLL_KEEP))) delete all[old];
    store.setItem(SCROLL_KEY, JSON.stringify(all));
  } catch {
    /* not remembered */
  }
}

/** Scroll position as a 0..1 fraction; 0 when nothing scrolls. */
export function scrollFraction(scrollTop: number, clientHeight: number, scrollHeight: number): number {
  const room = scrollHeight - clientHeight;
  return room > 0 ? Math.min(1, Math.max(0, scrollTop / room)) : 0;
}

/** The text is longer than the screen, so reaching its end is something the reader did. */
export function isScrollable(clientHeight: number, scrollHeight: number): boolean {
  return scrollHeight - clientHeight > 80;
}

export function reachedEnd(scrollTop: number, clientHeight: number, scrollHeight: number): boolean {
  return isScrollable(clientHeight, scrollHeight) && scrollTop + clientHeight >= scrollHeight - 40;
}

const noStore: Store = { getItem: () => null, setItem: () => {} };

/** `localStorage`, or a store that remembers nothing when the browser refuses access to it. */
export function browserStore(): Store {
  try {
    return typeof localStorage === "undefined" ? noStore : localStorage;
  } catch {
    return noStore;
  }
}
