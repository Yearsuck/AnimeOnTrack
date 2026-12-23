import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  mangaChapters: vi.fn(),
  mangaGetLanguages: vi.fn(async () => "es,en"),
  mangaChapterPageCount: vi.fn(async () => 20),
  mangaChapterPage: vi.fn(async () => "path"),
}));
vi.mock("../api", () => api);

import { warmOnIntent } from "./warmChapter";

const row = (id: string, language: string) => ({
  number: "1",
  language,
  source: "mangadex",
  source_chapter_id: id,
  group_name: null,
  external_url: null,
  published_at: null,
  downloaded: false,
});

describe("warming a chapter", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
    api.mangaChapters.mockResolvedValue({ chapters: [row("en1", "en"), row("es1", "es")], read: [] });
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("waits for the pointer to rest, then gets the first pages of the best copy, once", async () => {
    const button = warmOnIntent({ id: 1, anilist_id: 10 }, "1");
    button.onPointerEnter();
    button.onPointerLeave();
    await vi.advanceTimersByTimeAsync(500);
    expect(api.mangaChapters).not.toHaveBeenCalled();

    button.onPointerEnter();
    await vi.advanceTimersByTimeAsync(500);
    button.onPointerDown();
    await vi.advanceTimersByTimeAsync(0);
    expect(api.mangaChapterPageCount).toHaveBeenCalledExactlyOnceWith("mangadex", "es1");
    expect(api.mangaChapterPage).toHaveBeenCalledTimes(3);
  });

  it("tries again after a failure", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    api.mangaChapterPageCount.mockRejectedValueOnce(new Error("offline"));
    const button = warmOnIntent({ id: 2, anilist_id: 20 }, "1");
    button.onPointerDown();
    await vi.advanceTimersByTimeAsync(0);
    button.onPointerDown();
    await vi.advanceTimersByTimeAsync(0);
    expect(api.mangaChapterPageCount).toHaveBeenCalledTimes(2);
    expect(api.mangaChapterPage).toHaveBeenCalledTimes(3);
  });
});
