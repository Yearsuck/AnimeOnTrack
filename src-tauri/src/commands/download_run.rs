//! One episode's download: every server of every site that has it, until one gives a good file.
//! The queue and its commands are in `download.rs`.

use super::download::{note, Stage};
use super::*;
use crate::adapter::Downloads;
use crate::download_sources::{
    candidates, mytsumi_direct_media, parse_mega_answer, parse_mega_link, parse_mytsumi_tabs, resolve_from_page,
    supported_host, voe_redirect_target, Media, Server,
};
use crate::downloader::{self, or_cancelled, DlError};
use crate::hls::{parse_megaplay_playlist_url, parse_wrapper_iframe};
use crate::lock_util::LockRecover;
use scraper::{Html, Selector};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// Up to two episode downloads work at once, and their transfers run concurrently when they target
/// distinct CDN hosts: the host gate serialises those of the same host, so that parallel
/// multi-hundred-MB downloads from one mirror never throttle each other (the second waits until the
/// first finishes its network transfer, before post-download Defender scanning).
static QUEUE: LazyLock<Queue> = LazyLock::new(Queue::new);

#[derive(Default)]
struct HostGate {
    hosts: std::sync::Mutex<HashMap<String, Arc<tokio::sync::Semaphore>>>,
}

impl HostGate {
    fn semaphore_for(&self, host: &str) -> Arc<tokio::sync::Semaphore> {
        let key = host.to_ascii_lowercase();
        let mut map = self.hosts.lock_or_recover();
        map.entry(key)
            .or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(1)))
            .clone()
    }

    async fn acquire(
        &self,
        host: &str,
        cancel: &AtomicBool,
    ) -> Result<tokio::sync::OwnedSemaphorePermit, DlError> {
        let sem = self.semaphore_for(host);
        acquire_permit_or_cancel(sem, cancel).await
    }
}

/// Who goes next: a slot to work in, then the host's gate to transfer.
struct Queue {
    slots: Arc<tokio::sync::Semaphore>,
    /// One new claim at a time waits for a slot, so that a download coming back for its own is at
    /// most second in line and not behind the whole list.
    door: Arc<tokio::sync::Semaphore>,
    /// The one download that may wait for its host without a slot. With no limit, a long list on
    /// one host would have all its episodes searched at once.
    parked: Arc<tokio::sync::Semaphore>,
    hosts: HostGate,
}

impl Queue {
    fn new() -> Self {
        let semaphore = |permits| Arc::new(tokio::sync::Semaphore::new(permits));
        Queue { slots: semaphore(2), door: semaphore(1), parked: semaphore(1), hosts: HostGate::default() }
    }

    async fn slot(&self, cancel: &AtomicBool) -> Result<tokio::sync::OwnedSemaphorePermit, DlError> {
        let _door = acquire_permit_or_cancel(self.door.clone(), cancel).await?;
        acquire_permit_or_cancel(self.slots.clone(), cancel).await
    }

    /// The host's gate, for a download that holds a slot, and holds one again on return. While the
    /// gate is busy the slot goes to another download. It is never waited for with the gate in
    /// hand: whoever holds the slots may be waiting for that gate.
    async fn host(
        &self,
        host: &str,
        slot: &mut Option<tokio::sync::OwnedSemaphorePermit>,
        cancel: &AtomicBool,
        waiting: impl FnOnce(),
    ) -> Result<tokio::sync::OwnedSemaphorePermit, DlError> {
        if let Ok(gate) = self.hosts.semaphore_for(host).try_acquire_owned() {
            return Ok(gate);
        }
        waiting();
        if let Ok(_parked) = self.parked.clone().try_acquire_owned() {
            *slot = None;
            let gate = self.hosts.acquire(host, cancel).await?;
            if let Ok(free) = self.slots.clone().try_acquire_owned() {
                *slot = Some(free);
                return Ok(gate);
            }
            drop(gate);
            *slot = Some(acquire_permit_or_cancel(self.slots.clone(), cancel).await?);
        }
        self.hosts.acquire(host, cancel).await
    }
}

async fn acquire_permit_or_cancel(
    sem: Arc<tokio::sync::Semaphore>,
    cancel: &AtomicBool,
) -> Result<tokio::sync::OwnedSemaphorePermit, DlError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(DlError::Cancelled);
    }
    let fut = sem.acquire_owned();
    tokio::pin!(fut);
    loop {
        tokio::select! {
            biased;
            res = &mut fut => {
                let permit = res.map_err(|e| DlError::Net(e.to_string()))?;
                if cancel.load(Ordering::SeqCst) {
                    return Err(DlError::Cancelled);
                }
                return Ok(permit);
            }
            _ = tokio::time::sleep(std::time::Duration::from_millis(100)) => {
                if cancel.load(Ordering::SeqCst) {
                    return Err(DlError::Cancelled);
                }
            }
        }
    }
}

fn host_key_for_media(media: &Media) -> String {
    url::Url::parse(&media.url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| media.host.to_ascii_lowercase())
}

/// Whether the downloader understands this episode link.
fn is_supported_episode_url(url: &str) -> bool {
    site_of(url).is_some()
}

/// Plans the ordered sequence of URLs to attempt for an episode download.
///
/// The episode's own URL is attempted first if supported by the downloader (`is_supported_episode_url`),
/// so the user's active site preference is preserved.
/// Sibling URLs on other sites are then ordered by the user's configured `priority`
/// (sites not present in `priority` sort last in stable order).
/// URLs on unsupported sites (e.g. AnimeLand) are dropped, and duplicate URLs are deduplicated.
pub(crate) fn plan_download_urls(
    own_url: &str,
    siblings: &[(String, String)],
    priority: &[String],
) -> Vec<String> {
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();

    if is_supported_episode_url(own_url) && seen.insert(own_url.to_string()) {
        result.push(own_url.to_string());
    }

    let mut eligible: Vec<(usize, usize, &String)> = siblings
        .iter()
        .enumerate()
        .filter(|(_, (_site_id, url))| is_supported_episode_url(url))
        .map(|(idx, (site_id, url))| {
            let rank = priority
                .iter()
                .position(|p| p == site_id)
                .unwrap_or(usize::MAX);
            (rank, idx, url)
        })
        .collect();

    eligible.sort_by_key(|&(rank, idx, _)| (rank, idx));

    for (_, _, url) in eligible {
        if seen.insert(url.clone()) {
            result.push(url.clone());
        }
    }

    result
}

/// Picks the episode URL from a list of `(number, url)` pairs whose parsed episode number
/// matches the `canonical` target within a tolerance of 1e-6.
pub(crate) fn pick_episode_url(episodes: &[(String, String)], canonical: f64) -> Option<String> {
    for (num_str, url) in episodes {
        if let Some(parsed) = crate::db::parse_ep_number(num_str) {
            if (parsed - canonical).abs() < 1e-6 {
                return Some(url.clone());
            }
        }
    }
    None
}

/// How long a failed round waits before the second and last one, for what may pass by itself.
const SECOND_ROUND_AFTER: Duration = Duration::from_secs(90);

/// Whether trying again in a while may work: a busy or unreachable host, not a deleted file.
fn may_pass(error: &str) -> bool {
    [
        "HTTP 429",
        "HTTP 5",
        "error sending request",
        // What reqwest says when the connection drops in the middle of a body.
        "error decoding response body",
        "stalled",
        "ended early",
        "limit was reached",
    ]
        .iter()
        .any(|sign| error.contains(sign))
}

