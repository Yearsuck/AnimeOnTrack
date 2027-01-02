//! Ad blocking for the windows where the user browses third-party pages (the
//! episode player and the AniList page): requests to known ad / tracking /
//! pop-up networks are cancelled before they leave the machine.
//!
//! Two complementary layers protect the viewer windows:
//! 1. A short, conservative host list (`BLOCKED_HOSTS` / `is_blocked_host`)
//!    matching registrable-host suffixes (e.g. `x.doubleclick.net` is blocked
//!    but `notdoubleclick.net` is not). Hits on this list are always blocked.
//! 2. Open-source filter lists (EasyList, EasyList Spanish, EasyPrivacy,
//!    uBlock filters/annoyances) parsed and evaluated via Brave's `adblock`
//!    engine. A copy travels with the app and a fresher one is downloaded every few days
//!    (`lists`).
//!
//! An explicit `ALLOWED_HOSTS` registry protects streaming sites, catalog APIs,
//! and known video CDNs so the filter engine can never break media playback or
//! navigation.
//! The scraper's hidden windows deliberately do NOT use this: they must see
//! the page exactly as a browser would for Cloudflare to pass.

mod lists;
#[cfg(target_os = "linux")]
mod webkit;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
#[cfg(windows)]
use std::time::Duration;

use adblock::{
    lists::{FilterSet, ParseOptions},
    request::Request,
    Engine,
};

static ENGINE: OnceLock<Mutex<Engine>> = OnceLock::new();
static ENGINE_ENABLED: AtomicBool = AtomicBool::new(true);

/// Globally enables or disables the adblock filter engine.
pub fn set_engine_enabled(enabled: bool) {
    ENGINE_ENABLED.store(enabled, Ordering::SeqCst);
}

pub fn engine_enabled() -> bool {
    ENGINE_ENABLED.load(Ordering::Relaxed)
}

/// Injected in every frame of the viewer windows (see the file).
pub const POPUP_GUARD_SCRIPT: &str = include_str!("ad_block/popup_guard.js");

/// Hosts (and all their subdomains) that only serve ads, trackers or pop-unders.
const BLOCKED_HOSTS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "adservice.google.com",
    "google-analytics.com",
    "googletagservices.com",
    "adsterra.com",
    "adsterratools.com",
    "highperformanceformat.com",
    "profitablecpmrate.com",
    "profitablegatecpm.com",
    "effectivegatecpm.com",
    "popads.net",
    "popcash.net",
    "propellerads.com",
    "propellerclick.com",
    "onclickads.net",
    "clickadu.com",
    "exoclick.com",
    "exosrv.com",
    "exdynsrv.com",
    "juicyads.com",
    "trafficjunky.net",
    "trafficstars.com",
    "hilltopads.net",
    "adcash.com",
    "a-ads.com",
    "ad-maven.com",
    "admaven.com",
    "yllix.com",
    "mgid.com",
    "taboola.com",
    "outbrain.com",
    "adnxs.com",
    "rubiconproject.com",
    "pubmatic.com",
    "criteo.com",
    "criteo.net",
    "amazon-adsystem.com",
    "moatads.com",
    "scorecardresearch.com",
    "adform.net",
    "smartadserver.com",
    "casalemedia.com",
    "bidvertiser.com",
    "revcontent.com",
    "richpush.co",
    "pushwoosh.com",
    "notix.io",
    "vidoomy.com",
    "yadro.ru",
    "mc.yandex.ru",
    "ads.yahoo.com",
    // animeyt (ad and pop-under scripts)
    "adsco.re",
    "visariomedia.com",
    // animeflv (ad tag script)
    "llvpn.com",
    // jkanime (click/pop tracker and pop-under scripts/landing)
    "agl003.com",
    "cln9vhvfo2.top",
    "driverhugoverblown.com",
    // monoschinos (banner and pop-under scripts)
    "numbestkarree.com",
    "browsepantartful.com",
    // mixdrop embed (pop-under redirect)
    "greatdexchange.com",
    // mp4upload embed (ad scripts)
    "dopattaoutcant.com",
    "talpiddullity.com",
    "sxlzbz.com",
    // yourupload / tioanime (ad script)
    "cpmstar.com",
    // voe embed (pop-under redirect and ad script)
    "evasivewashoutsociety.com",
    "phruk.org",
    // trackers and widget analytics
    "sharethis.com",
    "mdstats.info",
    "whos.amung.us",
];

