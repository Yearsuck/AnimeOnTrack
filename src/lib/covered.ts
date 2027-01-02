/** Whether `element` is on a screen that something else covers, or in a tab that is not shown.
 *  A `window` key listener still fires there: `inert` does not stop it. */
export function isCovered(element: Element | null): boolean {
  return element?.closest("[inert], [hidden]") != null;
}