/// What an episode page offers.
#[derive(Default)]
struct Sources {
    /// Files that need nothing else.
    ready: Vec<Media>,
    /// Players the app can read, best first.
    servers: Vec<(Server, &'static str)>,
    /// Names of the players it cannot.
    unsupported: Vec<String>,
}

fn names_players(site: &Downloads, html: &str) -> bool {
    if let Some(own_player) = site.own_player {
        return own_player(html).is_some();
    }
    if site.container.is_some_and(|container| container(html).is_some()) {
        return true;
    }
    let servers = (site.servers)(html);
    if site.only_supported { !candidates(&servers).is_empty() } else { !servers.is_empty() }
}

async fn list_sources(app: AppHandle, episode_url: String, preferred_height: Option<u32>) -> Result<Sources, DlError> {
    if !is_safe_external_url(&episode_url) {
        return Err(DlError::Net("the episode link is not a public web address".into()));
    }
    let Some((_, site)) = site_of(&episode_url) else {
        return Err(DlError::Net(unsupported_site_error(&episode_url)));
    };
    let page = fetch_page(&app, &episode_url, None, |page| names_players(site, &page.html))
        .await
        .map_err(|e| DlError::Net(format!("could not load the episode page: {e}")))?;
    if let Some(own_player) = site.own_player {
        let player_url = own_player(&page.html).ok_or_else(|| DlError::Net("this episode has no player".into()))?;
        let media = resolve_own_player(&player_url, &episode_url).await?;
        return Ok(Sources { ready: vec![media], ..Sources::default() });
    }

    let mut found = Sources::default();
    let mut servers = (site.servers)(&page.html);
    if let Some(container) = site.container.and_then(|container| container(&page.html)) {
        // Its runtime page is plain HTML listing the servers and, often, a direct mp4 tab.
        match fetch_text(&container, &episode_url).await {
            Ok((_, runtime)) => {
                let tabs = parse_mytsumi_tabs(&runtime);
                let direct = mytsumi_direct_media(&tabs, preferred_height);
                found.ready.extend(direct.filter(|m| is_safe_external_url(&m.url)));
                servers.extend(tabs.into_iter().filter(|t| !t.direct_video).map(|t| Server { name: t.label, url: t.url }));
            }
            Err(e) => crate::file_log::info(&format!("download: could not open the player container: {e}")),
        }
    }

    let mut options = candidates(&servers);
    // Development aid: `AOT_DOWNLOAD_PREFER=<host id>` (e.g. `voe`, `mega`) tries
    // that host's mirrors first, so one extractor can be exercised on a live page.
    if let Some(prefer) = std::env::var("AOT_DOWNLOAD_PREFER").ok().filter(|p| !p.trim().is_empty()) {
        options.sort_by_key(|s| supported_host(s) != Some(prefer.trim().to_ascii_lowercase().as_str()));
    }
    found.servers = options.into_iter().filter_map(|s| supported_host(&s).map(|host| (s, host))).collect();
    for server in servers.iter().filter(|s| supported_host(s).is_none()) {
        if !found.unsupported.contains(&server.name) {
            found.unsupported.push(server.name.clone());
        }
    }
    Ok(found)
}

/// Episode lists of shows searched for on other sites, `None` when a site does not have the show:
/// the next episodes of the same show do not search again.
type FoundLists = HashMap<(String, i64), (Instant, Option<Vec<(String, String)>>)>;
static FOUND: LazyLock<std::sync::Mutex<FoundLists>> = LazyLock::new(Default::default);
const FOUND_FOR: Duration = Duration::from_secs(30 * 60);

/// The download of one episode. Every step answers `Err` only for what ends it all (cancelled,
/// metered network, disk): anything else is written down and the next source is tried.
pub(super) struct Run {
    app: AppHandle,
    episode_id: i64,
    series_id: i64,
    url: String,
    base: std::path::PathBuf,
    cancel: Arc<AtomicBool>,
    priority: Vec<String>,
    preferred_height: Option<u32>,
    /// How long an episode of this show is, if AniList knows.
    minutes: Option<i64>,
    slot: Option<tokio::sync::OwnedSemaphorePermit>,
    attempted: HashSet<String>,
    errors: Vec<(String, String)>,
}

/// Run `f` with the DB locked from a `DlError` context. A poisoned lock fails
/// the download with `DlError::Io("internal error: database lock poisoned")`.
fn dl_db<T>(state: &AppState, f: impl FnOnce(&Db) -> Result<T, DlError>) -> Result<T, DlError> {
    state
        .with_db(|db| Ok(f(db)))
        .map_err(|e| DlError::Io(e.to_string()))
        .and_then(|r| r)
}

type Step = Result<Option<String>, DlError>;

fn ends_it_all(e: &DlError) -> bool {
    matches!(e, DlError::Cancelled | DlError::Metered | DlError::Io(_))
}

pub(super) async fn run_download(app: &AppHandle, episode_id: i64, cancel: &Arc<AtomicBool>) -> Result<String, DlError> {
    let slot = Some(QUEUE.slot(cancel).await?);
    // Queued on Wi-Fi, started later: the network may be metered by now.
    if !crate::metered_data::should_run_background_heavy_work(app) {
        return Err(DlError::Metered);
    }
    let (ep, priority, preferred_height, minutes) = dl_db(&app.state::<AppState>(), |db| {
        let ep = db.get_episode(episode_id).map_err(|e| DlError::Io(e.to_string()))?;
        let known: Vec<&str> = crate::adapter::all_sites().iter().map(|s| s.id).collect();
        let height = db.get_download_quality().ok().and_then(|q| q.parse().ok());
        let minutes = db.known_minutes(episode_id).unwrap_or_default();
        Ok((ep, db.get_site_priority(&known).unwrap_or_default(), height, minutes))
    })?;
    let dir = app.path().app_data_dir().map_err(|e| DlError::Io(e.to_string()))?.join("downloads");
    // Created and locked down (no execute rights on its files) before anything lands in it.
    let hardened_dir = dir.clone();
    let _ = tokio::task::spawn_blocking(move || crate::download_safety::harden_downloads_dir(&hardened_dir)).await;

    let mut run = Run {
        app: app.clone(),
        episode_id,
        series_id: ep.series_id,
        url: ep.url,
        base: downloader::episode_file_base(&dir, ep.series_id, episode_id),
        cancel: cancel.clone(),
        priority,
        preferred_height,
        minutes,
        slot,
        attempted: HashSet::new(),
        errors: Vec::new(),
    };
    if let Some(path) = run.round().await? {
        return Ok(path);
    }
    if run.errors.iter().any(|(_, e)| may_pass(e)) {
        run.slot = None;
        run.stage(Stage::Queued, None);
        or_cancelled(cancel, tokio::time::sleep(SECOND_ROUND_AFTER)).await?;
        run.attempted.clear();
        run.errors.clear();
        if let Some(path) = run.round().await? {
            return Ok(path);
        }
    }
    Err(run.failure())
}

impl Run {
    /// Where the episode is known to be, then its show's other rows, then every other site.
    async fn round(&mut self) -> Step {
        for url in self.known_urls()? {
            if let Some(path) = self.try_url(url).await? {
                return Ok(Some(path));
            }
        }
        if let Some(path) = self.read_sibling_lists().await? {
            return Ok(Some(path));
        }
        self.search_other_sites().await
    }

    fn stage(&self, stage: Stage, percent: Option<u8>) {
        note(&self.app, self.episode_id, &self.cancel, stage, percent);
    }

    fn check(&self) -> Result<(), DlError> {
        if self.cancel.load(Ordering::SeqCst) { Err(DlError::Cancelled) } else { Ok(()) }
    }

