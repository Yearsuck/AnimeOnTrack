/** Text a user can paste into a bug report for a crashed screen. */
export function formatErrorDetails(
  scope: string,
  error: unknown,
  componentStack?: string | null,
): string {
  const e = error instanceof Error ? error : new Error(String(error));
  const lines = [`screen: ${scope}`, `error: ${e.name}: ${e.message}`];
  if (e.stack) lines.push(`stack:\n${e.stack}`);
  if (componentStack) lines.push(`component stack:${componentStack}`);
  return lines.join("\n");
}

const CHUNK_ERROR =
  /Failed to fetch dynamically imported module|error loading dynamically imported module|Importing a module script failed|ChunkLoadError|Loading chunk .* failed/i;

/** A failed dynamic import: React.lazy caches the rejection, so only a page reload recovers. */
export function isChunkLoadError(error: unknown): boolean {
  const e = error as { name?: string; message?: string } | null;
  return CHUNK_ERROR.test(`${e?.name ?? ""} ${e?.message ?? String(error)}`);
}

const handled = new WeakSet<object>();
/** Marks an error the boundary already logged, so the global handler skips it. */
export function markHandled(error: unknown): void {
  if (error && typeof error === "object") handled.add(error);
}
export function wasHandled(error: unknown): boolean {
  return Boolean(error) && typeof error === "object" && handled.has(error as object);
}

interface ErrorTarget {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  addEventListener(type: string, listener: (ev: any) => void): void;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  removeEventListener(type: string, listener: (ev: any) => void): void;
}

/**
 * Logs uncaught errors and rejected promises. There is no frontend-to-file-log command,
 * so console.error is the sink (the panic hook covers Rust side only).
 * Returns the uninstall function.
 */
export function installGlobalErrorHandlers(
  target: ErrorTarget = window,
  sink: (...args: unknown[]) => void = console.error,
): () => void {
  const onError = (ev: { error?: unknown; message?: string }) => {
    if (!wasHandled(ev.error)) sink("[uncaught]", ev.error ?? ev.message);
  };
  const onRejection = (ev: { reason?: unknown }) => {
    if (!wasHandled(ev.reason)) sink("[unhandledrejection]", ev.reason);
  };
  target.addEventListener("error", onError);
  target.addEventListener("unhandledrejection", onRejection);
  return () => {
    target.removeEventListener("error", onError);
    target.removeEventListener("unhandledrejection", onRejection);
  };
}
