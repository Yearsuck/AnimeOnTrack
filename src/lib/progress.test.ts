import { describe, it, expect } from "vitest";
import { interpolate } from "../i18n";
import { ca } from "../i18n/catalog/ca";
import { en } from "../i18n/catalog/en";
import { es } from "../i18n/catalog/es";

import {
  clampRatio,
  nextPresence,
  exitPresence,
  scanMode,
  isProgressDone,
  formatProgressLabel,
  INITIAL_PHASE_STATE,
  INITIAL_WIDGET_STATE,
  stepPhaseProgress,
  reduceRefreshProgress,
  reduceRefreshTimeout,
  reduceRefreshError,
  reduceRefreshDismissError,
  EXIT_MS,
  DONE_HOLD_MS,
  REFRESH_INACTIVITY_MS,
  reduceRefreshInactivity,
  refreshTitle,
  type RefreshProgressPayload,
} from "./progress";

const CATALOGS = { es, en, ca };

describe("clampRatio", () => {
  it("divides value by max", () => {
    expect(clampRatio(3, 12)).toBe(0.25);
  });
  it("clamps to 0..1", () => {
    expect(clampRatio(-4, 10)).toBe(0);
    expect(clampRatio(15, 10)).toBe(1);
  });
  it("is 0 for a missing, zero, negative or non-finite max", () => {
    expect(clampRatio(5, 0)).toBe(0);
    expect(clampRatio(5, -1)).toBe(0);
    expect(clampRatio(5, Number.NaN)).toBe(0);
    expect(clampRatio(5, Number.POSITIVE_INFINITY)).toBe(0);
  });
  it("is 0 for a missing or NaN value", () => {
    expect(clampRatio(undefined, 10)).toBe(0);
    expect(clampRatio(Number.NaN, 10)).toBe(0);
  });
});

describe("scanMode", () => {
  it("is indeterminate before the first series finishes", () => {
    expect(scanMode(0, 12, null)).toBe("indeterminate");
    expect(scanMode(0, 12, "extracting")).toBe("indeterminate");
  });
  it("is indeterminate while a page is opening or behind Cloudflare", () => {
    expect(scanMode(4, 12, "opening")).toBe("indeterminate");
    expect(scanMode(4, 12, "verifying")).toBe("indeterminate");
  });
  it("is determinate while extracting or downloading covers", () => {
    expect(scanMode(4, 12, "extracting")).toBe("determinate");
    expect(scanMode(4, 12, "covers")).toBe("determinate");
    expect(scanMode(4, 12, null)).toBe("determinate");
  });
  it("is determinate once complete, whatever the stale stage says", () => {
    expect(scanMode(12, 12, "verifying")).toBe("determinate");
    expect(scanMode(13, 12, null)).toBe("determinate");
  });
  it("is determinate when total is 0 to avoid an indeterminate sweep", () => {
    expect(scanMode(0, 0, null)).toBe("determinate");
    expect(scanMode(0, 0, "opening")).toBe("determinate");
  });
});

describe("progress done and label resolution", () => {
  it("shows title and does not mark done for {current:1, total:1, done:false, title:'Listado completo'}", () => {
    const payload: RefreshProgressPayload = {
      current: 1,
      total: 1,
      done: false,
      title: "Listado completo",
    };
    expect(isProgressDone(payload)).toBe(false);
    expect(formatProgressLabel(payload, null, {}, "Completado")).toBe("Listado completo");
  });

  it("shows title and does not mark done for {current:N, total:N, done:false, title:'Descargando carátulas: X'}", () => {
    const payload: RefreshProgressPayload = {
      current: 10,
      total: 10,
      done: false,
      title: "Descargando carátulas: X",
    };
    expect(isProgressDone(payload)).toBe(false);
    expect(formatProgressLabel(payload, null, {}, "Completado")).toBe("Descargando carátulas: X");
  });

  it("shows Completado and marks done for {done:true}", () => {
    const payload: RefreshProgressPayload = {
      current: 10,
      total: 10,
      done: true,
      title: "Completado",
    };
    expect(isProgressDone(payload)).toBe(true);
    expect(formatProgressLabel(payload, null, {}, "Completado")).toBe("Completado");
  });

  it("appends stage when not done", () => {
    const payload: RefreshProgressPayload = {
      current: 2,
      total: 10,
      done: false,
      title: "Series A",
    };
    expect(
      formatProgressLabel(payload, "extracting", { extracting: "Extrayendo" }, "Completado")
    ).toBe("Series A — Extrayendo");
  });

  it("shows title and is determinate 0 when total is 0 and done is false (no Completado 0/0 sweep)", () => {
    const payload: RefreshProgressPayload = {
      current: 0,
      total: 0,
      done: false,
      title: "Preparando...",
    };
    expect(isProgressDone(payload)).toBe(false);
    expect(formatProgressLabel(payload, null, {}, "Completado")).toBe("Preparando...");
    expect(scanMode(payload.current, payload.total, null)).toBe("determinate");
  });
});

