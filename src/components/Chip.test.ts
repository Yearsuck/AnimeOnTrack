import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Chip } from "./Chip";

describe("Chip", () => {
  it("says aloud whether it is selected", () => {
    const html = (active?: boolean) => renderToStaticMarkup(createElement(Chip, { active }, "x"));
    expect(html(true)).toContain('aria-pressed="true"');
    expect(html(false)).toContain('aria-pressed="false"');
    expect(html(), "not a toggle").not.toContain("aria-pressed");
  });
});
