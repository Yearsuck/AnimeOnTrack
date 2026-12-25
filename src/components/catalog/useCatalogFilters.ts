import { useCallback, useEffect, useState } from "react";
import {
  activeFilterChips,
  EMPTY_FILTERS,
  isBrowseMode,
  withoutFilter,
  type CatalogFilterState,
  type ChipLabels,
} from "../../views/catalog/browse";
import { useT } from "../../i18n";
import type { createFilterCache } from "../../lib/createFilterCache";
import { useReturnFocus } from "../../lib/useReturnFocus";

export interface CatalogFilterMemory {
  searchInput: string;
  filters: CatalogFilterState;
  drawerOpen: boolean;
}

/**
 * The catalogue's filters (anime and manga): one state object, the debounced search box, the
 * drawer, and the removable chips. `cache` keeps them across tab switches.
 */
export function useCatalogFilters(
  cache: ReturnType<typeof createFilterCache<CatalogFilterMemory>>,
  labels: Omit<ChipLabels, "score" | "date">
) {
  const t = useT();
  const [searchInput, setSearchInput] = useState(() => cache.current?.searchInput ?? "");
  const [filters, setFilters] = useState<CatalogFilterState>(() => cache.current?.filters ?? EMPTY_FILTERS);
  const [drawerOpen, setDrawerOpen] = useState(() => cache.current?.drawerOpen ?? false);
  // Focus moves into the drawer only when the user opens it, not when it is
  // restored open on returning to the tab.
  const [drawerFocus, setDrawerFocus] = useState(false);
  // Closing the drawer gives the focus back to what opened it.
  useReturnFocus(drawerOpen);

  useEffect(() => cache.write({ searchInput, filters, drawerOpen }), [cache, searchInput, filters, drawerOpen]);

  const patch = useCallback((next: Partial<CatalogFilterState>) => setFilters((f) => ({ ...f, ...next })), []);

  // Typing must not fire a query per keystroke.
  useEffect(() => {
    const search = searchInput.trim();
    const timer = setTimeout(() => setFilters((f) => (f.search === search ? f : { ...f, search })), 300);
    return () => clearTimeout(timer);
  }, [searchInput]);

  const toggleGenre = useCallback(
    (g: string) =>
      setFilters((f) => ({
        ...f,
        selectedGenres: f.selectedGenres.includes(g)
          ? f.selectedGenres.filter((x) => x !== g)
          : [...f.selectedGenres, g],
      })),
    []
  );
  const clear = useCallback(() => {
    setSearchInput("");
    setFilters(EMPTY_FILTERS);
  }, []);
  const toggleDrawer = useCallback(() => {
    setDrawerFocus(!drawerOpen);
    setDrawerOpen(!drawerOpen);
  }, [drawerOpen]);

  return {
    searchInput,
    setSearchInput,
    filters,
    patch,
    toggleGenre,
    clear,
    browse: isBrowseMode(filters),
    chips: activeFilterChips(filters, {
      ...labels,
      score: (min, max) =>
        max === null
          ? t("catalog.scoreChipMin", { min: min ?? 0 })
          : t("catalog.scoreChipRange", { min: min ?? 0, max }),
      date: (min, max) =>
        t("catalog.dateChip", {
          from: min !== null ? new Date(min * 1000).getUTCFullYear() : "…",
          to: max !== null ? new Date(max * 1000).getUTCFullYear() : "…",
        }),
    }).map((c) => ({
      id: c.id,
      label: c.label,
      onRemove: () => setFilters((f) => withoutFilter(f, c.key)),
    })),
    drawerOpen,
    drawerFocus,
    toggleDrawer,
    closeDrawer: useCallback(() => setDrawerOpen(false), []),
  };
}
