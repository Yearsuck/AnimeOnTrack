import { describe, expect, it, vi } from "vitest";
import type { ReadingDownload } from "../api";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("../api", () => ({ readingDownloads: vi.fn() }));

import { applyEvent, applyRows, batchSizes, notDownloaded, percentOf, summarize, type ReadingItems } from "./readingDownloads";

const row = (number: string, status: ReadingDownload["status"], manga_id = 1): ReadingDownload => ({
  manga_id,
  number,
  language: "",
  status,
  source: null,
  source_chapter_id: null,
  copy_language: null,
  bytes: 0,
  error: null,
});
const event = (number: string, status: "downloading" | "downloaded" | "failed" | "removed", done = 0, total = 0) => ({
  manga_id: 1,
  number,
  language: "",
  status,
  done,
  total,
  error: null,
});
const empty: ReadingItems = new Map();

describe("reading downloads", () => {
  it("follows a chapter from the queue to the disk and out", () => {
    let items = applyRows(empty, [row("1", "queued"), row("2", "downloaded")]);
    items = applyEvent(items, event("1", "downloading", 5, 20));
    expect(percentOf(items.get("1||1")!)).toBe(25);
    expect(summarize(items, 1)).toEqual({ downloaded: 1, active: 1, failed: 0 });
    items = applyEvent(items, event("1", "downloaded"));
    expect(summarize(items)).toEqual({ downloaded: 2, active: 0, failed: 0 });
    items = applyEvent(items, event("2", "removed"));
    expect([...items.keys()]).toEqual(["1||1"]);
  });

  it("keeps the progress of a chapter when the table is read again", () => {
    const running = applyEvent(empty, event("1", "downloading", 3, 4));
    expect(applyRows(running, [row("1", "queued")]).get("1||1")).toMatchObject({ status: "downloading", done: 3 });
    expect(applyRows(running, [row("1", "failed")]).get("1||1")).toMatchObject({ status: "failed", done: 0 });
    expect(applyRows(running, []).size).toBe(0);
  });

  it("offers what is neither on disk nor on its way", () => {
    const items = applyRows(empty, [row("1", "downloaded"), row("2", "queued"), row("3", "failed"), row("4", "queued", 2)]);
    expect(notDownloaded(items, 1, ["1", "2", "3", "4"])).toEqual(["3", "4"]);
    expect(notDownloaded(items, 1, ["1"], "es")).toEqual(["1"]);
    expect(batchSizes(4)).toEqual([]);
    expect(batchSizes(25)).toEqual([5, 10]);
    expect(batchSizes(400)).toEqual([5, 10, 25, 50]);
  });

  it("says nothing of the percent before the pages are known", () => {
    expect(percentOf({ done: 0, total: 0 })).toBeNull();
  });
});
