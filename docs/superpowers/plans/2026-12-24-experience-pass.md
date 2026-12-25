# Experience pass: try everything, then fix and polish (2026-12-24)

Base: `develop` at `9bb9cc6` (v1.3.1). The author asked for a long unattended pass by specialised teams: use the whole app hard,
fix what fails, and make what exists feel much better. A new feature only when it is
really good, very few of them, and none that gets in the way of using the app. Everything stays in `develop`:
no `main`, tag or release until the author has reviewed it and the Linux checks have passed.

The request was dictated and some words were garbled. Read as: "de velo" = develop, "Uruguay" = UI, "recortes de las pantallas
en streaming" = how the clean player crops and frames the video, "andrococo" = Android (ad blocking has its own track anyway).

## Phase 1: use it
Release build with its own identifier and a copy of the database (and empty data), without the debugging port. Every screen of
both modes at 940 and 1280 px, light and dark, three languages, reduced motion; stress (fast scrolling, fast tab, filter and
title changes, double clicks, downloads cancelled midway, a refresh with viewers open); failure (offline, slow or dead sites).

## Phase 2: tracks
| Track | Owns | Gate |
| --- | --- | --- |
| A. Ad blocking | `src-tauri/src/ad_block*` (with `ad_block/popup_guard.js`), `src-tauri/filters/` | request log before and after on real players, video still playing |
| B. Framing of the video | `src-tauri/src/clean_player.rs` | pictures per site and server at several sizes |
| C. Smoothness | lists, reads, loading states | longest frame, idle CPU, memory against 1.3.1 |
| D. Motion | transitions, finishing an episode or a show | transform and opacity only, interruptible, reduced motion, nothing running at rest |
| E. Security | capabilities, CSP, local servers, URL checks, dependencies | a test per fix |
| F. Android | Android build and mobile layout | walked on the emulator |
| G. Defects of phase 1 | what they touch | repro before, gone after |

No database migration and no change to the sync format. One PR per track into `develop`, each with an independent review and
green CI. At the end the merged result is built and walked again.

## Result (2026-12-25)
Merged into `develop`, each with a review and green CI. Nothing was released.

| Track | Pull request | What it changed |
| --- | --- | --- |
| Motion, finishing a show | #345 | a card when the last episode is watched, and what to go on with |
| Security | #346, #349 | scraped pages cannot reach the app, private addresses, downloads or permissions |
| Defects | #347, #348, #352 | what a night of use found; undo of marks keeps the dates |
| Framing | #355 | the player of every site fits the window, with a black veil until it is ready |
| Manga | #356, #358, #363, #365 | numbering, undo, end of a chapter, download queue, arrows between chapters |
| Screens and smoothness | #359 | failed reads say so, one gesture for every grid, drawn icons, one card redrawn per mark |
| Pages that do not open | #357, #360 | plain words and a button instead of the error of the browser |
| Ad blocking | #361 | Savefiles, Mixdrop and Voe; a log that can be replayed |
| Linux | #350, #351, #353, #354, #362, #364 | window size, ad lists, language of the refresh bar, missing GStreamer plugins |
| Android | #366 | back closes what is open, and nothing is cut or covered; only tried on the emulator |

Opened on Windows on 2026-12-25 with everything together: TioAnime, JKAnime, MonosChinos, GogoAnime, AnimeFLV and AnimeYT show
their player framed. AnimeFenix does too, but its video host answers 403.

## Left as it is
- The addresses stored for Aniwaves (`aniwaves.ru`) open a blank page, and an old AnimeLand address goes to its home page.
- AnimeYT and Byse/Filemoon sometimes ask for a human check. Doodstream and Lulu do not resolve.
- Manga-Oni numbers Solo Leveling one higher than the other sites. The daily figures of manga count chapters 0 and 0.01.
- The percentages of the genres and the total above them do not add up to the same figure.
- "Delete completely" in Discarded does not ask first. The guided tour skips finished steps when going back.
- A new user sees no sign of the manga on the first screen; the language of the chapters is only among the library filters.
- On Windows a bad certificate still shows the page of the browser.
