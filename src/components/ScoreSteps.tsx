import { useState } from "react";
import { useT } from "../i18n";
import { formatScore } from "../lib/userScore";
import "../styles/score-steps.css";

const TENS = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

/**
 * A score from 1 to 10 as ten bars, whole or by halves. The arrows walk through them; the bars under the
 * pointer light up before pressing.
 */
export function ScoreSteps({
  name,
  value,
  onChange,
  halves = false,
  disabled,
}: {
  /** Of the radio group: one per place it shows in. */
  name: string;
  value: number | null;
  onChange: (value: number) => void;
  halves?: boolean;
  disabled?: boolean;
}) {
  const t = useT();
  const [over, setOver] = useState<number | null>(null);
  const chosen = over ?? value;
  const shown = chosen ?? 0;
  return (
    <fieldset className={`steps${over === null ? "" : " aiming"}`} disabled={disabled} onMouseLeave={() => setOver(null)}>
      <legend>
        {t("score.label")}
        {chosen !== null && <strong>{formatScore(chosen)}</strong>}
      </legend>
      <div className="steps-bars">
        {TENS.map((n) => (
          <span key={n} className="steps-bar">
            {(halves ? [n - 0.5, n] : [n]).map((step) => (
              <label key={step} onMouseEnter={() => setOver(step)}>
                <input
                  type="radio"
                  name={name}
                  aria-label={formatScore(step)}
                  checked={value === step}
                  onChange={() => {
                    setOver(null);
                    onChange(step);
                  }}
                />
              </label>
            ))}
            <span className={`steps-fill${shown >= n ? " full" : shown === n - 0.5 ? " half" : ""}`} aria-hidden="true" />
          </span>
        ))}
      </div>
    </fieldset>
  );
}
