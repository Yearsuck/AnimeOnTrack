/**
 * A list read again, with the objects of the rows that did not change. The backend answers new
 * objects every time, so without this every memoized card was drawn again on each reload.
 * The old list itself when nothing changed.
 */
export function keepSame<T>(prev: T[], next: T[], keyOf: (item: T) => number | string): T[] {
  const old = new Map(prev.map((item) => [keyOf(item), item]));
  let same = prev.length === next.length;
  const out = next.map((item, i) => {
    const before = old.get(keyOf(item));
    const kept = before !== undefined && JSON.stringify(before) === JSON.stringify(item) ? before : item;
    if (kept !== prev[i]) same = false;
    return kept;
  });
  return same ? prev : out;
}
