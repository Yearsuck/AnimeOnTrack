// The picture of the year in review: drawn on a canvas so that what is saved is what was shown.
import { localCover } from "../../api";
import { fitText } from "../../lib/recap";
import { resolveCoverUrl } from "../../lib/posterFallback";
import type { YearRecap } from "../../types";

export const IMAGE_WIDTH = 1080;
export const IMAGE_HEIGHT = 1350;
const EDGE = 80;
const INK = "#ffffff";
const SOFT = "rgba(255,255,255,.66)";
const RED = "#e23b3b";

export interface RecapImageTexts {
  heading: string;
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

/** Shrunk to a few pixels and enlarged in steps: WebKit has no `filter` on a canvas. */
function blurred(image: HTMLImageElement): CanvasImageSource {
  let from: HTMLImageElement | HTMLCanvasElement = image;
  for (const w of [160, 32, 8, 32, 160]) {
    const to: HTMLCanvasElement = document.createElement("canvas");
    to.width = w;
    to.height = (w * IMAGE_HEIGHT) / IMAGE_WIDTH;
    const g = to.getContext("2d");
    if (!g) return from;
    g.imageSmoothingQuality = "high";
    drawCover(g, from, 0, 0, to.width, to.height);
    from = to;
  }
  return from;
}

export async function drawRecap(canvas: HTMLCanvasElement, recap: YearRecap, texts: RecapImageTexts): Promise<void> {
  const list = recap.top.length > 0 ? recap.top : recap.top_manga;
  const [covers] = await Promise.all([
    Promise.all(list.map((s) => loadCover(s.cover_url))),
    document.fonts.load('800 100px "Inter Variable"').catch(() => []),
  ]);
  canvas.width = IMAGE_WIDTH;
  canvas.height = IMAGE_HEIGHT;
  const g = canvas.getContext("2d");
  if (!g) return;
  const font = (weight: number, size: number) => {
    g.font = `${weight} ${size}px "Inter Variable", system-ui, sans-serif`;
  };
  const width = (s: string) => g.measureText(s).width;
  const inner = IMAGE_WIDTH - 2 * EDGE;

  g.fillStyle = "#0b0d12";
  g.fillRect(0, 0, IMAGE_WIDTH, IMAGE_HEIGHT);
  const backdrop = covers.find((c) => c);
  if (backdrop) {
    g.globalAlpha = 0.55;
    g.imageSmoothingQuality = "high";
    g.drawImage(blurred(backdrop), 0, 0, IMAGE_WIDTH, IMAGE_HEIGHT);
    g.globalAlpha = 1;
  }
  const shade = g.createLinearGradient(0, 0, 0, IMAGE_HEIGHT);
  shade.addColorStop(0, "rgba(11,13,18,.45)");
  shade.addColorStop(1, "rgba(11,13,18,.92)");
  g.fillStyle = shade;
  g.fillRect(0, 0, IMAGE_WIDTH, IMAGE_HEIGHT);

  g.textBaseline = "alphabetic";
  g.fillStyle = INK;
  font(600, 40);
  g.fillText(fitText(texts.heading, inner, width), EDGE, 130);
  font(800, 300);
  g.letterSpacing = "-12px";
  g.fillText(String(recap.year), EDGE - 14, 385);
  g.letterSpacing = "0px";

  const column = inner / 2;
  texts.figures.slice(0, 4).forEach(([value, label], i) => {
    const x = EDGE + (i % 2) * column;
    const y = 510 + Math.floor(i / 2) * 140;
    g.fillStyle = INK;
    font(750, 72);
    g.fillText(fitText(value, column - 30, width), x, y);
    g.fillStyle = SOFT;
    font(500, 30);
    g.fillText(fitText(label, column - 30, width), x, y + 42);
  });

  let y = 800;
  g.fillStyle = RED;
  g.fillRect(EDGE, y - 26, 8, 30);
  g.fillStyle = INK;
  font(650, 34);
  g.fillText(fitText(texts.topHeading, inner - 30, width), EDGE + 26, y);
  y += 32;
  list.slice(0, 4).forEach((show, i) => {
    const cover = covers[i];
    g.save();
    g.beginPath();
    g.roundRect(EDGE, y, 66, 94, 10);
    g.clip();
    g.fillStyle = "rgba(255,255,255,.1)";
    g.fillRect(EDGE, y, 66, 94);
    if (cover) drawCover(g, cover, EDGE, y, 66, 94);
    g.restore();
    g.fillStyle = INK;
    font(600, 34);
    g.fillText(fitText(show.title, inner - 100, width), EDGE + 94, y + 42);
    g.fillStyle = SOFT;
    font(500, 28);
    g.fillText(texts.counts[i] ?? "", EDGE + 94, y + 80);
    y += 112;
  });

  g.fillStyle = SOFT;
  font(600, 26);
  g.textAlign = "right";
  g.fillText("AnimeOnTrack", IMAGE_WIDTH - EDGE, IMAGE_HEIGHT - 40);
  g.textAlign = "left";
}

/** The canvas as PNG in base64, without the `data:` prefix. */
export function pngOf(canvas: HTMLCanvasElement): string {
  return canvas.toDataURL("image/png").split(",")[1] ?? "";
}
