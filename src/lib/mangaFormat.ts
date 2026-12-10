/** Which flavour a title is: AniList's "NOVEL" format, else its country of origin. */
export type MangaFormat = "manga" | "manhwa" | "manhua" | "novel";

export function mangaFormat(country: string | null | undefined, format?: string | null): MangaFormat | null {
  if (format?.toUpperCase() === "NOVEL") return "novel";
  switch (country?.toUpperCase()) {
    case "JP":
      return "manga";
    case "KR":
      return "manhwa";
    case "CN":
    case "TW":
      return "manhua";
    default:
      return null;
  }
}
