import type { MessageKey } from "../i18n";

// AniList's names are the values the app stores and filters by, always in
// English. Only what is shown is translated.
const GENRE_KEYS: Record<string, MessageKey> = {
  Action: "genre.action",
  Adventure: "genre.adventure",
  Comedy: "genre.comedy",
  Drama: "genre.drama",
  Ecchi: "genre.ecchi",
  Fantasy: "genre.fantasy",
  Hentai: "genre.hentai",
  Horror: "genre.horror",
  "Mahou Shoujo": "genre.mahouShoujo",
  Mecha: "genre.mecha",
  Music: "genre.music",
  Mystery: "genre.mystery",
  Psychological: "genre.psychological",
  Romance: "genre.romance",
  "Sci-Fi": "genre.sciFi",
  "Slice of Life": "genre.sliceOfLife",
  Sports: "genre.sports",
  Supernatural: "genre.supernatural",
  Thriller: "genre.thriller",
  // Themes the catalog lists among the genres (`distinct_catalog_genres` in Rust).
  Isekai: "genre.isekai",
  Magic: "genre.magic",
  School: "genre.school",
  "Super Power": "genre.superPower",
  "Martial Arts": "genre.martialArts",
  Military: "genre.military",
  Historical: "genre.historical",
  Parody: "genre.parody",
  Space: "genre.space",
  Vampire: "genre.vampire",
  Cyberpunk: "genre.cyberpunk",
  "Time Travel": "genre.timeTravel",
  Reincarnation: "genre.reincarnation",
  "Virtual World": "genre.virtualWorld",
  Cultivation: "genre.cultivation",
  "Post-Apocalyptic": "genre.postApocalyptic",
  Idol: "genre.idol",
  Gore: "genre.gore",
  Mythology: "genre.mythology",
  Detective: "genre.detective",
  Survival: "genre.survival",
  "Video Games": "genre.videoGames",
};

type Translate = (key: MessageKey) => string;

/** The genre in the reader's language; a name that is not AniList's stays as it came. */
export function genreLabel(t: Translate, raw: string): string {
  const key = GENRE_KEYS[raw];
  return key ? t(key) : raw;
}

/** The first `max` genres in one line. */
export function genreLine(t: Translate, genres: string[], max = genres.length): string {
  return genres
    .slice(0, max)
    .map((g) => genreLabel(t, g))
    .join(", ");
}

/** For the lists to pick from: in the alphabetical order of what is read. */
export function genresByLabel(t: Translate, genres: string[]): string[] {
  return [...genres].sort((a, b) => genreLabel(t, a).localeCompare(genreLabel(t, b)));
}