/// Registrable domains (and all their subdomains) that must NEVER be blocked by the engine,
/// besides the sites themselves: see [`allowed_hosts`].
#[cfg_attr(not(windows), allow(dead_code))]
const ALLOWED_HOSTS: &[&str] = &[
    "anilist.co",
    "yourupload.com",
    "mp4upload.com",
    "mediafire.com",
    "streamtape.com",
    "ok.ru",
    "mixdrop.ag",
    "mixdrop.co",
    "mixdrop.to",
    "voe.sx",
    "vidhide.com",
    "mytsumi.com",
    "megaplay.su",
    "megavid.buzz",
    "youtube.com",
    "youtube-nocookie.com",
    "ytimg.com",
    "dailymotion.com",
    "jsdelivr.net",
    // Players wait on these loaders; keep them unblocked as the host list does.
    "googletagmanager.com",
    "imasdk.googleapis.com",
    // Supported embed/video CDN hosts proven in download_sources.rs:
    "vidcache.net",           // download_sources.rs:1649 (YourUpload video CDN)
    "mxcontent.net",          // download_sources.rs:2310, 2386 (Mixdrop video CDN)
    "mxdrop.click",           // download_sources.rs:2380 (Mixdrop embed host)
    "mixdrop.top",            // download_sources.rs:1845 (Mixdrop embed host)
    "vidhidevip.com",         // download_sources.rs:1849 (Vidhide embed host)
    "callistanise.com",       // download_sources.rs:2346 (Vidhide embed host)
    "acek-cdn.com",           // download_sources.rs:2364 (Vidhide video CDN)
    "okcdn.ru",               // download_sources.rs:2409 (Ok.ru video CDN)
    "megankiddifference.com", // download_sources.rs:2556 (VOE embed redirect target)
    "cloudwindow-route.com",  // download_sources.rs:2571 (VOE video CDN)
    "zilla-networks.com",     // download_sources.rs:2615 (AnimeFLV player stream)
];

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn allowed_hosts() -> impl Iterator<Item = &'static str> {
    ALLOWED_HOSTS.iter().copied().chain(crate::adapter::all_sites().iter().map(|s| s.domain))
}

/// Whether a request to `host` must be cancelled by the conservative host blocklist.
pub fn is_blocked_host(host: &str) -> bool {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    BLOCKED_HOSTS
        .iter()
        .any(|blocked| host == *blocked || host.ends_with(&format!(".{blocked}")))
}

/// Whether `host` is an allowed domain that must never be blocked by the adblock engine.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_allowed_host(host: &str) -> bool {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    allowed_hosts().any(|allowed| host == allowed || host.ends_with(&format!(".{allowed}")))
}

/// Maps WebView2 `COREWEBVIEW2_WEB_RESOURCE_CONTEXT` integer values to adblock request type strings.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn request_type_for_context(ctx: i32) -> &'static str {
    match ctx {
        1 => "document",
        2 => "stylesheet",
        3 => "image",
        4 => "media",
        5 => "font",
        6 => "script",
        // The engine knows no "fetch" type (it would count as "other"), and the lists' $xhr covers both.
        7 | 8 => "xhr",
        9 => "other",
        10 => "other",
        11 => "websocket",
        12 => "other",
        13 => "other",
        14 => "ping",
        15 => "other",
        _ => "other",
    }
}

/// Builds an adblock engine from line-separated rule strings.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn build_engine(rules: &str) -> Engine {
    let mut set = FilterSet::new(false);
    set.add_filter_list(rules.to_string(), ParseOptions::default());
    Engine::new_with_filter_set(set)
}

fn unzip(bytes: &[u8]) -> Option<String> {
    use std::io::Read;
    let mut text = String::new();
    flate2::read::GzDecoder::new(bytes).read_to_string(&mut text).ok()?;
    Some(text)
}

/// The bundled gzipped ABP-syntax filter lists.
const BUNDLED_GZ: &[u8] = include_bytes!("../filters/lists.txt.gz");

/// Builds the engine from the public rules plus the app's own.
#[cfg_attr(not(windows), allow(dead_code))]
fn engine_from(public_rules: &str) -> Engine {
    build_engine(&lists::with_own_rules(public_rules))
}

/// Gets the filter lists ready in the background: the engine that answers each request on
/// Windows, the compiled content filter on Linux.
#[cfg(target_os = "linux")]
pub fn init_engine_in_background(app: tauri::AppHandle) {
    webkit::prepare_in_background(app);
}

/// Nothing to prepare: episodes open in the system browser there.
#[cfg(not(any(windows, target_os = "linux")))]
pub fn init_engine_in_background(_app: tauri::AppHandle) {}

