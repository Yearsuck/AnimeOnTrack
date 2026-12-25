import type { Manga } from "../api";

export type Media = "anime" | "manga";

/**
 * What the user just did, once the backend accepted it. The guided tour advances on these.
 * `id` is the row of the series or of the manga.
 */
export type UserAction = { media: Media } & (
  | { kind: "follow"; id: number; followed: boolean; manga?: Manga }
  | { kind: "status"; id: number; status: string | null }
  | { kind: "seen"; id: number; seen: boolean }
  | { kind: "score"; id: number }
  | { kind: "download"; id: number }
);

type Listener = (action: UserAction) => void;
const listeners = new Set<Listener>();

export function onUserAction(listener: Listener): () => void {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

/** Announces the action when `call` succeeds, and hands `call` back untouched. */
export function announce<T>(call: Promise<T>, action: UserAction | ((value: T) => UserAction)): Promise<T> {
  return call.then((value) => {
    const done = typeof action === "function" ? action(value) : action;
    for (const listener of listeners) listener(done);
    return value;
  });
}