describe("nextPresence", () => {
  it("shows when asked, from any state (a re-show interrupts a leave)", () => {
    expect(nextPresence("hidden", true)).toBe("shown");
    expect(nextPresence("shown", true)).toBe("shown");
    expect(nextPresence("leaving", true)).toBe("shown");
  });
  it("starts leaving from shown instead of unmounting", () => {
    expect(nextPresence("shown", false)).toBe("leaving");
    expect(nextPresence("leaving", false)).toBe("leaving");
  });
  it("stays hidden when it was never shown", () => {
    expect(nextPresence("hidden", false)).toBe("hidden");
  });
});

describe("timings", () => {
  it("unmounts after the leave transition (--dur-fast, 120ms) has finished", () => {
    expect(EXIT_MS).toBeGreaterThanOrEqual(120);
    expect(EXIT_MS).toBeLessThanOrEqual(300);
  });
  it("holds the completed state longer than the fill's --dur-slow (320ms) run to 100%", () => {
    expect(DONE_HOLD_MS).toBeGreaterThan(320);
  });
});

describe("refreshTitle", () => {
  const at = (extra: Partial<RefreshProgressPayload>): RefreshProgressPayload => ({ current: 0, total: 0, title: "", ...extra });
  const say = (lang: keyof typeof CATALOGS, payload: RefreshProgressPayload) =>
    refreshTitle(payload, (key, params) => interpolate(CATALOGS[lang][key], params));

  it("says each step in the language of the app", () => {
    expect(say("en", at({ phase: "listing" }))).toBe("Reading the airing list");
    expect(say("en", at({ phase: "listing", page: 3 }))).toBe("Reading the airing list (page 3)");
    expect(say("es", at({ phase: "listing", page: 3 }))).toBe("Leyendo la lista de «En emisión» (página 3)");
    expect(say("ca", at({ phase: "listed" }))).toBe("Llista llegida");
    expect(say("en", at({ phase: "covers", title: "Show A" }))).toBe("Cover of Show A");
  });

  it("leaves the name of a show as it is, whatever it looks like", () => {
    const show = at({ phase: "series", current: 1, total: 4, title: "Escaneando el cielo" });
    expect(say("en", show)).toBe("Escaneando el cielo");
    expect(stepPhaseProgress(INITIAL_PHASE_STATE, show, null).phase).toBe("series");
  });
});

