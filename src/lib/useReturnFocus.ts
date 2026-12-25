import { useLayoutEffect, useRef } from "react";

/**
 * While something covers the screen it is `inert`, which takes the focus from the card that
 * opened it: this gives it back when the screen is uncovered, unless somebody has it by then.
 */
export function useReturnFocus(covered: boolean): void {
  const opener = useRef<HTMLElement | null>(null);
  useLayoutEffect(() => {
    if (covered) {
      opener.current = document.activeElement as HTMLElement | null;
      return;
    }
    const back = opener.current;
    opener.current = null;
    if (back?.isConnected && document.activeElement === document.body) back.focus({ preventScroll: true });
  }, [covered]);
}