/// Gets the engine ready in the background and keeps its lists fresh while the app runs.
#[cfg(windows)]
pub fn init_engine_in_background(app: tauri::AppHandle) {
    use tauri::Manager;
    const FIRST_CHECK: Duration = Duration::from_secs(45);
    const CHECK_EVERY: Duration = Duration::from_secs(12 * 3600);

    let Ok(data_dir) = app.path().app_data_dir() else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        let dir = data_dir.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            if let Some(rules) = lists::current(&dir) {
                use_engine(engine_from(&rules));
            }
        })
        .await;
        // Startup has its own requests to make first.
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            if ENGINE_ENABLED.load(Ordering::Relaxed) {
                match lists::refresh(&data_dir).await {
                    Ok(Some(rules)) => {
                        let _ = tauri::async_runtime::spawn_blocking(move || use_engine(engine_from(&rules))).await;
                        crate::file_log::info("[ad_block] filter lists updated");
                    }
                    Ok(None) => {}
                    Err(e) => crate::file_log::warn(&format!("[ad_block] filter lists not updated: {e}")),
                }
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

/// Puts `engine` to work, also in the viewer windows already open.
#[cfg(windows)]
fn use_engine(engine: Engine) {
    if let Err(engine) = ENGINE.set(Mutex::new(engine)) {
        let engine = engine.into_inner().unwrap_or_else(|e| e.into_inner());
        // The old one is dropped after the lock is free: requests skip the engine meanwhile.
        let old = std::mem::replace(&mut *ENGINE.get().expect("just seen set").lock().unwrap_or_else(|e| e.into_inner()), engine);
        drop(old);
    }
}

/// Requests refused since the last [`store_blocked_count`].
static BLOCKED: AtomicU64 = AtomicU64::new(0);

/// Requests refused and not yet added to the stored total.
pub fn blocked_count() -> u64 {
    BLOCKED.load(Ordering::Relaxed)
}

/// Hands the count over to `store`, and takes it back when that fails.
pub fn store_blocked_count(store: impl FnOnce(u64) -> anyhow::Result<()>) -> anyhow::Result<()> {
    let count = BLOCKED.swap(0, Ordering::Relaxed);
    if count == 0 {
        return Ok(());
    }
    store(count).inspect_err(|_| {
        BLOCKED.fetch_add(count, Ordering::Relaxed);
    })
}

/// Checks if the adblock engine blocks the given network request.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn engine_blocks(engine: &Engine, url: &str, source_url: &str, req_type: &str) -> bool {
    let Ok(req) = Request::new(url, source_url, req_type, "GET") else {
        return false;
    };
    engine.check_network_request(&req).should_block()
}

/// Pure decision logic combining host blocklist, allowlist, and engine match result.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn decide(host: &str, engine_result: bool) -> bool {
    if is_blocked_host(host) {
        return true;
    }
    if is_allowed_host(host) {
        return false;
    }
    engine_result
}

/// `url` without its fragment: a navigation reports it, the request it makes does not.
#[cfg_attr(not(windows), allow(dead_code))]
fn without_fragment(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

/// Request type handed to the engine. WebView2's DOCUMENT context covers the main
/// frame and iframes alike, while the filter lists only treat iframes as
/// `subdocument` (a common ad vector), so a document that is not the page the
/// window is navigating to is one.
#[cfg_attr(not(windows), allow(dead_code))]
fn effective_request_type(resource_context: i32, url: &str, page: &str) -> &'static str {
    match request_type_for_context(resource_context) {
        "document" if without_fragment(url) != without_fragment(page) => "subdocument",
        other => other,
    }
}

/// The document a request is judged against. Requests of an embedded player belong to its
/// iframe, whose address only shows in the `Referer`; the page itself is the fallback. A host on
/// the throwaway domains `aot.txt` refuses to third parties gets the benefit of the doubt then: a
/// player that hides its address would lose its own scripts.
#[cfg_attr(not(windows), allow(dead_code))]
fn request_source<'a>(url: &'a url::Url, referer: Option<&'a str>, page: &'a str) -> &'a str {
    const THROWAWAY: &[&str] = &[".cfd", ".cyou", ".rest"];
    match referer {
        Some(r) if r.starts_with("http://") || r.starts_with("https://") => r,
        _ if url.host_str().is_some_and(|h| THROWAWAY.iter().any(|end| h.ends_with(end))) => url.as_str(),
        _ => page,
    }
}

/// Whether a request carries the video itself (or its subtitles). The filter lists never decide
/// on these: a wrong match there stops the episode, while an ad clip let through is only an ad.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_playback(url: &url::Url, resource_context: i32) -> bool {
    const EXTENSIONS: &[&str] = &[
        "m3u8", "mpd", "ts", "m4s", "mp4", "m4v", "m4a", "aac", "webm", "mkv", "key", "vtt", "srt", "ass",
    ];
    if request_type_for_context(resource_context) == "media" {
        return true;
    }
    let path = url.path().to_ascii_lowercase();
    path.rsplit_once('.').is_some_and(|(_, ext)| EXTENSIONS.contains(&ext))
}

/// Embedded players that play an advert clip from another site before the episode.
const PREROLL_PLAYERS: &[&str] = &["savefiles.com"];