    fn db<T>(&self, f: impl FnOnce(&Db) -> anyhow::Result<T>) -> Result<T, DlError> {
        dl_db(&self.app.state::<AppState>(), |db| f(db).map_err(|e| DlError::Io(e.to_string())))
    }

    async fn hold_slot(&mut self) -> Result<(), DlError> {
        if self.slot.is_none() {
            self.stage(Stage::Queued, None);
            self.slot = Some(QUEUE.slot(&self.cancel).await?);
        }
        Ok(())
    }

    /// Runs `work`, which cannot be interrupted, in a task of its own: a cancelled download lets go
    /// at once and its place in the queue goes to the next one.
    async fn apart<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = T> + Send + 'static,
    ) -> Result<T, DlError> {
        or_cancelled(&self.cancel, tauri::async_runtime::spawn(work))
            .await?
            .map_err(|e| DlError::Net(format!("internal error: {e}")))
    }

    fn known_urls(&self) -> Result<Vec<String>, DlError> {
        let siblings = self.db(|db| {
            Ok(db.sibling_episodes(self.episode_id)?.into_iter().map(|s| (s.site_id, s.url)).collect::<Vec<_>>())
        })?;
        let urls = plan_download_urls(&self.url, &siblings, &self.priority);
        Ok(urls.into_iter().filter(|url| !self.attempted.contains(url)).collect())
    }

    fn missed(&mut self, site: &str, why: impl std::fmt::Display) {
        crate::file_log::info(&format!("download: episode {} on {site}: {why}", self.episode_id));
        self.errors.push((site.to_string(), why.to_string()));
    }

    /// One episode page: all its servers.
    async fn try_url(&mut self, url: String) -> Step {
        self.check()?;
        if !self.attempted.insert(url.clone()) {
            return Ok(None);
        }
        let site = site_label(&url);
        match self.attempt(&url, &site).await {
            Ok(Some(path)) => {
                if url != self.url {
                    crate::file_log::info(&format!("download: episode {} came from {site}", self.episode_id));
                }
                Ok(Some(path))
            }
            Ok(None) => Ok(None),
            Err(e) if ends_it_all(&e) => Err(e),
            Err(e) => {
                self.missed(&site, e);
                Ok(None)
            }
        }
    }

    async fn attempt(&mut self, url: &str, site: &str) -> Step {
        self.hold_slot().await?;
        self.stage(Stage::Searching, None);
        let mut found = self.apart(list_sources(self.app.clone(), url.to_string(), self.preferred_height)).await??;
        let mut ready: std::collections::VecDeque<_> =
            found.ready.drain(..).map(|media| ("direct".to_string(), media)).collect();
        let mut tried = false;
        loop {
            let (name, media) = match ready.pop_front() {
                Some(next) => next,
                None if found.servers.is_empty() => break,
                None => {
                    self.hold_slot().await?;
                    self.stage(Stage::Searching, None);
                    let batch: Vec<_> = found.servers.iter().take(MIRROR_PROBE_CONCURRENCY).cloned().collect();
                    let probes = batch.iter().map(|(server, host)| {
                        resolve_server(server.clone(), host, url.to_string(), site.to_string())
                    });
                    let (won, failed) = or_cancelled(&self.cancel, probe_batch_concurrent(probes.collect())).await?;
                    // Only what answered leaves the list: the probes cut short get their turn later.
                    let gone = |server: &Server| {
                        failed.iter().any(|(s, _)| s == server) || won.as_ref().is_some_and(|(s, _)| s == server)
                    };
                    let kept: Vec<_> = batch.iter().filter(|(s, _)| won.is_some() && !gone(s)).cloned().collect();
                    found.servers.drain(..batch.len());
                    found.servers.splice(0..0, kept);
                    tried |= !failed.is_empty();
                    for (server, why) in failed {
                        self.errors.push((format!("{site}/{}", server.name), why));
                    }
                    let Some((server, media)) = won else { continue };
                    (server.name, media)
                }
            };
            tried = true;
            match self.transfer(&media).await {
                Ok(path) => return Ok(Some(path)),
                Err(e) if ends_it_all(&e) => return Err(e),
                Err(e) => self.missed(&format!("{site}/{name}"), e),
            }
        }
        if !tried {
            let names = if found.unsupported.is_empty() { "none".into() } else { found.unsupported.join(", ") };
            self.missed(site, format!("no player it can read (found: {names})"));
        }
        Ok(None)
    }

    async fn transfer(&mut self, media: &Media) -> Result<String, DlError> {
        self.hold_slot().await?;
        let queued = || note(&self.app, self.episode_id, &self.cancel, Stage::Queued, None);
        let host_permit = QUEUE.host(&host_key_for_media(media), &mut self.slot, &self.cancel, queued).await?;
        // After the waits, right before the bytes: also stops a fallback to another
        // source when the transfer failed because Wi-Fi dropped.
        if !crate::metered_data::should_run_background_heavy_work(&self.app) {
            return Err(DlError::Metered);
        }
        self.stage(Stage::Downloading, None);
        let (app, id, cancel) = (self.app.clone(), self.episode_id, self.cancel.clone());
        let mut last = None;
        let progress = move |done: u64, total: Option<u64>| {
            let Some(total) = total.filter(|t| *t > 0) else { return };
            let percent = Some((done.saturating_mul(100) / total).min(100) as u8);
            if percent != last {
                last = percent;
                note(&app, id, &cancel, Stage::Downloading, percent);
            }
        };
        let is_hls = media.host == "hls"
            || url::Url::parse(&media.url).is_ok_and(|u| u.path().to_ascii_lowercase().ends_with(".m3u8"));
        let staged = if is_hls {
            downloader::fetch_hls_to_part(&media.url, &media.referer, &self.base, &self.cancel, self.preferred_height, progress)
                .await?
        } else {
            downloader::fetch_to_part(media, &self.base, &self.cancel, progress).await?
        };
        if staged.far_too_short(self.minutes) {
            staged.discard().await;
            return Err(DlError::Rejected("the video is far shorter than the episode".into()));
        }
        // The next one in the queue can start while this file is scanned.
        drop(host_permit);
        self.slot = None;
        Ok(downloader::finalize_staged(staged).await?.to_string_lossy().into_owned())
    }

    /// Rows of the same show on other sites whose stored list lacks the episode: read it again.
    async fn read_sibling_lists(&mut self) -> Step {
        let mut rows = self.db(|db| db.siblings_to_scrape(self.episode_id))?;
        rows.retain(|row| is_supported_episode_url(&row.url));
        rows.sort_by_key(|row| rank_of(&self.priority, &row.site_id));
        for row in rows {
            self.check()?;
            let Some(a) = crate::adapter::adapter_for(&row.site_id) else { continue };
            self.hold_slot().await?;
            self.stage(Stage::Searching, None);
            let (app, url) = (self.app.clone(), row.url.clone());
            let read = self
                .apart(async move {
                    let page = fetch_page(&app, &url, a.episode_fetch_script(), |page| has_episodes(a, page))
                        .await
                        .map_err(|e| e.to_string())?;
                    Ok::<_, String>(a.parse_series(page.extra.as_deref().unwrap_or(&page.html)).map_err(|e| e.to_string()))
                })
                .await?;
            let episodes = match note_list_read(&row.url, read) {
                Ok(episodes) => episodes,
                Err(e) => {
                    self.missed(&row.site_id, format!("could not load the episode list: {e}"));
                    continue;
                }
            };
            self.db(|db| {
                db.apply_episode_diff(row.series_id, None, &episodes)?;
                // The watched progress of its twins, so that the new rows do not show up as unseen.
                let _ = db.sync_seen_progress_across_sites();
                Ok(())
            })?;
            let urls = self.known_urls()?;
            if urls.is_empty() {
                self.missed(&row.site_id, "episode not listed");
            }
            for url in urls {
                if let Some(path) = self.try_url(url).await? {
                    return Ok(Some(path));
                }
            }
        }
        Ok(None)
    }

