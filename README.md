<a id="readme-top"></a>

<!-- PROJECT SHIELDS -->
<div align="center">

[![Latest Release][release-shield]][release-url]
[![Total Downloads][downloads-shield]][downloads-url]
[![Stars][stars-shield]][stars-url]
[![Forks][forks-shield]][forks-url]
[![Issues][issues-shield]][issues-url]
[![License][license-shield]][license-url]
[![Platform][platform-shield]][platform-url]

</div>

<!-- PROJECT LOGO & HEADER -->
<br />
<div align="center">
  <a href="https://github.com/Yearsuck/AnimeOnTrack">
    <img src="src-tauri/icons/128x128.png" alt="AnimeOnTrack Logo" width="96" height="96" />
  </a>

  <img src="https://capsule-render.vercel.app/api?type=waving&color=0:0b1521,100:4aa8ff&height=190&section=header&text=AnimeOnTrack&fontSize=52&fontColor=e9eff5&fontAlignY=36&animation=fadeIn&desc=Stop%20refreshing%20the%20site.%20Let%20the%20app%20refresh%20it.&descAlignY=58&descSize=15&descColor=9fd4ff" width="100%" alt="AnimeOnTrack Banner" />

  <p align="center">
    <strong>A high-performance, local-first anime tracker and offline downloader for Windows and Linux.</strong>
    <br />
    Tracks currently-airing anime, notifies you the second a new episode drops, downloads episodes for offline viewing, and unifies your progress across ten streaming sites — without an account or cloud lock-in.
    <br />
    <br />
    <a href="https://github.com/Yearsuck/AnimeOnTrack/releases/latest"><strong>⬇ Download Installer (v1.5.2) »</strong></a>
    <br />
    <br />
    <a href="#about-the-project">About The Project</a>
    ·
    <a href="#key-features">Key Features</a>
    ·
    <a href="#supported-streaming-sites">Supported Sites</a>
    ·
    <a href="#getting-started">Getting Started</a>
    ·
    <a href="https://github.com/Yearsuck/AnimeOnTrack/issues/new?labels=bug">Report Bug</a>
    ·
    <a href="https://github.com/Yearsuck/AnimeOnTrack/issues/new?labels=enhancement">Request Feature</a>
  </p>
</div>

<!-- TABLE OF CONTENTS -->
<details>
  <summary><strong>Table of Contents</strong></summary>
  <ol>
    <li>
      <a href="#about-the-project">About The Project</a>
      <ul>
        <li><a href="#the-premise">The Premise</a></li>
        <li><a href="#built-with">Built With</a></li>
      </ul>
    </li>
    <li><a href="#key-features">Key Features</a></li>
    <li><a href="#supported-streaming-sites">Supported Streaming Sites</a></li>
    <li>
      <a href="#getting-started">Getting Started</a>
      <ul>
        <li><a href="#prebuilt-binaries">Prebuilt Binaries</a></li>
        <li><a href="#prerequisites">Prerequisites</a></li>
        <li><a href="#installation--development">Installation & Development</a></li>
        <li><a href="#build--test-suite">Build & Test Suite</a></li>
      </ul>
    </li>
    <li><a href="#architecture--engineering-highlights">Architecture & Engineering Highlights</a></li>
    <li><a href="#project-layout">Project Layout</a></li>
    <li><a href="#whats-new-in-v152">What's New in v1.5.2</a></li>
    <li><a href="#previous-release-v151">Previous release: v1.5.1</a></li>
    <li><a href="#previous-release-v150">Previous release: v1.5.0</a></li>
    <li><a href="#previous-release-v131">Previous release: v1.3.1</a></li>
    <li><a href="#previous-release-v130">Previous release: v1.3.0</a></li>
    <li><a href="#previous-release-v120">Previous release: v1.2.0</a></li>
    <li><a href="#previous-release-v110">Previous release: v1.1.0</a></li>
    <li><a href="#previous-release-v100">Previous release: v1.0.0</a></li>
    <li><a href="#previous-release-v0390">Previous release: v0.39.0</a></li>
    <li><a href="#previous-release-v0381">Previous release: v0.38.1</a></li>
    <li><a href="#previous-release-v0370">Previous release: v0.37.0</a></li>
    <li><a href="#previous-release-v0360">Previous release: v0.36.0</a></li>
    <li><a href="#previous-release-v0350">Previous release: v0.35.0</a></li>
    <li><a href="#previous-release-v0340">Previous release: v0.34.0</a></li>
    <li><a href="#previous-release-v0330">Previous release: v0.33.0</a></li>
    <li><a href="#previous-release-v0320">Previous release: v0.32.0</a></li>
    <li><a href="#previous-release-v0310">Previous release: v0.31.0</a></li>
    <li><a href="#previous-release-v0300">Previous release: v0.30.0</a></li>
    <li><a href="#previous-release-v0291">Previous release: v0.29.1</a></li>
    <li><a href="#previous-release-v0290">Previous release: v0.29.0</a></li>
    <li><a href="#previous-release-v0280">Previous release: v0.28.0</a></li>
    <li><a href="#previous-release-v0272">Previous release: v0.27.2</a></li>
    <li><a href="#previous-release-v0271">Previous release: v0.27.1</a></li>
    <li><a href="#previous-release-v0270">Previous release: v0.27.0</a></li>
    <li><a href="#previous-release-v0260">Previous release: v0.26.0</a></li>
    <li><a href="#previous-release-v0250">Previous release: v0.25.0</a></li>
    <li><a href="#previous-release-v0243">Previous release: v0.24.3</a></li>
    <li><a href="#previous-release-v0242">Previous release: v0.24.2</a></li>
    <li><a href="#previous-release-v0241">Previous release: v0.24.1</a></li>
    <li><a href="#previous-release-v0240">Previous release: v0.24.0</a></li>
    <li><a href="#previous-release-v0230">Previous release: v0.23.0</a></li>
    <li><a href="#previous-releases-v0110-to-v0220-highlights">Previous releases: v0.11.0 to v0.22.0 highlights</a></li>
    <li><a href="#previous-release-v0100">Previous release: v0.10.0</a></li>
    <li><a href="#previous-release-v090">Previous release: v0.9.0</a></li>
    <li><a href="#previous-release-v080">Previous release: v0.8.0</a></li>
    <li><a href="#contributing">Contributing</a></li>
    <li><a href="#a-note-on-piracy">A Note on Piracy</a></li>
    <li><a href="#disclaimer">Disclaimer</a></li>
    <li><a href="#license">License</a></li>
    <li><a href="#acknowledgments">Acknowledgments</a></li>
  </ol>
</details>

---

## About The Project

### The Premise

Streaming sites host almost every title currently airing, but their catalogs and release schedules sit behind Cloudflare anti-bot verification. A plain HTTP client gets `403 Forbidden` from a page that asks for the Turnstile/JavaScript challenge, which takes a real, modern rendering engine to pass.

**AnimeOnTrack** asks for a page over plain HTTP first and, when that is not enough, embeds a hidden WebView2 browser instance to transparently solve challenges, parses the rendered DOM inside native Rust, and alerts you the instant an episode drops for any series in your library. You decide what to watch; the app handles the tracking.

Crucially, the app maintains an **offline mirror of the AniList catalog (~22,000 titles)** inside an embedded SQLite database. Browsing, filtering, franchise aggregation, and deck discovery run locally at sub-millisecond speeds — the streaming site is only queried when strictly required.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

### Built With

* [![Tauri][tauri-shield]][tauri-url]
* [![Rust][rust-shield]][rust-url]
* [![React][react-shield]][react-url]
* [![TypeScript][typescript-shield]][typescript-url]
* [![Vite][vite-shield]][vite-url]
* [![SQLite][sqlite-shield]][sqlite-url]
* [![Three.js][threejs-shield]][threejs-url]

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Key Features

### 🚀 Your years of anime, in a minute
The first run asks for your language and then **what you have already seen**. Three ways in, to mix as you like:
- **Your AniList or MyAnimeList user name** (public lists): titles, states, progress and scores. MyAnimeList's export file (`.xml`, `.xml.gz`) works too.
- **Cards of the most popular sagas**: one click marks the whole saga as seen, being watched or wanted, and `−`/`+` says up to which part.
- **Paste a list** from your notes in the search box, one title per line.

What you are watching is then looked up on your site and lands in Pending with your progress. It is also in the empty Library, in Settings and in **Ctrl+K** ("Add what I have already seen"). It only ever adds. In the catalogue, **▶ Watch** on a search result starts a show and opens its first episode in one click.

### 🧭 A tour done on the real app
While you answer, the app finds a working site by itself. Then a tour rings the real buttons and waits until you press them: follow a show, see its episodes in Pending, choose which site to watch on, download an episode, mark it seen, drop it or unfollow it. The first time you switch to Manga a second tour does the same with a title and the reader. Leave at any point; both can be replayed from Settings.

**Ctrl+K** opens the quick search from any screen: type part of a name to open a title of your library, your manga or the catalogue, or to jump to a screen.

