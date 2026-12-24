import { openPlayer, playDownload } from "../api";
import { isMobile } from "./platform";

/** Opens a downloaded episode: in the player of the app, or in the one of the phone. */
export function playLocal(episodeId: number): Promise<void> {
  return isMobile ? playDownload(episodeId) : openPlayer(episodeId);
}
