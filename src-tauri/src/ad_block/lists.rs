//! Where the filter lists come from. A copy travels with the app; ad networks change domain every
//! few days, so a fresher one is downloaded in the background and used from then on.

#![cfg_attr(not(windows), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{anyhow, bail, Result};

/// The public lists, in the order they are joined, with the fewest rules each may bring: half of
/// what it holds today. Fewer means it came back broken. `!#include` lines are followed.
const SOURCES: &[(&str, usize)] = &[
    ("https://easylist.to/easylist/easylist.txt", 40_000),
    ("https://easylist-downloads.adblockplus.org/easylistspanish.txt", 1_200),
    ("https://easylist.to/easylist/easyprivacy.txt", 28_000),
    ("https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt", 15_000),
    ("https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/annoyances-others.txt", 3_000),
];

/// Rules of this app (see the file); always read after the public ones.
const OWN_RULES: &str = include_str!("../../filters/aot.txt");

/// Day of the copy in `filters/lists.txt.gz`: an older download loses to it after an app update.
const BUNDLED_AT: u64 = 1_798_070_400; // 2026-12-24

const MAX_AGE: Duration = Duration::from_secs(4 * 24 * 3600);
const MAX_LIST_BYTES: usize = 12 * 1024 * 1024;
/// The joined lists hold about 170,000 rules; far fewer means the stored copy is broken.
const MIN_RULES: usize = 60_000;

/// The conditions of `!#if` that hold in WebView2.
fn condition_holds(expression: &str) -> bool {
    expression.split("||").any(|any| {
        any.split("&&").all(|term| {
            let term = term.trim().trim_matches(|c| c == '(' || c == ')');
            match term.strip_prefix('!') {
                Some(name) => name.trim() != "env_chromium",
                None => term == "env_chromium",
            }
        })
    })
}

/// The lines of one list that are not inside a part meant for other browsers.
fn active_lines(list: &str) -> impl Iterator<Item = &str> {
    let mut branches: Vec<bool> = Vec::new();
    list.lines().map(str::trim).filter(move |line| {
        if let Some(expression) = line.strip_prefix("!#if ") {
            branches.push(condition_holds(expression));
        } else if *line == "!#else" {
            if let Some(last) = branches.last_mut() {
                *last = !*last;
            }
        } else if *line == "!#endif" {
            branches.pop();
        } else {
            return !line.is_empty() && branches.iter().all(|b| *b);
        }
        false
    })
}

/// The rules of one list, without comments and headers.
fn rules_of(list: &str) -> String {
    let mut out = String::with_capacity(list.len());
    for rule in active_lines(list).filter(|l| !l.starts_with('!') && !l.starts_with("[Adblock")) {
        out.push_str(rule);
        out.push('\n');
    }
    out
}

/// The files a list asks to be read with it, next to it.
fn includes(url: &str, list: &str) -> Vec<String> {
    let Some((folder, _)) = url.rsplit_once('/') else {
        return Vec::new();
    };
    active_lines(list)
        .filter_map(|l| l.strip_prefix("!#include "))
        .map(str::trim)
        .filter(|name| !name.contains("..") && !name.contains(':') && !name.starts_with('/'))
        .map(|name| format!("{folder}/{name}"))
        .collect()
}

/// The public rules plus the app's own, as the engine takes them.
pub fn with_own_rules(public: &str) -> String {
    format!("{public}\n{}", rules_of(OWN_RULES))
}

async fn fetch(client: &reqwest::Client, url: &str) -> Result<String> {
    let response = client.get(url).send().await?.error_for_status()?;
    Ok(crate::manga::http::read_capped(response, MAX_LIST_BYTES).await?)
}

/// Downloads every list. All or nothing: a missing one would silently let its ads back in.
async fn download() -> Result<String> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(60)).build()?;
    let mut rules = String::new();
    for (url, fewest) in SOURCES {
        let list = fetch(&client, url).await.map_err(|e| anyhow!("{url}: {e}"))?;
        let mut whole = String::new();
        for part in includes(url, &list) {
            whole.push_str(&rules_of(&fetch(&client, &part).await.map_err(|e| anyhow!("{part}: {e}"))?));
        }
        whole.push_str(&rules_of(&list));
        let count = whole.lines().count();
        if count < *fewest {
            bail!("{url}: only {count} rules");
        }
        rules.push_str(&whole);
    }
    Ok(rules)
}

fn zip(text: &str) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(text.as_bytes())?;
    Ok(gz.finish()?)
}

fn file_in(data_dir: &Path) -> PathBuf {
    data_dir.join("filters").join("lists.txt.gz")
}

/// When the downloaded copy was written; `None` without one newer than the bundled copy.
fn downloaded_at(data_dir: &Path) -> Option<SystemTime> {
    let at = std::fs::metadata(file_in(data_dir)).ok()?.modified().ok()?;
    (at > SystemTime::UNIX_EPOCH + Duration::from_secs(BUNDLED_AT)).then_some(at)
}

/// The newest public rules at hand.
pub fn current(data_dir: &Path) -> Option<String> {
    downloaded_at(data_dir)
        .and_then(|_| std::fs::read(file_in(data_dir)).ok())
        .and_then(|bytes| super::unzip(&bytes))
        .filter(|rules| rules.lines().count() >= MIN_RULES)
        .or_else(|| super::unzip(super::BUNDLED_GZ))
}

/// Whether the copy in use is old enough to ask for a new one.
fn is_stale(at: Option<SystemTime>, now: SystemTime) -> bool {
    let at = at.unwrap_or(SystemTime::UNIX_EPOCH + Duration::from_secs(BUNDLED_AT));
    // A clock set back leaves the date in the future: not stale, and no download loop either.
    now.duration_since(at).is_ok_and(|age| age > MAX_AGE)
}