Following a show reads its episodes at once, so it reaches Pending in a second or two instead of at the next refresh. In Pending, the arrow next to **Watch** downloads that episode or looks for it on the other sites.

### 📖 Manga: follow and read in the app
Search AniList, follow a title and say which chapter you are on; new chapters show up under the **Manga** switch in Pending. Chapters come from MangaDex (Spanish and English), Atsumaru, MangaTaro, Weeb Central, Mangapill and MangaKatana (English), Manga-Oni, ManhwaWeb, LectorTMO and InManga (Spanish), merged by chapter number, and open in a built-in reader: pages or vertical strip, right-to-left or left-to-right, swipe, tap zones, keyboard, double-tap zoom, one button to the next chapter at the end, and arrows to the one before or after at any moment. Pending lists every chapter left per title: mark one read (the earlier ones follow, with an Undo for a few seconds) or catch up with the whole title. Chapters that are only published on an official site open there. The **Chapter sources** panel of a followed title lists each source and whether it has the series, and lets you unlink a source that matched the wrong one (its chapters are removed), link it again, or choose the title yourself by searching that source (useful when a series is listed under a different name). A source that was never asked, for instance because it does not serve your languages, is shown as such instead of "Not found", and a source whose saved entry has disappeared is searched again. No source carries every chapter of every series, especially licensed ones, and a series listed only under a name neither AniList nor MangaDex knows may not be found. Following a title answers at once and its chapters appear as each source responds; if a source gives no pages for a chapter, the reader goes on with the next one and says so, and its settings let you pick the source. Each chapter shows its source, and its scanlation group when the source names one.

Each followed title has a reading state: Reading, Planned, Completed, On hold or Dropped. Only titles you are reading are checked for new chapters and listed in Pending. The manga Library has a tab per state, a title search, sorting, and the same filters as anime (format, publication status, genres to include or exclude), plus a selection mode to change several titles at once. The manga Catalog shows a featured title, rails (popular, manhwa, manhua, new releases, light novels), genre browsing, AniList search and the filter drawer of the anime catalogue (status, genres, format, score, dates, order). The manga Statistics page works like the anime one, with the same three tabs: a summary (chapters read, estimated reading time, completion, titles, a yearly heatmap and the last 30 days, your library by state, top titles and authors, decades, record, streak, reading hours, popularity and titles you left half-read), a 3D graph of your titles by genre, and ranked genre and tag cards with the split by type (manga, manhwa, manhua, novel). Times are estimates, since reading speed is not measured. Light novels are read in the app from LNORI, LibRead, Baka-Tsuki, ReadNovelFull, Bunkobon (English), TuNovelaLigera, Saitou Translations and Devilnovels (Spanish), and have a progress counter: "Volume 7 of 23" (or "Chapter 120 of 300" for web novels), a +1 button with Undo, a number you can type and a switch between volumes and chapters. Reaching the total offers to mark the title Completed, novels you are reading appear in Pending, and Statistics count novel volumes and chapters apart from manga chapters.

### 💾 Offline Downloads & Auto-Cleanup
* **Per-series downloads panel**: download one episode, **every pending episode of a series** (oldest first, up to two transfers at a time from different hosts, HLS segments in parallel), cancel a running one or stop them all from Pending, play it offline, or delete a series' downloads **without touching its watched state**.
* **Manga, manhwa and light novels too**: download one chapter, the next 5, 10, 25 or 50, or everything left of a title, and from Pending the next few of every title at once. Downloaded chapters open first in the reader and need no connection; if a source fails, the next one is tried, and an interrupted chapter goes on from the pages it has. They are removed once read, like episodes (Settings turns it off).
* **A player of its own** (Windows and Linux): downloaded episodes open in a window of the app that skips the opening, resumes where you left it, shows the picture under the pointer on the timeline, changes the speed (0.5x to 2x) and goes on to the next episode, downloaded or on its site. It works without a connection: the times of the opening are looked up when the episode is downloaded. If a file does not play there, one click opens it in your computer's player.
* **Android offline playback and data control**: downloaded episodes open in an installed video player; Settings → Data lets you allow large automatic syncs and downloads on metered mobile networks (off by default). A first-run catalog snapshot and manual Catalog sync remain available.
* **Seven download-capable sites, many hosts**: TioAnime, JKAnime, animeyt.cc, GogoAnime, AnimeFLV, MonosChinos and AnimeFenix, through Mp4upload, YourUpload, Mediafire, Mega, Streamtape, Mixdrop, Vidhide, VOE, Ok.ru and direct mp4 players, plus a built-in HLS downloader for stream-only hosts. If a server fails the next one is tried, then the other sites; an interrupted download goes on from where it was, and the queue survives a restart. See [`docs/superpowers/plans/2026-10-14-download-sources-research.md`](docs/superpowers/plans/2026-10-14-download-sources-research.md) for what each site serves and what cannot be done (captcha, encrypted or anti-bot hosts).
* **Quarantine before a file is kept**: every download is a `.part` until it is a real, well-formed video container (MP4, MPEG-TS or Matroska, checked end to end, with no Windows executable hidden inside; the extension comes from the bytes, never the URL; HLS segments are checked one by one) and Windows Defender finds nothing. Kept files get the Mark of the Web and the downloads folder denies *execute* on its files. This is hardening, not a virtual machine.
* **Auto-Delete on Seen**: the local file is removed once the episode is marked watched.

### 🖼️ AniList Spotlight & Landscape Banners
* **Wide Cinematic Banners**: The Airing Spotlight carousel fetches high-definition landscape banners directly from AniList's GraphQL API.
* **Graceful Cover Fallback**: Automatic fallback to high-resolution portrait posters whenever an official banner is unavailable.
* **In-App Anime Trailers**: Watch official YouTube trailers embedded directly in the Airing series detail view and catalog info sheets (`TrailerBox.tsx`).
* **Browse related titles in the app**: prequels, sequels and spin-offs open in the app's own sheet instead of AniList's page, and you can keep jumping from one to the next and step back (back button, Escape or system back). A manga's related manga opens its page, and its related anime opens the anime sheet.

### 🏷️ Watch States for Anime
* **Five states**: every followed show is Watching, Planned, Completed, On hold or Dropped, chosen with chips on the series page or from the card menu in the Library, which has a tab per state. The state applies to the show on every site.
* **Only Watching shows count**: On hold, Dropped, Planned and Completed shows leave Pending and send no notifications; On hold, Dropped and Planned shows are not checked for new episodes either, but keep their library row and progress. Unfollowing clears the state.
* **The end of a show**: when you mark its last episode a small card sums it up, takes your score while it is fresh and offers the next season. It leaves by itself.
* **Completed shows keep watching for a new season**: if a Completed show you had started gets an episode past the last one you saw, it goes back to Watching with a "New season of ..." notification. When AniList lists an airing sequel you do not follow, the Library card and the series page show a "New season airing" chip that opens it, and you are told once per sequel.

### ⚡ Intelligent Airing Detection
* **Sub-2-Second Quiet Scans**: Release schedule heuristics skip titles that cannot have updated yet, cutting refresh cycles from ~510s down to ~1.5s.
* **AniList-Driven Next-Episode Timing**: Airing schedule dates and next-episode countdowns synchronize directly from AniList, auto-refreshed periodically with focus-aware prioritization.
* **App-Wide Limits**: At most 6 plain HTTP requests and 4 browser windows at once, eliminating bot-detection triggers and WebView2 IPC stalls.

### 🔗 Canonical Tracking Across 10 Streaming Sites
* **Undo that gives everything back**: one mark can take many episodes with it. For ten seconds Undo puts them back as they were, with the dates they were watched.
* **Unified Watch History**: Followed series, watched episodes, and backlogs are shared canonically across all 10 supported sites using AniList ID resolution.
* **Seamless Site Switching**: Switching between streaming providers updates video links without disturbing your library progress or statistics.
* **Automatic Mirror Failover**: Each adapter contains a fallback mirror list that automatically bypasses dead domains or DNS takedowns.

### 🃏 Discover Swipe Deck with Multi-Level Undo
* **Tinder-Style Swiping**: Rapidly sort recommendations into *Want*, *Seen*, or *Discard* with keyboard shortcuts, buttons, or by dragging the card (tilt, decision tints and a springy return).
* **Taste-Weighted Algorithm**: Surfaces recommendations based on your completed and high-rated franchises.
* **Precision Filtering**: Filter by release date ranges (including future upcoming releases), score floor, formats (TV, Movie, OVA, ONA), and genres, backed by a ~5-step undo history.
* **Watchlist Manager**: The Want / Discarded / Seen lists open as a grid or dense list with score, year, format, status and genre filters, sorting, quick groups and bulk actions.

### Your own score and note

Every anime and manga detail page has a score from 0 to 10 in half steps (shown as a number, such as 8.5) and a private
note of up to 2,000 characters; both save by themselves. Both libraries can be sorted by score (unscored last), the
statistics show your average score and how your scores are spread, and Discover weighs the genres of shows you scored
by your own score instead of treating every followed show alike. Scores stay on your device.

