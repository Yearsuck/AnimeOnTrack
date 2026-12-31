import { useCallback, useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { openEpisode, openPlayer, playDownload, playerEpisode } from "../api";
import { useT } from "../i18n";
import { episodeTarget } from "../lib/episodeTarget";
import { viewerLabels } from "../lib/launchEpisode";
import { playLocalError } from "../lib/playLocal";
import type { PlayerEpisode } from "../types";
import { lacksDecoders, nextIn } from "./logic";
import { Screen } from "./Screen";

const PREFS = "aot.player";
/** Where Debian and Ubuntu keep the decoders. */
const PACKAGES = "gstreamer1.0-plugins-good, gstreamer1.0-libav";
export interface Prefs {
  volume: number;
  muted: boolean;
  rate: number;
}

function storedPrefs(): Prefs {
  try {
    const { volume, muted } = JSON.parse(localStorage.getItem(PREFS) ?? "{}");
    // The speed is not kept: the next show would start fast with no visible reason.
    return { volume: volume >= 0 && volume <= 1 ? volume : 1, muted: muted === true, rate: 1 };
  } catch {
    return { volume: 1, muted: false, rate: 1 };
  }
}

/** Full screen is the window's, which works the same on every system. */
function useFullScreen() {
  const [full, setFull] = useState(false);
  useEffect(() => {
    // The window manager can change it as well.
    const read = () => void getCurrentWindow().isFullscreen().then(setFull, () => {});
    read();
    window.addEventListener("resize", read);
    return () => window.removeEventListener("resize", read);
  }, []);
  const change = useCallback((on: boolean) => {
    setFull(on);
    getCurrentWindow().setFullscreen(on).catch((e) => console.error("setFullscreen failed", e));
  }, []);
  return [full, change] as const;
}

/** Opens an episode on its site, in place of this window. */
async function openOnSite(episode: { id: number; url: string }) {
  const { url } = await episodeTarget(episode);
  await openEpisode(url, { skipLabels: viewerLabels(), replaces: "player" });
}

export function Player({ first }: { first: number }) {
  const t = useT();
  const [id, setId] = useState(first);
  // With its id: until the next one is read, the one before is not it.
  const [read, setRead] = useState<{ id: number; info: PlayerEpisode } | null>(null);
  const info = read?.id === id ? read.info : null;
  const [undecodable] = useState(() => lacksDecoders((type) => document.createElement("video").canPlayType(type)));
  const [broken, setBroken] = useState(undecodable);
  const [failed, setFailed] = useState<string | null>(null);
  const [prefs, setPrefs] = useState(storedPrefs);
  const [full, setFull] = useFullScreen();

  useEffect(() => {
    let left = false;
    setBroken(undecodable);
    setFailed(null);
    playerEpisode(id).then(
      (found) => {
        if (left) return;
        setRead({ id, info: found });
        const title = `${found.title} · ${t("common.episodeNumber", { number: found.number })}`;
        document.title = title;
        getCurrentWindow().setTitle(title).catch(() => {});
      },
      (e) => {
        console.error("playerEpisode failed", e);
        if (!left) setBroken(true);
      },
    );
    return () => {
      left = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  useEffect(() => {
    localStorage.setItem(PREFS, JSON.stringify({ volume: prefs.volume, muted: prefs.muted }));
  }, [prefs.volume, prefs.muted]);

  // The screen of an episode has its own keys; without one, this is the way out of full screen.
  useEffect(() => {
    if (!broken || !full) return;
    const leave = (e: KeyboardEvent) => e.key === "Escape" && setFull(false);
    window.addEventListener("keydown", leave);
    return () => window.removeEventListener("keydown", leave);
  }, [broken, full, setFull]);

  async function next(from: PlayerEpisode) {
    // It may have been downloaded while this one played.
    const now = await playerEpisode(id).catch(() => from);
    if (now.next_episode_id == null || !now.next_url) return;
    const how = nextIn(now);
    // It opens the other player and closes this window.
    if (how === "outside") await openPlayer(now.next_episode_id);
    else if (how === "here") {
      // The address too, for the page to come back to it if it is loaded again.
      history.replaceState(null, "", `?id=${now.next_episode_id}`);
      setId(now.next_episode_id);
    } else await openOnSite({ id: now.next_episode_id, url: now.next_url });
  }

  if (broken) {
    const report = (say: (e: unknown) => string) => (e: unknown) => {
      console.error("opening the episode elsewhere failed", e);
      setFailed(say(e));
    };
    return (
      <main className="pl pl-broken">
        <p role="alert">{undecodable ? t("player.noDecoders", { packages: PACKAGES }) : t("player.cantPlay")}</p>
        <div className="pl-broken-actions">
          <button type="button" className="btn btn-primary" autoFocus onClick={() => playDownload(id).catch(report((e) => playLocalError(t, e)))}>
            {t("player.external")}
          </button>
          {info && (
            <button type="button" className="btn" onClick={() => openOnSite({ id, url: info.url }).catch(report(() => t("player.openFailed", { number: info.number })))}>
              {t("player.onSite")}
            </button>
          )}
        </div>
        {failed && <p className="pl-broken-why">{failed}</p>}
      </main>
    );
  }
  if (!info) return <main className="pl" />;
  return (
    <Screen
      key={id}
      id={id}
      info={info}
      prefs={prefs}
      setPrefs={setPrefs}
      full={full}
      setFull={setFull}
      onNext={() => next(info)}
      onBroken={() => setBroken(true)}
    />
  );
}
