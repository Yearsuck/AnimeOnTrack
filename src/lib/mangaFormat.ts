/** Which flavour of comic a title is, from AniList's country of origin. */
export type MangaFormat = "manga" | "manhwa" | "manhua";

export function mangaFormat(country: string | null | undefined): MangaFormat | null {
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
