//! "Clean player" mode for the episode viewer window.
//!
//! The pirate streaming sites wrap their player in menus, comments, ads and
//! recommendations. When the setting is on, once the page of an app-owned
//! viewer window is up we inject ONE synchronous script (host-side, through
//! `scraper_engine::eval`, i.e. WebView2 `ExecuteScript`: Tauri does not inject
//! its IPC into remote pages and ExecuteScript does not await promises) that:
//!
//! * finds the player (per-site selector table below, generic fallback = the
//!   largest visible `<iframe>`/`<video>`),
//! * keeps the player, the server/mirror switcher and the ancestors of both,
//! * hides everything else with a `data-aot-hide` attribute + a style element
//!   (no node is ever removed, the site's own JS keeps working),
//! * pins the player to the window below a slim dark title bar,
//! * neutralises transparent click-hijack layers sitting on the player,
//! * re-applies itself from a throttled `MutationObserver` when the site
//!   re-renders or injects a pop-up layer.
//!
//! The script is idempotent and reversible: if no player is found, or the
//! result would be a blank window, it leaves the page exactly as it was.

use crate::adapter::all_sites;
use std::time::{Duration, Instant};

/// Selectors for one site. A selector ending in `<` means "the parent of the
/// first match" (used when only a child, e.g. an iframe, is identifiable).
pub struct SiteSelectors {
    pub site: &'static str,
    /// Candidate player roots, tried in order; first one with a real size wins.
    pub players: &'static [&'static str],
    /// Server / mirror switcher roots that stay visible (docked at the bottom).
    pub switchers: &'static [&'static str],
    /// The player is rendered client-side, so the stored episode fixture does
    /// not contain it (used by the fixture tests only); `anchor` is a selector that IS in the fixture instead.
    #[cfg_attr(not(test), allow(dead_code))]
    pub dynamic: bool,
    #[cfg_attr(not(test), allow(dead_code))]
    pub anchor: &'static str,
}

pub const SELECTORS: &[SiteSelectors] = &[
    SiteSelectors {
        site: "animeytx",
        players: &[".aniyt-player-stage", "iframe[src*='mytsumi'] <"],
        switchers: &[".aniyt-player-shell > :not(.aniyt-player-stage)"],
        dynamic: false,
        anchor: "",
    },
    SiteSelectors {
        site: "tioanime",
        players: &["#video-container"],
        switchers: &["#episode-options"],
        dynamic: false,
        anchor: "",
    },
    SiteSelectors {
        site: "animeflv",
        players: &["#load <", "#iframePoster <"],
        switchers: &[".server-frames"],
        dynamic: false,
        anchor: "",
    },
    SiteSelectors {
        site: "jkanime",
        players: &["iframe.player_conte <", "#video_box"],
        switchers: &[".bg-servers"],
        dynamic: false,
        anchor: "",
    },
    SiteSelectors {
        site: "gogoanime",
        players: &["#player"],
        switchers: &["#w-servers .servers"],
        dynamic: false,
        anchor: "",
    },
    // The second toolbar holds the episode and server pickers.
    SiteSelectors {
        site: "animeland",
        players: &["#video_frame <", ".video_container"],
        switchers: &[".video_container + .tools"],
        dynamic: false,
        anchor: "",
    },
    // Player and servers are rendered by JS after load (the fixture has only
    // the static shell).
    SiteSelectors {
        site: "aniwaves",
        players: &[".player-container"],
        switchers: &[".player-controls-container"],
        dynamic: true,
        anchor: "#app-wrapper",
    },
    SiteSelectors {
        site: "monoschinos",
        players: &["div.player[data-key]"],
        switchers: &["button.srv <"],
        dynamic: false,
        anchor: "",
    },
    SiteSelectors {
        site: "animefenix",
        players: &["#pembed"],
        switchers: &[".video-nav"],
        dynamic: false,
        anchor: "",
    },
    // React SPA: the stored fixture is the SEO shell only.
    SiteSelectors {
        site: "animoratv",
        players: &["#player", "[class*='player']"],
        switchers: &[],
        dynamic: true,
        anchor: "#root",
    },
];

fn host_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    host.split('@')
        .next_back()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Last two labels (`w7.animeland.tv` -> `animeland.tv`), three under a country's own kind of
