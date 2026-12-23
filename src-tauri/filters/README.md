# Filter lists

`lists.txt.gz` is the copy of these public filter lists that travels with the app, joined in this order without comments, headers and the parts meant for other browsers (`!#if`). Snapshot of 2026-12-24, about 171,000 rules. They feed the `adblock` crate (Brave's adblock-rust, MPL-2.0) in `src/ad_block.rs` for network filtering inside the app's own viewer windows.

| List | Source | License |
|---|---|---|
| EasyList | https://easylist.to/easylist/easylist.txt | GPLv3+ / CC BY-SA 3.0 (dual) |
| EasyList Spanish | https://easylist-downloads.adblockplus.org/easylistspanish.txt | GPLv3+ / CC BY-SA 3.0 (dual) |
| EasyPrivacy | https://easylist.to/easylist/easyprivacy.txt | GPLv3+ / CC BY-SA 3.0 (dual) |
| uBlock filters | https://github.com/uBlockOrigin/uAssets (`filters/filters.txt` and the files it includes) | GPLv3 |
| uBlock annoyances (others) | https://github.com/uBlockOrigin/uAssets (`filters/annoyances-others.txt`) | GPLv3 |

`aot.txt` holds the app's own rules, read after the public ones: ad networks met in the embedded players that change domain faster than the lists follow.

On Windows the app downloads the same lists again every four days (`src/ad_block/lists.rs`) and keeps them in `<app data>/filters`. The copy here covers the first run, a failed download and Linux.

Rules written as a full regular expression (`/.../`), three of `aot.txt` among them, do nothing on Linux: WebKit content filters cannot express them and the conversion leaves them out.

To refresh the copy before a release, run this and set `BUNDLED_AT` in `src/ad_block/lists.rs` to the day:

```bash
cargo test --manifest-path src-tauri/Cargo.toml --lib -- --ignored rewrite_the_bundled_copy
```
