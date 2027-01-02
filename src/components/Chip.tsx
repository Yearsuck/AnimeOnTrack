import type { ButtonHTMLAttributes } from "react";

interface ChipProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "type"> {
  /** Adds the `active` class and `aria-pressed` (selected state). */
  active?: boolean;
}

/**
 * Toggle chip: a `<button type="button" class="chip-toggle [extra] [active]">`.
 * Everything else (disabled, title, onClick...) passes through.
 */
export function Chip({ active, className, children, ...rest }: ChipProps) {
  return (
    <button
      type="button"
      className={`chip-toggle${className ? ` ${className}` : ""}${active ? " active" : ""}`}
      aria-pressed={active}
      {...rest}
    >
      {children}
    </button>
  );
}
