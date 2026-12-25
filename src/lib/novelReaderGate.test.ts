import { describe, expect, it } from "vitest";
import { barIsDragged, onScrollBar, handledKey, inputIsRecent, scrollKeyCounts, lookupState, mayRemember, shouldAutoMark, textIsCurrent, type AutoMarkInput } from "./novelReaderGate";

const atEnd: AutoMarkInput = {
  loadedNumber: "5",
  current: "5",
  lastInputAt: 1000,
  now: 1100,
  isRead: false,
  alreadyTried: false,
  alreadySent: false,
  scrollTop: 2170,
  clientHeight: 800,
  scrollHeight: 3000,
};

describe("shouldAutoMark", () => {
  it("marks on a real scroll to the end", () => {
    expect(shouldAutoMark(atEnd)).toBe(true);
  });
  it("does not mark on open or on a restored end position (no user input)", () => {
    expect(shouldAutoMark({ ...atEnd, lastInputAt: null })).toBe(false);
  });
  it("does not mark when the input is old (a font change clamped the scroll)", () => {
    expect(shouldAutoMark({ ...atEnd, now: 1000 + 301 })).toBe(false);
  });
  it("fires once per chapter: a failed attempt is not retried", () => {
    expect(shouldAutoMark({ ...atEnd, alreadyTried: true })).toBe(false);
  });
  it("does not mark a chapter already read", () => {
    expect(shouldAutoMark({ ...atEnd, isRead: true })).toBe(false);
  });
  it("does not mark while the old text is still shown after a chapter switch", () => {
    expect(shouldAutoMark({ ...atEnd, loadedNumber: "5", current: "6" })).toBe(false);
    expect(shouldAutoMark({ ...atEnd, loadedNumber: null, current: "6" })).toBe(false);
  });
  it("does not mark twice, nor a short text, nor mid-chapter", () => {
    expect(shouldAutoMark({ ...atEnd, alreadySent: true })).toBe(false);
    expect(shouldAutoMark({ ...atEnd, scrollTop: 0, scrollHeight: 820 })).toBe(false);
    expect(shouldAutoMark({ ...atEnd, scrollTop: 500 })).toBe(false);
  });
});

describe("remember and lookup", () => {
  it("saves only for the chapter on screen", () => {
    expect(textIsCurrent("5", "5")).toBe(true);
    expect(mayRemember("5", "6", true)).toBe(false);
    expect(mayRemember(null, "5", true)).toBe(false);
    expect(mayRemember("5", "5", false)).toBe(false);
    expect(mayRemember("5", "5", true)).toBe(true);
  });
  it("tells not found apart from failed and loading", () => {
    expect(lookupState(false, false, false)).toBe("loading");
    expect(lookupState(false, true, false)).toBe("failed");
    expect(lookupState(true, false, false)).toBe("notFound");
    expect(lookupState(true, false, true)).toBe("found");
  });
});

describe("handledKey", () => {
  it("takes Escape anywhere and side arrows off controls only", () => {
    expect(handledKey("Escape", true)).toBe("close");
    expect(handledKey("ArrowLeft", false)).toBe("prev");
    expect(handledKey("ArrowRight", false)).toBe("next");
    expect(handledKey("ArrowRight", true)).toBeNull();
    expect(handledKey("a", false)).toBeNull();
  });
});

describe("input window and keys", () => {
  it("counts input only just before the scroll", () => {
    expect(inputIsRecent(null, 5)).toBe(false);
    expect(inputIsRecent(100, 400)).toBe(true);
    expect(inputIsRecent(100, 401)).toBe(false);
    expect(inputIsRecent(100, 50)).toBe(false);
  });
  it("a drag of the scroll bar counts, a press on its track does not", () => {
    expect(barIsDragged(0)).toBe(false);
    expect(barIsDragged(1)).toBe(false);
    expect(barIsDragged(2)).toBe(true);
    expect(onScrollBar(989, 0, 990)).toBe(false);
    expect(onScrollBar(990, 0, 990)).toBe(true);
  });
  it("scroll keys count only with the sheet closed and focus in the stage", () => {
    expect(scrollKeyCounts("ArrowDown", false, true)).toBe(true);
    expect(scrollKeyCounts("ArrowDown", true, true)).toBe(false);
    expect(scrollKeyCounts("ArrowDown", false, false)).toBe(false);
    expect(scrollKeyCounts("a", false, true)).toBe(false);
    for (const k of ["End", "Home", "PageDown", "PageUp", " "]) expect(scrollKeyCounts(k, false, true)).toBe(false);
    expect(scrollKeyCounts("ArrowDown", false, true)).toBe(true);
  });
});