### 📊 Watch Insights & Interactive 3D Force Graph
* **Comprehensive Stats**: View total hours watched, completion percentages, activity timelines, and genre distributions.
* **Franchise Rollups**: Multi-season epics (e.g., *One Piece*, *Boruto*) consolidate into single franchises instead of fragmented arcs.
* **3D Knowledge Graph**: Explore your entire anime universe with an interactive, GPU-accelerated 3D force-directed graph powered by Three.js: node and link weights follow watched episodes, click to select, right-click for a context menu.
* **Your year in anime**: a full-screen review of the year from Statistics, page after page: hours, a calendar of every day, your day and hour, the biggest marathon, top shows, genres, the ones you scored best, the oldest and the least known, manga, and a name for the way you watch. Earlier years can be opened too, and the last page has a picture to save, for a post or a story. Worked out on your computer; episodes you marked many at a time count as history, not as watched.
* **Yearly Activity Heatmap**: A full-year contribution-style grid with quartile-based intensity levels.

### ☁️ Google Drive Backup
* **Zero Cloud Lock-In**: The database is uploaded over HTTPS to a private, hidden folder in your own Google Drive (desktop only; Android has no Drive sign-in, use folder sync there). The app does not encrypt the file itself.
* **PKCE OAuth**: Easy one-click setup directly within Settings without custom compilation or baked-in secrets.
* **Cross-Machine Migration**: Restoring on a fresh installation detects your snapshot and stages it safely.

### 🔁 Device Sync
* **Conflict-Free Merge**: Follows and "Already seen" win over removal, the watch state, score and note follow the newest change, the highest watched episode watermark always wins, and *Want* takes precedence over *Discarded*.
* **Pair with a Code**: Two computers on the same home network, no account needed: one shows a six-digit code (Settings → Your data → *With a code*), you type it on the other, and they keep each other up to date whenever both have the app open. More devices can join the one that showed the code. The connection is encrypted and never leaves your network; Windows may ask once to let AnimeOnTrack through its firewall (port 47615, TCP and UDP). Manga is not included yet.
* **Flexible Transports**: Sync effortlessly through any shared folder (OneDrive, Syncthing, Google Drive for desktop...) or directly via your Google Drive's hidden app folder (desktop only).
* **Privacy by Design**: Nothing else leaves your device — settings, paths, downloads, and credentials stay strictly local.

### 🌐 Tri-Lingual Support
* Full localization in **English (`en`)**, **Spanish (`es`)**, and **Catalan (`ca`)**, verified at compile time with 100% key coverage.

### 🛡️ Ad-Free Clean Player & Pop-Up Blocking
* **Distraction-Free Playback**: Dedicated viewer window mode isolates the video stream and server switcher, stripping menus, banners, and third-party page clutter (`clean_player.rs`).
* **Comprehensive Ad & Tracker Shield**: EasyList, EasyPrivacy, the uBlock lists and a curated host list are enforced at the network layer, inside the embedded players too (Windows). The lists update themselves every few days, pop-ups are answered with a dummy window so a click goes to the player, and transparent click-hijack layers are neutralized (`ad_block.rs`). Settings shows how many requests were blocked.

### ⏯️ Picks up where you left it

