// d3-force-3d ships no types; only what StatsGraph uses is declared.
declare module "d3-force-3d" {
  export function forceCollide<N>(radius: (node: N) => number): {
    (alpha: number): void;
    iterations(n: number): ReturnType<typeof forceCollide<N>>;
  };
}
