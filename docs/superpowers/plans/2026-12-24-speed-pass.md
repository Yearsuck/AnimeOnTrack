# Speed pass (2026-12-24)

Asked for: "x100 faster in everything". Not possible for what waits on a site or on AniList, nor needed for reads that
already take 1 ms. What was left were the reads over the whole library, repeated after every write and every minute.

Measured on a copy of a real database (6,466 series, 9,603 episodes, 22,746 catalogue titles), release build, time of the
command in ms, worked out when asked for against prepared beforehand:

| Read | Before | Ready |
|---|---|---|
| Pending, its count | 25 | 0.01 |
| Library | 42 | 0.04 |
| On air | 91 | 0.01 |
| Statistics: summary, insights | 55, 108 | 0.01 |
| Statistics: genre and tag cards | 49, 78 | 0.01 |
| Catalogue filter lists | 49 | 0.01 |
| Taste behind the discover deck | 188 | 0.01 |

These are the backend's times, not what the eye sees: the window still has to draw. Right after a write, before the
thread is done (up to 1 s for everything, the first screens first), a read costs what it did.

Done: `commands/heavy_reads.rs`, `Db::quietly`, faster start of the clean player, the Pending tab counts what its list has.

Found by running the app: a time limit per read let the thread use 28 % of a core during the catalogue update that follows
a start. One budget for all of them and the quiet writes left it at 3-6 % (1 % without the thread).

Left alone: "hide watched" in the catalogue (60 ms), linking titles (300 ms, in the background), the time a site takes to
answer, and opening the player's window ahead of time (memory for something that may not be used).
