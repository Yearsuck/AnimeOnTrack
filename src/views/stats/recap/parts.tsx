import { useEffect, useState, type CSSProperties, type ReactNode } from "react";
import { useFormatNumber } from "../../../lib/formatNumber";
import { prefersReducedMotion } from "../../../lib/motion";
import { resolveCoverUrl, useCoverFailure } from "../../../lib/posterFallback";

const COUNT_MS = 1400;

/** The order things come in: `--i` times a short step. */
export const step = (i: number) => ({ "--i": i }) as CSSProperties;

/** Bars whose height or width is a share of the biggest. */
export const share = (n: number, max: number) => ({ "--share": max > 0 ? n / max : 0 }) as CSSProperties;

/** Counts up from zero once, when its page opens. */
export function Count({ value }: { value: number }) {
  const format = useFormatNumber();
  const [shown, setShown] = useState(() => (prefersReducedMotion() ? value : 0));
  useEffect(() => {
    if (prefersReducedMotion()) return;
    let frame = 0;
    const start = performance.now();
    const tick = (now: number) => {
      const left = 1 - Math.min(1, (now - start) / COUNT_MS);
      setShown(Math.round(value * (1 - left ** 4)));
      if (left > 0) frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [value]);
  return (
    <>
      <span aria-hidden="true">{format(shown)}</span>
      <span className="sr-only">{format(value)}</span>
    </>
  );
}

export function Cover({ url, className, i }: { url: string | null; className: string; i?: number }) {
  const src = resolveCoverUrl(url);
  const [failed, markFailed] = useCoverFailure(url);
  return (
    <span className={className} style={i === undefined ? undefined : step(i)}>
      {src && !failed && <img src={src} alt="" onError={markFailed} />}
    </span>
  );
}

export function Lead({ children, i = 0 }: { children: ReactNode; i?: number }) {
  return (
    <p className="recap-lead" style={step(i)}>
      {children}
    </p>
  );
}

export function Text({ children, i }: { children: ReactNode; i: number }) {
  return (
    <p className="recap-text" style={step(i)}>
      {children}
    </p>
  );
}

/** Figures in a row; the ones at zero are left out. */
export function Figures({ items, i }: { items: [number, string][]; i: number }) {
  const format = useFormatNumber();
  const told = items.filter(([value]) => value > 0);
  if (told.length === 0) return null;
  return (
    <dl className="recap-figures" style={step(i)}>
      {told.map(([value, label]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{format(value)}</dd>
        </div>
      ))}
    </dl>
  );
}