/// Whether a request is the advert clip of one of [`PREROLL_PLAYERS`]. The clip's host changes,
/// so it is told by its address: media from another site, two numbered folders and a file named
/// after its quality, size and bitrate. All of it must match, so that an episode is never refused.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_preroll(url: &url::Url, referer: Option<&str>, resource_context: i32) -> bool {
    // Asked first: the referer is only parsed for media.
    if request_type_for_context(resource_context) != "media" {
        return false;
    }
    let of_player = |host: &str| {
        PREROLL_PLAYERS.iter().any(|p| host == *p || host.strip_suffix(p).is_some_and(|rest| rest.ends_with('.')))
    };
    let from_player = referer
        .and_then(|r| url::Url::parse(r).ok())
        .is_some_and(|r| r.host_str().is_some_and(of_player));
    if !from_player || url.host_str().is_some_and(of_player) {
        return false;
    }
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = url.path().split('/').skip(1).collect();
    let [first, second, file] = parts[..] else {
        return false;
    };
    let Some(name) = file.strip_suffix(".mp4") else {
        return false;
    };
    let mut name = name.split('_');
    let (quality, size, bitrate, rest) = (name.next(), name.next(), name.next(), name.next());
    number(first)
        && number(second)
        && matches!(quality, Some("high" | "medium" | "low"))
        && size.and_then(|s| s.split_once('x')).is_some_and(|(w, h)| number(w) && number(h))
        && bitrate.is_some_and(number)
        && rest.is_none()
}

/// Whether a request should be blocked based on host lists and the adblock engine. `page` is
/// the address of the window's main frame, `referer` the header of the request.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_blocked_request(url: &str, page: &str, referer: Option<&str>, resource_context: i32) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };

    // Cheap exits first so the engine is only consulted when it can matter.
    if is_blocked_host(host) {
        return true;
    }
    if is_allowed_host(host) {
        return false;
    }
    if engine_enabled() && is_preroll(&parsed, referer, resource_context) {
        return true;
    }
    if is_playback(&parsed, resource_context) {
        return false;
    }
    let req_type = effective_request_type(resource_context, url, page);
    decide(host, engine_verdict(url, request_source(&parsed, referer, page), req_type))
}

/// Asks the shared engine; `false` while it is not ready, is busy or the user turned it off.
fn engine_verdict(url: &str, source: &str, req_type: &str) -> bool {
    if !ENGINE_ENABLED.load(Ordering::Relaxed) {
        return false;
    }
    let Some(engine_lock) = ENGINE.get() else {
        return false;
    };
    // The handler runs on the UI thread: never wait for the lock.
    let Ok(engine) = engine_lock.try_lock() else {
        return false;
    };
    // A panic inside the engine must not unwind through the COM callback.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        engine_blocks(&engine, url, source, req_type)
    }))
    .unwrap_or(false)
}

/// Whether the window may leave `page` for `url`. Ad scripts that cannot open a pop-up send the
/// whole window to the ad instead; the lists have no rule type for that, so the address is
/// judged as if the page had embedded it.
pub fn is_blocked_navigation(url: &url::Url, page: Option<&str>) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if is_blocked_host(host) {
        return true;
    }
    match page {
        Some(page) if !is_allowed_host(host) => engine_verdict(url.as_str(), page, "subdocument"),
        _ => false,
    }
}

/// Whether a viewer window must be created blank and sent to its page by [`install`]: WebView2
/// only reports the requests of iframes when the filter was there before the navigation.
pub const NAVIGATES_ON_INSTALL: bool = cfg!(windows);

/// Starts blocking ad requests in this window: on Windows every request goes
/// through the host list and the filter engine (WebView2), and the window is then sent to
/// `url`; on Linux WebKitGTK gets the same lists compiled into content filters (`webkit`).
/// No-op elsewhere. Failures are swallowed: an ad blocker that cannot install must never
/// stop the page from opening.
pub fn install(win: &tauri::WebviewWindow, url: &url::Url) {
    #[cfg(windows)]
    {
        let target = url.to_string();
        // The window is blank until then: whatever fails, it must get to its page. Later, and not
        // from inside the callback, which runs in the middle of the window's own event.
        let (late_win, late_url) = (win.clone(), url.clone());
        let navigate_anyway = move || {
            tauri::async_runtime::spawn(async move {
                if let Err(e) = late_win.navigate(late_url) {
                    eprintln!("[ad_block] second navigation: {e}");
                }
            });
        };
        let queued = win.with_webview(move |platform| unsafe {
            let Ok(core) = platform.controller().CoreWebView2() else {
                return navigate_anyway();
            };
            if let Err(e) = windows_filter::register(&core) {
                eprintln!("[ad_block] request filter: {e}");
            }
            if let Err(e) = core.Navigate(&windows::core::HSTRING::from(target)) {
                eprintln!("[ad_block] first navigation: {e}");
                navigate_anyway();
            }
        });
        if queued.is_err() {
            let _ = win.navigate(url.clone());
        }
    }
    #[cfg(target_os = "linux")]
    {
        let _ = url;
        let Some(store_dir) = webkit::store_dir(win) else {
            return;
        };
        let _ = win.with_webview(move |platform| webkit::install(&platform.inner(), &store_dir));
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (win, url);
    }
}