/// suffix (`animefenix.com.co`, `animeflv.or.at`); good enough to match a mirror of the same
/// family without a public-suffix list.
fn base_domain(host: &str) -> String {
    let labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    let shared = matches!(labels[..], [.., kind, country]
        if country.len() == 2 && matches!(kind, "com" | "co" | "or" | "org" | "net" | "ne" | "ac" | "gob" | "gov"));
    let kept = if shared { 3 } else { 2 };
    labels[labels.len().saturating_sub(kept)..].join(".")
}

/// Site ids whose default domain matches `url`'s host. Empty when the URL is
/// a mirror we cannot place (callers then try every site's selectors).
pub fn site_ids_for_url(url: &str) -> Vec<&'static str> {
    let bd = base_domain(&host_of(url));
    all_sites()
        .iter()
        .filter(|s| base_domain(&host_of(s.default_base_url)) == bd)
        .map(|s| s.id)
        .collect()
}

/// Whether `url` points to an external site that must never be touched by the
/// clean-player injection.
///
/// AniList pages (e.g. series info, user profiles) can be viewed in the app's
/// viewer window. Because `anilist.co` is not a recognized streaming site in
/// `site_ids_for_url`, `config_json` falls back to trying all sites' selectors.
/// The generic selectors (like `iframe` or `[class*='player']`) then match
/// AniList's trailer embeds or media elements, hide everything else on the page,
/// and leave the user with an unusable black screen.
pub fn is_exempt(url: &str) -> bool {
    base_domain(&host_of(url)) == "anilist.co"
}

/// Whether `url` should receive clean-player injection.
///
/// Exempt domains (such as AniList) return false so the clean-player script is
/// never injected.
pub fn should_inject(url: &str) -> bool {
    !is_exempt(url)
}

/// JSON config handed to the page script for `url`.
pub fn config_json(url: &str) -> String {
    let ids = site_ids_for_url(url);
    let rows: Vec<&SiteSelectors> = SELECTORS
        .iter()
        .filter(|r| ids.is_empty() || ids.contains(&r.site))
        .collect();
    let players: Vec<&str> = rows.iter().flat_map(|r| r.players.iter().copied()).collect();
    let switchers: Vec<&str> = rows.iter().flat_map(|r| r.switchers.iter().copied()).collect();
    serde_json::json!({ "players": players, "switchers": switchers }).to_string()
}

/// The full script for `url`. Evaluates to a status string:
/// `ok` | `already` | `noplayer` | `challenge` | `error`.
pub fn script_for(url: &str) -> String {
    format!("({})({})", CLEAN_SCRIPT, config_json(url))
}

/// The buttons that change server, on the sites with several of them that have a name. Not the whole
/// switcher: it can also hold "next episode" or "autoplay", which must never be pressed by itself.
const SERVER_BUTTONS: &[(&str, &str)] = &[
    ("tioanime", "#episode-options a"),
    ("animeflv", ".server-frames button"),
    ("jkanime", ".bg-servers a.servers"),
    ("monoschinos", "button.srv"),
];

/// Page script that opens the server the user last watched on (see `server_memory.js`), for a site
/// that has one to remember.
pub fn server_memory_script(url: &str) -> Option<String> {
    let ids = site_ids_for_url(url);
    let (_, buttons) = SERVER_BUTTONS.iter().find(|(site, _)| ids.contains(site))?;
    let config = serde_json::json!({ "buttons": buttons }).to_string();
    Some(include_str!("server_memory.js").replace("__CONFIG__", &config))
}

/// Keep applying the clean layout to `win` until it closes. Fire-and-forget
/// (runs on the async runtime, never blocks the main thread): polls the page
/// (condition-based, bounded) until a player appears, then re-checks slowly so
/// a navigation inside the window (new episode, server change) is cleaned too.
///
/// Exempt URLs (such as AniList pages) return immediately without injecting:
/// their content is not an episode player and injecting would break the page layout.
pub fn spawn_injection(win: tauri::WebviewWindow, url: String) {
    if !should_inject(&url) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let script = script_for(&url);
        let started = Instant::now();
        let mut state = PollState::default();
        loop {
            tokio::time::sleep(state.pause(started.elapsed())).await;
            let outcome = match crate::scraper_engine::eval(&win, &script, 5).await {
                Ok(res) => EvalOutcome::Status(res),
                Err(_) => EvalOutcome::Error,
            };
            if state.next(outcome, started.elapsed()) == PollAction::Stop {
                return;
            }
        }
    });
}

