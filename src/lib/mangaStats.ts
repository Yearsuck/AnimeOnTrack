import type { MessageKey } from "../i18n";

const LOW = Math.log10(100);
const HIGH = Math.log10(300_000);

/** Where an AniList reader count sits on the popularity meter (0-100), on a log scale. */
export function popularityPercent(readers: number): number {
  if (!(readers > 0)) return 0;
  return Math.min(100, Math.max(0, ((Math.log10(readers) - LOW) / (HIGH - LOW)) * 100));
}

const KIND_LABELS: Record<string, MessageKey> = {
  MANGA: "manga.format.manga",
  MANHWA: "manga.format.manhwa",
  MANHUA: "manga.format.manhua",
  NOVEL: "manga.format.novel",
  ONE_SHOT: "mangaStats.kindOneShot",
};

/** The label of a title kind as `Db::manga_stats` names it. */
export function kindLabel(kind: string): MessageKey {
  return KIND_LABELS[kind] ?? "stats.graphKindOther";
}

/** Sums what a set of graph titles amounts to: chapters and, apart, novel volumes. */
export function amountRead(titles: { chapters: number; volumes: number }[]): { chapters: number; volumes: number } {
  return titles.reduce(
    (sum, x) => ({ chapters: sum.chapters + x.chapters, volumes: sum.volumes + x.volumes }),
    { chapters: 0, volumes: 0 }
  );
}
