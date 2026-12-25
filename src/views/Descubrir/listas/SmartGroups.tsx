import { useT } from "../../../i18n";
import { Chip } from "../../../components/Chip";
import type { QuickFilter } from "./types";

export interface SmartGroupsProps {
  quickFilter: QuickFilter;
  onToggleQuickFilter: (qf: QuickFilter) => void;
  /** The lists are not read yet: the counts are not zeros. */
  waiting: boolean;
  counts: {
    airing: number;
    topRated: number;
    short: number;
  };
}

// Quick filters as ordinary filter chips (`.chip-toggle`), with the count in
// the same pill the segmented controls use.
export function SmartGroups({
  quickFilter,
  onToggleQuickFilter,
  counts,
  waiting,
}: SmartGroupsProps) {
  const t = useT();

  const groups: { key: QuickFilter; label: string; count: number }[] = [
    { key: "airing", label: t("discover.listas.smartAiring"), count: counts.airing },
    { key: "top_rated", label: t("discover.listas.smartTopRated"), count: counts.topRated },
    { key: "short", label: t("discover.listas.smartShort"), count: counts.short },
  ];

  return (
    <div className="chip-row" role="toolbar" aria-label={t("discover.listas.quickFiltersAria")}>
      {groups.map((grp) => {
        const active = quickFilter === grp.key;
        return (
          <Chip
            key={grp.key}
            active={active}
            onClick={() => onToggleQuickFilter(grp.key)}
            aria-pressed={active}
          >
            {grp.label}
            <span className={`seg-count${waiting ? " waiting" : ""}`}>{grp.count}</span>
          </Chip>
        );
      })}
    </div>
  );
}