* **Skip the intro**: a button over the video, inside the players of the sites, jumps over the opening, the recap and the credits. Settings can make it skip by itself or turn it off. The times come from [AniSkip](https://aniskip.com), timed by other viewers; only the public number of the show and the episode number are sent, and nothing appears for an episode nobody has timed. They are looked up for the exact length of the video, an automatic skip can be undone for a few seconds, the **S** key does the same as the button, and an episode nobody has timed offers a jump of 1:25.
* **The saga in order**: a title page lists all its seasons, films and specials as they came out, with what you have watched and which one is next.
* **What do I watch?**: say how long you have (30 minutes to 3 hours) and Pending puts together a list of episodes that fits, with the time each one starts and when you finish.
* **Continue watching**: what you left halfway goes on top of Pending, one click away.
* **Resume**: close the player halfway and the episode opens at the same minute next time, also when you change server. Pending and the title page show the time you reached.
* **Your server first**: the player opens on the server you last chose and watched on that site, instead of the site's first one, which is often a deleted video. The server buttons show their real name (Mega, Voe, YourUpload), not "Option 1".
* **Next episode from the player**: when the closing credits start (once they are over, if a scene follows and they can be skipped), a **Next episode** button shows over the video: it marks this one as watched and opens the next one on the same screen, with the server you last chose. It can go on by itself after 5 seconds, while the outline of the button fills; a pause stops it, and the ✕ leaves the episode unmarked. The tour asks how you want it, and Settings changes it or turns it off. Nothing is marked without your answer, unless you choose the countdown. Desktop only.

### 🔄 Signed In-App Updates
* **One-Click Auto-Updates**: Checks GitHub for newer releases in the background with manual "Check now" controls in Settings (`UpdateBanner.tsx`).
* **Cryptographically Signed**: Every release payload is signed with a private key and verified host-side before installation.

### 🛠️ Diagnostics, Watchdog & Debug Sandbox
* **UI-Hang Watchdog**: Background heartbeat monitors the main GUI thread every 2 seconds, logging freezes and safely restarting if the main loop hangs (`ui_watchdog.rs`).
* **Isolated Debug Sandbox & CDP**: Run against an isolated copy of the database via Chrome DevTools Protocol without touching live user data (`tools/sandbox/`).
* **Rotating Diagnostics**: In-app exportable diagnostics bundle with a bounded, rotating local log (`file_log.rs`).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Supported Streaming Sites

Ten adapters are bundled out of the box, all conforming to a pluggable `SiteAdapter` interface:

| Site | Default Domain | Adapter ID | Primary Language | Offline downloads |
|:---|:---|:---|:---:|:---:|
| **AnimeYT** | `animeyt.cc` | `animeytx` | Spanish (Castilian / LatAm) | Mega, YourUpload, Ok.ru… |
| **TioAnime** | `tioanime.com` | `tioanime` | Spanish (Castilian / LatAm) | Mega, YourUpload, Mp4upload, VOE, Ok.ru… |
| **AnimeFLV** | `animeflv.or.at` | `animeflv` | Spanish (Castilian / LatAm) | Mp4upload, VOE |
| **JKanime** | `jkanime.net` | `jkanime` | Spanish (Castilian / LatAm) | Mediafire, Mega, Mp4upload, Mixdrop, Streamtape, VOE… |
| **GogoAnime** | `gogoanime.by` | `gogoanime` | English (Sub / Dub) | HLS |
| **AnimeLand** | `w7.animeland.tv` | `animeland` | English (Dubbed) | not possible (see research doc) |
| **Aniwaves** | `aniwaves.pro` | `aniwaves` | English | - |
| **MonosChinos** | `monoschinos.st` | `monoschinos` | Spanish (Castilian / LatAm) | Mp4upload, Ok.ru, VOE… |
| **AnimeFenix** | `animefenix.com.co` | `animefenix` | Spanish (Castilian / LatAm) | direct mp4 player |
| **AnimoraTV** | `www.animoratv.com` | `animoratv` | Spanish (Castilian / LatAm) | - |

Every adapter keeps a per-site mirror list that fails over automatically when a domain dies. AnimeFLV moved to a new WordPress site (`animeflv.or.at`) in October 2026; existing installs are migrated to it on first launch.

> [!TIP]
> Adding support for a new site requires only a single `SiteInfo` registry entry and a `SiteAdapter` implementation — no frontend modifications required.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Getting Started

### Prebuilt Binaries

1. Navigate to the [**Releases Page**](https://github.com/Yearsuck/AnimeOnTrack/releases/latest).
2. Download the installer for your system: `AnimeOnTrack_*_x64-setup.exe` or `.msi` (Windows), `.deb` or `.AppImage` (Linux).
3. Run it. On first launch choose your subtitle language; the app picks a working site and shows what is airing. The site can be changed later in **Settings**.

> [!NOTE]
> **Linux** scrapes through WebKitGTK. Differences from Windows: the viewer's ad blocker only gets new filter lists with app updates, downloads are not antivirus-scanned, the Google Drive secrets are stored unencrypted and there is no in-app uninstaller.
> **macOS** installers are no longer published (since 0.37.0): the scraper is not ported yet (see [`docs/cross-platform-porting.md`](docs/cross-platform-porting.md)).

### Prerequisites

To build AnimeOnTrack from source, ensure your environment has:

* **[Rust](https://rustup.rs/)** (stable toolchain, `x86_64-pc-windows-msvc`)
* **[Node.js](https://nodejs.org/)** (20.19+ or 22.12+, with `npm`)
* **Visual Studio 2022 Build Tools** with the *Desktop development with C++* workload (required for compiling bundled SQLite from C via `rusqlite`)

On Linux (Ubuntu/Debian) the last two are replaced by the `x86_64-unknown-linux-gnu` toolchain and:

```bash
sudo apt install build-essential pkg-config patchelf libwebkit2gtk-4.1-dev libgtk-3-dev \
  librsvg2-dev libayatana-appindicator3-dev libssl-dev libxdo-dev \
  gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav
```

### Installation & Development

1. Clone the repository and checkout the `develop` branch:
   ```bash
   git clone https://github.com/Yearsuck/AnimeOnTrack.git
   cd AnimeOnTrack
   ```

2. Install frontend dependencies:
   ```bash
   npm install
   ```

3. Launch the desktop application with live hot-reloading:
   ```bash
   npm run tauri dev
   ```

### Build & Test Suite

Verify both backend and frontend layers prior to opening pull requests:

```bash
# Rust backend: Run all 1100+ automated unit & integration tests
cargo test --manifest-path src-tauri/Cargo.toml

# Rust backend: Strict linter check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings

# Frontend: Typecheck, unit tests (Vitest) & production bundle build
npx tsc --noEmit
npm test
npm run build
```

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Architecture & Engineering Highlights

```mermaid
flowchart TD
    subgraph UI ["Frontend (React 19 + TypeScript)"]
        Views["Views (Airing, Library, Discover, Downloads, Stats)"]
        Store["State & i18n (en / es / ca)"]
        ThreeGraph["3D Force Graph (Three.js)"]
    end

    subgraph Core ["Tauri IPC & Rust Engine"]
        Commands["Tauri Commands Layer"]
        Limiter["Concurrency Semaphore (4 Windows)"]
        Engine["Scraper Engine (WebView2)"]
        Downloader["Offline Downloader (Auto-Delete)"]
        AniList["AniList GraphQL Client"]
        GDoc["Google Drive Backup (PKCE)"]
    end

    subgraph Storage ["Local Storage"]
        DB[(Embedded SQLite DB)]
        Media[("Local Downloads / Video Cache")]
    end

    Views <--> Commands
    Commands --> Limiter
    Limiter --> Engine
    Commands --> Downloader
    Downloader --> Media
    Downloader --> DB
    Commands --> DB
    Commands --> AniList
    Commands --> GDoc
    Engine --> DB
```

* **WebView2 vs. `reqwest`**: Pages are tried with `reqwest` first. Where Cloudflare Turnstile blocks it, AnimeOnTrack instantiates a hidden WebView2 window, lets the challenge execute legitimately, and harvests rendered HTML back into Rust.
* **Global Concurrency Semaphores**: Browser windows share a 4-permit semaphore and plain HTTP requests a 6-permit one. This prevents rate-limiting IP bans and avoids IPC deadlocks.
* **Strict Gap-Free Progression**: Marking episode 12 as seen automatically marks episodes 1 through 11; un-marking episode 12 cascades forward. Numbering parsers gracefully handle notations like `1x05`, `12.5`, and multi-part specials.
* **Smart Airing Skip Predicate**: Refreshes skip series that cannot mathematically have updated based on their broadcast schedule, speeding up typical background checks to ~1.5s.
* **Local-First SQLite Database**: The application database lives locally at `%APPDATA%\com.animeontrack.app\animeontrack.sqlite`. No telemetry or mandatory cloud connections.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Project Layout

```text
AnimeOnTrack/
├── .github/
│   └── workflows/           # Multi-platform CI (build, clippy, tests) and release pipeline
├── src-tauri/
│   ├── src/
│   │   ├── adapter/         # SiteAdapter trait and 10 streaming implementations
│   │   ├── backup/          # Google Drive OAuth (PKCE), snapshot, and staged restore
│   │   ├── commands/        # Tauri command handlers (app API surface)
│   │   ├── db/              # rusqlite schema, migrations, queries, and catalog indexing
│   │   ├── anilist.rs       # AniList GraphQL sync, landscape banner & metadata resolver
│   │   ├── anizip.rs        # ani.zip episode map (per-season vs absolute numbering, air dates)
│   │   ├── catalog_snapshot.rs # gzip snapshot of the whole catalog for a fast first run
│   │   ├── clean_player.rs  # Clean player mode isolating streams and hiding ads, menus and pop-ups
│   │   ├── cover_cache.rs   # Disk cover image cache (direct HTTP download with WebView2 fallback)
│   │   ├── dates.rs         # Date parser for localized release timestamps and air schedules
│   │   ├── diff.rs          # Number-keyed episode diffing to prevent duplicates across mirror changes
│   │   ├── download_sources.rs # Pure parsers: server lists and file hosts -> a downloadable link
│   │   ├── downloader.rs    # Streams a file or an HLS stream to disk (.part -> checks -> rename)
│   │   ├── download_safety.rs # Content sniffing, structure validation, Defender scan, Mark of the Web, no-execute folder
│   │   ├── extras_guard.rs  # Concurrency guard and failure backoff for on-demand AniList metadata
│   │   ├── hls.rs           # HLS playlist parsing and the GogoAnime player chain
│   │   ├── html_cache.rs    # Short-TTL in-memory cache for rendered HTML pages
│   │   ├── ad_block.rs      # Ad/tracker request blocking in the app's viewer windows
│   │   ├── domain_breaker.rs# Backs off hosts that keep failing
│   │   ├── file_log.rs      # Small rotating aot.log
│   │   ├── genres.rs        # Normalizes site genre tags into canonical AniList categories
│   │   ├── matching.rs      # Fuzzy and exact title matching algorithms
│   │   ├── player.rs        # Dedicated viewer window lifecycle (maximised, ads blocked)
│   │   ├── video_server.rs  # Hands a downloaded video to the app's own player (Linux, macOS)
│   │   ├── recommend.rs     # Taste-based scoring and recommendation engine for the discover deck
│   │   ├── scraper_engine.rs# Hidden WebView2 challenge solver & canvas cover decoder
│   │   ├── swipe.rs         # Card selection, PRNG, and filtering helpers for the swipe discovery deck
│   │   └── ui_watchdog.rs   # Main-thread heartbeat watchdog detecting freezes and auto-restarting
│   ├── Cargo.toml           # Rust backend dependencies & build settings
│   └── tauri.conf.json      # Tauri application bundle configuration
├── src/
│   ├── components/          # Design system primitives & UI widgets (TrailerBox, PosterCard, Menu...)
│   ├── i18n/                # Zero-dependency catalog with full en/es/ca coverage
│   ├── views/               # Screen views (Airing, Spotlight, Library, Discover, Stats, Tutorial...)
│   ├── api.ts               # Strongly-typed wrapper over window.__TAURI__.invoke
│   └── styles.css           # Custom design system tokens, typography, and dark/light themes
├── tools/
│   └── sandbox/             # CDP debugging sandbox and sanitized test database tooling
├── docs/                    # Technical documentation and platform guides
└── package.json             # Frontend dependencies & scripts
```

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## What's New in v1.5.2

* **Drive backup**: a new computer no longer overwrites your only copy before you can restore it, and restoring keeps that computer's own pairing.
* **Progress**: dropping a show, or a device that is behind, no longer un-marks episodes on your other devices.
* **Old episodes that opened black**: the ones on StreamSB, a server that has closed, go to the next server by themselves.
* **Downloads**: *Undo* within 15 seconds of marking an episode as watched keeps its file, a video whose sound comes apart is refused instead of saved silent, and a queue stopped by a metered network is shown as failed.
* **Pairing**: a device you remove is really cut off, and it is told.
* **Screens**: a refresh no longer takes you to Pending if you have moved on, more failures are said, and a double click on *Watch* does no harm.
* **Security updates** of the libraries inside the app.
* **Known limits**: the Drive changes were tested without a real Google account and pairing without two separate computers. SkyNovels (Spanish novels) does not work: the site closed what the app used. There is no Android package yet.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v1.5.1

* **Skipping works in full screen**: in a site's own player, the *Skip opening* button and the card at the end of an episode were drawn, but the click went to the video, which paused or left full screen. A double click no longer reaches the video either, and the player's keys go on working.
* **Openings are found in more episodes**: lists that join several seasons ask for the times of the right one, a failed question is asked again, and a video of another length offers what is left of the opening.
* **AnimeFLV**: a season the site does not have no longer shows the episodes of another one.
* **Statistics** give the same answer every time when two sites tie.
* **Known limits**: about one episode in five has no opening times on AniSkip. Skipping in full screen was tried with four players in the browser engine the app uses on Windows, not yet on Linux nor on every site. There is no Android package yet.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v1.5.0

* **Two computers in step, without accounts**: one shows a six-digit code, you type it on the other, and what you follow, what you have watched, your lists, scores and notes stay the same on both while they have the app open on the same network. Settings → Your data → *With a code*.
* **Nobody loses progress**: joining two libraries keeps the furthest episode of each show.
* **"Sync now" waits its turn** instead of failing when a sync was already running.
* **Known limits**: tried with two copies of the app on one Linux computer, not yet between two separate ones. Windows may ask to let AnimeOnTrack through its firewall: accept it. Manga is not synced yet. There is no Android package yet.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v1.4.0

* **Players that fit**: the player of every site fills the window as it should, with fewer ads, and a site that does not open says so and lets you try again.
* **When you finish a show**: a card to score it and see its next season.
* **Undo**: every mark that takes several episodes or chapters can be taken back.
* **Library and catalogue**: a click opens a title. Selecting is a mode of its own, and several titles can be moved to any state at once.
* **Manga and light novels**: go to the chapter before or after from the reader, stop the download queue, and a chapter counts as read only when you have read it.
* **A clearer look**: drawn icons, tidier title pages and statistics, and a score you pick on ten bars.
* **Lighter**: far less processor while nothing happens. On Linux, Pending went from 46 % to 3.5 % of a core.
* **Safer**: the sites you open cannot reach the app or your network, and cannot download anything.
* **Linux**: Alt+Left goes back, a manga strip opens where you left it, and the app says which video components are missing.
* **Known limits**: Mixdrop did not start in our tests. Savefiles can show an ad for the first seconds after installing or updating. Some servers of AnimeYT ask you to prove you are not a robot, and one of them (Epsilon) still shows an ad for adults on Windows. There is no Android package yet.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v1.3.1

* **The next episode starts by itself on Mega too**: with "go on to the next one" turned on, the next episode opened but stayed paused when its server was Mega.
* **Checked on Linux**: the button at the end of an episode, the new step of the tour and the sound of the app's own player.
* **Known limits**: this fix has been tried by hand on Linux only. There is no Android package yet. On Windows, downloads saved as `.ts` open in your computer's own player.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v1.3.0

* **One button at the end of an episode**: "Next episode", which also marks the one you have just watched, and a ✕ to leave it as it is.
* **On to the next one by itself**: with that turned on, the app waits 5 seconds while the outline of the button fills. Pause the video and it stays where it is.
* **Buttons that let you see the video**: what the app draws over an episode is now see-through, and turns solid under the pointer.
* **Choose it once**: the anime tour asks whether to skip the opening and the credits, and whether to go on by itself. If you already use the app, your settings stay as they were: turn both on in Settings, or take the tour again.
* **Known limits**: the new button and the tour step have been tried by hand on Windows only, not on Linux. There is no Android package yet. On Windows, downloads saved as `.ts` open in your computer's own player.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v1.2.0

* **A player of its own**: downloaded episodes open in a window of the app. It skips the opening and the credits, goes on where you left off, shows a picture as you move along the timeline, changes the speed and moves on to the next episode.
* **Downloads you can trust**: a clip that a site shows in place of a deleted video is no longer taken for the episode, and the ones you already had can be downloaded again. A file you moved or deleted stops showing as downloaded.
* **Quieter tiles**: a tile of Pending fills while its episode downloads, with no text on top, and "Download all" counts only what is left.
* **The main site no longer changes your screens**: it only decides where the app looks and opens first. Your library, your lists and your statistics stay the same when you pick another one.
* **Long shows from the first episode**: on AnimeYT a show with more than 50 episodes seemed to start near the end (Black Clover at 151). Open its page and the whole list comes in, to watch, mark or unmark.
* **Fixes**: on Windows the whole app could freeze when a window opened at a bad moment. Airing no longer fills up with shows that ended years ago, and an episode started again no longer jumps to the old position.
* **Known limits**: there is no Android package yet, and the sound of the new player has not been checked on Linux. On Windows, downloads saved as `.ts` open in your computer's own player. Statistics can still move a little when you add a site.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v1.1.0

* **Your year in anime, told properly**: thirteen pages that turn by themselves (your days, streaks, shows, genres, finds and the kind of viewer you were), earlier years too, and two pictures to share. Episodes marked all at once do not count, because nobody knows which day they were watched.
* **Your days travel with you**: the JSON export and the device sync now carry the day you watched each episode, and the JSON also the day you read each chapter. Files saved with an earlier version do not have them: update both computers, then export again.
* **Downloads that keep trying**: every server of the page, then the same episode on the other sites, and a second round later. The queue no longer stays at 0% when you click again, and a failure is just a small mark on the icon.
* **Seen, and on to the next one**: at the end of an episode a button over the video marks it and opens the next. In Settings it can do it without asking, or not appear at all.
* **Better skipping**: the opening and credits times are picked for the length of your video, and an episode with no times gets a 1:25 jump.
* **Clearer words**: every text reviewed in English, Spanish and Catalan, and genres shown in your language.
* **Fixes**: YouTube trailers showed "Error 153" in the installed app on Linux.
* **Known limits**: tested by hand on Linux only; Windows passes the automatic tests. Opening the next episode without asking has not been tried on a real site. Downloaded episodes open in your system's player, without the skip button.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v1.0.0

* **Your first minutes**: the app asks what you have already seen. Bring your public AniList or MyAnimeList list by user name, mark whole sagas with one click or paste a list, and watch from a search result.
* **A better player**: episodes go on where you left them, a button skips the opening and the credits, on four sites the server you chose last opens by itself, and at the end the app offers to mark the episode and open the next one.
* **Fewer ads**: the filter now works inside the embedded players too, and on Windows its lists update by themselves.
* **Always something to watch**: "Continue watching" on top of Pending, "What do I watch?" for the time you have, whole sagas in release order, and quick search with Ctrl+K.
* **Your year in anime**: a review in Statistics, with a picture to save.
* **Lighter and faster**: Pending, Library, Airing and Statistics are ready before you open them. The app's own process takes about half the memory, a quiet screen is no longer redrawn all the time, and on Windows memory is handed back while an episode plays.
* **Fixes**: later seasons no longer link to the first one, the Pending tab always matches its list, and Spanish synopses show their accents.
* **Known limits**: tested by hand on Windows only; Linux passes the automatic tests. A slow or 4 GB computer is still untested, and there is no Android package yet.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v0.39.0

* **Read offline**: download manga, manhwa and light novel chapters, one by one, the next few or everything left of a title. If a site fails the next one is tried, the queue goes on after a restart, and chapters are removed once read (you can turn that off).
* **Pick the site from Pending** for manga too: the arrow next to **Read** lists the sites that have the chapter.
* **Faster**: chapters already on disk open at once without asking their site, new ones start loading when the pointer rests on **Read**, and Pending and Airing answer from memory when nothing has changed.
* **Fixes**: in manga mode the Pending badge counts chapters instead of anime episodes, and followed shows that have finished no longer count down to a next episode.
* **Known limits**: offline chapters were tested on Linux only.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v0.38.1

* **Light novels, really readable**: seven text sites (five in English, two in Spanish) feed the chapter list and the reader, and unread chapters show in Pending like everything else.
* **Far more manga and manhwa**: ten sites are asked at once and titles are matched even when they are spelled differently. Tall pages open as a vertical strip, and the reader moves to another site when one fails.
* **Anime and manga look and work the same**: Pending, Library, Catalogue, title pages and Statistics share one design.
* **Much faster**: most pages no longer need a hidden browser window. On our Linux test machine the airing list went from 9.9 s to 0.8 s, and a refresh with nothing new from 7.9 s to 0.7 s.
* **A tour on the real app**, one for anime and one for manga: follow, pick a site, download, mark, drop and unfollow.
* **Fixes**: AnimeLand and Aniwaves work again, JKAnime lists every airing show, and on Linux the server buttons of the player respond and opening a title no longer crashes with software rendering.
* **More fixes**: Pending notices when a download ends, so "Watch" opens the file; choosing another site finds episodes that came out recently; the server bar no longer covers GogoAnime's subtitles and controls; Aniwaves covers load.
* **Known limits**: AnimoraTV's server is failing and AnimeFenix's video server refuses the player. Version 0.38.0 was withdrawn before its release was complete; this one replaces it.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v0.37.0

* **Download all pending**: one button on the Pending screen queues every episode listed there.
* **Progress survives linking**: an imported or carried-over show keeps its watched episodes when it is linked to another site.
* **No more macOS installers**: it could not scan sites there. Windows and Linux only from now on.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v0.36.0

* **Import your library**: the JSON you export on one computer can now be imported on another (Settings → Data & backup → "Import JSON"). Scores, notes and watch states are now part of the export too.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v0.35.0

* **Linux works**: the `.deb` and AppImage can now scan sites and detect new episodes (earlier Linux builds opened but could not get past setup). The episode viewer blocks ad hosts, and the packages bring the video plugins it needs.
* **Known limits on Linux**: the ad blocker only gets new filter lists with app updates, downloads are not antivirus-scanned, Google Drive secrets are stored unencrypted, and video playback inside the viewer is not verified yet.
* **Known broken site (every system)**: AnimoraTV's server is failing, so its scans return an error.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0340"></a>

## Previous release: v0.34.0

* **Light novels you can read in the app**: a novel's page lists its chapters (grouped by volume when the site has volumes) and opens them in a text reader with font size, line height and column width, resume where you stopped, previous/next chapter and keyboard keys. Reaching the end of a chapter marks it, and the earlier ones, as read and raises your counter. Sources: Baka-Tsuki and ReadNovelFull (English), TuNovelaLigera (Spanish). A "Where to read" panel lets you unlink a source or pick the title by hand.
* **More manhwa**: Weeb Central and Mangapill (English) join the chapter sources, so far more manhwa open in the manga reader.
* **Known limits**: novel chapter numbers are positions in each site's list, so they can shift if a site inserts a chapter; Royal Road, Scribble Hub and FreeWebNovel block automated access and are not included.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0330"></a>

## Previous release: v0.33.0

* **Watch states for anime**: mark a show as Watching, Not started, Completed, Paused or Dropped. The state applies to the same show on every site. Only Watching fills Pending, and paused, dropped and not-started shows are not scraped. A Completed show keeps looking for a new season (the next episode after the last one you saw, or a sequel that is airing) and tells you once.
* **Your score and a note**: rate any anime or manga from 0 to 10 and keep a personal comment. Libraries sort by your score, Statistics show your average and the distribution, and Discover weights genres by what you rated.
* **Related titles open in the app**: from an anime sheet you hop from one related title to the next with history (button, Escape or the system back), and a related manga opens its page.
* **Manga looks like anime**: the manga library, catalogue, pending list, statistics and title page now share the anime layout, cards, filter bar, progress bars (green) and detail page. Manga cards show the chapter you are on ("Cap 12", or "Vol 2" for a novel).
* **Label**: the not-started state reads "Por empezar" everywhere.
* **Fixes**: the airing banner no longer goes blank with fewer than four featured series, poster chips no longer overlap, the scan indicator shows its details on hover and no longer sits over the reader, "Catch up" is no longer cut off on phones, long menus scroll, popups respect the phone notch, and the related-titles row and the manga catalogue rows no longer show an empty scrollbar (use touch, a trackpad or Shift+wheel to move them).
* **Sync**: the sync file moved to schema 2 (it carries state, score and note). An older app refuses the new file until it is updated, so update every device together.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0320"></a>

## Previous release: v0.32.0

* **Catch up in Pending**: one button marks everything you are behind on as seen, with undo.
* **Estimated dates are marked**: a next-episode date the app guessed (animeytx adds one week to the last one) shows "≈".
* **Novels have a counter**: volumes, or chapters for web novels, with +1, undo and typing the number. Statistics count them apart from manga chapters.
* **Manga sources say why**: each source shows "not searched yet", "not for your languages" or "not found", a match that disappeared is searched again, and you can pick the right title by hand when the automatic match is wrong.
* **Export your library** to JSON or CSV from Settings (anime and manga, every site). The CSV opens in Excel with accents and Japanese titles intact.
* **Safer downloads**: a downloaded video is checked from start to end before it is kept.
* **Fewer crashes**: a screen that fails shows a small card with Reload and leaves the rest of the app working, and an internal error no longer takes the app down.
* **Tauri 2.13**: fixes the crash report Windows logged when you shut down with the app open.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0310"></a>

## Previous release: v0.31.0

* **A redesigned manga side**: Pending, Library, Catalogue, Statistics and the title page were rebuilt. Titles have a reading state (reading, planned, completed, paused, dropped), genres and format, and the library filters by all of them.
* **Manhwa, manhua and light novels** from AniList, with their own catalogue rails. Novels have no chapters to read in the app: you track them with a volume or chapter counter.
* **Chapters from five sources**: besides MangaDex, Atsumaru and MangaTaro (English) and Manga-Oni and ManhwaWeb (Spanish), merged by chapter number. Each chapter shows where it comes from, and a wrong match can be unlinked per title. A site that is down no longer stops the others.
* **Reading statistics** count only the chapters you marked, not the earlier ones filled in for you.
* **The Anime / Manga switch moved to the top bar**, next to Refresh, instead of a row above every screen. The top bar also fits a narrow desktop window.
* **Aniwaves works again** at its new address, aniwaves.pro. Series followed there before need to be found again.
* **Android**: Refresh without a connection now says so, counts read "1 series" correctly, tab labels stay readable with large system fonts, and Google Drive is no longer offered where it cannot sign in. There is still no APK to install.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0300"></a>

## Previous release: v0.30.0

* **Manga**: follow manga from AniList, see the chapters you have not read, and mark them as you go. An Anime / Manga switch sits in Pending, Library and Catalogue. Chapters come from MangaDex (es, en and more); other sources are not in yet.
* **A built-in reader**: pages or a vertical strip, left-to-right or right-to-left, swipe, tap, pinch and double-tap zoom, smooth page turns (switch them off in the reader settings), next-chapter button. Pages are cached on disk (500 MB, least recently read go first).
* **Android fixes**: no more freeze on a cold start or when reopening after Back, and the screens fit small phones. There is still no APK to install.
* **A refreshed tutorial** that tours the real screens.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0291"></a>

## Previous release: v0.29.1

* **Opening a series from the stats graph works**: the graph panels no longer draw over the series page.
* **A roomier graph**: series with the same genres are spread further apart.
* **The hourly chart says when you watch**: it counts only episodes marked from Pending. Earlier marks have no recorded origin, so the chart starts empty.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0290"></a>

## Previous release: v0.29.0

* **No more endless "loading synopsis"**: when AniList is busy, the detail view says so and offers a retry, and background syncing leaves room for what you open.
* **Pending, tidier**: the site picker is part of the Watch button and opens as a floating list; a finished series folds away.
* **Faster library and stats**: they are reused until something changes.
* **Android groundwork** (no APK published yet): downloads open in your video player, and mobile data for large transfers is off unless you allow it.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0280"></a>

## Previous release: v0.28.0

* **Faster downloads**: HLS segments download in parallel, two episodes can run at once (never from the same host), mirrors are probed together, and the Windows Defender scan no longer holds up the next download.
* **A new refresh indicator**: a small ring in the bottom-right corner with smooth progress replaces the full-width bar.
* **Drag the Discover cards**: they follow the pointer, tilt, and fly off or spring back.
* **Softer interactions**: press feedback, covers that fade in, rows that fold away when marked seen, and views preloaded in the background.
* **Stats count "Already watched"**: the headline episode and time totals now include what you marked as already seen.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0272"></a>

## Previous release: v0.27.2

* **Pending loads leaner**: each show is sent once instead of once per episode, and posters load lazily.
* **Faster Catalog**: searching runs once instead of twice, and a page loads its genres and tags in one go.
* **Lighter startup and bundle**: the library is not rewritten when nothing changed, and only the Latin subsets of the Inter font ship (Cyrillic, Greek and Vietnamese-only characters use the system font).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0271"></a>

## Previous release: v0.27.1

* **Faster**: Pending, Stats, the library rebuild and startup run far fewer database queries, airing season titles are cached, and the Catalog genre filter has proper indexes.
* **No crash on a poisoned database lock**: sync and download commands return an error instead.
* **Internal cleanup**: refactors and tests with no change in behaviour.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0270"></a>

## Previous release: v0.27.0

* **En emisión sorted by score**: airing shows can be ordered by their AniList score, shown as a badge on each card.
* **Episode sources as chips**: opening an episode in Pendientes shows one chip per streaming site, with your main site tagged "Principal".
* **Covers and airing status fixed**: missing AnimeFLV covers are fetched from the series page, and unfollowed shows AniList marks finished no longer appear as airing.
* **Clearer empty and loading screens**: empty views offer one action, and loading placeholders keep their size so content no longer jumps.
* **Accessibility and touch**: colours meet WCAG AA contrast in both themes, the shortcuts dialog keeps keyboard focus, settings controls are labelled, and buttons are at least 44 px on touch screens.
* **Android**: desktop-only settings (player monitor, window mode, uninstall) are hidden.
* **Settings that fail to save say so**: a player setting that could not be saved shows an error and goes back to its previous value.
* **More robust internals**: many commands return an error instead of crashing when the database lock is poisoned, each scan's listing is saved in one transaction, and AniList rate limits use a shared retry policy.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0260"></a>

## Previous release: v0.26.0

* **Sync between your devices**: Settings → Data & backup → "Sync between devices" keeps followed shows, watched episodes, "Ya lo vi" and your want/discarded lists in step across PC and Android, through a shared folder (OneDrive, Syncthing, Google Drive for desktop…) or, on desktop, your Google Drive. Changes from each device are merged field by field; an old or out-of-date copy of the sync file never undoes newer progress, and a show you removed on one device is not brought back. Settings, downloads and credentials stay on each device. Nothing is uploaded when nothing changed.
* **Export my library**: Settings → Data & backup → "Export my library" writes your anime and manga from every site (followed, "Ya lo vi", want/discarded, highest episode or chapter read, novel progress, last activity) to your Downloads folder (or the app's `exports` folder when Downloads is not writable) as JSON or CSV. The CSV opens in Excel with accents intact.
* **Import on another computer**: Settings → Data & backup → "Import JSON" merges a library file into the app. It only adds (nothing is unfollowed or unmarked). Followed shows are then linked to the active site one by one, and their episode progress appears as each one is linked. Titles it cannot identify are listed so you can add them by hand. Watch dates are not restored.
* **Download all pending**: the button on the Pending screen queues every episode listed there that the downloader supports.
* **Android: scans keep going with the screen off**: a scan runs as a foreground service with a "Buscando episodios nuevos…" notification, so Android no longer pauses it when the screen turns off. The first scan asks once for permission to show that notification.
* **Android: episodes open in your browser**: the in-app window covered the whole screen with the site's ads, had no close button and ignored the back key; the system browser has its own back navigation.
* **Android: Google Drive secrets are kept in the Android Keystore**.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0250"></a>

## Previous release: v0.25.0

* **Pendientes no longer changes when you switch sites**: the list depends on the anime (AniList) and on what you have seen, not on which sites have it. A show you marked as watched and that AniList lists as finished stays out even if a newly scanned site still lists it as airing, and episodes past what AniList says has aired are hidden (nothing is deleted).
* **"Ver" opens your main site, and every site is one click away**: "▶ Ver" opens the episode on your active site when it has it. Clicking the episode shows one "Open on …" button for each site that has that same episode.
* **Never behind the Windows taskbar**: the main window and the episode viewer now fit inside the visible work area of the screen (on a 1080p screen at 125 % the bottom ~40 px used to sit behind the taskbar).
* **Cleaner player on more sites**: MonosChinos keeps its server buttons in one row, AnimeYT's lazily loaded player no longer stays hidden, Gogoanime no longer jumps to fullscreen on load (hiding the close button), AnimeLand no longer mistakes the synopsis for the player, and server switchers keep their own layout.
* **AniList decides, everywhere**: an airing show is no longer treated as a long runner (which could link a season 2 to season 1), following a show on a new site never carries progress between different AniList entries, and the library's progress and "completed" use AniList's episode total and status.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0243"></a>

## Previous release: v0.24.3

* **Catalog rows no longer filled with other shows' episodes**: a followed show that is not linked to a site yet was scraped as if the site had a page for it. On animeyt.cc that returned a feed of unrelated episodes, which ended up in Pendientes under the wrong show (Goblin, Magic Repo Man, Frieren 3 and more). Those rows are no longer scraped, their episodes are ignored in Pendientes, and the bad ones already stored are removed once at startup, after writing a copy of the database next to it (`animeontrack.sqlite.before-synthetic-repair`).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0242"></a>

## Previous release: v0.24.2

* **No more phantom "next episode" from animeyt**: animeyt.cc lists the episode that has not aired yet as a normal card (only a countdown), and it ended up in Pendientes as an episode that does not exist. Those cards are now skipped, and the placeholders already stored are removed on the next scan of that series (only unseen, undated, undownloaded rows right after the last listed episode).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0241"></a>

## Previous release: v0.24.1

* **Seasons the site names only in the link**: some sites title every season the same (animeyt shows both seasons of Black Clover as just "Black Clover"; jkanime does it for Re:Zero, Mashle, Aharen-san and Classroom of the Elite). The season is now also read from the page link (`…-temporada-2`, `…-2nd-season`, `…-iii`), so those rows are linked to the right AniList season and repaired at startup if they were not.
* **No more episodes marked seen by another season**: progress is only shared between sites for the same season. Before, a season-2 row linked to season 1 inherited season 1's progress and its new episodes were marked seen and never reached Pendientes. The fallback search and the first-follow carry-over got the same season check.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0240"></a>

## Previous release: v0.24.0

* **Statistics you can trust**: "pending" no longer counts series marked «Ya lo vi», the dusty list only shows shows you actually left half-watched (grouped by franchise, so a finished season 1 is not "abandoned" while you watch season 2), seasons watched on different sites now add up without double-counting mirrors or sites that number a whole show 1..25, an AniList duration of 0 no longer means 0 minutes, and the year list stays in order. Checked franchise by franchise against a real library.
* **Estimates are marked as estimates**: watch time shows "≈" and the share that uses default episode lengths, «Ya lo vi» episodes and minutes are listed apart from what you really marked, next-episode dates extrapolated by a week carry "≈" and an explanation, and the popularity meter is now your percentile against the whole local AniList catalog instead of an arbitrary 0-10 scale.
* **Right season, right data**: titles like "… Temporada 2: <subtitle>" or "Act II Temporada 2" are read as the season they are, and series that had been linked to their franchise's first season are taken off it at startup (relinked to the right season when unambiguous).
* **One countdown, honest numbers**: every screen shows the same next-episode countdown, the series page counts seen episodes against those that exist plus the planned total ("4 / 4 (12)"), movies show their runtime instead of "min per episode", the activity heatmap labels months on the right week, and decimals use your language's separator.
* **Smoother loading**: the scan and catalog-sync bars fill smoothly and enter and leave instead of popping, the catalog sync no longer shows a percentage of an estimated total, busy buttons show a spinner, and the scan bar no longer reads "completed" while covers are still downloading.
* **Android groundwork**: the app now builds for Android, with its own off-screen scraper, the system back button, and a phone layout (bottom navigation, safe areas). No Android installer is published yet.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-release-v0230"></a>

## Previous release: v0.23.0

* **Open-source ad blocker**: the viewer windows now run Brave's `adblock` engine with bundled EasyList, EasyList Spanish, EasyPrivacy and uBlock filter lists, so pop-ups, pop-unders and tracker frames from the streaming sites are cancelled before they load. The site, its video hosts and AniList are always allowed. It can be switched off in Settings (Player), and the lists are a snapshot with refresh steps in `src-tauri/filters/README.md`.
* **No more black screen on AniList**: the clean player no longer runs on anilist.co, where its generic selectors hid the whole page behind a black layer. Viewer windows also cancel navigations to known ad hosts.
* **Extrapolated animeyt dates are flagged**: animeyt.cc only shows when the last episode aired, so the app used to present "last slot + 1 week" as a published date. The scan now stores that date as an estimate, the airing grid shows it with "≈" and the "estimated date" tooltip, and an AniList date replaces it.
* **Consistent next-episode date**: the series screen now rolls an expired AniList date forward by a week, the same rule the airing grid uses, and an exact ani.zip date wins over that estimate.
* **Sturdier statistics tests**: the day-bucket tests no longer depend on the time of day or on daylight-saving changes.
* **README**: all ten sites, the missing feature sections and highlights of v0.11 to v0.21.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<a id="previous-releases-v0110-to-v0220-highlights"></a>

## Previous releases: v0.11.0 to v0.22.0 highlights

* **Next-episode timing from AniList**: the series screen and the airing grid read the same AniList date, refreshed every 30 minutes and on focus; plus the AniList trailer on the airing detail (v0.22.0).
* **Expanded site coverage**: Added full streaming adapters for Aniwaves, MonosChinos, AnimeFenix, and AnimoraTV, expanding catalog tracking to 10 streaming providers (v0.16.0).
* **Multi-site download fallback**: Downloads automatically fall back to identical episodes across sibling sites when a source fails or lags (v0.12.0, v0.12.1).
* **Instant local playback**: The pending queue plays downloaded `.mp4` and `.mkv` files directly when clicking Watch (v0.11.0).
* **Dedicated storage manager**: Added disk space monitoring in Settings to inspect cached media, reclaim storage safely, and truncate crash logs (v0.15.0).
* **Adaptive streaming & quality selection**: Choose preferred video resolutions for direct MP4 downloads and HLS stream variants (v0.15.0).
* **Distraction-free clean player**: Optional viewer mode isolating the player frame and server switchers while stripping site ads, menus, and pop-up overlays (v0.19.0).
* **In-app anime sheets & trailers**: Inspect rich synopsis, relations, and trailers in modal sheets without leaving the app (v0.19.0, v0.20.0).
* **Catalog Explorar overhaul**: Curated shelf browsing, a seasonal hero banner, and unified navigation linking Explorar, Descubrir, and Listas (v0.19.0, v0.20.0).
* **Enhanced swipe deck & Listas**: Refactored card decisions with granular filters, drawer toolbars, smart groups, and batch actions (v0.17.0, v0.20.0).
* **Fluid motion & transitions**: Added poster-to-detail zoom morphs, sheet ease-in transitions, tab slide indicators, and launch curtains (v0.20.0, v0.21.0).
* **First-run interactive tutorial**: Guided introductory tour for new users with an on-demand replay option in Settings (v0.17.0, v0.17.1).
* **Stats & 3D graph redesign**: Overhauled Resumen tab with a unified hero band, separated AniList tags from true genres, and made the 3D force graph readable (v0.17.2, v0.18.0).
* **Network & WebView hardening**: Blocked private/NAT64/6to4 IP ranges in scrapers, capped cover image sizes, and enforced timeouts on Google Drive OAuth redirects (v0.16.2, v0.16.3).
* **Engine performance & WAL**: Switched SQLite to write-ahead logging (WAL), minimized mutex lock holding times during scans, and batched recommendation deck queries (v0.15.0, v0.15.1).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v0.10.0

* **In-app updates**: the app checks GitHub for a newer release shortly after start (switchable in Settings → Appearance, with a manual "Check now") and offers *Install and restart*. Nothing installs without a click, and every installer is signed; the app verifies the signature against the public key in `tauri.conf.json`. 0.10.0 is the first release that ships it, so it has to be installed by hand once; from then on new versions arrive by themselves.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Previous release: v0.9.0

Details of each change and how it was tested: [`docs/new-additions-review.md`](docs/new-additions-review.md).

* **Offline downloads**, per series, with a quarantine for every file (see *Key Features*), five sites and a built-in HLS downloader.
* **Fast first run**: a new install imports a 2.8 MB gzip snapshot of the catalog (22,600 titles in about 4 s) instead of crawling AniList for 15+ minutes; the crawl remains as the fallback. Until the snapshot is published as a release asset (`catalog-snapshot`) the crawl is used.
* **Faster AniList crawl**: ten pages per request, pacing that counts the request time and the pre-2000 years crawled by decade — the full 22,600-title sync dropped from 15+ min to about 3 min.
* **A smoother app**: every command runs off the UI thread, the 3D graph code loads only when Estadísticas opens, the catalog list no longer rebuilds dozens of pages on return, and the dev build optimises SQLite.
* **Discover**: deck filters apply on their own and can be reset; a popular ↔ niche slider and tag/studio-aware recommendations; the slider is hidden in random mode.
* **Catalog**: start watching a series (it moves to Pendientes) straight from the selection bar.
* **Smaller things**: next-episode air date on the series screen (ani.zip), per-episode number alignment across sites, keyboard shortcuts (`?`), a Windows toast for new episodes, export diagnostics + a rotating `aot.log`, ad and pop-up blocking in the app's own windows, and the AniList page opening inside the app.

## Previous release: v0.8.0

* **AniList is the source of truth**: titles, covers and metadata come from AniList for every linked series; the streaming sites only supply episode links and the airing signal.
* **animeyt.cc relaunch supported** with its new `aniyt` theme; old `*.animeytx.net` URLs are migrated on startup.
* **Site priority**: order the six sites and the app opens the episode from the highest-priority site that has it.
* **Pendientes merges sites per episode number**: the same episode on two sites shows once; a show's missing episodes are fetched from another site when its own listing lags.
* **Season relink**: a listed multi-season row follows the season that is actually releasing.

*(For detailed historical release notes, see the [Releases](https://github.com/Yearsuck/AnimeOnTrack/releases) tab).*

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Contributing

Contributions are what make the open source community such an amazing place to learn, inspire, and create. Any contributions you make are **greatly appreciated**.

This project follows the **Gitflow** branching workflow:
* `main`: Production-ready, tagged releases only (`vX.Y.Z`).
* `develop`: Active integration branch.
* `feat/*`, `fix/*`, `docs/*`: Short-lived feature and bugfix branches.

### Workflow

1. Fork the Project.
2. Create your Feature Branch off `develop`:
   ```bash
   git checkout develop
   git checkout -b feat/AmazingFeature
   ```
3. Commit your Changes using [Conventional Commits](https://www.conventionalcommits.org/):
   ```bash
   git commit -m "feat(scraper): add support for new streaming provider"
   ```
4. Verify tests and linting:
   ```bash
   cargo test --manifest-path src-tauri/Cargo.toml
   npm run build
   ```
5. Push to your branch:
   ```bash
   git push origin feat/AmazingFeature
   ```
6. Open a Pull Request targeting `develop`.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## A Note on Piracy

I'll say this plainly: I always advocate paying for the content you watch. Creators, studios, and the people who make anime don't live on air — if you can support them officially, you should, and I do.

Spanish- and English-language anime piracy has, for decades, been the **first door into anime** for most fans outside Japan. Without fansubs and community streaming, the medium simply would not be as global, accessible, or beloved as it is today. Furthermore, plenty of older and niche titles are never licensed or distributed officially in given regions — so for those, "just pay for it" simply isn't an option. You cannot support what nobody is selling you.

Support creators wherever you actually can, and understand this tool for what it is: a tracker built by someone who loves the medium, not an excuse to skip the official release when one exists.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Disclaimer

AnimeOnTrack is an independent, open-source software project. It interacts with third-party streaming sites that the author does not operate, host, or endorse. The application stores no copyrighted media files on remote servers and hosts no streaming content — it parses publicly-rendered web pages to detect release updates and opens playback links in an isolated browser window. Users are solely responsible for their use of the software and compliance with local laws and regulations.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## License

Distributed under the **GNU General Public License v3.0 or later**. See [`LICENSE`](LICENSE) for more information.

```text
AnimeOnTrack - Cross-site anime tracker and manager
Copyright (C) 2026 Yearsuck and contributors

This program is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, either version 3 of the License, or
(at your option) any later version.
```

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Acknowledgments

* [othneildrew/Best-README-Template](https://github.com/othneildrew/Best-README-Template) — for the outstanding README structure and inspiration.
* [AniList API v2](https://anilist.gitbook.io/anilist-api-v2-docs/) — for providing comprehensive anime metadata and banner artwork.
* [Tauri](https://tauri.app/) — for delivering a lightweight, secure native desktop shell.
* [rusqlite](https://github.com/rusqlite/rusqlite) & [SQLite](https://www.sqlite.org/) — for rock-solid embedded local data persistence.
* [react-force-graph-3d](https://github.com/vasturiano/react-force-graph) & [Three.js](https://threejs.org/) — for 3D library visualization.
* [Capsule Render](https://github.com/kyechan99/capsule-render) — for dynamic SVG banner artwork.
* [Shields.io](https://shields.io/) — for dynamic GitHub status badges.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<div align="center">
  <img src="https://capsule-render.vercel.app/api?type=waving&color=0:4aa8ff,100:0b1521&height=110&section=footer&animation=fadeIn" width="100%" alt="Footer Banner" />
</div>

<!-- MARKDOWN LINKS & IMAGES -->
[release-shield]: https://img.shields.io/github/v/release/Yearsuck/AnimeOnTrack?style=for-the-badge&color=4aa8ff&labelColor=0b1521&label=release
[release-url]: https://github.com/Yearsuck/AnimeOnTrack/releases/latest
[downloads-shield]: https://img.shields.io/github/downloads/Yearsuck/AnimeOnTrack/total?style=for-the-badge&color=46d19e&labelColor=0b1521&label=downloads
[downloads-url]: https://github.com/Yearsuck/AnimeOnTrack/releases
[stars-shield]: https://img.shields.io/github/stars/Yearsuck/AnimeOnTrack.svg?style=for-the-badge&color=4aa8ff&labelColor=0b1521
[stars-url]: https://github.com/Yearsuck/AnimeOnTrack/stargazers
[forks-shield]: https://img.shields.io/github/forks/Yearsuck/AnimeOnTrack.svg?style=for-the-badge&color=4aa8ff&labelColor=0b1521
[forks-url]: https://github.com/Yearsuck/AnimeOnTrack/network/members
[issues-shield]: https://img.shields.io/github/issues/Yearsuck/AnimeOnTrack.svg?style=for-the-badge&color=4aa8ff&labelColor=0b1521
[issues-url]: https://github.com/Yearsuck/AnimeOnTrack/issues
[license-shield]: https://img.shields.io/badge/license-GPL--3.0--or--later-46d19e?style=for-the-badge&labelColor=0b1521
[license-url]: https://github.com/Yearsuck/AnimeOnTrack/blob/main/LICENSE
[platform-shield]: https://img.shields.io/badge/platform-Windows%20%7C%20Linux-e9eff5?style=for-the-badge&labelColor=0b1521
[platform-url]: https://github.com/Yearsuck/AnimeOnTrack/releases

[tauri-shield]: https://img.shields.io/badge/Tauri_2-24C8D8?style=for-the-badge&logo=tauri&logoColor=white
[tauri-url]: https://tauri.app/
[rust-shield]: https://img.shields.io/badge/Rust_stable-DEA584?style=for-the-badge&logo=rust&logoColor=black
[rust-url]: https://www.rust-lang.org/
[react-shield]: https://img.shields.io/badge/React_19-20232A?style=for-the-badge&logo=react&logoColor=61DAFB
[react-url]: https://react.dev/
[typescript-shield]: https://img.shields.io/badge/TypeScript-3178C6?style=for-the-badge&logo=typescript&logoColor=white
[typescript-url]: https://www.typescriptlang.org/
[vite-shield]: https://img.shields.io/badge/Vite-646CFF?style=for-the-badge&logo=vite&logoColor=white
[vite-url]: https://vitejs.dev/
[sqlite-shield]: https://img.shields.io/badge/SQLite_3-003B57?style=for-the-badge&logo=sqlite&logoColor=white
[sqlite-url]: https://www.sqlite.org/
[threejs-shield]: https://img.shields.io/badge/Three.js-000000?style=for-the-badge&logo=three.js&logoColor=white
[threejs-url]: https://threejs.org/