#[derive(Debug, Clone, PartialEq)]
enum EvalOutcome {
    Status(String),
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum PollAction {
    Continue,
    Stop,
}

/// Poll bookkeeping, pure so the stop rules are testable.
#[derive(Debug, Default)]
struct PollState {
    applied: bool,
    ever_applied: bool,
    consecutive_errors: u32,
}

/// A single eval timeout (busy page) must not end the loop; a closed window
/// fails every eval, so 3 in a row means it is gone.
const MAX_CONSECUTIVE_ERRORS: u32 = 3;
const GIVE_UP_WITHOUT_PLAYER: Duration = Duration::from_secs(120);
/// While the page is loading: the player must not be seen in the raw page first.
const OPENING: Duration = Duration::from_secs(8);

impl PollState {
    fn pause(&self, elapsed: Duration) -> Duration {
        Duration::from_millis(match self.applied {
            true => 5000,
            false if elapsed < OPENING => 120,
            false => 900,
        })
    }

    fn next(&mut self, outcome: EvalOutcome, elapsed: Duration) -> PollAction {
        match outcome {
            EvalOutcome::Error => {
                self.consecutive_errors += 1;
                // The page being replaced as it opens fails a few quick ones in a row.
                if self.consecutive_errors >= MAX_CONSECUTIVE_ERRORS && elapsed >= OPENING {
                    return PollAction::Stop;
                }
            }
            EvalOutcome::Status(res) => {
                self.consecutive_errors = 0;
                if res.contains("\"ok\"") || res.contains("\"already\"") {
                    self.applied = true;
                    self.ever_applied = true;
                } else {
                    // The page lost (or never had) a player: back to fast polling.
                    self.applied = false;
                    if elapsed > GIVE_UP_WITHOUT_PLAYER && !self.ever_applied {
                        // Never found a player: give up, the page stays untouched.
                        return PollAction::Stop;
                    }
                }
            }
        }
        PollAction::Continue
    }
}

/// Runs in the viewer page before any of its scripts. Ad scripts listen on the window in the
/// capture phase and swallow every click to open a pop-up; with pop-ups denied they never let go,
/// so the server buttons did nothing. Listeners of that kind do not get the events of a docked
/// switcher (`.aot-sw`), which then reach the site's own handlers.
pub const GUARD_SCRIPT: &str = r####"(function(){
  if(window.__aotGuard) return; window.__aotGuard=true;
  // Black with a ring while the page loads, so that the raw site is not seen before the clean
  // player. It only paints: the page is laid out and clickable under it. Gone on a challenge, which
  // the viewer has to see, and after a few seconds whatever happens.
  (function veil(){
    if(window!==window.top||/(^|\.)anilist\.co$/i.test(location.hostname)) return;
    var css='html{scrollbar-width:none}'
      +'html::before{content:"";position:fixed;inset:0;background:#000;z-index:2147483646;pointer-events:none}'
      +'html::after{content:"";position:fixed;left:50%;top:50%;width:34px;height:34px;margin:-20px 0 0 -20px;border:3px solid #333;border-top-color:#c62f3b;border-radius:50%;z-index:2147483647;pointer-events:none;animation:aot-turn .9s linear infinite}'
      +'@keyframes aot-turn{to{transform:rotate(360deg)}}';
    // The blank page a window starts on waits for the site, however long it takes.
    var blank=location.protocol==='about:', style=null, started=Date.now(), loaded=0, early=null;
    window.__aotUnveil=function(){ clearInterval(timer); if(early) early.disconnect(); if(style&&style.parentNode) style.parentNode.removeChild(style); style=null; };
    var timer=setInterval(look,50);
    // As soon as there is a root to hang it on, before a first light frame.
    if(window.MutationObserver&&!document.documentElement){
      early=new MutationObserver(function(){ if(document.documentElement){ early.disconnect(); look(); } });
      early.observe(document,{childList:true});
    }
    function look(){
      var root=document.documentElement;
      if(!root) return;
      if(!style){ style=document.createElement('style'); style.textContent=css; }
      if(!style.parentNode) root.appendChild(style);
      if(!loaded&&document.readyState!=='loading') loaded=Date.now();
      if(/just a moment|un momento|attention required|checking your browser/i.test(document.title||'')
        ||(!blank&&(Date.now()-started>7000||(loaded&&Date.now()-loaded>3500)))) window.__aotUnveil();
    }
    look();
  })();
  var types=/^(click|auxclick|mousedown|mouseup|pointerdown|pointerup|touchstart|touchend)$/;
  var proto=EventTarget.prototype, add=proto.addEventListener, remove=proto.removeEventListener, wrapped=new WeakMap();
  function onSwitcher(e){ var t=e&&e.target; if(t&&t.nodeType===3) t=t.parentNode; return !!(t&&t.closest&&t.closest('.aot-sw')); }
  function global(t){ return !t||t===window||t===document||t===document.documentElement||t===document.body; }
  function guarded(fn){
    var g=wrapped.get(fn);
    if(!g){
      g=function(e){ if(onSwitcher(e)) return; return typeof fn==='function'?fn.apply(this,arguments):fn.handleEvent(e); };
      wrapped.set(fn,g);
    }
    return g;
  }
  function capture(o){ return o===true||!!(o&&typeof o==='object'&&o.capture); }
  function applies(t,type,fn,o){ return fn&&(typeof fn==='function'||typeof fn==='object')&&capture(o)&&types.test(type)&&global(t); }
  proto.addEventListener=function(type,fn,o){ return add.call(this||window,type,applies(this,type,fn,o)?guarded(fn):fn,o); };
  proto.removeEventListener=function(type,fn,o){ return remove.call(this||window,type,applies(this,type,fn,o)?guarded(fn):fn,o); };
})();"####;

