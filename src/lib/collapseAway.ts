import { prefersReducedMotion } from "./motion";

/**
 * Fold an element that is about to be removed, so what follows slides up
 * instead of jumping. Cancel the returned animation if the removal fails.
 */
export function collapseAway(el: HTMLElement, ms: number): Animation | null {
  if (prefersReducedMotion() || typeof el.animate !== "function") return null;
  const style = getComputedStyle(el);
  el.style.overflow = "hidden";
  const anim = el.animate(
    [
      {
        height: `${el.offsetHeight}px`,
        opacity: 1,
        paddingTop: style.paddingTop,
        paddingBottom: style.paddingBottom,
        marginBottom: style.marginBottom,
      },
      { height: "0px", opacity: 0, paddingTop: "0px", paddingBottom: "0px", marginBottom: "0px", borderWidth: "0px" },
    ],
    { duration: ms, easing: "cubic-bezier(0.23, 1, 0.32, 1)", fill: "forwards" }
  );
  anim.oncancel = () => {
    el.style.overflow = "";
  };
  return anim;
}
