import { useEffect, useState } from "react";

/** How long the button waits for the second press. */
const ARMED_MS = 5000;

/**
 * A button that asks before acting, in its own place: the first press turns it into the question
 * and the second one does it. It goes back by itself, on Escape, or when it loses the focus.
 */
export function ConfirmButton({
  label,
  question,
  className,
  disabled,
  onConfirm,
}: {
  label: string;
  question: string;
  className: string;
  disabled?: boolean;
  onConfirm: () => void;
}) {
  // The question it was armed with: if that changes (another selection), it must be asked again.
  const [asked, setAsked] = useState<string | null>(null);
  const armed = asked === question && !disabled;

  useEffect(() => {
    if (asked === null) return;
    const timer = setTimeout(() => setAsked(null), ARMED_MS);
    return () => clearTimeout(timer);
  }, [asked]);

  return (
    <>
      <button
        type="button"
        className={armed ? "btn btn-danger" : className}
        disabled={disabled}
        onBlur={() => setAsked(null)}
        onKeyDown={(e) => {
          // A key held down presses the button again and again.
          if (e.repeat) e.preventDefault();
          if (e.key !== "Escape" || !armed) return;
          e.stopPropagation();
          setAsked(null);
        }}
        onClick={(e) => {
          // The second click of a double click is not an answer.
          if (armed && e.detail < 2) {
            setAsked(null);
            onConfirm();
          } else {
            setAsked(question);
          }
        }}
      >
        {armed ? question : label}
      </button>
      <span className="sr-only" role="status">
        {armed ? question : ""}
      </span>
    </>
  );
}
