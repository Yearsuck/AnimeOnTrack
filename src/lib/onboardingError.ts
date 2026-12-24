import type { MessageKey } from "../i18n";

/**
 * What "Choose another site" shows when the scan fails. The backend's error is technical and
 * untranslated (mirror URLs, transport errors), so it goes to the console only.
 */
export function otherSiteError(error: unknown, t: (key: MessageKey) => string): string {
  console.error("first scan of the chosen site failed", error);
  return t("onboarding.otherFailed");
}
