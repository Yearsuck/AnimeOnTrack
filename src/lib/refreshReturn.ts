/** What the user has on screen, as far as a refresh that ends later cares. */
export interface Place {
  view: string;
  /** Which part of the catalog tab. */
  section: string;
  kind: string;
  detail: number | null;
  manga: number | null;
  reading: boolean;
  /** The quick search or the starter list is open. */
  overlay: boolean;
}

/** Whether the user is still where they asked for the refresh. The quick search may have been the
 *  way to ask, so only an overlay that is open now counts. */
export function stillThere(pressed: Place, now: Place): boolean {
  return (
    now.view === pressed.view &&
    now.section === pressed.section &&
    now.kind === pressed.kind &&
    now.detail === pressed.detail &&
    now.manga === pressed.manga &&
    !now.reading &&
    !now.overlay
  );
}