describe("phase progress mapping", () => {
  it("maps listing events within 0..0.10 even when total is 0", () => {
    const start = stepPhaseProgress(
      INITIAL_PHASE_STATE,
      { current: 0, total: 0, phase: "listing", title: "", done: false },
      null
    );
    expect(start.phase).toBe("listing");
    expect(start.ratio).toBeGreaterThanOrEqual(0);
    expect(start.ratio).toBeLessThanOrEqual(0.1);

    const page2 = stepPhaseProgress(
      start,
      { current: 2, total: 0, phase: "listing", page: 2, title: "", done: false },
      null
    );
    expect(page2.phase).toBe("listing");
    expect(page2.ratio).toBeGreaterThanOrEqual(start.ratio);
    expect(page2.ratio).toBeLessThanOrEqual(0.1);

    const complete = stepPhaseProgress(
      page2,
      { current: 0, total: 0, phase: "listed", title: "", done: false },
      null
    );
    expect(complete.phase).toBe("listing");
    expect(complete.ratio).toBeCloseTo(0.1, 6);
  });

  it("maps series 1..4 within 0.10..0.80 and increases with current", () => {
    const afterListing = stepPhaseProgress(
      INITIAL_PHASE_STATE,
      { current: 0, total: 0, phase: "listed", title: "", done: false },
      null
    );
    const s1 = stepPhaseProgress(
      afterListing,
      { current: 1, total: 4, title: "Series 1", done: false },
      "extracting"
    );
    const s2 = stepPhaseProgress(
      s1,
      { current: 2, total: 4, title: "Series 2", done: false },
      "extracting"
    );
    const s3 = stepPhaseProgress(
      s2,
      { current: 3, total: 4, title: "Series 3", done: false },
      "extracting"
    );

    expect(s1.phase).toBe("series");
    expect(s1.ratio).toBeGreaterThan(0.1);
    expect(s1.ratio).toBeLessThan(0.8);
    expect(s2.ratio).toBeGreaterThan(s1.ratio);
    expect(s3.ratio).toBeGreaterThan(s2.ratio);
    expect(s3.ratio).toBeLessThanOrEqual(0.8);
  });

  it("uses the episodes stage to identify series work when total is unknown", () => {
    const listing = stepPhaseProgress(
      INITIAL_PHASE_STATE,
      { current: 0, total: 0, phase: "listed", title: "", done: false },
      null
    );
    const series = stepPhaseProgress(
      listing,
      { current: 0, total: 0, title: "Series 1", done: false },
      "episodes"
    );

    expect(series.phase).toBe("series");
    expect(series.ratio).toBe(0.1);
  });

  it("maps covers phase within 0.80..1.00", () => {
    const inSeries = stepPhaseProgress(
      INITIAL_PHASE_STATE,
      { current: 3, total: 4, title: "Series 3", done: false },
      null
    );
    const c1 = stepPhaseProgress(
      inSeries,
      { current: 1, total: 10, phase: "covers", title: "Anime A", done: false },
      "covers"
    );
    const c2 = stepPhaseProgress(
      c1,
      { current: 5, total: 10, phase: "covers", title: "Anime B", done: false },
      null
    );
    expect(c1.phase).toBe("covers");
    expect(c1.ratio).toBeGreaterThanOrEqual(0.8);
    expect(c1.ratio).toBeLessThanOrEqual(1);
    expect(c2.ratio).toBeGreaterThan(c1.ratio);
    expect(c2.ratio).toBeLessThanOrEqual(1);

    const coverBatchComplete = stepPhaseProgress(
      c2,
      { current: 10, total: 10, phase: "covers", title: "Anime C", done: false },
      "covers"
    );
    expect(coverBatchComplete.ratio).toBeLessThan(1);
  });

  it("never goes backwards when total changes between phases or sub-phases", () => {
    let state = INITIAL_PHASE_STATE;
    state = stepPhaseProgress(state, { current: 8, total: 10, title: "Series 8", done: false }, null);
    const seriesRatio = state.ratio;

    // Cover backlog starts at 0/20: ratio must stay >= seriesRatio and jump into >= 0.80.
    state = stepPhaseProgress(
      state,
      { current: 0, total: 20, phase: "covers", title: "Backlog", done: false },
      "covers"
    );
    expect(state.ratio).toBeGreaterThanOrEqual(seriesRatio);
    expect(state.ratio).toBeGreaterThanOrEqual(0.8);

    // Phase A advances to 15/20 (0.95).
    state = stepPhaseProgress(
      state,
      { current: 15, total: 20, phase: "covers", title: "Airing", done: false },
      "covers"
    );
    const peakCoverRatio = state.ratio;
    expect(peakCoverRatio).toBeGreaterThan(0.9);

    // Phase B starts with a new smaller total (0/3): must NOT go backwards!
    state = stepPhaseProgress(
      state,
      { current: 0, total: 3, phase: "covers", title: "Fallback", done: false },
      "covers"
    );
    expect(state.ratio).toBe(peakCoverRatio);
  });

  it("does not reuse the completed series ratio when a covers stage arrives", () => {
    const series = stepPhaseProgress(
      INITIAL_PHASE_STATE,
      { current: 40, total: 40, title: "Series 40", done: false },
      "episodes"
    );
    const covers = stepPhaseProgress(
      series,
      { current: 0, total: 0, title: "Series 40", done: false },
      "covers"
    );

    expect(series.ratio).toBeCloseTo(0.8, 6);
    expect(covers.ratio).toBeGreaterThanOrEqual(0.8);
    expect(covers.ratio).toBeLessThanOrEqual(0.85);
  });

  it("tolerates out-of-order events and total=0 mid-run without regressing", () => {
    let state = stepPhaseProgress(
      INITIAL_PHASE_STATE,
      { current: 2, total: 4, title: "Series 2", done: false },
      null
    );
    const ratioBefore = state.ratio;

    // Out-of-order listing event arriving during series phase is ignored for regression.
    state = stepPhaseProgress(
      state,
      { current: 1, total: 0, phase: "listing", page: 1, title: "", done: false },
      null
    );
    expect(state.phase).toBe("series");
    expect(state.ratio).toBe(ratioBefore);

    // Series event with total=0 mid-run preserves progress.
    state = stepPhaseProgress(
      state,
      { current: 0, total: 0, title: "Series 3", done: false },
      null
    );
    expect(state.phase).toBe("series");
    expect(state.ratio).toBe(ratioBefore);
  });
});

