import type { NovelProgress } from "../api";
import type { MessageKey } from "../i18n";

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** True once the counter has reached the AniList total (never when there is no total). */
export function novelDone(p: Pick<NovelProgress, "read" | "total">): boolean {
  return p.total != null && p.read >= p.total;
}

/** "Volume 7 of 23" / "Chapter 120" (no total when AniList has none). */
export function novelProgressText(t: Translate, p: NovelProgress): string {
  const unit = p.unit === "volume" ? "Volume" : "Chapter";
  const key = `manga.novel.progress${unit}${p.total == null ? "NoTotal" : ""}` as MessageKey;
  return t(key, { read: p.read, total: p.total ?? 0 });
}

/** Compact library form: "7/23 volumes". */
export function novelLibraryText(t: Translate, p: NovelProgress): string {
  const unit = p.unit === "volume" ? "Volumes" : "Chapters";
  const key = `manga.novel.library${unit}${p.total == null ? "NoTotal" : ""}` as MessageKey;
  return t(key, { read: p.read, total: p.total ?? 0 });
}

/** A typed value: whole, not negative; anything else is rejected (null). */
export function parseNovelInput(raw: string): number | null {
  const text = raw.trim();
  if (!/^\d{1,6}$/.test(text)) return null;
  return Number(text);
}
