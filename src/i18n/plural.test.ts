import { describe, expect, it } from "vitest";
import { interpolate } from "./index";
import { es } from "./catalog/es";
import { en } from "./catalog/en";
import { ca } from "./catalog/ca";

const one = (text: string) => interpolate(text, { count: 1, days: 1, local: 1, remote: 1, linked: 1, skipped: 1, total: 1, series: 1, genres: 1, current: 1, best: 1, failed: 1 });

describe("plural forms", () => {
  it("picks the singular for 1 only", () => {
    const t = "{count} {count|serie|series}";
    expect(interpolate(t, { count: 1 })).toBe("1 serie");
    expect(interpolate(t, { count: "1" })).toBe("1 serie");
    expect(interpolate(t, { count: 0 })).toBe("0 series");
    expect(interpolate(t, { count: 2 })).toBe("2 series");
    expect(interpolate(t, {})).toBe(t);
  });

  it("reads naturally with a count of one", () => {
    expect(one(es["common.seriesCount"])).toBe("1 serie");
    expect(one(en["common.seriesCount"])).toBe("1 show");
    expect(one(ca["common.seriesCount"])).toBe("1 sèrie");
    expect(one(es["notify.body"])).toBe("1 episodio nuevo");
    expect(one(en["pending.episodesToWatch"])).toBe("1 episode to watch");
    expect(one(ca["discover.linked"])).toBe("✓ Trobat (1 episodi)");
    expect(one(es["mangaStats.titlesWithoutData"])).toContain("De 1 título terminado no sabemos cuántos capítulos tiene");
    expect(one(en["mangaStats.titlesWithoutData"])).toContain("how many chapters 1 completed title has");
    expect(one(ca["mangaStats.streakBest"])).toBe("la millor: 1 dia seguit");
    expect(one(es["settings.syncReportSummary"])).toBe("1 cambio enviado, 1 recibido");
  });
});
