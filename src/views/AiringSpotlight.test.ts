import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { I18nProvider } from "../i18n";
import type { AiringItem } from "../types";
import { AiringSpotlight } from "./AiringSpotlight";

const mk = (id: number) => ({ series: { id, title: `T${id}`, cover_url: null, followed: false } }) as unknown as AiringItem;

describe("AiringSpotlight", () => {
  it("leaves only the slide on screen within reach of the keyboard", () => {
    const banner = createElement(AiringSpotlight, { items: [mk(1), mk(2), mk(3)], onOpenSeries: () => {} });
    const html = renderToStaticMarkup(createElement(I18nProvider, null, banner));
    const slides = [...html.matchAll(/<div class="spotlight-slide"([^>]*)>/g)].map((m) => m[1].includes("inert"));
    expect(slides).toEqual([false, true, true]);
  });
});
