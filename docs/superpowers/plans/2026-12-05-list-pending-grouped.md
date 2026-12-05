# Proposal: grouped `list_pending` payload (perf audit #9)

Status: **implemented** on `perf/pending-grouped` (approved; not yet merged). The command returns
`PendingGroup[]`; series with non-contiguous rows are merged into their first group.

`serde_json::to_vec(..).len()` in bytes, from a temporary test on a synthetic in-memory fixture
(`file:` cover path of about 140 characters, `data:` cover of 100 KB):

| Cover | Shows x episodes | Flat (before) | Grouped (after) |
| --- | --- | --- | --- |
| `file:` | 100 x 5 | 252,613 | 118,665 |
| `file:` | 100 x 20 | 1,013,974 | 376,596 |
| `file:` | 25 x 1 | 12,559 | 12,634 |
| `data:` | 100 x 5 | 51,397,113 | 10,347,565 |
| `data:` | 100 x 20 | 205,591,974 | 10,605,496 |
| `data:` | 25 x 1 | 2,569,784 | 2,569,859 |

With one episode per show the grouped payload is 3 bytes per show larger. How often `data:` covers
occur on real data was not measured. The text below is the proposal as approved.

## Problem

`list_pending` returns one `{ series, episode }` per episode, so every episode repeats its show's
title, URLs and cover. `cover_url` can be a `data:` URL (the query in `db/airing.rs` allows it).
The payload size on real data has not been measured.

## Proposed contract

```ts
export interface PendingGroup {
  series: Series;
  episodes: Episode[];
}
listPending(sort?): Promise<PendingGroup[]>
```

Order of groups and of episodes stays as the flat list has it today. `Pending.tsx` already
regroups by `series.id`, so that code goes away. The header count becomes the sum of
`episodes.length`.

`Db::list_pending` keeps its flat result (its tests stay as they are); only
`commands/library.rs` groups before serialising.

## Files

`src-tauri/src/commands/library.rs`, `src/types.ts`, `src/api.ts`, `src/views/Pending.tsx`
and `src/views/Pending.test.ts`.

## First step

Measure `serde_json::to_vec(..).len()` before and after on a scaled fixture, with `file:` and
with `data:` covers. If only `file:` covers occur in practice, the gain is small and the change
may not be worth it.
