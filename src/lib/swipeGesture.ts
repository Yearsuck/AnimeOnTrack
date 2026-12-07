export type Release = {
  dx: number;
  dy: number;
  vx: number;
  vy: number;
  width: number;
};

export type ReleaseDecision = "commit-right" | "commit-left" | "commit-up" | "cancel";

const DISTANCE_RATIO = 0.3;
const VELOCITY_THRESHOLD = 0.5;
const MAX_ROTATION = 12;
const VELOCITY_WINDOW_MS = 100;
const CLICK_SUPPRESS_DISTANCE = 6;

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function shouldFinishDrag(busy: boolean, dragCardUrl: string, currentCardUrl: string | null): boolean {
  return !busy && dragCardUrl === currentCardUrl;
}

export function shouldIgnorePointerMove(pointerType: string, buttons: number): boolean {
  return pointerType === "mouse" && buttons === 0;
}

export function shouldSuppressClick(dx: number, dy: number): boolean {
  return Math.hypot(dx, dy) > CLICK_SUPPRESS_DISTANCE;
}

export function classifyRelease({ dx, dy, vx, vy, width }: Release): ReleaseDecision {
  const threshold = Math.max(1, width) * DISTANCE_RATIO;
  const candidates: { decision: ReleaseDecision; strength: number }[] = [];

  if (dx > 0 && (dx >= threshold || vx >= VELOCITY_THRESHOLD)) {
    candidates.push({ decision: "commit-right", strength: Math.max(dx / threshold, vx / VELOCITY_THRESHOLD) });
  }
  if (dx < 0 && (dx <= -threshold || vx <= -VELOCITY_THRESHOLD)) {
    candidates.push({ decision: "commit-left", strength: Math.max(-dx / threshold, -vx / VELOCITY_THRESHOLD) });
  }
  if (dy < 0 && (dy <= -threshold || vy <= -VELOCITY_THRESHOLD)) {
    candidates.push({ decision: "commit-up", strength: Math.max(-dy / threshold, -vy / VELOCITY_THRESHOLD) });
  }

  return candidates.sort((a, b) => b.strength - a.strength)[0]?.decision ?? "cancel";
}

export function dragVisuals(dx: number, dy: number, width: number): {
  rotate: number;
  discardOpacity: number;
  wantOpacity: number;
  seenOpacity: number;
} {
  const safeWidth = Math.max(1, width);
  const threshold = safeWidth * DISTANCE_RATIO;
  return {
    rotate: clamp((dx / safeWidth) * MAX_ROTATION, -MAX_ROTATION, MAX_ROTATION),
    discardOpacity: clamp(-dx / threshold, 0, 1),
    wantOpacity: clamp(dx / threshold, 0, 1),
    seenOpacity: clamp(-dy / threshold, 0, 1),
  };
}

export type PointerSample = { x: number; y: number; time: number };
export type Velocity = { vx: number; vy: number };

export function createVelocityTracker(windowMs = VELOCITY_WINDOW_MS): {
  add: (sample: PointerSample) => void;
  velocity: (now: number) => Velocity;
} {
  let samples: PointerSample[] = [];

  return {
    add(sample) {
      samples = [...samples.filter((current) => current.time >= sample.time - windowMs), sample];
    },
    velocity(now) {
      const recent = samples.filter((sample) => sample.time >= now - windowMs && sample.time <= now);
      if (recent.length < 2) return { vx: 0, vy: 0 };

      const last = recent[recent.length - 1];
      const previous = recent[recent.length - 2];
      const elapsed = last.time - previous.time;
      if (elapsed <= 0) return { vx: 0, vy: 0 };

      return {
        vx: (last.x - previous.x) / elapsed,
        vy: (last.y - previous.y) / elapsed,
      };
    },
  };
}
