# Plan 2026-12-07: first publishable Android version

Status: **proposed, no code until the author approves the decisions below.**
Previous plans: `2026-10-30-android.md` (port), `2026-11-25-android-sync.md` (sync).

## Measured on the author's desktop data (2026-12-07, read-only)
| Item | Size | On a phone |
|---|---|---|
| SQLite DB (22,715 catalog rows, 6,466 series, 9,579 episodes) | 34 MB + 7.5 MB WAL | fine |
| Cover cache | 6.5 MB | fine |
| Downloaded episodes | 13 GB | the only real storage problem |
| Catalog snapshot download (`catalog-snapshot` release) | 3 MB | fine, avoids the long AniList crawl |
| Debug APK, unstripped | 379 MB (one ABI) | release size not measured yet |

## Phone limits found
1. **Downloads.** No `isMobile` gate hides them, and files go to the app's private data dir. `open_download`
   uses `opener().open_path`, which is unlikely to play a private file on Android (**not tested**).
2. **No episode notifications with the app closed.** The refresh runs only while the app lives (foreground
   service during a scan, no WorkManager).
3. **Mobile data.** Catalog maintenance, ani.zip sync and cover downloads do not check for a metered network.
4. **Android auto backup.** The manifest does not set `allowBackup="false"`. A restored DB would carry secrets
   sealed with a Keystore key that does not exist on the new phone.
5. **No updater** on Android (the plugin is desktop-only).
6. **No release signing config** and no CI job, so no installable release APK today.
7. Folder sync under Android scoped storage: **not verified**. Drive sync needs an Android OAuth client.

## Phases
- **A1 safe defaults (S):** hide download UI and commands on Android; `allowBackup="false"`.
- **A2 data use (S):** heavy maintenance (backfill, full sync, ani.zip) only on unmetered networks.
- **A3 installable APK (M):** stripped arm64 release build, signing key in GitHub secrets, job in
  `release.yml`, in-app "new version" notice linking to the GitHub release. Record the APK size.
- **A4 device pass (M):** mobile checklist of the 2026-10-30 plan, folder sync, long scan with screen off.
- **A5 Drive OAuth (M):** needs the author's Android OAuth client.
- **Later, optional:** periodic background check with WorkManager and a notification. Costs battery and the
  scraper needs a WebView, so measure before promising it.

## Decisions for the author
1. Downloads on the phone: remove them (recommended) or keep them (needs public storage, a player and a size cap).
2. Heavy updates on mobile data: Wi-Fi only (recommended) or always.
3. Distribution: signed APK on GitHub Releases only (recommended; Play Store would reject the app).

## Decisions and progress (2026-12-07)
- Downloads stay on the phone. The user chooses mobile data, off by default. Signed APK on GitHub Releases.
- Merged in #240: A1 (with playback instead of hiding downloads), A2, A3 except the new-version notice.
- Left: signing secrets, new-version notice, A4, A5.
