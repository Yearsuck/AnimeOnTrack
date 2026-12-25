import { useEffect, useRef } from "react";
import { Chip } from "../Chip";
import { useBackLayer } from "../../lib/backStack";
import { useT, type MessageKey } from "../../i18n";
import { DateRangeControl, ScoreRangeControl } from "../filters";
import { genreLabel, genresByLabel } from "../../lib/genreLabel";
import { Icon } from "../Icon";

export interface SelectField {
  label: string;
  /** The "any" choice, value "". */
  any?: string;
  options: { value: string; label: string }[];
  value: string;
  onChange: (value: string) => void;
}

function Select({ field }: { field: SelectField }) {
  return (
    <label className="cat-drawer-field">
      <span className="cat-drawer-legend">{field.label}</span>
      <select className="input" value={field.value} onChange={(e) => field.onChange(e.target.value)}>
        {field.any !== undefined && <option value="">{field.any}</option>}
        {field.options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </label>
  );
}

/**
 * Every filter of the catalogue (anime and manga) in one side panel. Any change applies at
 * once (the grid behind it updates live), so there is no apply button.
 */
export function FilterDrawer({
  statuses,
  status,
  setStatus,
  genres,
  selectedGenres,
  toggleGenre,
  selects,
  minScore,
  maxScore,
  onScoreChange,
  minStartDate,
  maxStartDate,
  onDateChange,
  hide,
  autoFocus,
  onClose,
}: {
  statuses: readonly (readonly [string, MessageKey])[];
  status: string;
  setStatus: (s: string) => void;
  genres: string[];
  selectedGenres: string[];
  toggleGenre: (g: string) => void;
  /** Two of them share a line; a single or third one takes the full width. */
  selects: SelectField[];
  minScore: number | null;
  maxScore: number | null;
  onScoreChange: (min: number | null, max: number | null) => void;
  /** Unix seconds. */
  minStartDate: number | null;
  maxStartDate: number | null;
  onDateChange: (min: number | null, max: number | null) => void;
  /** Leaves out what the user already has. */
  hide: { label: string; title: string; value: boolean; onChange: (v: boolean) => void };
  /** Move focus in on mount: only when the user just opened the drawer. */
  autoFocus: boolean;
  onClose: () => void;
}) {
  const t = useT();
  const closeRef = useRef<HTMLButtonElement>(null);
  useBackLayer(true, onClose);

  useEffect(() => {
    if (autoFocus) closeRef.current?.focus();
    // Mount only: a later prop change must not pull focus back.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <aside
      id="cat-filter-drawer"
      className="cat-drawer"
      aria-label={t("catalog.filters")}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          onClose();
        }
      }}
    >
      <div className="cat-drawer-head">
        <h2 className="cat-drawer-title">{t("catalog.filters")}</h2>
        <div className="spacer" />
        <button
          ref={closeRef}
          type="button"
          className="btn btn-ghost btn-sm"
          onClick={onClose}
          aria-label={t("catalog.filtersClose")}
        >
          <Icon name="close" />
        </button>
      </div>

      <fieldset className="cat-drawer-group">
        <legend className="cat-drawer-legend">{t("filters.statusLabel")}</legend>
        <div className="chip-row">
          {statuses.map(([value, key]) => (
            <Chip
              key={value}
              active={status === value}
              aria-pressed={status === value}
              onClick={() => setStatus(status === value ? "" : value)}
            >
              {t(key)}
            </Chip>
          ))}
        </div>
      </fieldset>

      {genres.length > 0 && (
        <fieldset className="cat-drawer-group">
          <legend className="cat-drawer-legend">{t("catalog.genres")}</legend>
          <div className="chip-row">
            {genresByLabel(t, genres).map((g) => (
              <Chip
                key={g}
                active={selectedGenres.includes(g)}
                aria-pressed={selectedGenres.includes(g)}
                onClick={() => toggleGenre(g)}
              >
                {genreLabel(t, g)}
              </Chip>
            ))}
          </div>
        </fieldset>
      )}

      {selects.length > 1 && (
        <div className="cat-drawer-pair">
          <Select field={selects[0]} />
          <Select field={selects[1]} />
        </div>
      )}
      {(selects.length > 1 ? selects.slice(2) : selects).map((field) => (
        <Select key={field.label} field={field} />
      ))}

      <ScoreRangeControl
        minScore={minScore}
        maxScore={maxScore}
        onChange={onScoreChange}
        label={t("catalog.scoreRangeLabel")}
      />
      <DateRangeControl
        minStartDate={minStartDate}
        maxStartDate={maxStartDate}
        onChange={onDateChange}
        label={t("catalog.dateRangeLabel")}
      />

      <Chip
        className="cat-drawer-hide"
        active={hide.value}
        onClick={() => hide.onChange(!hide.value)}
        aria-pressed={hide.value}
        title={hide.title}
      >
        {hide.value && <Icon name="check" />}
        {hide.label}
      </Chip>
    </aside>
  );
}
