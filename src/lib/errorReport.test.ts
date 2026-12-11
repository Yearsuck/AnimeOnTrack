import { describe, expect, it, vi } from "vitest";
import { formatErrorDetails, installGlobalErrorHandlers, isChunkLoadError, markHandled } from "./errorReport";

describe("formatErrorDetails", () => {
  it("includes scope, message and component stack", () => {
    const out = formatErrorDetails("library", new TypeError("boom"), "\n  at Foo");
    expect(out).toContain("screen: library");
    expect(out).toContain("TypeError: boom");
    expect(out).toContain("at Foo");
  });
  it("accepts non-Error throws", () => {
    expect(formatErrorDetails("x", "plain")).toContain("plain");
  });
});

describe("installGlobalErrorHandlers", () => {
  function fakeTarget() {
    const map = new Map<string, (ev: unknown) => void>();
    return {
      map,
      addEventListener: (t: string, l: (ev: unknown) => void) => void map.set(t, l),
      removeEventListener: (t: string) => void map.delete(t),
    };
  }
  it("logs errors and rejections, then uninstalls", () => {
    const t = fakeTarget();
    const sink = vi.fn();
    const off = installGlobalErrorHandlers(t, sink);
    (t.map.get("error") as (e: unknown) => void)({ error: new Error("a") });
    (t.map.get("unhandledrejection") as (e: unknown) => void)({ reason: "r" });
    expect(sink).toHaveBeenCalledTimes(2);
    expect(sink.mock.calls[1]).toEqual(["[unhandledrejection]", "r"]);
    off();
    expect(t.map.size).toBe(0);
  });
});

describe("isChunkLoadError", () => {
  it("detects dynamic import failures only", () => {
    expect(isChunkLoadError(new TypeError("Failed to fetch dynamically imported module: x.js"))).toBe(true);
    expect(isChunkLoadError(new Error("Importing a module script failed."))).toBe(true);
    expect(isChunkLoadError(new Error("undefined is not a function"))).toBe(false);
  });
});

describe("dedupe", () => {
  it("skips errors the boundary already logged", () => {
    const map = new Map<string, (ev: unknown) => void>();
    const t = {
      addEventListener: (k: string, l: (ev: unknown) => void) => void map.set(k, l),
      removeEventListener: () => {},
    };
    const sink = vi.fn();
    installGlobalErrorHandlers(t, sink);
    const err = new Error("x");
    markHandled(err);
    map.get("error")!({ error: err });
    expect(sink).not.toHaveBeenCalled();
    map.get("error")!({ error: new Error("y") });
    expect(sink).toHaveBeenCalledTimes(1);
  });
});
