import { describe, expect, it, vi } from "vitest";
import { ca } from "../i18n/catalog/ca";
import { en } from "../i18n/catalog/en";
import { es } from "../i18n/catalog/es";
import { otherSiteError } from "./onboardingError";

describe("otherSiteError", () => {
  it("shows a short localised message and keeps the technical text in the console", () => {
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    const technical = "ninguna web funcionó; último error: https://x/: x did not answer: error sending request";
    for (const catalog of [es, en, ca]) {
      const shown = otherSiteError(technical, (key) => catalog[key]);
      expect(shown).toBe(catalog["onboarding.otherFailed"]);
      expect(shown).toBeTruthy();
      expect(shown).not.toContain("error sending request");
    }
    expect(log).toHaveBeenCalledWith(expect.any(String), technical);
    log.mockRestore();
  });
});
