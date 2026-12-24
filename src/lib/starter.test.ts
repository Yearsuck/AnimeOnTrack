import { describe, expect, it } from "vitest";
import type { StarterEntry, StarterSaga } from "../api";
import { addedMessage, countTitles, isMine, movePick, readListFile, titlesOf, togglePick, type Picks } from "./starter";

const entry = (id: number, over: Partial<StarterEntry> = {}): StarterEntry => ({
  id,
  title: `Part ${id}`,
  format: "TV",
  year: 2010 + id,
  episodes: 12,
  releasing: false,
  aired: 0,
  mine: null,
  ...over,
});
const saga: StarterSaga = {
  id: 1,
  title: "Saga",
  cover_url: null,
  entries: [entry(1), entry(2), entry(3, { releasing: true, aired: 4, episodes: null })],
};
const none: Picks = new Map();

describe("starter picks", () => {
  it("marks a whole saga with one click and unmarks it with another", () => {
    const one = togglePick(none, saga, "seen");
    expect(one.get(1)).toMatchObject({ mode: "seen", upto: 3 });
    expect(togglePick(one, saga, "seen").size).toBe(0);
    expect(togglePick(one, saga, "want").get(1)?.mode).toBe("want");
    expect(none.size).toBe(0);
  });

  it("follows the part still coming out, up to date, instead of calling it seen", () => {
    const titles = titlesOf(togglePick(none, saga, "seen"));
    expect(titles.map((t) => [t.anilist_id, t.watched_externally, t.followed, t.highest_seen_episode])).toEqual([
      [1, true, false, 12],
      [2, true, false, 12],
      [3, false, true, 4],
    ]);
  });

  it("stops at the part the user says, within the saga", () => {
    let picks = togglePick(none, saga, "seen");
    picks = movePick(picks, 1, 1);
    expect(picks.get(1)?.upto).toBe(3);
    picks = movePick(movePick(movePick(picks, 1, -1), 1, -1), 1, -1);
    expect(picks.get(1)?.upto).toBe(1);
    expect(titlesOf(picks)).toHaveLength(1);
    expect(movePick(picks, 9, 1)).toBe(picks);
  });

  it("watching a part means having seen the ones before", () => {
    const titles = titlesOf(movePick(togglePick(none, saga, "watching"), 1, -1));
    expect(titles.map((t) => [t.anilist_id, t.watched_externally, t.followed, t.highest_seen_episode])).toEqual([
      [1, true, false, 12],
      [2, false, true, 0],
    ]);
  });

  it("wants only the first part, and leaves alone what is already there", () => {
    expect(titlesOf(togglePick(none, saga, "want")).map((t) => t.backlog_status)).toEqual(["want"]);
    const had = { ...saga, entries: [entry(1, { mine: "seen" }), entry(2)] };
    expect(isMine(had)).toBe(false);
    expect(titlesOf(togglePick(none, had, "seen")).map((t) => t.anilist_id)).toEqual([2]);
    expect(isMine({ ...saga, entries: [entry(1, { mine: "want" })] })).toBe(true);
  });

  it("counts a list by shelf", () => {
    const titles = titlesOf(togglePick(none, saga, "seen"));
    expect(countTitles([...titles, { ...titles[2], watch_status: "dropped" }])).toEqual({
      seen: 2,
      watching: 1,
      want: 0,
      other: 1,
    });
  });

  it("says after saving what it did not recognise, naming a few", () => {
    const say = (key: string, params?: Record<string, unknown>) => `${key} ${JSON.stringify(params)}`;
    const report = (skipped_titles: string[]) => ({ anime: 3, manga: 0, skipped: skipped_titles.length, skipped_titles });
    const t = say as Parameters<typeof addedMessage>[1];
    expect(addedMessage(report([]), t)).toBe('starter.saved {"count":3}');
    expect(addedMessage(report(["a", "b", "c", "d", "e", "f"]), t)).toContain('{"count":6,"titles":"a, b, c, d, e…"}');
  });

  it("reads an export file, zipped or not", async () => {
    const xml = "<myanimelist>ñ</myanimelist>";
    expect(await readListFile(new File([xml], "a.xml"))).toBe(xml);
    const zipped = await new Response(new Blob([xml]).stream().pipeThrough(new CompressionStream("gzip"))).blob();
    expect(await readListFile(new File([zipped], "a.xml.gz"))).toBe(xml);
  });
});