describe("refresh widget lifecycle", () => {
  it("uses a waiting arc for unknown page-open and verification stages", () => {
    const opening = reduceRefreshProgress(
      INITIAL_WIDGET_STATE,
      { current: 1, total: 4, title: "Series 1", done: false },
      "opening"
    );
    const verifying = reduceRefreshProgress(
      opening,
      { current: 1, total: 4, title: "Series 1", done: false },
      "verifying"
    );
    const extracting = reduceRefreshProgress(
      verifying,
      { current: 1, total: 4, title: "Series 1", done: false },
      "extracting"
    );

    expect(opening.waiting).toBe(true);
    expect(verifying.waiting).toBe(true);
    expect(extracting.waiting).toBe(false);
  });

  it("never leaves the widget visible forever after a done event", () => {
    let widget = reduceRefreshProgress(
      INITIAL_WIDGET_STATE,
      { current: 1, total: 4, title: "Series 1", done: false },
      null
    );
    expect(widget.visible).toBe(true);
    expect(widget.status).toBe("running");

    widget = reduceRefreshProgress(
      widget,
      { current: 4, total: 4, title: "Completado", done: true },
      null
    );
    expect(widget.visible).toBe(true);
    expect(widget.status).toBe("done");
    expect(widget.phase.ratio).toBe(1);

    // When DONE_HOLD_MS timer fires, widget hides and presence exits to hidden.
    widget = reduceRefreshTimeout(widget);
    expect(widget.visible).toBe(false);

    let presence = nextPresence("shown", widget.visible);
    expect(presence).toBe("leaving");
    presence = exitPresence(presence);
    expect(presence).toBe("hidden");
  });

  it("hides a running widget after the inactivity watchdog timeout", () => {
    expect(REFRESH_INACTIVITY_MS).toBe(90_000);
    const running = reduceRefreshProgress(
      INITIAL_WIDGET_STATE,
      { current: 1, total: 4, title: "Series 1", done: false },
      null
    );
    const inactive = reduceRefreshInactivity(running);

    expect(inactive.visible).toBe(false);
    expect(inactive.status).toBe("idle");
    expect(reduceRefreshInactivity({ ...running, status: "done" })).toEqual({
      ...running,
      status: "done",
    });
  });

  it("stays visible in error state until explicitly dismissed", () => {
    let widget = reduceRefreshProgress(
      INITIAL_WIDGET_STATE,
      { current: 1, total: 4, title: "Series 1", done: false },
      null
    );
    widget = reduceRefreshError(widget);
    expect(widget.visible).toBe(true);
    expect(widget.status).toBe("error");

    // Timeout does not hide an error.
    widget = reduceRefreshTimeout(widget);
    expect(widget.visible).toBe(true);
    expect(widget.status).toBe("error");

    // Clicking dismiss hides it.
    widget = reduceRefreshDismissError(widget);
    expect(widget.visible).toBe(false);
    expect(widget.status).toBe("idle");
  });
});
