import { useState, type ReactNode } from "react";
import { useT } from "../../i18n";
import { Reveal } from "../Reveal";
import { SearchField } from "../SearchField";

export interface Option {
  value: string;
  label: string;
}

/** A labelled row of the "Más filtros" panel with a segmented control. */
export function SegRow({
  id,
  label,
  options,
  value,
  onChange,
}: {
  id: string;
  label: string;
  options: Option[];
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <div className="filter-collapsible-row">
      <span className="filter-label" id={id}>
        {label}
      </span>
      <div className="seg" role="group" aria-labelledby={id}>
        {options.map((o) => (
          <button
            key={o.value}
            type="button"
            className={`seg-btn${value === o.value ? " active" : ""}`}
            aria-pressed={value === o.value}
            onClick={() => onChange(o.value)}
          >
            {o.label}
          </button>
        ))}
      </div>
    </div>
  );
}

/**
 * The filter bar of Mi biblioteca, anime and manga: search, status tabs with counts, the
 * main selects, and everything else (`children`) behind "Más filtros" so it never wraps
 * the primary controls onto extra lines.
 */
export function LibraryFilterBar({
  idPrefix,
  query,
  onQuery,
  tabs,
  tab,
  onTab,
  selects,
  moreCount,
  anyActive,
  onClear,
  children,
}: {
  idPrefix: string;
  query: string;
  onQuery: (query: string) => void;
  tabs: (Option & { count: number })[];
  tab: string;
  onTab: (tab: string) => void;
  selects: { label: string; options: Option[]; value: string; onChange: (value: string) => void }[];
  /** Filters in use inside the panel; it starts open when there is one. */
  moreCount: number;
  anyActive: boolean;
  onClear: () => void;
  children: ReactNode;
}) {
  const t = useT();
  const [open, setOpen] = useState(moreCount > 0);
  const panelId = `${idPrefix}-more-filters`;
  return (
    <div className="filter-bar lib-filters">
      <div className="filter-row">
        <SearchField
          id={`${idPrefix}-search`}
          label={t("library.searchAriaLabel")}
          placeholder={t("common.searchPlaceholder")}
          value={query}
          onChange={onQuery}
        />
        <div className="seg lib-tabs" role="group" aria-label={t("library.filterStatus")}>
          {tabs.map((o) => (
            <button
              key={o.value}
              type="button"
              className={`seg-btn${tab === o.value ? " active" : ""}`}
              aria-pressed={tab === o.value}
              onClick={() => onTab(o.value)}
            >
              {o.label}
              <span className="seg-count">{o.count}</span>
            </button>
          ))}
        </div>
        {selects.map((s) => (
          <select
            key={s.label}
            className="input filter-select"
            aria-label={s.label}
            value={s.value}
            onChange={(e) => s.onChange(e.target.value)}
          >
            {s.options.map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </select>
        ))}
        <button
          type="button"
          className={`btn btn-secondary filter-toggle-btn${open ? " active" : ""}`}
          onClick={() => setOpen((v) => !v)}
          aria-expanded={open}
          aria-controls={panelId}
        >
          {open ? t("library.lessFilters") : t("library.moreFilters")}
          {moreCount > 0 && <span className="filter-active-badge">{moreCount}</span>}
        </button>
        {anyActive && (
          <button type="button" className="btn btn-ghost" onClick={onClear}>
            {t("library.clearFilters")}
          </button>
        )}
      </div>
      {open && (
        <Reveal>
          <div className="filter-collapsible-panel" id={panelId}>
            {children}
          </div>
        </Reveal>
      )}
    </div>
  );
}
