import type { CSSProperties } from "react";
import { Icon, type IconName } from "./Icon";

/** Hue per supported site, spaced around the wheel so two hosts never look alike. */
const SITE_HUES: Record<string, number> = {
  animeflv: 210,
  tioanime: 28,
  jkanime: 140,
  animeyt: 265,
  monoschinos: 300,
  animefenix: 48,
  gogoanime: 95,
  animeland: 330,
  animoratv: 180,
  aniwaves: 240,
  animeytx: 0,
};

/** Stable hue per site so each host keeps its colour across episodes and sessions. */
function siteHue(siteId: string): number {
  const known = SITE_HUES[siteId];
  if (known !== undefined) return known;
  let h = 0;
  for (let i = 0; i < siteId.length; i++) h = (h * 31 + siteId.charCodeAt(i)) >>> 0;
  return Math.round((h * 137.508) % 360);
}

/** Two letters from the site name: capitals when it has them (AnimeFLV -> AF), else the first two. */
function siteMonogram(name: string): string {
  const caps = name.replace(/[^A-Z]/g, "");
  return (caps.length >= 2 ? caps.slice(0, 2) : name.slice(0, 2)).toUpperCase();
}

/** The coloured disc that stands for a site in a menu. */
export function HostMark({ id, name }: { id: string; name: string }) {
  return (
    <span className="ep-host-mark" aria-hidden="true" style={{ "--host-hue": siteHue(id) } as CSSProperties}>
      {siteMonogram(name)}
    </span>
  );
}

/** Its counterpart for the entries that act on the file. */
export function DownloadMark({ name = "down" }: { name?: IconName }) {
  return (
    <span className="ep-host-mark ep-download-mark" aria-hidden="true">
      <Icon name={name} />
    </span>
  );
}

export function ChevronIcon() {
  return (
    <svg className="split-chevron" viewBox="0 0 12 12" aria-hidden="true">
      <path d="M3 4.5 6 7.5 9 4.5" />
    </svg>
  );
}
