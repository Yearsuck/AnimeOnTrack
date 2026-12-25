let last: Promise<unknown> = Promise.resolve();

/**
 * Calls to the backend that must not overtake each other: each one starts when the one before has
 * ended. Commands run at the same time and wait for the same lock in no particular order, so of two
 * scores picked in a row the first could be the one that stayed.
 */
export function inOrder<T>(call: () => Promise<T>): Promise<T> {
  const mine = last.then(call, call);
  last = mine.catch(() => {});
  return mine;
}
