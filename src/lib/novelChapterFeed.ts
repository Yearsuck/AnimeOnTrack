/** What a pending novel was last loaded for: the app's version and its counter. */
export interface Seen {
  version: number;
  read: number;
}

/**
 * Whether the reload it now needs asks the sources, or `null` when it needs none. The app's
 * Refresh bumps `version`, so that one asks; a counter change only reads.
 */
export function reloadAsks(seen: Seen, now: Seen): boolean | null {
  if (seen.version !== now.version) return true;
  return seen.read !== now.read ? false : null;
}

/**
 * Loads a novel's chapter list and loads it again as its sources answer.
 * `refresh` is whether that load may start a round of requests to the sources.
 */
export function followNovelChapters(
  mangaId: number,
  load: (refresh: boolean) => void,
  listen: (on: (mangaId: number) => void) => Promise<() => void>
): () => void {
  let stopped = false;
  const unlisten = listen((id) => {
    // Only reads: a round announces its end, and one no source answered would start again.
    if (!stopped && id === mangaId) load(false);
  });
  // After the listener is in place, so the end of a quick round is not missed.
  const open = () => {
    if (!stopped) load(true);
  };
  unlisten.then(open, open);
  return () => {
    stopped = true;
    unlisten.then((off) => off()).catch(() => {});
  };
}
