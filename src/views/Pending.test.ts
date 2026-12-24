import { describe, it, expect, vi } from "vitest";

// No DOM in this setup, so the component is called as a function with minimal hook
// stubs that honour effect dependency arrays across renders.
const hooks = vi.hoisted(() => ({ state: [] as unknown[], deps: [] as unknown[][], index: 0, stateIndex: 0, callbacks: [] as { fn: unknown; deps: unknown[] }[], cbIndex: 0 }));

vi.mock("react", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react")>()),
  // `hooks.state` preloads state by declaration order (0: groups, 1: loaded).
  useState: (initial: unknown) => {
    const i = hooks.stateIndex++;
    return [i in hooks.state ? hooks.state[i] : initial, () => {}];
  },
  useRef: (initial: unknown) => ({ current: initial }),
  useSyncExternalStore: (_subscribe: unknown, snapshot: () => unknown) => snapshot(),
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
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock("../i18n", () => ({ useT: () => (key: string, vars?: { count?: number }) => (vars?.count === undefined ? key : `${key}:${vars.count}`) }));
vi.mock("../api", () => ({
  watchPositions: vi.fn(() => Promise.resolve([])),
  getActiveSite: vi.fn(() => Promise.resolve({ id: "animeflv" })),
  listPending: vi.fn(() => Promise.resolve([])),
}));

import { getActiveSite, listPending } from "../api";
import { PendingBlock } from "../components/PendingBlock";
import { Pending } from "./Pending";

const onOpenSeries = () => {};
const onChanged = () => {};
const onCount = () => {};

function render(refreshSignal: number) {
  hooks.index = 0;
  hooks.cbIndex = 0;
  hooks.stateIndex = 0;
  return Pending({ onOpenSeries, onChanged, onCount, refreshSignal });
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

// Every string and number in the element tree. Only the shared block is expanded: the folding
// and catch-up rules live in it.
function texts(node: unknown): string[] {
  if (typeof node === "string" || typeof node === "number") return [String(node)];
  if (Array.isArray(node)) return node.flatMap(texts);
  const el = node as { type?: unknown; props?: { children?: unknown } } | null;
  if (el?.type === PendingBlock) return texts(PendingBlock(el.props as Parameters<typeof PendingBlock>[0]));
  const props = el?.props;
  return props ? texts(props.children) : [];
}

describe("Pending grouped payload", () => {
  const group = (id: number, title: string, numbers: string[]) => ({
    series: { id, title, cover_url: null },
    episodes: numbers.map((number) => ({ id: id * 100 + Number(number), series_id: id, number })),
  });

  it("renders groups in payload order, sums the header count and folds long groups", () => {
    hooks.state = [[group(2, "Second", ["1"]), group(1, "First", ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"])], true];
    const out = texts(render(0));
    hooks.state = [];
    expect(out).toContain("pending.episodesToWatch:11");
    expect(out.indexOf("Second")).toBeLessThan(out.indexOf("First"));
    expect(out).toContain("pending.new:1");
    expect(out).toContain("pending.newPlural:10");
    expect(out).toContain("pending.showMore:2");
    expect(out.filter((s) => s === "common.watch")).toHaveLength(9);
  });

  it("offers catch-up only for series with two or more pending episodes", () => {
    hooks.state = [[group(2, "Solo", ["1"]), group(1, "Many", ["1", "2", "3"])], true];
    const out = texts(render(0));
    hooks.state = [];
    expect(out.filter((s) => s === "pending.catchUp")).toHaveLength(1);
  });
});
