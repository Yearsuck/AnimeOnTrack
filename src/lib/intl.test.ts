import { describe, expect, it } from "vitest";
import { dateFormat, formatDay, numberFormat } from "./intl";

describe("kept formatters", () => {
  it("builds one formatter per locale and options", () => {
    expect(numberFormat("es-ES")).toBe(numberFormat("es-ES"));
    expect(numberFormat("es-ES")).not.toBe(numberFormat("en-GB"));
    expect(numberFormat("es-ES", { maximumFractionDigits: 1 })).not.toBe(numberFormat("es-ES"));
    expect(dateFormat("en", { month: "short" })).toBe(dateFormat("en", { month: "short" }));
  });
});

describe("formatDay", () => {
  const long = { weekday: "long", year: "numeric", month: "long", day: "numeric" } as const;
  it("prints the same text as toLocaleDateString", () => {
    const day = new Date("2026-12-24T00:00:00");
    for (const lang of ["es", "en", "ca"]) {
      expect(formatDay("2026-12-24", lang, long)).toBe(day.toLocaleDateString(lang, long));
    }
  });
  it("returns text that is not a day as it is", () => {
    expect(formatDay("unknown", "es", long)).toBe("unknown");
  });
});
