import type { ReactNode } from "react";

/** The bar over a grid while cards are selected: "N seleccionadas" and what to do with them. */
export function BatchBar({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="batch-bar">
      <span className="muted">{label}</span>
      <div className="spacer" />
      {children}
    </div>
  );
}
