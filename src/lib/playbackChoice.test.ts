import { expect, it } from "vitest";
import { modeFor } from "./playbackChoice";

it("no is the button, unless nothing at all was wanted", () => {
  expect(modeFor(true, "off")).toBe("auto");
  expect(modeFor(false, "auto")).toBe("button");
  expect(modeFor(false, "button")).toBe("button");
  expect(modeFor(false, "off")).toBe("off");
});
