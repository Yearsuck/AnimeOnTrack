import type { Box } from "./flip";

// The cover the user just tapped, so the detail's cover can grow out of it.
// Consumed once; an old tap must not animate a later, unrelated open.
let origin: { box: Box; at: number } | null = null;
const FRESH_MS = 1500;

export function rememberCover(el: Element | null | undefined): void {
  if (!el) return;
  const r = el.getBoundingClientRect();
  origin = { box: { left: r.left, top: r.top, width: r.width, height: r.height }, at: Date.now() };
}

export function takeCoverOrigin(): Box | null {
  const held = origin;
  origin = null;
  return held && Date.now() - held.at < FRESH_MS ? held.box : null;
}
