import { useT } from "../i18n";
import type { Selection } from "../lib/useSelection";

/** "Select" / "Cancel" of a grid. It stays while cards are being picked, whatever the filters leave. */
export function SelectToggle<T>({
  selection,
  busy,
  className = "btn btn-ghost",
}: {
  selection: Selection<T>;
  busy: boolean;
  className?: string;
}) {
  const t = useT();
  const { selecting, start, end } = selection;
  return (
    <button type="button" className={className} data-select-toggle disabled={busy} onClick={selecting ? end : start}>
      {t(selecting ? "library.cancelSelect" : "library.selectMode")}
    </button>
  );
}