#[cfg(windows)]
mod windows_filter {
    use std::cell::RefCell;
    use std::rc::Rc;

    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2HttpRequestHeaders, ICoreWebView2_2, ICoreWebView2_22,
        ICoreWebView2NavigationStartingEventArgs, COREWEBVIEW2_PERMISSION_KIND,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
    };
    use std::sync::atomic::{AtomicU64, Ordering};
    use webview2_com::{
        take_pwstr, NavigationStartingEventHandler, NewWindowRequestedEventHandler,
        PermissionRequestedEventHandler, WebResourceRequestedEventHandler,
    };
    use windows::core::{w, Interface, Result, PWSTR};

    unsafe fn referer(headers: &ICoreWebView2HttpRequestHeaders) -> Option<String> {
        let mut value = PWSTR::null();
        headers.GetHeader(w!("Referer"), &mut value).ok()?;
        Some(take_pwstr(value)).filter(|v| !v.is_empty())
    }

    unsafe fn log_navigation(
        window: u64,
        kind: &str,
        args: &ICoreWebView2NavigationStartingEventArgs,
        uri: &str,
        cancelled: bool,
    ) {
        let (mut by_user, mut redirected) = (windows::core::BOOL::default(), windows::core::BOOL::default());
        let _ = args.IsUserInitiated(&mut by_user);
        let _ = args.IsRedirected(&mut redirected);
        let flags = format!(
            "user={} redirect={} cancelled={cancelled}",
            by_user.as_bool(),
            redirected.as_bool()
        );
        super::log_line(window, kind, &[&flags, uri]);
    }

    /// What the request filter does not see: frames changing page, pop-ups and permission prompts.
    unsafe fn log_events(core: &ICoreWebView2, window: u64) -> Result<()> {
        let mut token = 0i64;
        core.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    log_navigation(window, "frame-nav", &args, &take_pwstr(uri), false);
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let mut by_user = windows::core::BOOL::default();
                    args.IsUserInitiated(&mut by_user)?;
                    let flags = format!("user={}", by_user.as_bool());
                    super::log_line(window, "new-window", &[&flags, &take_pwstr(uri)]);
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND(0);
                    args.PermissionKind(&mut kind)?;
                    super::log_line(window, "permission", &[&kind.0.to_string(), &take_pwstr(uri)]);
                }
                Ok(())
            })),
            &mut token,
        )
    }

    /// Must run on the window's own thread, before its first real navigation.
    pub unsafe fn register(core: &ICoreWebView2) -> Result<()> {
        static WINDOWS: AtomicU64 = AtomicU64::new(0);
        let window = WINDOWS.fetch_add(1, Ordering::Relaxed) + 1;
        let env = core.cast::<ICoreWebView2_2>()?.Environment()?;

        // `Source` still names the previous page while the new one is being requested.
        let page = Rc::new(RefCell::new(String::new()));
        let mut token = 0i64;
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new({
                let page = page.clone();
                move |_, args| {
                    if let Some(args) = args {
                        // Refused by the window's own rule (it runs first): the page stays.
                        let mut cancelled = windows::core::BOOL::default();
                        args.Cancel(&mut cancelled)?;
                        let mut uri = PWSTR::null();
                        args.Uri(&mut uri)?;
                        let uri = take_pwstr(uri);
                        log_navigation(window, "nav", &args, &uri, cancelled.as_bool());
                        if cancelled.as_bool() {
                            return Ok(());
                        }
                        *page.borrow_mut() = uri;
                    }
                    Ok(())
                }
            })),
            &mut token,
        )?;

        if super::log_file().is_some() {
            // Only a log: without it the window still needs its filter.
            if let Err(e) = log_events(core, window) {
                crate::file_log::warn(&format!("ad log without the events of the window: {e}"));
            }
        }

        // The plain filter only reports the main frame and iframes of the same site, and every
        // embedded player is an iframe of another one: its ads were never checked.
        match core.cast::<ICoreWebView2_22>() {
            Ok(core22) => core22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?,
            Err(_) => core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
        }

        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let request = args.Request()?;
            let mut uri = PWSTR::null();
            request.Uri(&mut uri)?;
            let uri = take_pwstr(uri);
            let referer = request.Headers().ok().and_then(|h| referer(&h));
            let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT(0);
            let _ = args.ResourceContext(&mut context);

            let page = page.borrow();
            let blocked = super::is_blocked_request(&uri, &page, referer.as_deref(), context.0);
            if super::log_file().is_some() {
                super::log_line(
                    window,
                    if blocked { "BLOCK" } else { "pass" },
                    &[
                        super::effective_request_type(context.0, &uri, &page),
                        &context.0.to_string(),
                        referer.as_deref().unwrap_or("-"),
                        &uri,
                        &page,
                    ],
                );
            }
            if blocked {
                super::BLOCKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let response = env.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?;
                args.SetResponse(&response)?;
            }
            Ok(())
        }));
        core.add_WebResourceRequested(&handler, &mut token)
    }
}

/// With `AOT_ADBLOCK_LOG=<file>` every request, navigation, pop-up and permission prompt of the
/// viewer windows is written there with the decision taken, to find out why an ad got through or
/// a player stopped.
#[cfg(windows)]
fn log_file() -> Option<&'static Mutex<std::fs::File>> {
    static LOG: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
    LOG.get_or_init(|| {
        let path = std::env::var_os("AOT_ADBLOCK_LOG")?;
        std::fs::OpenOptions::new().create(true).append(true).open(path).ok().map(Mutex::new)
    })
    .as_ref()
}

