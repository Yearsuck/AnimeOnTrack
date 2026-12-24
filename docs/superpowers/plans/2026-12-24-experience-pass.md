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

## Findings and result
Written here as the tracks finish.
