import { describe, expect, it } from "vitest";
import { translate } from "../i18n";
import { openErrorText } from "./linkError";

describe("openErrorText", () => {
  it("says in plain words that nothing can open the link", () => {
    const raw = "No Activity found to handle Intent { act=android.intent.action.VIEW dat=https://anilist.co/... }";
    expect(openErrorText(raw)).toBe(translate("common.linkFailed"));
  });
  it("keeps any other error as it is", () => {
    expect(openErrorText(new Error("boom"))).toBe("boom");
    expect(openErrorText("boom")).toBe("boom");
  });
});
