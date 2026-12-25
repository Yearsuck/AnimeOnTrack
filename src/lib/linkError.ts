import { translate } from "../i18n";

/** Android reports a link that no app opens in its own words: show ours. */
export function openErrorText(e: unknown): string {
  const raw = e instanceof Error ? e.message : String(e);
  return /No Activity found/i.test(raw) ? translate("common.linkFailed") : raw;
}
