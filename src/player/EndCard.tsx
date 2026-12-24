import { useEffect, useRef, useState } from "react";
import { useT } from "../i18n";
import type { PlayerEpisode } from "../types";

const COUNTDOWN = 10;

interface Props {
  info: PlayerEpisode;
  /** The moment has come to go on without being asked. */
  counts: boolean;
  /** False when the viewer has stopped the video, which stops the count for good. */
  playing: boolean;
  onAnswer: (choice: "next" | "seen" | "no") => void;
}

/** The question at the end: seen and the next one, seen, or not yet. */
export function EndCard({ info, counts, playing, onAnswer }: Props) {
  const t = useT();
  const main = info.next_url ? "next" : "seen";
  const [left, setLeft] = useState<number | null>(null);
  const [stopped, setStopped] = useState(false);
  const answer = useRef(onAnswer);
  answer.current = onAnswer;

  if (left !== null && !playing && !stopped) setStopped(true);
  const counting = counts && playing && !stopped;
  useEffect(() => {
    if (!counting) return;
    const until = Date.now() + COUNTDOWN * 1000;
    const tick = () => {
      const seconds = Math.ceil((until - Date.now()) / 1000);
      if (seconds > 0) return setLeft(seconds);
      clearInterval(timer);
      answer.current(main);
    };
    const timer = setInterval(tick, 250);
    tick();
    return () => {
      clearInterval(timer);
      setLeft(null);
    };
  }, [counting, main]);

  const number = info.next_number ?? "";
  return (
    <section className="pl-end" aria-label={t("player.endTitle", { number: info.number })}>
      <p>{t("player.endTitle", { number: info.number })}</p>
      <div className="pl-end-actions" onMouseDown={(e) => e.preventDefault()}>
        <button type="button" className="btn btn-primary" onClick={() => onAnswer(main)}>
          {left === null
            ? t(main === "next" ? "player.endNext" : "player.endSeen", { number })
            : t(main === "next" ? "player.endNextIn" : "player.endSeenIn", { number, seconds: left })}
        </button>
        {main === "next" && (
          <button type="button" className="btn" onClick={() => onAnswer("seen")}>
            {t("player.endSeen")}
          </button>
        )}
        <button type="button" className="btn" onClick={() => onAnswer("no")}>
          {t("watch.notYet")}
        </button>
      </div>
    </section>
  );
}
