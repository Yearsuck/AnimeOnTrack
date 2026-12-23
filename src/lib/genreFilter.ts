/** Tri-state genre filter (off, must have, must not have) of the anime and manga libraries. */
export interface GenreFilterState {
  included: ReadonlySet<string>;
  excluded: ReadonlySet<string>;
}

export const NO_GENRES: GenreFilterState = { included: new Set(), excluded: new Set() };

export type GenreMark = "neutral" | "include" | "exclude";

export function genreMark(state: GenreFilterState, genre: string): GenreMark {
  if (state.included.has(genre)) return "include";
  return state.excluded.has(genre) ? "exclude" : "neutral";
}

/** The filter as text, to tell two states apart (`JSON.stringify` prints any `Set` as `{}`). */
export function genreKey(state: GenreFilterState): string {
  return `+${[...state.included].join()}-${[...state.excluded].join()}`;
}

/** off -> include -> exclude -> off */
export function cycleGenre(state: GenreFilterState, genre: string): GenreFilterState {
  const included = new Set(state.included);
  const excluded = new Set(state.excluded);
  if (included.delete(genre)) excluded.add(genre);
  else if (!excluded.delete(genre)) included.add(genre);
  return { included, excluded };
}

export function matchesGenres(state: GenreFilterState, genres: readonly string[]): boolean {
  return (
    [...state.included].every((g) => genres.includes(g)) && ![...state.excluded].some((g) => genres.includes(g))
  );
}

export const genreFilterCount = (state: GenreFilterState): number => state.included.size + state.excluded.size;

/** Caps the chip row; a genre in use always stays visible, so it can be turned off. */
export function visibleGenres(all: string[], state: GenreFilterState, showAll: boolean, cap = 12): string[] {
  if (showAll || all.length <= cap) return all;
  const active = all.filter((g) => genreMark(state, g) !== "neutral");
  const rest = all.filter((g) => genreMark(state, g) === "neutral");
  return [...active, ...rest].slice(0, Math.max(cap, active.length));
}
