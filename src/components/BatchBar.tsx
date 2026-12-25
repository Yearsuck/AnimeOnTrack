import type { ReactNode } from "react";

/**
 * The bar of a grid whose cards are being selected: "N seleccionadas" and what to do with them.
 * It goes before the grid in the document (the keyboard reaches it first) and is pinned under it,
 * inside a `.select-stack`, so that neither showing it nor picking a card moves a poster.
 */
export function BatchBar({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="batch-bar batch-bar-bottom">
      <span className="muted">{label}</span>
      <div className="spacer" />
      {children}
    </div>
  );
}
