import type { LibraryImportReport, ListTitle, StarterEntry, StarterSaga } from "../api";
import type { useT } from "../i18n";

/** What a click on a card says about the saga. */
export type StarterMode = "seen" | "watching" | "want";

export interface Pick {
  saga: StarterSaga;
  mode: StarterMode;
  /** Up to which part, counting from 1: the last one seen, or the one being watched. */
  upto: number;
}

export type Picks = ReadonlyMap<number, Pick>;

/** Everything in it is in the user's lists already: nothing left to say. */
export const isMine = (saga: StarterSaga) => saga.entries.every((e) => e.mine !== null);

/** A click: marks the card, changes what it was marked as, or unmarks it. */
export function togglePick(picks: Picks, saga: StarterSaga, mode: StarterMode): Picks {
  const next = new Map(picks);
  const had = next.get(saga.id);
  if (had?.mode === mode) next.delete(saga.id);
  else next.set(saga.id, { saga, mode, upto: had?.upto ?? saga.entries.length });
  return next;
}

export function movePick(picks: Picks, id: number, by: 1 | -1): Picks {
  const pick = picks.get(id);
  if (!pick) return picks;
  const upto = Math.min(pick.saga.entries.length, Math.max(1, pick.upto + by));
  return new Map(picks).set(id, { ...pick, upto });
}

function title(e: StarterEntry, over: Partial<ListTitle>): ListTitle {
  return {
    title: e.title,
    anilist_id: e.id,
    sites: [],
    followed: false,
    watched_externally: false,
    backlog_status: null,
    highest_seen_episode: 0,
    total_episodes: e.episodes,
    last_seen_at: null,
    ...over,
  };
}

/** Up to date: a finished one is seen whole, one still coming out is followed from the next episode. */
const seen = (e: StarterEntry) =>
  e.releasing
    ? title(e, { followed: true, highest_seen_episode: e.aired })
    : title(e, { watched_externally: true, highest_seen_episode: e.episodes ?? 0 });

/** The titles to save. What the user already has is left as it is. */
export function titlesOf(picks: Picks): ListTitle[] {
  return [...picks.values()].flatMap(({ saga, mode, upto }) => {
    const parts = saga.entries.slice(0, upto).map((entry, i) => {
      if (entry.mine !== null) return null;
      if (mode === "seen" || (mode === "watching" && i < upto - 1)) return seen(entry);
      if (mode === "watching") return title(entry, { followed: true });
      return i === 0 ? title(entry, { backlog_status: "want" }) : null;
    });
    return parts.filter((p) => p !== null);
  });
}

export interface ListCounts {
  seen: number;
  watching: number;
  want: number;
  /** Paused or dropped. */
  other: number;
}

export function countTitles(titles: readonly ListTitle[]): ListCounts {
  const counts = { seen: 0, watching: 0, want: 0, other: 0 };
  for (const t of titles) {
    if (t.watch_status) counts.other++;
    else if (t.watched_externally) counts.seen++;
    else if (t.followed) counts.watching++;
    else counts.want++;
  }
  return counts;
}

const NAMED = 5;

/** What to say after saving, with the titles that could not be told apart. */
export function addedMessage(report: LibraryImportReport, t: ReturnType<typeof useT>): string {
  const added = t("starter.saved", { count: report.anime });
  const missing = report.skipped_titles;
  if (missing.length === 0) return added;
  const named = missing.slice(0, NAMED).join(", ") + (missing.length > NAMED ? "…" : "");
  return `${added}. ${t("starter.savedMissing", { count: missing.length, titles: named })}`;
}

/** The text of a list file: MyAnimeList exports it as .xml or .xml.gz. */
export async function readListFile(file: File): Promise<string> {
  const head = new Uint8Array(await file.slice(0, 2).arrayBuffer());
  if (head[0] !== 0x1f || head[1] !== 0x8b) return file.text();
  return new Response(file.stream().pipeThrough(new DecompressionStream("gzip"))).text();
}
