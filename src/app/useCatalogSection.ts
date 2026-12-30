import { useCallback, useEffect, useRef, useState } from "react";
import { CATALOG_SECTIONS, DEFAULT_CATALOG_SECTION, type CatalogSection } from "../lib/catalogSection";
import { tabDirection } from "../lib/slidingIndicator";

/** The part of Catálogo on screen and, for a moment after a switch, the side it slides in from. */
export function useCatalogSection() {
  // Catálogo's active sub-section (Explorar / Descubrir / Listas). Kept here,
  // not in the view, so it survives switching tabs and back.
  const [catalogSection, setCatalogSection] = useState<CatalogSection>(DEFAULT_CATALOG_SECTION);
  // The direction the new content slides from (CSS: [data-sdir]).
  const [sectionDir, setSectionDir] = useState<"fwd" | "back" | null>(null);
  const sectionTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(sectionTimer.current), []);
  // Section switch inside Catálogo: remember which way it moved so the new
  // content can slide in from that side; cleared once the entrance is over.
  function changeSection(next: CatalogSection) {
    if (next === catalogSection) return;
    clearTimeout(sectionTimer.current);
    setSectionDir(tabDirection(CATALOG_SECTIONS, catalogSection, next));
    setCatalogSection(next);
    sectionTimer.current = setTimeout(() => setSectionDir(null), 500);
  }
  const clearSectionDir = useCallback(() => {
    clearTimeout(sectionTimer.current);
    setSectionDir(null);
  }, []);
  return { catalogSection, setCatalogSection, sectionDir, changeSection, clearSectionDir };
}
