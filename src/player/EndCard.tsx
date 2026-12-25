import { useEffect, useRef, useState } from "react";
import { useT } from "../i18n";
import type { PlayerEpisode } from "../types";
import { Icon } from "../components/Icon";

/** The outline of the box fills in as long: `pl-ring` in player.css. */
const COUNTDOWN_MS = 5000;

interface Props {
  info: PlayerEpisode;
  /** The moment has come to go on without being asked. */
  counts: boolean;
  /** False when the viewer has stopped the video, which stops the count for good. */
  playing: boolean;
  onAnswer: (choice: "next" | "seen" | "no") => void;
}

/** At the end: the next one, which marks this one as seen, or leave it as it is. */
export function EndCard({ info, counts, playing, onAnswer }: Props) {
  const t = useT();
  const main = info.next_url ? "next" : "seen";
  const [started, setStarted] = useState(false);
  const [stopped, setStopped] = useState(false);
  const answer = useRef(onAnswer);
  answer.current = onAnswer;

  const counting = counts && playing && !stopped;
  if (counting && !started) setStarted(true);
  if (started && !playing && !stopped) setStopped(true);
  useEffect(() => {
    if (!counting) return;
    const timer = setTimeout(() => answer.current(main), COUNTDOWN_MS);
    return () => clearTimeout(timer);
  }, [counting, main]);

  return (
    <section
      className={`pl-end${counting ? " counting" : ""}`}
      aria-label={t("player.endTitle", { number: info.number })}
      onMouseDown={(e) => e.preventDefault()}
    >
      <button type="button" className="pl-end-go" onClick={() => onAnswer(main)}>
        {t(main === "next" ? "player.endNext" : "player.endSeen")}
      </button>
      <button
        type="button"
        className="pl-end-no"
        aria-label={t("watch.notYet")}
        title={t("watch.notYet")}
        onClick={() => onAnswer("no")}
      >
        <Icon name="close" />
      </button>
      <svg className="pl-ring" aria-hidden="true">
        <rect width="100%" height="100%" rx="9" pathLength={100} />
        <rect width="100%" height="100%" rx="9" pathLength={100} />
      </svg>
    </section>
  );
}
