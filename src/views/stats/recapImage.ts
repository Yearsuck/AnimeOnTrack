// The picture of the year in review: drawn on a canvas so that what is saved is what was shown.
import { localCover } from "../../api";
import { fitText, recapType } from "../../lib/recap";
import { resolveCoverUrl } from "../../lib/posterFallback";
import type { YearRecap } from "../../types";

const WIDTH = 1080;
const EDGE = 72;
const INK = "#ffffff";
const SOFT = "rgba(255,255,255,.74)";

/** Baselines of each block. `wall`: where the posters have faded out. */
const FORMATS = {
  post: { height: 1350, wall: 640, heading: 500, year: 712, type: 786, figures: 890, top: 1000, shows: 3 },
  story: { height: 1920, wall: 1040, heading: 790, year: 1002, type: 1076, figures: 1200, top: 1330, shows: 5 },
} as const;
export type RecapFormat = keyof typeof FORMATS;

export interface RecapImageTexts {
  heading: string;
  type: string;
  /** Value and label of each figure, at most four. */
  figures: [string, string][];
  topHeading: string;
  /** One per show of the list. */
  counts: string[];
}

/** Null when it cannot be read: the canvas could not be saved with it. */
async function loadCover(url: string | null): Promise<HTMLImageElement | null> {
  const local = url?.startsWith("https:") ? await localCover(url).catch(() => null) : url;
  const src = resolveCoverUrl(local);
  if (!src) return null;
  return new Promise((resolve) => {
    const image = new Image();
    image.crossOrigin = "anonymous";
    image.onload = () => resolve(image);
    image.onerror = () => resolve(null);
    image.src = src;
  });
}

function drawCover(g: CanvasRenderingContext2D, image: CanvasImageSource & { width: number; height: number }, x: number, y: number, w: number, h: number) {
  const scale = Math.max(w / image.width, h / image.height);
  const [sw, sh] = [w / scale, h / scale];
  g.drawImage(image, (image.width - sw) / 2, (image.height - sh) / 2, sw, sh, x, y, w, h);
}

const COLUMNS = 6;
const POSTERS = 24;

/** The posters of the year, tilted, on the upper part. */
function drawWall(g: CanvasRenderingContext2D, images: HTMLImageElement[], bottom: number) {
  if (images.length === 0) return;
  const [w, h, gap] = [214, 300, 18];
  g.save();
  g.translate(WIDTH / 2, bottom / 2 - 60);
  g.rotate(-0.14);
  g.translate(-(COLUMNS * (w + gap)) / 2, -(3 * (h + gap)) / 2 - 40);
  for (let i = 0; i < POSTERS; i++) {
    const column = i % COLUMNS;
    const row = Math.floor(i / COLUMNS);
    const x = column * (w + gap);
    const y = row * (h + gap) + (column % 2 === 0 ? 0 : 60);
    g.save();
    g.beginPath();
    g.roundRect(x, y, w, h, 16);
    g.clip();
    // Another start in each row, so that a short list does not show the same poster twice in a column.
    drawCover(g, images[(i + row * 2) % images.length], x, y, w, h);
    g.restore();
  }
  g.restore();
}

/** The same colour, transparent: `transparent` alone would fade through grey. */
function clear(colour: string): string {
  const probe = /^#([0-9a-f]{6})$/i.exec(colour.trim());
  return probe ? `#${probe[1]}00` : colour.trim().replace(/^rgb\((.*)\)$/, "rgba($1, 0)");
}

