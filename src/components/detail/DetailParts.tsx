import type { ReactNode } from "react";
import { useT } from "../../i18n";
import { genreLabel } from "../../lib/genreLabel";

/** Name/value facts under the title (status, format, score…). */
export function DetailFacts({ facts }: { facts: { label: string; value: ReactNode }[] }) {
  if (facts.length === 0) return null;
  return (
    <dl className="detail-facts">
      {facts.map((f) => (
        <div key={f.label} className="detail-fact">
          <dt>{f.label}</dt>
          <dd>{f.value}</dd>
        </div>
      ))}
    </dl>
  );
}

export function DetailGenres({ genres }: { genres: string[] }) {
  const t = useT();
  if (genres.length === 0) return null;
  return (
    <div className="detail-genres">
      {genres.map((g) => (
        <span key={g} className="tag">
          {genreLabel(t, g)}
        </span>
      ))}
    </div>
  );
}

/** One chip per state; the current one is filled. */
export function StatusChips<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: { value: T; label: string }[];
  value: T | null;
  onChange: (value: T) => void;
}) {
  return (
    <div className="md-status" role="group" aria-label={label}>
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          aria-pressed={value === o.value}
          className={`md-chip${value === o.value ? " on" : ""}`}
          onClick={() => onChange(o.value)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** The colours of the cover, out of focus, as light behind the top of a title page. */
export function CoverGlow({ src }: { src: string | null }) {
  if (!src) return null;
  return (
    <div className="detail-glow" aria-hidden="true">
      <img key={src} src={src} alt="" />
    </div>
  );
}
