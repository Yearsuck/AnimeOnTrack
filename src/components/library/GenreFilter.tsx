import { useState } from "react";
import { useT } from "../../i18n";
import {
  cycleGenre,
  genreFilterCount,
  genreMark,
  NO_GENRES,
  visibleGenres,
  type GenreFilterState,
} from "../../lib/genreFilter";
import { genreLabel, genresByLabel } from "../../lib/genreLabel";

const CAP = 12;

/** Tri-state genre chips under "Más filtros". */
export function GenreFilter({
  id,
  options,
  value,
  onChange,
}: {
  id: string;
  options: string[];
  value: GenreFilterState;
  onChange: (next: GenreFilterState) => void;
}) {
  const t = useT();
  const [showAll, setShowAll] = useState(false);
  if (options.length === 0) return null;
  const shown = visibleGenres(genresByLabel(t, options), value, showAll, CAP);
  const hidden = options.length - shown.length;
  return (
    <div className="filter-group">
      <span className="filter-label" id={id}>
        {t("library.filterGenre")}
      </span>
      <div className="chip-row" role="group" aria-labelledby={id}>
        {shown.map((g) => {
          const mark = genreMark(value, g);
          return (
            <button
              key={g}
              type="button"
              className={`chip-toggle${mark !== "neutral" ? ` active chip-${mark}` : ""}`}
              onClick={() => onChange(cycleGenre(value, g))}
              aria-pressed={mark !== "neutral"}
              aria-label={t("library.genreChipAria", { genre: genreLabel(t, g), state: t(`library.genreState.${mark}`) })}
            >
              {mark !== "neutral" && (
                <span className="chip-state" aria-hidden="true">
                  {mark === "include" ? "+" : "−"}
                </span>
              )}
              {genreLabel(t, g)}
            </button>
          );
        })}
        {hidden > 0 && (
          <button type="button" className="btn btn-sm btn-ghost" onClick={() => setShowAll(true)}>
            {t("library.showMoreGenres", { count: hidden })}
          </button>
        )}
        {showAll && options.length > CAP && (
          <button type="button" className="btn btn-sm btn-ghost" onClick={() => setShowAll(false)}>
            {t("library.showLessGenres")}
          </button>
        )}
        {genreFilterCount(value) > 0 && (
          <button type="button" className="btn btn-sm btn-ghost" onClick={() => onChange(NO_GENRES)}>
            {t("library.clearGenreFilters")}
          </button>
        )}
      </div>
    </div>
  );
}
