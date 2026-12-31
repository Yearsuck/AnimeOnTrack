import { openPlayer, playDownload } from "../api";
import type { useT } from "../i18n";
import { oneAtATime } from "./oneAtATime";
import { isMobile } from "./platform";

/** Shared by the screens with a Watch button: a second click while the player window is being
 *  built would fail, and Pendientes would answer that by opening the site as well. */
export const openingEpisode = oneAtATime<number>();

/** Opens a downloaded episode: in the player of the app, or in the one of the phone. */
export function playLocal(episodeId: number): Promise<void> {
  return isMobile ? playDownload(episodeId) : openPlayer(episodeId);
}

/** Why it did not open, in the words of the app. */
export function playLocalError(t: ReturnType<typeof useT>, e: unknown): string {
  const missing = String(e).includes("the downloaded file is missing");
  return t("download.openPlayerFailed", { error: missing ? t("download.fileMissing") : String(e) });
}