    /// The sites that have no row of the show yet. Writes nothing to the database.
    async fn search_other_sites(&mut self) -> Step {
        let Some(context) = self.db(|db| db.download_search_context(self.episode_id))? else { return Ok(None) };
        let mut sites: Vec<&crate::adapter::SiteInfo> = crate::adapter::all_sites()
            .iter()
            .filter(|s| is_supported_episode_url(s.default_base_url) && !context.group_site_ids.iter().any(|id| id == s.id))
            .collect();
        sites.sort_by_key(|s| rank_of(&self.priority, s.id));
        for site in sites {
            self.check()?;
            let key = (site.id.to_string(), self.series_id);
            let known = FOUND.lock_or_recover().get(&key).filter(|(at, _)| at.elapsed() < FOUND_FOR).map(|(_, list)| list.clone());
            let list = match known {
                Some(list) => list,
                None => {
                    self.hold_slot().await?;
                    self.stage(Stage::Searching, None);
                    match self.apart(find_show(self.app.clone(), site, context.clone())).await? {
                        Ok(list) => {
                            FOUND.lock_or_recover().insert(key, (Instant::now(), list.clone()));
                            list
                        }
                        Err(e) => {
                            self.missed(site.id, format!("search failed: {e}"));
                            continue;
                        }
                    }
                }
            };
            let Some(episodes) = list else {
                self.missed(site.id, "show not found");
                continue;
            };
            let Some(url) = pick_episode_url(&episodes, context.canonical_number) else {
                self.missed(site.id, "episode not listed");
                continue;
            };
            if let Some(path) = self.try_url(url).await? {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }

    fn failure(&self) -> DlError {
        let said: Vec<String> = self.errors.iter().map(|(site, e)| format!("{site} ({e})")).collect();
        DlError::Net(format!("all sources failed: {}", said.join("; ")))
    }
}

fn rank_of(priority: &[String], site_id: &str) -> usize {
    priority.iter().position(|p| p == site_id).unwrap_or(usize::MAX)
}

/// The episodes (number, address) of a show on a site, `None` when the site does not have it.
async fn find_show(
    app: AppHandle,
    site: &'static crate::adapter::SiteInfo,
    context: crate::db::SearchContext,
) -> Result<Option<Vec<(String, String)>>, String> {
    let Some(a) = crate::adapter::adapter_for(site.id) else { return Ok(None) };
    let mirrors = app
        .state::<AppState>()
        .with_db(|db| Ok(crate::commands::mirrors::load_mirrors(db, site.id).ok().filter(|v| !v.is_empty())))?
        .unwrap_or_else(|| vec![site.default_base_url.to_string()]);
    let (romaji, english) = &context.titles;
    let title = &context.series_title;
    let queries = follow::link_search_queries(title, Some(romaji), english.as_deref());
    // As this site's own row is called first: the sites copy each other's names.
    let queries = follow::dedup_queries(std::iter::once(title.clone()).chain(queries).collect());
    let matched =
        follow::search_series_for_link(&app, &mirrors, a, &queries, title, Some(romaji), english.as_deref()).await?;
    let Some(card) = matched else { return Ok(None) };
    crate::file_log::info(&format!("download: {} has \"{romaji}\" at {}", site.id, card.url));
    let read = crate::commands::scan::fetch_episode_list_for(&app, &mirrors, &card.url, a).await;
    match &read {
        Ok(_) => crate::domain_breaker::record_success(&card.url),
        Err(_) => crate::domain_breaker::record_failure(&card.url),
    }
    Ok(Some(read?.into_iter().map(|e| (e.number, e.url)).collect()))
}

/// The site whose episode pages the downloader understands, by the exact domain: a mirror does not count.
fn site_of(url: &str) -> Option<(&'static str, &'static Downloads)> {
    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))?;
    let is = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    crate::adapter::all_sites().iter().find_map(|site| {
        let downloads = site.downloads.as_ref()?;
        (is(site.domain) || downloads.other_domains.iter().any(|d| is(d))).then_some((site.id, downloads))
    })
}

fn site_label(url: &str) -> String {
    match site_of(url) {
        Some((id, _)) => id.to_string(),
        None => url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
            .unwrap_or_else(|| "unknown".to_string()),
    }
}

fn unsupported_site_error(url: &str) -> String {
    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default();
    format!("downloads from {host} are not supported yet")
}