/// One line: time in ms, window, verdict, then what the event carries.
#[cfg(windows)]
fn log_line(window: u64, verdict: &str, fields: &[&str]) {
    use std::io::Write;
    let Some(Ok(mut file)) = log_file().map(|f| f.lock()) else {
        return;
    };
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let _ = writeln!(file, "{at}\t{window}\t{verdict}\t{}", fields.join("\t"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_newly_added_fixture_ad_hosts_and_subdomains() {
        let added_hosts = [
            "adsco.re",
            "visariomedia.com",
            "llvpn.com",
            "agl003.com",
            "cln9vhvfo2.top",
            "driverhugoverblown.com",
            "numbestkarree.com",
            "browsepantartful.com",
            "greatdexchange.com",
            "dopattaoutcant.com",
            "talpiddullity.com",
            "sxlzbz.com",
            "cpmstar.com",
            "evasivewashoutsociety.com",
            "phruk.org",
            "sharethis.com",
            "mdstats.info",
            "whos.amung.us",
        ];
        for host in added_hosts {
            assert!(is_blocked_host(host), "host {host} should be blocked");
            let sub = format!("x.{host}");
            assert!(is_blocked_host(&sub), "subdomain {sub} should be blocked");
        }
        assert!(is_blocked_host("x.adsco.re"));
    }

    #[test]
    fn blocks_listed_hosts_and_their_subdomains() {
        assert!(is_blocked_host("doubleclick.net"));
        assert!(is_blocked_host("ad.doubleclick.net"));
        assert!(is_blocked_host("A.B.PopAds.net"));
        assert!(is_blocked_host("exoclick.com."));
    }

    #[test]
    fn does_not_block_lookalikes_or_unrelated_hosts() {
        assert!(!is_blocked_host("notadsco.re"));
        assert!(!is_blocked_host("googletagmanager.com"));
        assert!(!is_blocked_host("imasdk.googleapis.com"));
        assert!(!is_blocked_host("megankiddifference.com"));
        assert!(!is_blocked_host("silverlinencreativeworks.com"));
        assert!(!is_blocked_host("silverlinencreativeworks.store"));
        assert!(!is_blocked_host("callistanise.com"));
        assert!(!is_blocked_host("notdoubleclick.net"));
        assert!(!is_blocked_host("doubleclick.net.example.org"));
        assert!(!is_blocked_host("anilist.co"));
        assert!(!is_blocked_host("s4.anilist.co"));
        assert!(!is_blocked_host("animeyt.cc"));
        assert!(!is_blocked_host("cdn.jsdelivr.net"));
        assert!(!is_blocked_host(""));
    }

    #[test]
    fn matching_uses_the_host_only() {
        let blocked = |u: &str| is_blocked_request(u, "https://site.example/", None, 6);
        assert!(blocked("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js"));
        assert!(!blocked("https://animeyt.cc/tv/x/?ref=doubleclick.net"));
    }

    #[test]
    fn iframe_documents_are_typed_subdocument() {
        let page = "https://site.example/ver/x";
        assert_eq!(effective_request_type(1, page, page), "document");
        assert_eq!(effective_request_type(1, "https://ads.example/frame.html", page), "subdocument");
        assert_eq!(effective_request_type(6, "https://ads.example/a.js", page), "script");
        assert_eq!(effective_request_type(1, page, &format!("{page}#server-2")), "document");
    }

    #[test]
    fn a_count_that_could_not_be_stored_is_kept() {
        BLOCKED.store(5, Ordering::Relaxed);
        assert!(store_blocked_count(|_| anyhow::bail!("database busy")).is_err());
        assert_eq!(blocked_count(), 5);
        let mut stored = 0;
        store_blocked_count(|n| {
            stored = n;
            Ok(())
        })
        .unwrap();
        assert_eq!((stored, blocked_count()), (5, 0));
    }

    #[test]
    fn a_request_is_judged_against_the_frame_that_made_it() {
        let page = "https://site.example/ver/x";
        let player = "https://player.example/";
        let script = url::Url::parse("https://cdn.example/a.js").unwrap();
        assert_eq!(request_source(&script, Some(player), page), player);
        assert_eq!(request_source(&script, None, page), page);
        assert_eq!(request_source(&script, Some("about:client"), page), page);

        // An unknown asker on a throwaway domain may be that very site.
        let own = url::Url::parse("https://player.cyou/player.js").unwrap();
        assert_eq!(request_source(&own, None, page), own.as_str());
        assert_eq!(request_source(&own, Some(player), page), player);

        // A first-party rule of the player's own site only holds inside its iframe.
        let engine = build_engine("||cdn.example^$script,domain=player.example");
        let ad = "https://cdn.example/a.js";
        assert!(engine_blocks(&engine, ad, request_source(&script, Some(player), page), "script"));
        assert!(!engine_blocks(&engine, ad, request_source(&script, None, page), "script"));
    }

    #[test]
    fn the_lists_never_decide_on_the_video() {
        let parse = |u: &str| url::Url::parse(u).unwrap();
        for u in [
            "https://cdn.example/hls/master.m3u8?t=1",
            "https://cdn.example/hls/seg-1.ts",
            "https://cdn.example/v/VIDEO.MP4",
            "https://cdn.example/key.key",
            "https://cdn.example/subs/es.vtt",
        ] {
            assert!(is_playback(&parse(u), 7), "{u}");
        }
        // The media context counts whatever the address looks like.
        assert!(is_playback(&parse("https://cdn.example/stream/abc"), 4));
        assert!(!is_playback(&parse("https://cdn.example/player.js"), 6));
        assert!(!is_playback(&parse("https://cdn.example/m3u8"), 7));
        // A known ad host is still refused, video or not.
        assert!(is_blocked_request("https://x.exoclick.com/ad.mp4", "https://site.example/", None, 4));
    }

    #[test]
    fn the_window_never_leaves_for_an_ad_host() {
        let to = |u: &str| is_blocked_navigation(&url::Url::parse(u).unwrap(), Some("https://site.example/ver/x"));
        assert!(to("https://www.popads.net/x"));
        assert!(!to("https://jkanime.net/one-piece/2/"));
        assert!(!to("about:blank"));
    }

    #[test]
    fn a_player_with_an_advert_clip_only_plays_its_own_video() {
        let page = "https://site.example/ver/x";
        let ask = |url: &str, referer: Option<&str>, context| is_blocked_request(url, page, referer, context);
        let player = Some("https://savefiles.com/");
        let clip = "https://adclips.example/459/241/high_1920x1080_6000.mp4";
        assert!(ask(clip, player, 4));
        assert!(ask(clip, Some("https://www.savefiles.com:443/e/abc"), 4));
        assert!(!ask("https://s1.savefiles.com/459/241/high_1920x1080_6000.mp4", player, 4), "its own host");
        // Its own video, whatever the context, and the pieces it reads with xhr.
        assert!(!ask("https://s1.savefiles.com/hls2/01/index.m3u8", player, 4));
        assert!(!ask("https://s1.savefiles.com/hls2/01/seg-1.ts", player, 7));
        assert!(!ask("https://cdn.example/seg-1.ts", player, 7));
        // An episode the player keeps on another host is never shaped like a clip.
        for episode in [
            "https://cdn.example/v/abc123/episode.mp4",
            "https://cdn.example/459/241/video.mp4",
            "https://cdn.example/hls/459/241/high_1920x1080_6000.mp4",
            "https://cdn.example/459/abc/high_1920x1080_6000.mp4",
            "https://cdn.example/459/241/high_quality_6000.mp4",
        ] {
            assert!(!ask(episode, player, 4), "{episode}");
        }
        // Every other player keeps its video wherever it lives.
        assert!(!ask(clip, Some("https://mytsumi.example/"), 4));
        assert!(!ask(clip, Some("https://notsavefiles.com/"), 4));
        assert!(!ask(clip, None, 4));

        // Here and not in a test of its own: the switch is of the whole process.
        set_engine_enabled(false);
        let without_filter = ask(clip, player, 4);
        set_engine_enabled(true);
        assert!(!without_filter);
        assert!(ask(clip, player, 4));
    }

    /// Runs a log written with `AOT_ADBLOCK_LOG` through the rules of the app and the bundled lists:
    /// what changes its verdict and what a request costs. The app may have had newer lists when it
    /// wrote the log. No request is made.
    #[test]
    #[ignore = "needs AOT_ADBLOCK_REPLAY=<log>"]
    fn replay_a_request_log() {
        let path = std::env::var("AOT_ADBLOCK_REPLAY").expect("AOT_ADBLOCK_REPLAY");
        let log = std::fs::read_to_string(path).unwrap();
        let _ = ENGINE.set(Mutex::new(engine_from(&unzip(BUNDLED_GZ).unwrap())));
        let requests: Vec<Vec<&str>> = log
            .lines()
            .map(|l| l.split('\t').collect::<Vec<_>>())
            .filter(|f| f.len() == 8 && (f[2] == "BLOCK" || f[2] == "pass"))
            .collect();
        let started = std::time::Instant::now();
        let verdicts: Vec<bool> = requests
            .iter()
            .map(|f| {
                let referer = (f[5] != "-").then_some(f[5]);
                is_blocked_request(f[6], f[7], referer, f[4].parse().unwrap_or(0))
            })
            .collect();
        let each = started.elapsed() / requests.len().max(1) as u32;
        let mut changed = std::collections::BTreeSet::new();
        for (f, blocked) in requests.iter().zip(&verdicts) {
            if (f[2] == "BLOCK") != *blocked {
                let url: String = f[6].chars().take(110).collect();
                changed.insert(format!("{} {} {url}", if *blocked { "NOW BLOCKED" } else { "NOW PASSES" }, f[3]));
            }
        }
        for line in &changed {
            println!("{line}");
        }
        let blocked = verdicts.iter().filter(|b| **b).count();
        println!("{} requests, {blocked} refused, {} changed, {each:?} each", requests.len(), changed.len());
    }

    #[test]
    fn request_type_for_context_maps_webview2_contexts() {
        assert_eq!(request_type_for_context(1), "document");
        assert_eq!(request_type_for_context(2), "stylesheet");
        assert_eq!(request_type_for_context(3), "image");
        assert_eq!(request_type_for_context(4), "media");
        assert_eq!(request_type_for_context(5), "font");
        assert_eq!(request_type_for_context(6), "script");
        assert_eq!(request_type_for_context(7), "xhr");
        assert_eq!(request_type_for_context(8), "xhr");
        assert_eq!(request_type_for_context(9), "other");
        assert_eq!(request_type_for_context(10), "other");
        assert_eq!(request_type_for_context(11), "websocket");
        assert_eq!(request_type_for_context(12), "other");
        assert_eq!(request_type_for_context(13), "other");
        assert_eq!(request_type_for_context(14), "ping");
        assert_eq!(request_type_for_context(15), "other");
        assert_eq!(request_type_for_context(16), "other");
        assert_eq!(request_type_for_context(99), "other");
        assert_eq!(request_type_for_context(-1), "other");
    }

    #[test]
    fn a_fetch_call_is_held_to_the_xhr_rules() {
        let engine = build_engine("||ads.example^$xhr\n||cdn.example^\n@@||cdn.example/api$xhr");
        let blocks = |url| engine_blocks(&engine, url, "https://site.example/", request_type_for_context(8));
        assert!(blocks("https://ads.example/ad.json"));
        assert!(!blocks("https://cdn.example/api"));
    }

    #[test]
    fn engine_from_rules_blocks_matching_and_respects_exceptions() {
        let rules = "||ads.example.com^\n@@||ads.example.com/ok.js^";
        let engine = build_engine(rules);
        assert!(engine_blocks(
            &engine,
            "https://ads.example.com/banner.js",
            "https://site.example/",
            "script"
        ));
        assert!(!engine_blocks(
            &engine,
            "https://ads.example.com/ok.js",
            "https://site.example/",
            "script"
        ));
        assert!(!engine_blocks(
            &engine,
            "https://good.example/app.js",
            "https://site.example/",
            "script"
        ));
    }

    #[test]
    fn allowed_hosts_and_subdomain_matching() {
        assert!(is_allowed_host("www.mp4upload.com"));
        assert!(is_allowed_host("mp4upload.com"));
        assert!(!is_allowed_host("notmp4upload.com"));
        assert!(!is_allowed_host("anilist.co.evil.example"));
        assert!(is_allowed_host("anilist.co"));
        assert!(is_allowed_host("s4.anilist.co"));
        assert!(is_allowed_host("animeyt.cc"));
        assert!(is_allowed_host("cdn.jsdelivr.net"));
        assert!(is_allowed_host("www.googletagmanager.com"));
        assert!(is_allowed_host("imasdk.googleapis.com"));
        assert!(!is_allowed_host(""));
    }

    #[test]
    fn allow_list_wins_over_engine() {
        let engine = build_engine("||mp4upload.com^");
        let blocked_by_engine = engine_blocks(
            &engine,
            "https://www.mp4upload.com/embed.js",
            "https://site.example/",
            "script",
        );
        assert!(blocked_by_engine, "engine rule matches mp4upload.com");
        assert!(
            !decide("www.mp4upload.com", blocked_by_engine),
            "decision must not block allowed host even when engine matched"
        );
        assert!(!decide("www.mp4upload.com", true));
    }

    #[test]
    fn existing_host_list_hits_stay_blocked() {
        assert!(is_blocked_host("doubleclick.net"));
        assert!(is_blocked_host("ad.doubleclick.net"));
        assert!(is_blocked_host("googlesyndication.com"));
        assert!(decide("doubleclick.net", false));
        assert!(decide("ad.doubleclick.net", false));
    }

    #[test]
    fn bundled_engine_blocks_known_ad_and_permits_allowed_embed() {
        let engine = engine_from(&unzip(BUNDLED_GZ).unwrap());
        assert!(engine_blocks(
            &engine,
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://some-site.example/",
            "script"
        ));
        assert!(!engine_blocks(
            &engine,
            "https://www.mp4upload.com/embed-x.html",
            "https://some-site.example/",
            "subdocument"
        ));
    }

    #[test]
    fn corrupt_gz_is_no_list() {
        assert!(unzip(&[0, 1, 2]).is_none());
        assert!(unzip(&[]).is_none());
    }

    #[test]
    fn is_blocked_request_rejects_non_http_schemes() {
        assert!(!is_blocked_request("data:text/plain,hello", "", None, 1));
        assert!(!is_blocked_request("javascript:alert(1)", "", None, 6));
        assert!(!is_blocked_request("not-a-valid-url", "", None, 1));
    }
}
