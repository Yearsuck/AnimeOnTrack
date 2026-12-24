import type { ReactNode } from "react";
import { useGradual } from "../lib/useGradual";

/** The poster grid of a long list: the first rows at once, the rest over the next frames. */
export function GradualGrid({ resetKey, children }: { resetKey: string; children: ReactNode[] }) {
  const shown = useGradual(children.length, resetKey);
  return <div className="grid">{shown < children.length ? children.slice(0, shown) : children}</div>;
}
