import { prefersReducedMotion } from "./motion";

/**
 * Fades out an element that is about to be removed; what follows slides into its place afterwards
 * (`useFlipList`). Cancel the returned animation if the removal fails.
 */
export function fadeAway(el: HTMLElement, ms: number): Animation | null {
  if (typeof el.animate !== "function") return null;
  const to = prefersReducedMotion() ? { opacity: 0 } : { opacity: 0, transform: "scale(0.97)" };
  return el.animate([{ opacity: 1 }, to], { duration: ms, easing: "cubic-bezier(0.16, 1, 0.3, 1)", fill: "forwards" });
}
