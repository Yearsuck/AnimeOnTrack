import { useT } from "../../i18n";

export type MediaKind = "anime" | "manga";

const KEY = "aot.mediaKind";

export function readKind(): MediaKind {
  try {
    return localStorage.getItem(KEY) === "manga" ? "manga" : "anime";
  } catch {
    return "anime";
  }
}

export function writeKind(kind: MediaKind): void {
  try {
    localStorage.setItem(KEY, kind);
  } catch {
    /* not remembered */
  }
}

export function MediaKindSwitch({ value, onChange }: { value: MediaKind; onChange: (kind: MediaKind) => void }) {
  const t = useT();
  return (
    <div className="seg kind-switch" role="group" aria-label={t("manga.kindAria")}>
      {(["anime", "manga"] as const).map((kind) => (
        <button
          key={kind}
          type="button"
          data-tour={`kind-${kind}`}
          aria-pressed={value === kind}
          className={`seg-btn${value === kind ? " active" : ""}`}
          onClick={() => onChange(kind)}
        >
          {t(kind === "anime" ? "manga.kindAnime" : "manga.kindManga")}
        </button>
      ))}
    </div>
  );
}
