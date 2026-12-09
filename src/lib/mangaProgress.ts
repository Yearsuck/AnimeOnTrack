/** Share of chapters read, 0..1 (0 when there are no chapters). */
export function readFraction(read: number, total: number): number {
  if (total <= 0) return 0;
  return Math.min(1, Math.max(0, read / total));
}
