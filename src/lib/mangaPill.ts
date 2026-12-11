import type { MangaLibraryItem, NovelProgress } from "../api";

export interface MangaPill {
  kind: "chapter" | "volume";
  number: string;
}

/**
 * The "Cap N" / "Vol N" pill of a library card: the chapter the reader is on
 * (the next one to read), or for a novel its counter in the unit it uses.
 * Null when nothing is read or known yet.
 */
export function mangaPill(item: Pick<MangaLibraryItem, "next_number">, novel?: NovelProgress | null): MangaPill | null {
  if (novel) {
    if (novel.read <= 0) return null;
    return { kind: novel.unit === "volume" ? "volume" : "chapter", number: String(novel.read) };
  }
  return item.next_number ? { kind: "chapter", number: item.next_number } : null;
}

/** Real counts for a ProgressTrack (never the 0..1 fraction): max 0 means no known total. */
export function mangaProgressCounts(
  item: Pick<MangaLibraryItem, "read_count" | "total">,
  novel?: NovelProgress | null
): { value: number; max: number } {
  if (novel) return novel.total == null ? { value: 0, max: 0 } : { value: novel.read, max: novel.total };
  return { value: item.read_count, max: item.total };
}