/// Plain HTTP GET of an embed / host page (these hosts are not behind
/// Cloudflare, unlike the episode pages): browser UA, the previous page as
/// Referer, 20 s, size-capped. Returns `(final_url, body)`.
async fn fetch_text(url: &str, referer: &str) -> Result<(String, String), String> {
    const MAX_PAGE_BYTES: u64 = 3 * 1024 * 1024;
    if !is_safe_external_url(url) {
        return Err("not a public web address".into());
    }
    let mut resp = downloader::client()
        .get(url)
        .header(reqwest::header::USER_AGENT, downloader::browser_user_agent())
        .header(reqwest::header::REFERER, referer)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    if resp.content_length().is_some_and(|n| n > MAX_PAGE_BYTES) {
        return Err("page too large".into());
    }
    // The URL after redirects: relative links and Referer checks depend on it.
    let final_url = resp.url().to_string();
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if downloader::would_exceed(body.len() as u64, chunk.len(), MAX_PAGE_BYTES) {
            return Err("page too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    let body = String::from_utf8_lossy(&body).into_owned();
    Ok((final_url, body))
}

/// Plain HTTP GET of a JSON endpoint: browser UA, the previous page as Referer,
/// Accept: application/json, 20 s timeout, size-capped. Returns body text.
async fn fetch_json_text(url: &str, referer: &str) -> Result<String, String> {
    const MAX_JSON_BYTES: u64 = 1024 * 1024;
    if !is_safe_external_url(url) {
        return Err("not a public web address".into());
    }
    let mut resp = downloader::client()
        .get(url)
        .header(reqwest::header::USER_AGENT, downloader::browser_user_agent())
        .header(reqwest::header::REFERER, referer)
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    if resp.content_length().is_some_and(|n| n > MAX_JSON_BYTES) {
        return Err("response too large".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if downloader::would_exceed(body.len() as u64, chunk.len(), MAX_JSON_BYTES) {
            return Err("response too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    let body = String::from_utf8_lossy(&body).into_owned();
    Ok(body)
}

/// Parses the video source endpoint URL from a megavid.buzz player embed.
///
/// Returns `None` if the embed URL does not belong to `megavid.buzz` (or a subdomain),
/// or if `#player-payload` JSON with a non-empty `sourceUrl` is absent.
pub(crate) fn parse_megavid_source_url(embed_url: &str, embed_html: &str) -> Option<String> {
    let base = url::Url::parse(embed_url).ok()?;
    let host = base.host_str()?.to_ascii_lowercase();
    if !(host == "megavid.buzz" || host.ends_with(".megavid.buzz")) {
        return None;
    }

    let doc = Html::parse_document(embed_html);
    let sel = Selector::parse("#player-payload").ok()?;
    let el = doc.select(&sel).next()?;
    let text = el.text().collect::<String>();
    let val: serde_json::Value = serde_json::from_str(&text).ok()?;
    let source_url = val.get("sourceUrl").and_then(|v| v.as_str())?.trim();
    if source_url.is_empty() {
        return None;
    }

    let joined = base.join(source_url).ok()?;
    if joined.scheme() != "http" && joined.scheme() != "https" {
        return None;
    }
    Some(joined.to_string())
}

/// Parses the JSON response from megavid's source endpoint.
///
/// Returns the master playlist URL on `status == "ok"` with a non-empty `source`,
/// or an error description otherwise (including server `message` if present).
pub(crate) fn parse_megavid_source_response(json: &str) -> Result<String, String> {
    let val: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| format!("invalid JSON response from video source: {e}"))?;

    let status = val.get("status").and_then(|v| v.as_str()).unwrap_or("");
    if status == "ok" {
        let source = val
            .get("source")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
        if source.is_empty() {
            return Err("video source returned status 'ok' with empty source URL".into());
        }
        Ok(source.to_string())
    } else {
        let msg = val.get("message").and_then(|v| v.as_str()).unwrap_or("").trim();
        if !msg.is_empty() {
            Err(format!("video source error ({status}): {msg}"))
        } else if !status.is_empty() {
            Err(format!("video source returned status '{status}'"))
        } else {
            Err("video source returned unrecognized response".into())
        }
    }
}

/// GogoAnime: episode page -> its player wrapper -> the megaplay or megavid embed -> an
/// HLS playlist. Every hop is plain HTTP; the result is a `.m3u8` for the HLS downloader.
async fn resolve_own_player(player_url: &str, episode_url: &str) -> Result<Media, DlError> {
    let (_, wrapper) = fetch_text(player_url, episode_url)
        .await
        .map_err(|e| DlError::Net(format!("could not open the player: {e}")))?;
    let embed_url = parse_wrapper_iframe(&wrapper)
        .ok_or_else(|| DlError::Net("the player has no video frame".into()))?;
    let (_, embed) = fetch_text(&embed_url, player_url)
        .await
        .map_err(|e| DlError::Net(format!("could not open the video frame: {e}")))?;

    if let Some(playlist) = parse_megaplay_playlist_url(&embed) {
        if !is_safe_external_url(&playlist) {
            return Err(DlError::Net("the stream is not a public web address".into()));
        }
        return Ok(Media { url: playlist, referer: "https://megaplay.su/".to_string(), host: "hls", cipher: None });
    }

    if let Some(endpoint) = parse_megavid_source_url(&embed_url, &embed) {
        let json = fetch_json_text(&endpoint, &embed_url)
            .await
            .map_err(|e| DlError::Net(format!("could not retrieve the video source: {e}")))?;
        let source = parse_megavid_source_response(&json).map_err(DlError::Net)?;
        if !is_safe_external_url(&source) {
            return Err(DlError::Net("the stream is not a public web address".into()));
        }
        return Ok(Media { url: source, referer: "https://megavid.buzz/".to_string(), host: "hls", cipher: None });
    }

    Err(DlError::Net("the video frame has no stream".into()))
}

const MIRROR_PROBE_CONCURRENCY: usize = 3;

/// Mega's own API names the file behind a public link; the key stays in the link.
async fn resolve_mega(url: &str) -> Result<Media, String> {
    let (id, cipher) = parse_mega_link(url).ok_or("not a file link")?;
    let answer = downloader::client()
        .post("https://g.api.mega.co.nz/cs")
        .timeout(std::time::Duration::from_secs(20))
        .json(&serde_json::json!([{ "a": "g", "g": 1, "ssl": 2, "p": id }]))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let body = crate::manga::http::read_capped(answer, 256 * 1024).await.map_err(|e| e.to_string())?;
    let file = parse_mega_answer(&body)?;
    if !is_safe_external_url(&file) {
        return Err("not a public web address".into());
    }
    Ok(Media { url: file, referer: "https://mega.nz/".into(), host: "mega", cipher: Some(cipher) })
}

async fn resolve_server(
    server: Server,
    host: &'static str,
    episode_url: String,
    url_host: String,
) -> Result<(Server, Media), (Server, String)> {
    if host == "mega" {
        return match resolve_mega(&server.url).await {
            Ok(media) => Ok((server, media)),
            Err(reason) => {
                crate::file_log::info(&format!("download: {url_host} server {}: {reason}", server.name));
                Err((server, reason))
            }
        };
    }
    let (mut page_url, mut html) = match fetch_text(&server.url, &episode_url).await {
        Ok(p) => p,
        Err(e) => {
            crate::file_log::info(&format!("download: {url_host} server {}: {e}", server.name));
            return Err((server, e));
        }
    };
    // VOE answers with a tiny page whose script redirects to the domain
    // that currently serves the video; follow it (at most twice).
    if host == "voe" {
        for _ in 0..2 {
            let Some(next) = voe_redirect_target(&html) else { break };
            match fetch_text(&next, &page_url).await {
                Ok(p) => (page_url, html) = p,
                Err(e) => {
                    crate::file_log::info(&format!("download: {url_host} server {}: {e}", server.name));
                    return Err((server, e));
                }
            }
        }
    }
    match resolve_from_page(host, &html, &page_url) {
        Some(media) if is_safe_external_url(&media.url) => Ok((server, media)),
        _ => {
            let reason = "no downloadable file".to_string();
            crate::file_log::info(&format!("download: {url_host} server {}: {reason}", server.name));
            Err((server, reason))
        }
    }
}

/// How long a lower-ranked mirror's success waits for better-ranked probes still running.
const PROBE_GRACE: std::time::Duration = std::time::Duration::from_millis(1500);

/// Probe a batch of mirror tasks concurrently, but keep the preference order: the
/// lowest-index `Ok` wins. A success returns at once when every better-ranked probe has
/// already failed; otherwise the better-ranked ones get `grace` to finish before the best
/// success seen so far is taken. The rest are aborted. The second value are the probes that
/// failed, in input preference order.
async fn probe_batch_concurrent<T, E, Fut>(futs: Vec<Fut>) -> (Option<T>, Vec<E>)
where
    T: Send + 'static,
    E: Send + 'static,
    Fut: std::future::Future<Output = Result<T, E>> + Send + 'static,
{
    probe_batch_with_grace(futs, PROBE_GRACE).await
}

async fn probe_batch_with_grace<T, E, Fut>(futs: Vec<Fut>, grace: std::time::Duration) -> (Option<T>, Vec<E>)
where
    T: Send + 'static,
    E: Send + 'static,
    Fut: std::future::Future<Output = Result<T, E>> + Send + 'static,
{
    let n = futs.len();
    if n == 0 {
        return (None, Vec::new());
    }
    let mut join_set = tokio::task::JoinSet::new();
    for (idx, fut) in futs.into_iter().enumerate() {
        join_set.spawn(async move { (idx, fut.await) });
    }
    let mut results: Vec<Option<Result<T, E>>> = (0..n).map(|_| None).collect();
    let mut deadline: Option<tokio::time::Instant> = None;
    loop {
        if let Some(best) = results.iter().position(|r| matches!(r, Some(Ok(_)))) {
            if results[..best].iter().all(|r| matches!(r, Some(Err(_)))) {
                break;
            }
            deadline.get_or_insert_with(|| tokio::time::Instant::now() + grace);
        }
        let next = match deadline {
            Some(d) => match tokio::time::timeout_at(d, join_set.join_next()).await {
                Ok(next) => next,
                Err(_) => break,
            },
            None => join_set.join_next().await,
        };
        match next {
            None => break,
            Some(Ok((idx, res))) => results[idx] = Some(res),
            Some(Err(_)) => {}
        }
    }
    join_set.abort_all();
    while join_set.join_next().await.is_some() {}
    let mut won = None;
    let mut failed = Vec::new();
    for result in results.into_iter().flatten() {
        match result {
            Ok(value) if won.is_none() => won = Some(value),
            Ok(_) => {}
            Err(e) => failed.push(e),
        }
    }
    (won, failed)
}

/// The episodes of a page read again. The outer error is the page not loading, the only one that
/// counts against its host (see `domain_breaker`).
fn note_list_read(url: &str, read: Result<Result<Vec<crate::models::Episode>, String>, String>) -> Result<Vec<crate::models::Episode>, String> {
    match read {
        Ok(parsed) => {
            crate::domain_breaker::record_success(url);
            parsed
        }
        Err(e) => {
            crate::domain_breaker::record_failure(url);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_page_that_did_not_load_counts_against_its_host() {
        let parse = "https://parse-error.test/a";
        let fetch = "https://fetch-error.test/a";
        for _ in 0..3 {
            assert!(note_list_read(parse, Ok(Err("no list".into()))).is_err());
            assert!(note_list_read(fetch, Err("timeout".into())).is_err());
        }
        assert!(!crate::domain_breaker::is_open(parse));
        assert!(crate::domain_breaker::is_open(fetch));
    }

    fn id_of(url: &str) -> Option<&'static str> {
        site_of(url).map(|(id, _)| id)
    }

    /// What each server of some episode pages gives, without a browser:
    /// `AOT_URLS="<page> <page>" cargo test --lib live_servers -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "network"]
    async fn live_servers() {
        for page in std::env::var("AOT_URLS").unwrap_or_default().split_whitespace() {
            let Some((_, site)) = site_of(page) else { continue };
            let html = match fetch_text(page, page).await {
                Ok((_, html)) => html,
                Err(e) => {
                    println!("{page}: {e}");
                    continue;
                }
            };
            let servers = (site.servers)(&html);
            for server in &servers {
                let Some(host) = supported_host(server) else {
                    println!("{page} {}: not supported", server.name);
                    continue;
                };
                match resolve_server(server.clone(), host, page.to_string(), "live".into()).await {
                    Ok((_, media)) => {
                        let base = std::env::temp_dir().join(format!("aot-live-{}", std::process::id())).join("1").join("1");
                        let cancel = AtomicBool::new(false);
                        let hls = media.url.contains(".m3u8");
                        let mut seen = (0, None);
                        let work = async {
                            if hls {
                                downloader::fetch_hls_to_part(&media.url, &media.referer, &base, &cancel, Some(480), |d, t| seen = (d, t)).await
                            } else {
                                downloader::fetch_to_part(&media, &base, &cancel, |d, t| seen = (d, t)).await
                            }
                        };
                        let ended = tokio::time::timeout(Duration::from_secs(8), work).await;
                        let ended = ended.map(|r| r.map(|_| "whole")).unwrap_or(Ok("still coming after 8 s"));
                        println!("{page} {}: {ended:?}, {seen:?}", server.name);
                        let _ = std::fs::remove_dir_all(base.parent().unwrap().parent().unwrap());
                    }
                    Err((_, why)) => println!("{page} {}: {why}", server.name),
                }
            }
        }
    }

    #[test]
    fn a_second_round_is_for_what_may_pass() {
        for e in ["HTTP 503 Service Unavailable", "the transfer stalled", "error sending request for url (x)", "Mega's limit was reached, try later", "network error: error decoding response body"] {
            assert!(may_pass(e), "{e}");
        }
        for e in ["HTTP 404 Not Found", "show not found", "no downloadable file", "the file is no longer there"] {
            assert!(!may_pass(e), "{e}");
        }
    }

    #[test]
    fn site_detection_covers_the_three_supported_sites_and_their_subdomains() {
        assert_eq!(id_of("https://tioanime.com/ver/x-1"), Some("tioanime"));
        assert_eq!(id_of("https://www.tioanime.com/ver/x-1"), Some("tioanime"));
        assert_eq!(id_of("https://jkanime.net/kanojo/2/"), Some("jkanime"));
        assert_eq!(id_of("https://animeyt.cc/1/anime/x-capitulo-8/"), Some("animeytx"));
        assert_eq!(id_of("https://ANIMEYT.CC/x"), Some("animeytx"));
        assert_eq!(id_of("https://gogoanime.by/dark-machine-episode-1-english-subbed/"), Some("gogoanime"));
    }

    #[test]
    fn site_detection_rejects_lookalikes_and_other_sites() {
        assert_eq!(id_of("https://tioanime.com.evil.example/x"), None);
        assert_eq!(id_of("https://notjkanime.net/x"), None);
        assert_eq!(id_of("https://animeflv.or.at/2026/10/11/x-episodio-3/"), Some("animeflv"));
        assert_eq!(id_of("https://animeflv.or.at.evil.example/x"), None);
        assert_eq!(id_of("https://monoschinos.st/ver/haikyuu-episodio-1"), Some("monoschinos"));
        assert_eq!(site_label("https://monoschinos.st/ver/haikyuu-episodio-1"), "monoschinos");
        assert_eq!(id_of("https://monoschinos.st.evil.example/x"), None);
        assert_eq!(id_of("https://aniwaves.pro/title/88516/31912809-episode-1"), None, "aniwaves hosts are not readable yet");
        assert_eq!(id_of("https://www4.animeflv.net/ver/x-1"), None);
        assert_eq!(id_of("https://animefenix.com.es/ver/x-episode-1-sub-espanol/"), Some("animefenix"));
        assert_eq!(id_of("https://gogoanime.by.evil.example/x"), None);
        assert_eq!(id_of("not a url"), None);
        assert!(!is_supported_episode_url("https://example.com/x"));
        assert!(is_supported_episode_url("https://jkanime.net/x/1/"));
    }

    #[test]
    fn plan_download_urls_own_first_and_siblings_ordered_by_priority_and_animeland_dropped() {
        let own = "https://tioanime.com/ver/x-1";
        let siblings = vec![
            ("animeytx".to_string(), "https://animeyt.cc/tv/x/1".to_string()),
            ("animeflv".to_string(), "https://animeflv.or.at/ver/x-1".to_string()),
            ("animeland".to_string(), "https://w7.animeland.tv/x-1".to_string()),
        ];
        let priority = vec!["animeflv".to_string(), "animeytx".to_string(), "tioanime".to_string()];
        let plan = plan_download_urls(own, &siblings, &priority);
        assert_eq!(
            plan,
            vec![
                "https://tioanime.com/ver/x-1",
                "https://animeflv.or.at/ver/x-1",
                "https://animeyt.cc/tv/x/1",
            ]
        );
    }

    #[test]
    fn a_page_is_read_once_it_names_a_player_worth_having() {
        let unknown = Downloads {
            other_domains: &[],
            servers: |_| vec![Server { name: "Netu".into(), url: "https://hqq.example/e/1".into() }],
            only_supported: false,
            container: None,
            own_player: None,
        };
        assert!(names_players(&unknown, ""));
        let picky = Downloads { only_supported: true, ..unknown };
        assert!(!names_players(&picky, ""));
        let with_container = Downloads { container: Some(|html| Some(html.to_string())), ..picky };
        assert!(names_players(&with_container, ""));
        let single = Downloads { own_player: Some(|_| None), ..with_container };
        assert!(!names_players(&single, ""));
    }

    #[test]
    fn plan_download_urls_unsupported_own_url_falls_back_to_siblings_in_priority_order() {
        let own = "https://w7.animeland.tv/x-1";
        let siblings = vec![
            ("tioanime".to_string(), "https://tioanime.com/ver/x-1".to_string()),
            ("animeflv".to_string(), "https://animeflv.or.at/ver/x-1".to_string()),
        ];
        let priority = vec!["animeflv".to_string(), "tioanime".to_string()];
        let plan = plan_download_urls(own, &siblings, &priority);
        assert_eq!(
            plan,
            vec![
                "https://animeflv.or.at/ver/x-1",
                "https://tioanime.com/ver/x-1",
            ]
        );
    }

    #[test]
    fn plan_download_urls_deduplicates_identical_urls() {
        let own = "https://tioanime.com/ver/x-1";
        let siblings = vec![
            ("tioanime".to_string(), "https://tioanime.com/ver/x-1".to_string()),
            ("animeflv".to_string(), "https://animeflv.or.at/ver/x-1".to_string()),
            ("animeytx".to_string(), "https://animeflv.or.at/ver/x-1".to_string()),
        ];
        let priority = vec!["animeflv".to_string(), "animeytx".to_string()];
        let plan = plan_download_urls(own, &siblings, &priority);
        assert_eq!(
            plan,
            vec![
                "https://tioanime.com/ver/x-1",
                "https://animeflv.or.at/ver/x-1",
            ]
        );
    }

    #[test]
    fn plan_download_urls_unknown_site_id_sorts_after_listed_priority() {
        let own = "https://tioanime.com/ver/x-1";
        let siblings = vec![
            ("unknown_site".to_string(), "https://jkanime.net/x/1/".to_string()),
            ("animeflv".to_string(), "https://animeflv.or.at/ver/x-1".to_string()),
        ];
        let priority = vec!["animeflv".to_string()];
        let plan = plan_download_urls(own, &siblings, &priority);
        assert_eq!(
            plan,
            vec![
                "https://tioanime.com/ver/x-1",
                "https://animeflv.or.at/ver/x-1",
                "https://jkanime.net/x/1/",
            ]
        );
    }

    #[test]
    fn plan_download_urls_returns_empty_when_nothing_supported() {
        let own = "https://w7.animeland.tv/x-1";
        let siblings = vec![
            ("animeland".to_string(), "https://w7.animeland.tv/alt/x-1".to_string()),
            ("unsupported".to_string(), "https://example.com/video/1".to_string()),
        ];
        let priority = vec!["animeflv".to_string(), "tioanime".to_string()];
        let plan = plan_download_urls(own, &siblings, &priority);
        assert!(plan.is_empty());
    }

    #[test]
    fn unsupported_site_error_formats_host() {
        assert_eq!(
            unsupported_site_error("https://w7.animeland.tv/x-1"),
            "downloads from w7.animeland.tv are not supported yet"
        );
        assert_eq!(
            unsupported_site_error("invalid-url"),
            "downloads from  are not supported yet"
        );
    }

    #[test]
    fn is_supported_episode_url_works_on_series_urls_by_host() {
        assert!(is_supported_episode_url("https://tioanime.com/anime/steel-ball-run"));
        assert!(is_supported_episode_url("https://animeflv.or.at/anime/steel-ball-run"));
        assert!(is_supported_episode_url("https://gogoanime.by/category/steel-ball-run"));
        assert!(is_supported_episode_url("https://animeyt.cc/tv/steel-ball-run"));
        assert!(is_supported_episode_url("https://jkanime.net/steel-ball-run"));
        assert!(!is_supported_episode_url("https://w7.animeland.tv/steel-ball-run"));
    }

    #[test]
    fn parse_megavid_source_url_resolves_payload_present() {
        let embed_url = "https://megavid.buzz/mal/61469/1/sub";
        let html = r#"<!DOCTYPE html>
<html>
<head>
    <script type="application/json" id="player-payload">{"sourceUrl":"/mal/61469/1/sub/source","subtitles":[]}</script>
</head>
<body></body>
</html>"#;
        assert_eq!(
            parse_megavid_source_url(embed_url, html),
            Some("https://megavid.buzz/mal/61469/1/sub/source".to_string())
        );
    }

    #[test]
    fn parse_megavid_source_url_returns_none_when_payload_absent() {
        let embed_url = "https://megavid.buzz/mal/61469/1/sub";
        let html = "<html><body><div>no player payload</div></body></html>";
        assert_eq!(parse_megavid_source_url(embed_url, html), None);
    }

    #[test]
    fn parse_megavid_source_url_returns_none_for_non_megavid_host() {
        let embed_url = "https://evil.example.com/mal/61469/1/sub";
        let html = r#"<script type="application/json" id="player-payload">{"sourceUrl":"/mal/61469/1/sub/source"}</script>"#;
        assert_eq!(parse_megavid_source_url(embed_url, html), None);
    }

    #[test]
    fn parse_megavid_source_response_extracts_source_on_ok() {
        let json = r#"{"status":"ok","source":"https://cdnx.aniwatchtv.site/uwu/master.m3u8","tracks":[]}"#;
        assert_eq!(
            parse_megavid_source_response(json).unwrap(),
            "https://cdnx.aniwatchtv.site/uwu/master.m3u8"
        );
    }

    #[test]
    fn parse_megavid_source_response_returns_err_on_missing_with_message() {
        let json = r#"{"status":"missing","message":"x"}"#;
        let err = parse_megavid_source_response(json).unwrap_err();
        assert!(err.contains('x'), "expected error to contain 'x', got: {err}");
    }

    #[test]
    fn parse_megavid_source_response_returns_err_on_countdown() {
        let json = r#"{"status":"countdown","iframeUrl":"https://megavid.buzz/countdown"}"#;
        let err = parse_megavid_source_response(json).unwrap_err();
        assert!(err.contains("countdown"), "expected error to contain countdown, got: {err}");
    }

    #[test]
    fn parse_megavid_source_response_returns_err_on_garbage() {
        let err = parse_megavid_source_response("not valid json at all").unwrap_err();
        assert!(!err.is_empty());
    }

    #[test]
    fn parse_megavid_source_response_returns_err_on_ok_with_empty_source() {
        let json = r#"{"status":"ok","source":""}"#;
        let err = parse_megavid_source_response(json).unwrap_err();
        assert!(err.contains("empty source"), "expected error to mention empty source, got: {err}");

        let json_spaces = r#"{"status":"ok","source":"   "}"#;
        assert!(parse_megavid_source_response(json_spaces).is_err());

        let json_missing_source = r#"{"status":"ok"}"#;
        assert!(parse_megavid_source_response(json_missing_source).is_err());
    }

    #[test]
    fn pick_episode_url_exact_match() {
        let episodes = vec![
            ("1".to_string(), "https://site/ep1".to_string()),
            ("2".to_string(), "https://site/ep2".to_string()),
        ];
        assert_eq!(
            pick_episode_url(&episodes, 1.0),
            Some("https://site/ep1".to_string())
        );
        assert_eq!(
            pick_episode_url(&episodes, 2.0),
            Some("https://site/ep2".to_string())
        );
    }

    #[test]
    fn pick_episode_url_leading_zero_style() {
        let episodes = vec![
            ("01".to_string(), "https://site/ep01".to_string()),
            ("02".to_string(), "https://site/ep02".to_string()),
        ];
        assert_eq!(
            pick_episode_url(&episodes, 1.0),
            Some("https://site/ep01".to_string())
        );
    }

    #[test]
    fn pick_episode_url_decimal_episodes() {
        let episodes = vec![
            ("12".to_string(), "https://site/ep12".to_string()),
            ("12.5".to_string(), "https://site/ep12_5".to_string()),
            ("13".to_string(), "https://site/ep13".to_string()),
        ];
        assert_eq!(
            pick_episode_url(&episodes, 12.5),
            Some("https://site/ep12_5".to_string())
        );
    }

    #[test]
    fn pick_episode_url_no_match() {
        let episodes = vec![
            ("1".to_string(), "https://site/ep1".to_string()),
            ("2".to_string(), "https://site/ep2".to_string()),
            ("OVA".to_string(), "https://site/ova".to_string()),
        ];
        assert_eq!(pick_episode_url(&episodes, 3.0), None);
    }

    #[test]
    fn pick_episode_url_empty_list() {
        let episodes: &[(String, String)] = &[];
        assert_eq!(pick_episode_url(episodes, 1.0), None);
    }

    type BoxProbe<T, E> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, E>> + Send>>;

    #[test]
    fn a_download_waiting_for_its_host_leaves_its_slot_to_another() {
        tauri::async_runtime::block_on(async {
            let queue = Arc::new(Queue::new());
            let cancel = Arc::new(AtomicBool::new(false));
            // The first one transfers from the host and the second finds it busy.
            let first = (queue.slot(&cancel).await.unwrap(), queue.hosts.acquire("a", &cancel).await.unwrap());
            let mut slot = Some(queue.slot(&cancel).await.unwrap());
            let (q, c) = (queue.clone(), cancel.clone());
            let second = tauri::async_runtime::spawn(async move {
                let gate = q.host("a", &mut slot, &c, || {}).await.unwrap();
                (gate, slot)
            });
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(queue.slots.available_permits(), 1, "the third cannot start");
            let third = queue.slot(&cancel).await.unwrap();
            drop(first);
            let (_gate, slot) = second.await.unwrap();
            assert!(slot.is_some(), "a transfer holds a slot");
            drop(third);
        });
    }

    #[test]
    fn only_one_download_waits_for_a_host_without_a_slot() {
        tauri::async_runtime::block_on(async {
            let queue = Arc::new(Queue::new());
            let cancel = Arc::new(AtomicBool::new(false));
            let _busy = queue.hosts.acquire("a", &cancel).await.unwrap();
            let waiter = || {
                let (q, c) = (queue.clone(), cancel.clone());
                tauri::async_runtime::spawn(async move {
                    let mut slot = Some(q.slot(&c).await.unwrap());
                    q.host("a", &mut slot, &c, || {}).await.map(|_| ())
                })
            };
            // Without the limit a long list of one host's episodes would all be searched at once.
            let (second, third) = (waiter(), waiter());
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(queue.slots.available_permits(), 1);
            cancel.store(true, Ordering::SeqCst);
            assert!(second.await.unwrap().is_err() && third.await.unwrap().is_err());
        });
    }

    #[tokio::test]
    async fn host_gate_serialises_same_host_and_allows_different_hosts() {
        let gate = Arc::new(HostGate::default());
        let cancel = Arc::new(AtomicBool::new(false));
        let p_a1 = gate.acquire("a", &cancel).await.unwrap();

        let second_acquired = Arc::new(AtomicBool::new(false));
        let gate2 = Arc::clone(&gate);
        let cancel2 = Arc::clone(&cancel);
        let flag2 = Arc::clone(&second_acquired);
        let waiter = tokio::spawn(async move {
            let _p_a2 = gate2.acquire("a", &cancel2).await.unwrap();
            flag2.store(true, Ordering::SeqCst);
        });

        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert!(
            !second_acquired.load(Ordering::SeqCst),
            "second acquisition for host 'a' must wait while first is held"
        );

        let p_b = tokio::time::timeout(
            std::time::Duration::from_millis(100),
            gate.acquire("b", &cancel),
        )
        .await
        .expect("acquisition for distinct host 'b' must not block on host 'a'")
        .unwrap();
        drop(p_b);

        assert!(!second_acquired.load(Ordering::SeqCst));
        drop(p_a1);
        waiter.await.unwrap();
        assert!(second_acquired.load(Ordering::SeqCst));
    }

    #[test]
    fn host_key_for_media_extracts_lowercased_hostname_with_host_fallback() {
        let m1 = Media {
            url: "https://CDN.Example.COM/path/video.mp4".to_string(),
            referer: "https://example.com/".to_string(),
            host: "yourupload",
            cipher: None,
        };
        assert_eq!(host_key_for_media(&m1), "cdn.example.com");

        let m2 = Media {
            url: "not-a-valid-url".to_string(),
            referer: String::new(),
            host: "YourUpload",
            cipher: None,
        };
        assert_eq!(host_key_for_media(&m2), "yourupload");
    }

    #[tokio::test]
    async fn probe_batch_concurrent_first_success_wins_and_cancels_rest() {
        use std::sync::atomic::AtomicUsize;

        struct ActiveGuard(Arc<AtomicUsize>);
        impl Drop for ActiveGuard {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }

        let active = Arc::new(AtomicUsize::new(0));
        let a0 = Arc::clone(&active);
        let a1 = Arc::clone(&active);
        let a2 = Arc::clone(&active);

        let futs: Vec<BoxProbe<&'static str, &'static str>> = vec![
            Box::pin(async move {
                a0.fetch_add(1, Ordering::SeqCst);
                let _g = ActiveGuard(a0);
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                Err("slow0")
            }),
            Box::pin(async move {
                a1.fetch_add(1, Ordering::SeqCst);
                let _g = ActiveGuard(a1);
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                Ok("winner")
            }),
            Box::pin(async move {
                a2.fetch_add(1, Ordering::SeqCst);
                let _g = ActiveGuard(a2);
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                Err("slow2")
            }),
        ];

        let res = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            probe_batch_with_grace(futs, std::time::Duration::from_millis(100)),
        )
        .await
        .expect("after the grace period the best success must win without waiting for slow probes");
        assert_eq!(res, (Some("winner"), vec![]));
        assert_eq!(active.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn probe_batch_keeps_preference_when_better_ranked_finishes_within_grace() {
        let futs: Vec<BoxProbe<&'static str, &'static str>> = vec![
            Box::pin(async {
                tokio::time::sleep(std::time::Duration::from_millis(60)).await;
                Ok("preferred")
            }),
            Box::pin(async {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                Ok("fast but lower ranked")
            }),
        ];
        let res = probe_batch_with_grace(futs, std::time::Duration::from_millis(500)).await;
        assert_eq!(res, (Some("preferred"), vec![]));
    }

    #[tokio::test]
    async fn probe_batch_returns_at_once_when_better_ranked_probes_already_failed() {
        let futs: Vec<BoxProbe<&'static str, &'static str>> = vec![
            Box::pin(async { Err("dead") }),
            Box::pin(async {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                Ok("second")
            }),
            Box::pin(async {
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                Ok("never waited for")
            }),
        ];
        let res = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            probe_batch_with_grace(futs, std::time::Duration::from_secs(60)),
        )
        .await
        .expect("must not wait for a worse-ranked probe or the grace period");
        assert_eq!(res, (Some("second"), vec!["dead"]));
    }

    #[tokio::test]
    async fn probe_batch_concurrent_all_fail_preserves_input_order() {
        let futs: Vec<BoxProbe<(), &'static str>> = vec![
            Box::pin(async {
                tokio::time::sleep(std::time::Duration::from_millis(40)).await;
                Err("first")
            }),
            Box::pin(async {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                Err("second")
            }),
            Box::pin(async { Err("third") }),
        ];

        let (_, err) = probe_batch_concurrent(futs).await;
        assert_eq!(err, vec!["first", "second", "third"]);
    }
}
