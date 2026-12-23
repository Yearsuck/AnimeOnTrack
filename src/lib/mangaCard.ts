import type { CatalogManga } from "../api";
import type { useT } from "../i18n";
import { mangaFormat } from "./mangaFormat";

type T = ReturnType<typeof useT>;

/** "Manhwa", or undefined when AniList does not say where it is from. */
export function mangaFormatText(t: T, m: { country: string | null; format?: string | null }): string | undefined {
  const kind = mangaFormat(m.country, m.format);
  return kind ? t(`manga.format.${kind}`) : undefined;
}

/** The anime card's meta line for a manga: "139 capítulos · 85%", or "En publicación · 85%" with no count yet. */
export function mangaMetaLine(
  t: T,
  m: Pick<CatalogManga, "chapters" | "status"> & { average_score?: number | null }
): string {
  return [
    m.chapters ? t("mangaCat.chapters", { count: m.chapters }) : m.status === "RELEASING" ? t("mangaCat.releasing") : "",
    m.average_score ? `${m.average_score}%` : "",
  ]
    .filter(Boolean)
    .join(" · ");
}

/** Unix seconds (the date controls) to AniList's `YYYYMMDD`. */
export function fuzzyDate(epoch: number | null): number | null {
  if (epoch === null) return null;
  const d = new Date(epoch * 1000);
  return d.getUTCFullYear() * 10_000 + (d.getUTCMonth() + 1) * 100 + d.getUTCDate();
}
