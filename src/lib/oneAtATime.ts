/** Drops a second call for a key while the first one is still running. */
export function oneAtATime<K>() {
  const busy = new Set<K>();
  return async (key: K, run: () => Promise<unknown>): Promise<void> => {
    if (busy.has(key)) return;
    busy.add(key);
    try {
      await run();
    } finally {
      busy.delete(key);
    }
  };
}
