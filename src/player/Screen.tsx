import { useCallback, useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { playDownload, playerTimes, savePlayerPosition, setSeenCascade } from "../api";
import { useT, type MessageKey } from "../i18n";
import { clock } from "../lib/watchPositions";
import type { PlayerEpisode, PlayerTimes } from "../types";
import type { Prefs } from "./Player";
import { EndCard } from "./EndCard";
import { Icon } from "./Icon";
import { SeekBar } from "./SeekBar";
import { RATES, actionOf, cardShows, clamp, endOf, rateAfter, resumeAt, skipAt, type SkipKind } from "./logic";

const SAVE_EVERY_MS = 5000;
const IDLE_MS = 2500;
/** How long the skip button stays without moving the pointer, and how long a skip can be undone. */
const SKIP_SHOWN_MS = 12000;
const UNDO_MS = 8000;

const SKIP_WORDS: Record<SkipKind, MessageKey> = {
  op: "player.skipOpening",
  ed: "player.skipCredits",
  recap: "player.skipRecap",
  jump: "player.jump",
};

interface Props {
  id: number;
  info: PlayerEpisode;
  prefs: Prefs;
  setPrefs: (change: (p: Prefs) => Prefs) => void;
  full: boolean;
  setFull: (on: boolean) => void;
  onNext: () => Promise<void>;
  onBroken: () => void;
}

/** One episode on screen: the video and everything over it. */
export function Screen({ id, info, prefs, setPrefs, full, setFull, onNext, onBroken }: Props) {
  const t = useT();
  const video = useRef<HTMLVideoElement>(null);
  const src = info.stream ?? convertFileSrc(info.path);
  const [time, setTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [ended, setEnded] = useState(false);
  const [times, setTimes] = useState<PlayerTimes | null>(null);
  const [answered, setAnswered] = useState(false);
  const [menu, setMenu] = useState(false);
  const [flash, setFlash] = useState<{ text: string; n: number } | null>(null);
  const say = useCallback((text: string) => setFlash((f) => ({ text, n: (f?.n ?? 0) + 1 })), []);

  // --- Controls: they leave with the pointer still and the video playing.
  const [active, setActive] = useState(true);
  const idle = useRef<ReturnType<typeof setTimeout>>(undefined);
  const overControls = useRef(false);
  const wake = useCallback(() => {
    setActive(true);
    clearTimeout(idle.current);
    idle.current = setTimeout(() => {
      if (!overControls.current) setActive(false);
    }, IDLE_MS);
  }, []);
  useEffect(() => {
    wake();
    return () => clearTimeout(idle.current);
  }, [wake]);
  const shown = active || !playing || menu;

  // --- Position.
  const end = endOf(times, duration);
  const finished = duration > 0 && (ended || time >= end);
  const ask = info.asks && finished && !answered;
  const save = useRef(() => {});
  save.current = () => {
    const v = video.current;
    if (!v || !duration || v.currentTime <= 0) return;
    savePlayerPosition(id, { seconds: Math.min(v.currentTime, duration), duration, finished, ask }).catch((e) =>
      console.error("savePlayerPosition failed", e),
    );
  };
  useEffect(() => {
    if (!playing) return;
    const timer = setInterval(() => save.current(), SAVE_EVERY_MS);
    return () => clearInterval(timer);
  }, [playing]);
  // At once when there is something to ask: the window can be closed at any moment.
  useEffect(() => save.current(), [ask]);
  useEffect(() => {
    const leaving = () => save.current();
    window.addEventListener("pagehide", leaving);
    return () => window.removeEventListener("pagehide", leaving);
  }, []);

  function start() {
    const v = video.current;
    if (!v || duration || !Number.isFinite(v.duration)) return;
    setDuration(v.duration);
    const at = resumeAt(info.left_at, v.duration);
    if (at !== null) {
      v.currentTime = at;
      setTime(at);
      say(t("player.resumed", { at: clock(at) }));
    }
    v.play().catch((e) => console.error("play failed", e));
    playerTimes(id, v.duration).then(setTimes, (e) => console.error("playerTimes failed", e));
  }

  useEffect(() => {
    const v = video.current;
    if (!v) return;
    v.volume = prefs.volume;
    v.muted = prefs.muted;
    v.playbackRate = v.defaultPlaybackRate = prefs.rate;
  }, [prefs]);

  const go = useCallback((to: number) => {
    const v = video.current;
    if (!v || !Number.isFinite(v.duration)) return;
    const at = clamp(to, 0, v.duration);
    v.currentTime = at;
    setTime(at);
    // Forward again at the very end is no going back: `ended` does not fire a second time.
    setEnded((was) => was && at >= v.duration);
  }, []);
  function toggle() {
    const v = video.current;
    if (!v) return;
    if (v.paused) v.play().catch((e) => console.error("play failed", e));
    else v.pause();
  }

  // --- Skipping the opening.
  const [jumped, setJumped] = useState(false);
  const [undo, setUndo] = useState<number | null>(null);
  const byItself = useRef(new Set<SkipKind>());
  const found = duration ? skipAt(times, duration, time, jumped) : null;
  const card = cardShows(ask, info.end, found, duration);
  const skip = card ? null : found;
  const auto = skip !== null && playing && times?.skip === "auto" && skip.sure && !skip.mixed;
  useEffect(() => {
    if (!auto || !skip || byItself.current.has(skip.kind)) return;
    byItself.current.add(skip.kind);
    setUndo(video.current?.currentTime ?? null);
    go(skip.to);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [auto, skip?.kind]);
  useEffect(() => {
    if (undo === null) return;
    const timer = setTimeout(() => setUndo(null), UNDO_MS);
    return () => clearTimeout(timer);
  }, [undo]);
  // Right after an automatic skip, what is left of the opening is of more use than going back.
  const back = undo !== null && !skip?.rest;
  const offer: SkipKind | "back" | null = card ? null : back ? "back" : (skip?.kind ?? null);
  const [fresh, setFresh] = useState(false);
  useEffect(() => {
    if (!offer) return;
    setFresh(true);
    const timer = setTimeout(() => setFresh(false), SKIP_SHOWN_MS);
    return () => clearTimeout(timer);
    // In sight again for what is left of the same one.
  }, [offer, skip?.rest]);
  function pressSkip() {
    if (back) {
      go(undo);
      setUndo(null);
    } else if (skip) {
      setUndo(null);
      if (skip.kind === "jump") setJumped(true);
      go(skip.to);
    }
  }

  // --- The end of the episode.
  const going = useRef(false);
  async function next() {
    if (going.current || !info.next_url) return;
    going.current = true;
    video.current?.pause();
    say(t("player.opening", { number: info.next_number ?? "" }));
    try {
      await onNext();
    } catch (e) {
      console.error("opening the next episode failed", e);
      say(t("player.openFailed", { number: info.next_number ?? "" }));
    } finally {
      going.current = false;
    }
  }
  async function answer(choice: "next" | "seen" | "no") {
    if (answered) return;
    setAnswered(true);
    if (choice === "no") return;
    try {
      await setSeenCascade(info.series_id, info.number, true, true);
    } catch (e) {
      console.error("marking the episode failed", e);
      say(t("watch.markFailed"));
      setAnswered(false);
      return;
    }
    // The lists are in the main window.
    void emit("episode-marked");
    if (choice === "next") await next();
  }

  // --- Keys, and those of the keyboard and the headphones.
  function setVolume(volume: number) {
    const v = clamp(Math.round(volume * 100) / 100, 0, 1);
    setPrefs((p) => ({ ...p, volume: v, muted: v === 0 }));
    return v;
  }
  function setRate(rate: number) {
    setPrefs((p) => ({ ...p, rate }));
    say(`${rate}×`);
  }
  const onKey = useRef((_: KeyboardEvent) => {});
  onKey.current = (e) => {
    const on = e.target instanceof HTMLElement ? e.target : null;
    // A focused button takes its own keys, and the volume its arrows.
    if ((e.key === " " || e.key === "Enter") && on?.closest("button")) return;
    if (e.key.startsWith("Arrow") && on?.closest("input, [role=menu]")) return;
    const action = actionOf(e);
    if (!action) return;
    e.preventDefault();
    switch (action.do) {
      case "toggle":
        return toggle();
      case "mute":
        setPrefs((p) => ({ ...p, muted: !p.muted }));
        return say(t(prefs.muted ? "player.unmute" : "player.mute"));
      case "full":
        return setFull(!full);
      case "window":
        return menu ? setMenu(false) : full ? setFull(false) : undefined;
      case "skip":
        return pressSkip();
      case "next":
        return void next();
      case "seek": {
        const at = clamp((video.current?.currentTime ?? 0) + action.by, 0, duration);
        go(at);
        return say(clock(at));
      }
      case "volume":
        return say(`${t("player.volume")} ${Math.round(setVolume((prefs.muted ? 0 : prefs.volume) + action.by) * 100)} %`);
      case "rate":
        return setRate(rateAfter(prefs.rate, action.by));
      case "go":
        go(action.share * duration);
        return say(clock(action.share * duration));
    }
  };
  useEffect(() => {
    const listener = (e: KeyboardEvent) => onKey.current(e);
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, []);
  const onNextKey = useRef(next);
  onNextKey.current = next;
  useEffect(() => {
    if (!("mediaSession" in navigator) || typeof MediaMetadata === "undefined") return;
    navigator.mediaSession.metadata = new MediaMetadata({
      title: t("common.episodeNumber", { number: info.number }),
      artist: info.title,
    });
    navigator.mediaSession.setActionHandler("nexttrack", info.next_url ? () => void onNextKey.current() : null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [info]);

  const loud = prefs.muted || prefs.volume === 0 ? "mute" : prefs.volume < 0.5 ? "low" : "loud";
  return (
    <main
      className={`pl${shown ? "" : " idle"}`}
      onPointerMove={wake}
      onPointerDown={wake}
      onContextMenu={(e) => e.preventDefault()}
    >
      <video
        ref={video}
        className="pl-video"
        src={src}
        preload="auto"
        onLoadedMetadata={start}
        onTimeUpdate={(e) => setTime(e.currentTarget.currentTime)}
        onPlay={() => {
          setPlaying(true);
          setEnded(false);
          wake();
        }}
        onPause={(e) => {
          // The browser also pauses at the very end, just before `ended`: nobody stopped it, and
          // a stop would call off the count to the next episode.
          if (!e.currentTarget.ended) setPlaying(false);
          save.current();
        }}
        onEnded={() => {
          setPlaying(false);
          setEnded(true);
        }}
        onSeeked={() => save.current()}
        onError={onBroken}
        onClick={() => (menu ? setMenu(false) : toggle())}
        onDoubleClick={() => setFull(!full)}
      />

      <div className="pl-flash" role="status">
        {flash && <span key={flash.n}>{flash.text}</span>}
      </div>

      {offer && (
        <button
          type="button"
          className={`pl-skip${shown || (offer !== "jump" && fresh) ? "" : " away"}`}
          onMouseDown={(e) => e.preventDefault()}
          onClick={pressSkip}
        >
          {t(offer === "back" ? "player.skipUndo" : SKIP_WORDS[offer])} <kbd>S</kbd>
        </button>
      )}
      {card && (
        <EndCard
          info={info}
          counts={info.end === "auto" && (ended || time >= (times?.next_from ?? duration - 7))}
          playing={playing || ended}
          onAnswer={(choice) => void answer(choice)}
        />
      )}

      <header className="pl-top">
        <p className="pl-title">{info.title}</p>
        <p className="pl-number">{t("common.episodeNumber", { number: info.number })}</p>
      </header>

      <div
        className="pl-controls"
        onPointerEnter={() => (overControls.current = true)}
        onPointerLeave={() => {
          overControls.current = false;
          wake();
        }}
        onFocus={wake}
        // A click must not leave the focus here: the space bar would press the button again.
        onMouseDown={(e) => (e.target as HTMLElement).closest("button") && e.preventDefault()}
      >
        <SeekBar src={src} time={time} duration={duration} segments={times?.segments ?? []} onSeek={go} />
        <div className="pl-row">
          <Button icon={playing ? "pause" : "play"} label={t(playing ? "player.pause" : "player.play")} keys="K" onClick={toggle} />
          {info.next_url && (
            <Button
              icon="next"
              label={t("player.next", { number: info.next_number ?? "" })}
              keys="N"
              onClick={() => void next()}
            />
          )}
          <span className="pl-volume">
            <Button
              icon={loud}
              label={t(prefs.muted ? "player.unmute" : "player.mute")}
              keys="M"
              onClick={() => setPrefs((p) => ({ ...p, muted: !p.muted }))}
            />
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={prefs.muted ? 0 : prefs.volume}
              aria-label={t("player.volume")}
              onChange={(e) => setVolume(Number(e.target.value))}
              onPointerUp={(e) => e.currentTarget.blur()}
            />
          </span>
          <span className="pl-time">
            {clock(time)} <span>/ {clock(duration)}</span>
          </span>
          <span className="pl-space" />
          <span
            className="pl-speed"
            onBlur={(e) => !e.currentTarget.contains(e.relatedTarget) && e.relatedTarget && setMenu(false)}
          >
            <button
              type="button"
              className="pl-btn pl-rate"
              title={t("player.speed")}
              aria-label={`${t("player.speed")}: ${prefs.rate}×`}
              aria-haspopup="menu"
              aria-expanded={menu}
              onClick={() => setMenu(!menu)}
            >
              {prefs.rate}×
            </button>
            {menu && (
              <span className="pl-menu" role="menu" aria-label={t("player.speed")}>
                {RATES.map((rate) => (
                  <button
                    key={rate}
                    type="button"
                    role="menuitemradio"
                    aria-checked={rate === prefs.rate}
                    onClick={() => {
                      setRate(rate);
                      setMenu(false);
                    }}
                  >
                    {rate}×
                  </button>
                ))}
              </span>
            )}
          </span>
          <Button
            icon="external"
            label={t("player.external")}
            onClick={() => {
              video.current?.pause();
              playDownload(id).catch((e) => say(t("download.openPlayerFailed", { error: String(e) })));
            }}
          />
          <Button
            icon={full ? "window" : "full"}
            label={t(full ? "player.window" : "player.full")}
            keys="F"
            onClick={() => setFull(!full)}
          />
        </div>
      </div>
    </main>
  );
}

function Button({ icon, label, keys, onClick }: { icon: string; label: string; keys?: string; onClick: () => void }) {
  return (
    <button type="button" className="pl-btn" title={keys ? `${label} (${keys})` : label} aria-label={label} onClick={onClick}>
      <Icon name={icon} />
    </button>
  );
}