/** Draws with the colours of how someone watches; not `--recap-a`, which is still changing as the page opens. */
export async function drawRecap(
  canvas: HTMLCanvasElement,
  recap: YearRecap,
  format: RecapFormat,
  texts: RecapImageTexts,
  stop?: AbortSignal,
): Promise<void> {
  const at = FORMATS[format];
  const list = (recap.top.length > 0 ? recap.top : recap.top_manga).slice(0, at.shows);
  const [covers, wall] = await Promise.all([
    Promise.all(list.map((s) => loadCover(s.cover_url))),
    Promise.all(recap.covers.slice(0, POSTERS).map(loadCover)),
    document.fonts.load('800 100px "Inter Variable"').catch(() => []),
  ]);
  const g = canvas.getContext("2d");
  if (!g || stop?.aborted) return;
  canvas.width = WIDTH;
  canvas.height = at.height;
  const font = (weight: number, size: number) => {
    g.font = `${weight} ${size}px "Inter Variable", system-ui, sans-serif`;
  };
  const width = (s: string) => g.measureText(s).width;
  const inner = WIDTH - 2 * EDGE;
  const page = getComputedStyle(canvas);
  const [from, to] = ["a", "b"].map((side) => page.getPropertyValue(`--recap-type-${recapType(recap)}-${side}`).trim() || "#4a0d28");

  const colours = g.createLinearGradient(0, 0, WIDTH * 0.5, at.height);
  colours.addColorStop(0, from);
  colours.addColorStop(0.8, to);
  g.fillStyle = colours;
  g.fillRect(0, 0, WIDTH, at.height);
  g.imageSmoothingQuality = "high";
  drawWall(g, wall.filter((c) => c !== null), at.wall);
  const fade = g.createLinearGradient(0, 0, 0, at.wall);
  fade.addColorStop(0.1, clear(to));
  fade.addColorStop(0.72, to);
  g.fillStyle = fade;
  g.fillRect(0, 0, WIDTH, at.height);
  // Some of the first colour again below the figures, or the lower half is flat.
  // Straight down: at a slant it would already be there on one side of the first row, as an edge.
  const glow = g.createLinearGradient(0, at.year, 0, at.height);
  glow.addColorStop(0, clear(from));
  glow.addColorStop(1, from);
  g.fillStyle = glow;
  g.fillRect(0, at.year, WIDTH, at.height - at.year);

  g.textBaseline = "alphabetic";
  g.fillStyle = INK;
  font(600, 38);
  const brand = width("AnimeOnTrack");
  g.fillText(fitText(texts.heading, inner - brand - 40, width), EDGE, at.heading);
  g.fillStyle = SOFT;
  g.fillText("AnimeOnTrack", WIDTH - EDGE - brand, at.heading);
  g.fillStyle = INK;
  font(800, 262);
  g.letterSpacing = "-10px";
  g.fillText(String(recap.year), EDGE - 12, at.year);
  g.letterSpacing = "0px";
  font(700, 46);
  g.fillText(fitText(texts.type, inner, width), EDGE, at.type);

  const column = inner / Math.max(3, texts.figures.length);
  texts.figures.slice(0, 4).forEach(([value, label], i) => {
    const x = EDGE + i * column;
    g.fillStyle = INK;
    font(750, 60);
    g.fillText(fitText(value, column - 20, width), x, at.figures);
    g.fillStyle = SOFT;
    font(500, 23);
    g.fillText(fitText(label, column - 10, width), x, at.figures + 38);
  });

  g.fillStyle = SOFT;
  font(600, 30);
  g.fillText(fitText(texts.topHeading, inner, width), EDGE, at.top);
  list.forEach((show, i) => {
    const y = at.top + 24 + i * 106;
    const cover = covers[i];
    g.save();
    g.beginPath();
    g.roundRect(EDGE, y, 64, 90, 10);
    g.clip();
    g.fillStyle = "rgba(255,255,255,.16)";
    g.fillRect(EDGE, y, 64, 90);
    if (cover) drawCover(g, cover, EDGE, y, 64, 90);
    g.restore();
    g.fillStyle = INK;
    font(650, 34);
    g.fillText(fitText(show.title, inner - 90, width), EDGE + 90, y + 40);
    g.fillStyle = SOFT;
    font(500, 27);
    g.fillText(texts.counts[i] ?? "", EDGE + 90, y + 76);
  });
}

/** The canvas as PNG in base64, without the `data:` prefix. */
export function pngOf(canvas: HTMLCanvasElement): string {
  return canvas.toDataURL("image/png").split(",")[1] ?? "";
}
