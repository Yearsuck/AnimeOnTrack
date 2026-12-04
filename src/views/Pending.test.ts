import { describe, it, expect, vi } from "vitest";

// No DOM in this setup, so the component is called as a function with minimal hook
// stubs that honour effect dependency arrays across renders.
const hooks = vi.hoisted(() => ({ deps: [] as unknown[][], index: 0, callbacks: [] as { fn: unknown; deps: unknown[] }[], cbIndex: 0 }));

vi.mock("react", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react")>()),
  useState: (initial: unknown) => [initial, () => {}],
  useCallback: (fn: unknown, deps: unknown[]) => {
    const i = hooks.cbIndex++;
    const prev = hooks.callbacks[i];
    if (!prev || deps.some((d, j) => !Object.is(d, prev.deps[j]))) hooks.callbacks[i] = { fn, deps };
    return hooks.callbacks[i].fn;
  },
  useEffect: (fn: () => void, deps: unknown[]) => {
    const i = hooks.index++;
    const prev = hooks.deps[i];
    hooks.deps[i] = deps;
    if (!prev || deps.some((d, j) => !Object.is(d, prev[j]))) fn();
  },
}));
vi.mock("../i18n", () => ({ useT: () => (key: string) => key }));
vi.mock("../api", () => ({
  getActiveSite: vi.fn(() => Promise.resolve({ id: "animeflv" })),
  listPending: vi.fn(() => Promise.resolve([])),
}));

import { getActiveSite, listPending } from "../api";
import { Pending } from "./Pending";

const onOpenSeries = () => {};
const onChanged = () => {};

function render(refreshSignal: number) {
  hooks.index = 0;
  hooks.cbIndex = 0;
  Pending({ onOpenSeries, onChanged, refreshSignal });
}

describe("Pending fetching", () => {
  // A site switch happens in Settings, where Pending is unmounted, so one fetch per mount is enough.
  it("reads the active site once per mount but reloads the list on every refreshSignal", () => {
    render(0);
    render(1);
    render(2);
    render(2);
    expect(getActiveSite).toHaveBeenCalledTimes(1);
    expect(listPending).toHaveBeenCalledTimes(3);
  });
});
