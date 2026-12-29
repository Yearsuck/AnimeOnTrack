import type { MessageKey } from "../i18n";

/** The tags `pair::PairError` sends (`src-tauri/src/pair/mod.rs`), and the words for each. */
const REASONS: Record<string, MessageKey> = {
  "pair:offline": "pair.offline",
  "pair:not-found": "pair.notFound",
  "pair:wrong-code": "pair.wrongCode",
  "pair:removed": "pair.removed",
  "pair:bad-address": "pair.badAddress",
  "pair:not-here": "pair.notHere",
  "pair:cannot-listen": "pair.cannotListen",
};

/** What to say about an error of the pairing, or null when it is another kind of error. */
export function pairingReason(error: unknown): MessageKey | null {
  return REASONS[String(error)] ?? null;
}

/** The six digits of what was typed or pasted: "123 456" and "123-456" are the same code. */
export function codeDigits(text: string): string {
  return text.replace(/\D/g, "").slice(0, 6);
}

/** As it is read aloud: "123 456". */
export function spacedCode(code: string): string {
  return code.length > 3 ? `${code.slice(0, 3)} ${code.slice(3)}` : code;
}
