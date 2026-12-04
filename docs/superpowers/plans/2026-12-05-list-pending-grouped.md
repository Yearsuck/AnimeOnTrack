# Proposal: grouped `list_pending` payload (perf audit #9)

Status: **proposed, waiting for approval. No code written.** It changes the command contract.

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

## Question for the author

Approve the `PendingGroup` contract?
