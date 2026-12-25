// The user's own score (0-10 in half steps) and note, shared by anime and manga.

export const NOTE_MAX = 2000;
/** The char counter appears from this many characters on. */
export const NOTE_COUNTER_FROM = 1800;

/** "8.5", "8" (never "8.0"). */
export function formatScore(score: number): string {
  return Number.isInteger(score) ? String(score) : score.toFixed(1);
}

/** Characters as the backend counts them (code points, not UTF-16 units). */
export function noteLength(note: string): number {
  return Array.from(note).length;
}

/** Empty or blank note is stored as null. */
export function noteToSave(note: string): string | null {
  return note.trim() === "" ? null : note;
}

/** Highest score first, unscored last; `tie` orders equal and missing scores. */
export function byScore<T>(
  score: (x: T) => number | null | undefined,
  tie: (a: T, b: T) => number
): (a: T, b: T) => number {
  return (a, b) => {
    const sa = score(a);
    const sb = score(b);
    if (sa == null && sb == null) return tie(a, b);
    if (sa == null) return 1;
    if (sb == null) return -1;
    return sb - sa || tie(a, b);
  };
}
