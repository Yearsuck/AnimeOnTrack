# Running on small computers (2026-12-24)

Whole process tree (app and WebView2), release build, copy of a real library, held to one core of a Ryzen 7 7840HS. Private
memory; CPU as a share of one core, average of 8 s. One run each, so a few points and some tens of MB are noise.

| State | Before | After |
|---|---|---|
| CPU drawing (GPU process and page) on a quiet screen | 6-9 % | 0-1 % |
| CPU of everything, quiet screens | 6-14 % | 2-7 %, the app's own work after a start |
| Memory of the app's own process | 80-98 MB | 44-67 MB |
| Memory, minimised | 295 MB | 202 MB |
| Memory, after visiting every screen | 518 MB | 496 MB |
| Memory, player just opened | 756 MB | 743 MB |
| Memory, player in front for 45 s | not measured | 340 MB |

Done: the hidden spinner no longer turns; no blur on the bar and the posters' chips; `idle_memory.rs`; SQLite's cache from 32 to
16 MB (8 makes the reads take twice as long), and the background reader hands its own back after each round; the statistics are worked out again every quarter of an hour, not every minute.

Tried and left out: unloading the ad blocker (it only takes 10 MB) and capping the GPU memory with a browser flag (5-15 %,
and every window has to be created with the same flags).

Not tested: a really slow or 4 GB computer (one fast core is not a slow one), integrated graphics of old laptops, Linux and Android.
