// Ranking for the quick search (Ctrl+K). Pure, so it can be tested without a DOM.

/** Lower case, no accents, punctuation as spaces: "Re:ZERO" and "re zero" are the same search. */
export function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

/**
 * How well `title` answers `query` (both folded): 0 = not at all. A title that starts with the
 * query beats one with a word that does, which beats one that only contains its words.
 */
export function matchScore(title: string, query: string): number {
  if (!query) return 0;
  if (title === query) return 5;
  if (title.startsWith(query)) return 4;
  if (` ${title}`.includes(` ${query}`)) return 3;
  const words = query.split(" ");
  const padded = ` ${title}`;
  if (words.every((w) => padded.includes(` ${w}`))) return 2;
  return title.includes(query) ? 1 : 0;
}

/** The best `limit` items for `query`; equal matches keep their order. */
export function bestMatches<T>(items: readonly T[], titleOf: (item: T) => string, query: string, limit: number): T[] {
  const wanted = fold(query);
  return items
    .map((item, index) => ({ item, index, score: matchScore(fold(titleOf(item)), wanted) }))
    .filter((r) => r.score > 0)
    .sort((a, b) => b.score - a.score || a.index - b.index)
    .slice(0, limit)
    .map((r) => r.item);
}

/**
 * What the catalog answered, which is by popularity, with the titles that match best first: "another" is
 * Another before the well-known ones that only have the word. By its best name; nothing is dropped.
 */
export function byMatch<T>(items: readonly T[], titlesOf: (item: T) => (string | null | undefined)[], query: string): T[] {
  const wanted = fold(query);
  const score = (item: T) => Math.max(...titlesOf(item).map((title) => (title ? matchScore(fold(title), wanted) : 0)));
  return items
    .map((item) => ({ item, score: score(item) }))
    .sort((a, b) => b.score - a.score)
    .map((r) => r.item);
}

/** Moves the highlighted row, wrapping at both ends. */
export function moveActive(active: number, delta: 1 | -1, count: number): number {
  return count === 0 ? 0 : (active + delta + count) % count;
}
