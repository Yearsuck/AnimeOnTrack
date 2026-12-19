import type { NovelSourceState } from "../api";
import { sourceLabel, type SourceLabel } from "./mangaSources";

/** Same wording logic as manga sources: "not found" only for a source that was really asked. */
export function novelSourceLabel(state: NovelSourceState): SourceLabel {
  return sourceLabel(state);
}
