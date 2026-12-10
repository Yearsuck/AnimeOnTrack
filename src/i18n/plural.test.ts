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
    expect(one(en["common.seriesCount"])).toBe("1 series");
    expect(one(ca["common.seriesCount"])).toBe("1 sèrie");
    expect(one(es["notify.body"])).toBe("1 episodio nuevo");
    expect(one(en["pending.episodesToWatch"])).toBe("1 episode to watch");
    expect(one(ca["manga.home.count"])).toBe("1 sèrie amb capítols nous");
    expect(interpolate(es["mangaStats.caughtUpHelp"], { pct: 90, unread: "1" })).toContain("Te queda 1 capítulo sin leer");
    expect(interpolate(en["mangaStats.caughtUpHelp"], { pct: 90, unread: "1" })).toContain("1 chapter is still unread");
    expect(interpolate(ca["mangaStats.caughtUpHelp"], { pct: 90, unread: "1" })).toContain("Et queda 1 capítol sense llegir");
    expect(one(es["settings.syncReportSummary"])).toBe("1 cambio enviado, 1 recibido");
  });
});
