import { useEffect, useRef, useState, type PointerEvent } from "react";
import { useT } from "../i18n";
import { clock } from "../lib/watchPositions";
import type { SkipSegment } from "../types";
import { clamp, spanOf } from "./logic";

interface Props {
  src: string;
  time: number;
  duration: number;
  segments: readonly SkipSegment[];
  onSeek: (to: number) => void;
}

/** The line of the video, with its opening and credits marked, and the picture under the pointer. */
export function SeekBar({ src, time, duration, segments, onSeek }: Props) {
  const t = useT();
  const line = useRef<HTMLDivElement>(null);
  const [over, setOver] = useState<number | null>(null);
  const [dragging, setDragging] = useState(false);
  const share = (seconds: number) => (duration ? clamp(seconds / duration, 0, 1) : 0);

  function at(e: PointerEvent): number {
    const box = line.current!.getBoundingClientRect();
    return clamp((e.clientX - box.left) / box.width, 0, 1) * duration;
  }
  const shown = dragging && over !== null ? over : time;
  return (
    <div
      className={`pl-seek${dragging ? " dragging" : ""}`}
      role="slider"
      tabIndex={0}
      aria-label={t("player.seek")}
      aria-valuemin={0}
      aria-valuemax={Math.round(duration)}
      aria-valuenow={Math.round(shown)}
      aria-valuetext={`${clock(shown)} / ${clock(duration)}`}
      onPointerMove={(e) => setOver(at(e))}
      onPointerLeave={() => !dragging && setOver(null)}
      onPointerDown={(e) => {
        if (e.button !== 0 || !duration) return;
        // Keeps the focus off the bar and the text of the page unselected.
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
        setDragging(true);
        setOver(at(e));
      }}
      onPointerUp={(e) => {
        if (!dragging) return;
        setDragging(false);
        onSeek(at(e));
      }}
      onPointerCancel={() => setDragging(false)}
    >
      <div className="pl-line" ref={line}>
        {segments.map((s) => {
          const span = spanOf(s, duration);
          return (
            span && (
              <span
                key={s.kind}
                className="pl-mark"
                style={{ left: `${share(span[0]) * 100}%`, width: `${share(span[1] - span[0]) * 100}%` }}
              />
            )
          );
        })}
        <span className="pl-done" style={{ transform: `scaleX(${share(shown)})` }} />
      </div>
      <span className="pl-knob" style={{ left: `${share(shown) * 100}%` }} />
      {over !== null && duration > 0 && <Preview src={src} at={over} share={share(over)} />}
    </div>
  );
}

/** A second, silent copy of the video that only shows one frame. */
function Preview({ src, at, share }: { src: string; at: number; share: number }) {
  const video = useRef<HTMLVideoElement>(null);
  const [ready, setReady] = useState(false);
  // One every few seconds is enough, and asking for each pixel would never let it finish.
  const wanted = useRef(0);
  wanted.current = Math.round(at / 4) * 4;
  const look = () => {
    const v = video.current;
    if (v && v.readyState > 0 && !v.seeking && Math.abs(v.currentTime - wanted.current) > 0.5) v.currentTime = wanted.current;
  };
  useEffect(look, [at]);
  return (
    <span className="pl-preview" style={{ left: `clamp(88px, ${share * 100}%, calc(100% - 88px))` }}>
      <video
        ref={video}
        className={ready ? "ready" : undefined}
        src={src}
        muted
        preload="metadata"
        tabIndex={-1}
        onLoadedMetadata={look}
        onSeeked={() => {
          setReady(true);
          look();
        }}
      />
      <span>{clock(at)}</span>
    </span>
  );
}
