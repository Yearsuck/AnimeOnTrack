/** What the user just did, once the backend accepted it. The guided tour advances on these. */
export type UserAction =
  | { kind: "follow"; seriesId: number; followed: boolean }
  | { kind: "status"; seriesId: number; status: string | null }
  | { kind: "seen"; seriesId: number; seen: boolean }
  | { kind: "download"; episodeId: number };

type Listener = (action: UserAction) => void;
const listeners = new Set<Listener>();

export function onUserAction(listener: Listener): () => void {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

/** Announces `action` when `call` succeeds, and hands `call` back untouched. */
export function announce<T>(call: Promise<T>, action: UserAction): Promise<T> {
  return call.then((value) => {
    for (const listener of listeners) listener(action);
    return value;
  });
}