/// Page script. A function expression taking the config object. Synchronous
/// and ES5-ish on purpose (ExecuteScript does not await promises).
const CLEAN_SCRIPT: &str = include_str!("clean_player.js");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_memory_only_knows_real_server_buttons() {
        for (site, buttons) in SERVER_BUTTONS {
            let base = all_sites().iter().find(|s| s.id == *site).unwrap().default_base_url;
            let script = server_memory_script(&format!("{base}/x")).unwrap();
            assert!(script.contains(&serde_json::json!({ "buttons": buttons }).to_string()));
            let page = std::fs::read_to_string(format!("tests/fixtures/{site}_episode.html")).unwrap();
            let found = scraper::Html::parse_document(&page).select(&scraper::Selector::parse(buttons).unwrap()).count();
            assert!(found > 1, "{site}: {found}");
        }
        assert!(server_memory_script("https://aniwaves.pro/watch/x").is_none());
        assert!(server_memory_script("https://anilist.co/anime/1").is_none());
    }

    #[test]
    fn poll_tolerates_transient_errors_but_stops_when_gone() {
        let mut st = PollState::default();
        for _ in 0..5 {
            assert_eq!(st.next(EvalOutcome::Error, Duration::from_secs(1)), PollAction::Continue, "still opening");
        }
        assert!(st.pause(Duration::from_secs(1)) < st.pause(Duration::from_secs(10)));
        st = PollState::default();
        let t = Duration::from_secs(10);
        assert_eq!(st.next(EvalOutcome::Error, t), PollAction::Continue);
        assert_eq!(st.next(EvalOutcome::Error, t), PollAction::Continue);
        assert_eq!(st.next(EvalOutcome::Status("\"ok\"".into()), t), PollAction::Continue);
        assert!(st.applied);
        assert_eq!(st.next(EvalOutcome::Error, t), PollAction::Continue);
        assert_eq!(st.next(EvalOutcome::Error, t), PollAction::Continue);
        assert_eq!(st.next(EvalOutcome::Error, t), PollAction::Stop);
    }

    #[test]
    fn poll_gives_up_only_when_a_player_never_appeared() {
        let mut st = PollState::default();
        let np = || EvalOutcome::Status("\"noplayer\"".into());
        assert_eq!(st.next(np(), Duration::from_secs(10)), PollAction::Continue);
        assert_eq!(st.next(np(), Duration::from_secs(130)), PollAction::Stop);
    }

    use scraper::{Html, Selector};
    use std::path::PathBuf;

    fn fixture(site: &str) -> Option<Html> {
        // The animeytx adapter's fixture is named after the domain (animeyt.cc).
        let site = if site == "animeytx" { "animeyt" } else { site };
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(format!("{site}_episode.html"));
        let bytes = std::fs::read(p).ok()?;
        Some(Html::parse_document(&String::from_utf8_lossy(&bytes)))
    }

    fn sel(raw: &str) -> Selector {
        Selector::parse(raw.trim().trim_end_matches('<').trim())
            .unwrap_or_else(|e| panic!("bad selector {raw:?}: {e:?}"))
    }

    #[test]
    fn table_covers_every_site_once() {
        for s in all_sites() {
            let n = SELECTORS.iter().filter(|r| r.site == s.id).count();
            assert_eq!(n, 1, "site {} must have exactly one selector row", s.id);
        }
        for r in SELECTORS {
            assert!(all_sites().iter().any(|s| s.id == r.site), "unknown site {}", r.site);
            assert!(!r.players.is_empty(), "{} has no players", r.site);
        }
    }

    #[test]
    fn all_selectors_parse() {
        for r in SELECTORS {
            for s in r.players.iter().chain(r.switchers.iter()) {
                let _ = sel(s);
            }
            if !r.anchor.is_empty() {
                let _ = sel(r.anchor);
            }
        }
    }

    #[test]
    fn selectors_match_the_episode_fixtures() {
        for r in SELECTORS {
            let Some(doc) = fixture(r.site) else {
                assert!(r.dynamic, "{} is static but has no episode fixture", r.site);
                continue;
            };
            let hits = |list: &[&str]| list.iter().any(|s| doc.select(&sel(s)).next().is_some());
            if r.dynamic {
                if !r.anchor.is_empty() {
                    assert!(doc.select(&sel(r.anchor)).next().is_some(), "{} anchor missing", r.site);
                }
            } else {
                assert!(hits(r.players), "{}: no player selector matches the fixture", r.site);
                // animeytx only renders extra source buttons when an episode has
                // several sources; its fixture has one, so that selector is a guess.
                if !r.switchers.is_empty() && r.site != "animeytx" {
                    assert!(hits(r.switchers), "{}: no switcher selector matches the fixture", r.site);
                }
            }
        }
    }

    #[test]
    fn url_maps_to_its_site_or_to_all() {
        assert_eq!(site_ids_for_url("https://www.tioanime.com/ver/x-1"), vec!["tioanime"]);
        assert_eq!(site_ids_for_url("https://animeland.tv/ep"), vec!["animeland"]);
        assert!(site_ids_for_url("https://some-mirror.example/x").is_empty());
        assert_eq!(site_ids_for_url("https://www.animefenix.com.co/ver/x-1"), vec!["animefenix"]);
        assert_eq!(site_ids_for_url("https://animeflv.or.at/x"), vec!["animeflv"]);
        for stranger in ["https://other.com.co/x", "https://other.or.at/x"] {
            assert!(site_ids_for_url(stranger).is_empty(), "{stranger}");
        }
        let all: serde_json::Value = serde_json::from_str(&config_json("https://m.example/x")).unwrap();
        assert!(all["players"].as_array().unwrap().len() > 5);
    }

    #[test]
    fn is_exempt_identifies_anilist_domains() {
        assert!(is_exempt("https://anilist.co/anime/21/One-Piece"));
        assert!(is_exempt("https://s4.anilist.co/file/x.jpg"));
        assert!(is_exempt("https://graphql.anilist.co"));

        assert!(!is_exempt("https://animeyt.cc/tv/x/"));
        assert!(!is_exempt("https://notanilist.co/"));
        assert!(!is_exempt("https://anilist.co.evil.example/"));
        assert!(!is_exempt("not a url"));
    }

    #[test]
    fn should_inject_exempts_anilist_and_keeps_streaming_sites() {
        assert!(!should_inject("https://anilist.co/anime/21/One-Piece"));
        assert!(!should_inject("https://s4.anilist.co/file/x.jpg"));
        assert!(!should_inject("https://graphql.anilist.co"));

        assert!(should_inject("https://animeyt.cc/tv/x/"));
        assert!(should_inject("https://unknown-mirror.example/ver/x"));
    }

    #[test]
    fn unknown_mirror_domain_still_returns_merged_selectors() {
        let cfg: serde_json::Value =
            serde_json::from_str(&config_json("https://unknown-mirror.example/ver/x")).unwrap();
        let players = cfg["players"].as_array().expect("players array");
        assert!(!players.is_empty(), "players list must not be empty for unknown mirror");
        let switchers = cfg["switchers"].as_array().expect("switchers array");
        assert!(!switchers.is_empty(), "switchers list must not be empty for unknown mirror");
    }

    #[test]
    fn polished_selectors_specifically_match_fixtures() {
        let gogo = fixture("gogoanime").expect("gogoanime fixture");
        assert!(
            gogo.select(&sel("#w-servers .servers")).next().is_some(),
            "gogoanime #w-servers .servers must match fixture"
        );

        let jk = fixture("jkanime").expect("jkanime fixture");
        assert!(
            jk.select(&sel("iframe.player_conte <")).next().is_some(),
            "jkanime iframe.player_conte < must match fixture"
        );
        assert!(
            jk.select(&sel("#video_box")).next().is_some(),
            "jkanime #video_box must match fixture"
        );
    }

    #[test]
    fn script_contains_overlay_regex_and_raised_misses_threshold() {
        let s = script_for("https://tioanime.com/ver/x-1");
        assert!(
            s.contains("/adang|adsco|popunder|popup|clickunder|hijack/i"),
            "script should contain overlay id/class regex"
        );
        assert!(
            s.contains("misses>=10"),
            "script should have misses threshold raised to 10"
        );
    }

    #[test]
    fn script_is_one_balanced_expression() {
        let s = script_for("https://tioanime.com/ver/x-1");
        assert!(s.starts_with("(function(cfg){"));
        assert!(s.contains("#video-container"));
        assert_eq!(s.matches('{').count(), s.matches('}').count(), "unbalanced braces");
        assert!(!s.contains("await ") && !s.contains("Promise"), "script must be synchronous");
    }

    #[test]
    fn boxes_around_the_video_do_not_size_it() {
        assert!(CLEAN_SCRIPT.contains("rule('.aot-wrap','position:static;"), "wrappers must not size the video");
        assert!(CLEAN_SCRIPT.contains("w.classList.add('aot-wrap')"), "wrappers must be marked");
        assert!(CLEAN_SCRIPT.contains("'aot-main','aot-wrap')"), "undo must clear the mark");
        assert!(CLEAN_SCRIPT.contains("iframe.aot-main:not(.aot-player)"), "a framed player is a centred 16:9 box");
    }

    #[test]
    fn the_layout_outranks_the_sites_and_reserves_the_real_height_of_the_bars() {
        // An id in :not() beats the class selectors of a site, !important or not.
        assert!(CLEAN_SCRIPT.contains("':root '+sel+':not(#aot-x){'"));
        assert!(CLEAN_SCRIPT.contains("height:calc(100% - '+BAR+'px - var(--aot-sw,0px))"));
        assert!(CLEAN_SCRIPT.contains("set(root,'--aot-sw',off+'px')"), "no cap on what is reserved");
        assert!(CLEAN_SCRIPT.contains("on(W,'resize'"), "a resize is followed at once");
        assert!(CLEAN_SCRIPT.contains("new ResizeObserver"));
    }

    #[test]
    fn the_veil_of_the_opening_never_hides_a_challenge() {
        assert!(GUARD_SCRIPT.contains("just a moment|un momento"));
        assert!(GUARD_SCRIPT.contains("anilist"), "AniList pages are not cleaned, nor veiled");
        assert!(GUARD_SCRIPT.contains("pointer-events:none"));
        assert!(CLEAN_SCRIPT.contains("W.__aotUnveil()"), "lifted as soon as the player is ready");
    }

    #[test]
    fn clean_script_contains_no_es2015_syntax() {
        assert!(!CLEAN_SCRIPT.contains("=>"), "script must not contain arrow functions (=>)");
        assert!(!CLEAN_SCRIPT.contains("let "), "script must not contain 'let '");
        assert!(!CLEAN_SCRIPT.contains("const "), "script must not contain 'const '");
        assert!(!CLEAN_SCRIPT.contains('`'), "script must not contain backtick character");
    }
}