/// Downloads the lists when the copy in use is old. Returns the new rules, `None` when the
/// ones in use are still good.
pub async fn refresh(data_dir: &Path) -> Result<Option<String>> {
    if !is_stale(downloaded_at(data_dir), SystemTime::now()) {
        return Ok(None);
    }
    let rules = download().await?;
    let path = file_in(data_dir);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Written aside and renamed: closing the app halfway must not leave half a list.
    let partial = path.with_extension("partial");
    std::fs::write(&partial, zip(&rules)?)?;
    std::fs::rename(&partial, &path)?;
    Ok(Some(rules))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_rules_meant_for_this_browser() {
        let list = "[Adblock Plus 2.0]\n! comment\n||a.example^\r\n\n!#if env_firefox\n||firefox.example^\n!#else\n||rest.example^\n!#endif\n\
                    !#if env_chromium && !env_mobile\n||desktop.example^\n!#if env_safari\n||nested.example^\n!#endif\n!#endif\n||z.example^";
        assert_eq!(rules_of(list), "||a.example^\n||rest.example^\n||desktop.example^\n||z.example^\n");
    }

    #[test]
    fn conditions_follow_the_desktop_chromium_view() {
        assert!(condition_holds("env_chromium"));
        assert!(condition_holds("!env_mobile"));
        assert!(condition_holds("env_firefox || env_chromium"));
        assert!(!condition_holds("cap_html_filtering"));
        assert!(!condition_holds("!env_chromium"));
        assert!(!condition_holds("env_chromium && ext_ubol"));
    }

    #[test]
    fn included_files_are_read_from_the_same_folder_only() {
        let list = "!#include filters-2026.txt\n||a^\n!#include ../../etc/x\n!#include https://other.example/x.txt\n\
                    !#if env_mobile\n!#include filters-mobile.txt\n!#endif\n";
        assert_eq!(includes("https://lists.example/f/filters.txt", list), ["https://lists.example/f/filters-2026.txt"]);
    }

    #[test]
    fn a_copy_is_refreshed_after_four_days() {
        let bundled = SystemTime::UNIX_EPOCH + Duration::from_secs(BUNDLED_AT);
        let day = Duration::from_secs(24 * 3600);
        assert!(!is_stale(None, bundled + day));
        assert!(is_stale(None, bundled + 5 * day));
        assert!(!is_stale(Some(bundled + 5 * day), bundled + 6 * day));
        assert!(!is_stale(Some(bundled + 5 * day), bundled));
    }

    #[test]
    fn a_broken_download_falls_back_to_the_bundled_copy() {
        let dir = std::env::temp_dir().join(format!("aot-lists-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("filters")).unwrap();
        for broken in [b"not gzip".to_vec(), zip("||one.example^\n").unwrap()] {
            std::fs::write(file_in(&dir), broken).unwrap();
            assert!(current(&dir).unwrap().lines().count() >= MIN_RULES);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn own_rules_stop_the_rotating_networks_and_nothing_else() {
        let engine = super::super::build_engine(&with_own_rules(""));
        let blocks = |url: &str, kind: &str| {
            super::super::engine_blocks(&engine, url, "https://player.example/e/1", kind)
        };
        assert!(blocks("https://ui.eruptcapone.com/rcH87lwBrdMvW/128512", "script"));
        assert!(blocks("https://vn.shottervills.com/abcdefghij12/116810", "script"));
        // The same loader with letters where the zone number was, and on a domain seen before.
        assert!(blocks("https://ui.eruptcapone.com/sYU1RjVEP3y/wgmRB", "script"));
        assert!(blocks("https://vn.shottervills.com/other", "xhr"));
        assert!(blocks("https://riotrywharves.cfd/s/d4/fe/x.js", "script"));
        assert!(blocks("https://mfyppiohvcpo.de/jwoag/alr", "script"));
        assert!(blocks("https://adbomvzulxz.in/ovkl/qurxa/husxca", "script"));
        // The same cards, loaded from a single word.
        assert!(blocks("https://twesirrukxa.de/ltagidj", "script"));
        // The rules look at the case of the letters: those addresses are lowercase, or mixed at random.
        assert!(!blocks("https://vidplayer.net/EmbedJS", "script"));
        assert!(!blocks("https://js.somecdn.com/javascripts/player", "script"));
        assert!(!blocks("https://unpkg.com/vue", "script"));
        assert!(!blocks("https://cdn.somelibrary.com/bundle", "script"));
        assert!(!blocks("https://somelibrary.com/player.js", "script"));
        assert!(!blocks("https://openlib.example/npm/player.js", "script"));
        assert!(!blocks("https://player-api.example/embed/api", "script"));
        // Players keep video, previews and their own scripts on domains of that kind.
        assert!(!blocks("https://cdn.example.cfd/preview/thumbnail.jpg", "image"));
        assert!(!blocks("https://cdn.example.cfd/hls/master.m3u8", "xhr"));
        assert!(!blocks("https://cdn.jwplayer.com/libraries/abcDEF12.js", "script"));
        let own = super::super::engine_blocks(&engine, "https://player.cfd/app.js", "https://player.cfd/e/1", "script");
        assert!(!own);
    }

    /// Rewrites the copy that travels with the app: run it before a release and set `BUNDLED_AT`.
    #[tokio::test]
    #[ignore = "downloads the public lists and rewrites filters/lists.txt.gz"]
    async fn rewrite_the_bundled_copy() {
        let rules = download().await.unwrap();
        println!("{} rules", rules.lines().count());
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/filters/lists.txt.gz"), zip(&rules).unwrap()).unwrap();
    }
}
