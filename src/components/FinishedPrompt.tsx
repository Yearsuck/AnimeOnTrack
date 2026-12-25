import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { openPlayer, setSeenCascade } from "../api";
import { useT } from "../i18n";
import { launchEpisode } from "../lib/launchEpisode";
import { resolveCoverUrl, useCoverFailure } from "../lib/posterFallback";
import { usePresence } from "../lib/usePresence";
import type { EndAnswer, FinishedEpisode } from "../types";
import { Icon } from "./Icon";
import "../styles/watched.css";

const EXIT_MS = 200;

const sameEpisode = (a: FinishedEpisode, b: FinishedEpisode) => a.series_id === b.series_id && a.number === b.number;

/** The next one is on disk: it opens in the player of the app. */
async function playedHere(done: FinishedEpisode): Promise<boolean> {
  if (!done.next_downloaded || done.next_episode_id == null) return false;
  return openPlayer(done.next_episode_id, done.window).then(
    () => true,
    (e) => {
      console.error("openPlayer failed, opening the site:", e);
      return false;
    },
  );
}

/** Asks what to do with the episode that has just ended in a viewer window. It waits for an answer
 *  because nobody is looking at this window while the credits roll. */
export function FinishedPrompt({ onChanged }: { onChanged: () => void | Promise<void> }) {
  const t = useT();
  // Two windows can end an episode while this one waits: one question at a time.
  const [queue, setQueue] = useState<FinishedEpisode[]>([]);
  const episode = queue[0] ?? null;
  const [failed, setFailed] = useState(false);
  const last = useRef<FinishedEpisode | null>(null);
  if (episode) last.current = episode;
  const presence = usePresence(episode !== null, EXIT_MS);
  const busy = useRef(false);

  useEffect(() => {
    const unlisten = listen<FinishedEpisode>("episode-finished", (e) => {
      setQueue((all) => (all.some((q) => sameEpisode(q, e.payload)) ? all : [...all, e.payload]));
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  const shown = episode ?? last.current;
  const cover = shown ? resolveCoverUrl(shown.cover_url) : null;
  const [coverFailed, markCoverFailed] = useCoverFailure(shown?.cover_url ?? null);

  function answered(done: FinishedEpisode) {
    setFailed(false);
    setQueue((all) => all.filter((q) => !sameEpisode(q, done)));
  }

  // The same question over the video, answered there. If marking it fails, it stays asked here.
  const onAnswer = useRef<(a: EndAnswer) => void>(() => {});
  onAnswer.current = ({ episode: done, choice }) => {
    if (choice === "no") return answered(done);
    setQueue((all) => (all.some((q) => sameEpisode(q, done)) ? all : [...all, done]));
    void finish(done, choice === "next", null);
  };
  useEffect(() => {
    const unlisten = listen<EndAnswer>("episode-answered", (e) => onAnswer.current(e.payload));
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  // Marked in the player of the downloaded episodes.
  const onMarked = useRef(onChanged);
  onMarked.current = onChanged;
  useEffect(() => {
    const unlisten = listen("episode-marked", () => void onMarked.current());
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  async function markSeen(origin: Element | null) {
    // Nothing to answer while it is leaving.
    if (episode) await finish(episode, origin !== null, origin);
  }

  async function finish(episode: FinishedEpisode, next: boolean, origin: Element | null) {
    if (busy.current) return;
    busy.current = true;
    try {
      await setSeenCascade(episode.series_id, episode.number, true, true);
    } catch (e) {
      console.error("marking the finished episode failed", e);
      setFailed(true);
      return;
    } finally {
      busy.current = false;
    }
    answered(episode);
    if (next && episode.next_url && !(await playedHere(episode))) {
      void launchEpisode({
        url: episode.next_url,
        origin,
        title: episode.title,
        episode: episode.next_number,
        cover: resolveCoverUrl(episode.cover_url),
        replaces: episode.window,
      });
    }
    await onChanged();
  }

  // The live region stays mounted, or a screen reader would not announce what appears in it.
  if (!shown || presence === "hidden") return <div role="status" />;
  return (
    <div role="status">
    <div className={`finished${presence === "leaving" ? " leaving" : ""}`}>
      {cover && !coverFailed && (
        <img className="finished-cover" src={cover} alt="" width={54} height={80} onError={markCoverFailed} />
      )}
      <div className="finished-main">
        <p className="finished-title">{shown.title}</p>
        <p className="finished-text">
          {failed
            ? t("watch.markFailed")
            : t(shown.next_url ? "watch.finishedNext" : "watch.finished", { number: shown.number })}
        </p>
        {/* The second click of a double click would answer the next question, in the same place. */}
        <div className="finished-actions" onClickCapture={(e) => e.detail > 1 && e.stopPropagation()}>
          <button
            type="button"
            className="btn btn-sm btn-primary"
            onClick={(e) => void markSeen(shown.next_url ? e.currentTarget : null)}
          >
            {t(shown.next_url ? "player.endNext" : "player.endSeen")}
          </button>
          <button
            type="button"
            className="btn btn-sm btn-ghost"
            aria-label={t("watch.notYet")}
            title={t("watch.notYet")}
            onClick={() => episode && answered(episode)}
          >
            <Icon name="close" />
          </button>
        </div>
      </div>
    </div>
    </div>
  );
}
