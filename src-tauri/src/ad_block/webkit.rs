//! The filter lists on WebKitGTK: it takes no per-request callback, so the rules are handed over
//! as content filters. Compiling the full lists takes seconds, so that is done once per version
//! of the lists, in the background, and the result stays in the cache dir.

use super::{ALLOWED_HOSTS, BLOCKED_HOSTS, BUNDLED_GZ};
use adblock::content_blocking::{CbAction, CbRule, CbTrigger, CbType};
use adblock::lists::{FilterSet, ParseOptions};

/// WebKit refuses a list with more rules than this.
const MAX_RULES: usize = 150_000;

/// A rule for a host and its subdomains, like `is_blocked_host`.
fn host_rule(host: &str, typ: CbType) -> CbRule {
    CbRule {
        action: CbAction { typ, selector: None },
        trigger: CbTrigger {
            url_filter: format!("^[a-z]+://([^/:]+\\.)?{}[:/]", host.replace('.', "\\.")),
            ..Default::default()
        },
    }
}

fn hosts_json() -> String {
    let rules: Vec<_> = BLOCKED_HOSTS.iter().map(|host| host_rule(host, CbType::Block)).collect();
    serde_json::to_string(&rules).unwrap_or_default()
}

/// The network rules of `lists` as content-blocker JSON. Later rules win: the streaming and
/// video hosts are let through last, as `decide` does for the engine.
fn lists_json(lists: &str) -> Option<String> {
    let mut set = FilterSet::new(true);
    set.add_filter_list(lists.to_string(), ParseOptions::default());
    let (rules, _) = set.into_content_blocking().ok()?;
    let mut rules: Vec<CbRule> = rules
        .into_iter()
        .filter(|r| matches!(r.action.typ, CbType::Block | CbType::IgnorePreviousRules))
        .collect();
    // The exceptions are at the end, so the cut takes blocking rules.
    let excess = (rules.len() + ALLOWED_HOSTS.len()).saturating_sub(MAX_RULES);
    rules.drain(..excess);
    rules.extend(ALLOWED_HOSTS.iter().map(|host| host_rule(host, CbType::IgnorePreviousRules)));
    serde_json::to_string(&rules).ok()
}

/// Names the compiled lists after their content, so an app update compiles the new ones.
fn lists_id() -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(super::lists::with_own_rules(""));
    hash.update(BUNDLED_GZ);
    for host in ALLOWED_HOSTS {
        hash.update(host);
    }
    let hash = hash.finalize();
    format!("aot-lists-{}", hash.iter().take(6).map(|b| format!("{b:02x}")).collect::<String>())
}

pub use platform::*;

mod platform {
    use super::*;
    use std::ffi::CString;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::Ordering;
    use tauri::Manager;
    use webkit2gtk::glib::{self, translate::*};
    use webkit2gtk::{ffi, gio, WebViewExt};

    pub fn store_dir(app: &impl Manager<tauri::Wry>) -> Option<PathBuf> {
        Some(app.path().app_cache_dir().ok()?.join("content-filters"))
    }

    type Finish = unsafe extern "C" fn(
        *mut ffi::WebKitUserContentFilterStore,
        *mut gio::ffi::GAsyncResult,
        *mut *mut glib::ffi::GError,
    ) -> *mut ffi::WebKitUserContentFilter;

    /// Ends a save or a load. `user_data` is null or a strong reference to the content manager
    /// that gets the filter.
    unsafe fn finish(
        finish: Finish,
        source: *mut glib::gobject_ffi::GObject,
        result: *mut gio::ffi::GAsyncResult,
        user_data: glib::ffi::gpointer,
    ) {
        let manager = user_data as *mut ffi::WebKitUserContentManager;
        let mut error = std::ptr::null_mut();
        let filter = finish(source as *mut _, result, &mut error);
        if filter.is_null() {
            let error: Option<glib::Error> = from_glib_full(error);
            eprintln!("[ad_block] content filter: {error:?}");
        } else {
            if !manager.is_null() {
                ffi::webkit_user_content_manager_add_filter(manager, filter);
            }
            ffi::webkit_user_content_filter_unref(filter);
        }
        if !manager.is_null() {
            glib::gobject_ffi::g_object_unref(manager as *mut _);
        }
    }

    unsafe extern "C" fn saved(
        source: *mut glib::gobject_ffi::GObject,
        result: *mut gio::ffi::GAsyncResult,
        user_data: glib::ffi::gpointer,
    ) {
        finish(ffi::webkit_user_content_filter_store_save_finish, source, result, user_data);
    }

    unsafe extern "C" fn loaded(
        source: *mut glib::gobject_ffi::GObject,
        result: *mut gio::ffi::GAsyncResult,
        user_data: glib::ffi::gpointer,
    ) {
        finish(ffi::webkit_user_content_filter_store_load_finish, source, result, user_data);
    }

    /// Compiles `json` under `id` and gives it to `manager`, if any. Asynchronous; call it on
    /// the main thread.
    fn save(store_dir: &Path, id: &str, json: String, manager: Option<&webkit2gtk::UserContentManager>) {
        let (Some(dir), Ok(id)) = (store_dir.to_str(), CString::new(id)) else { return };
        let rules = glib::Bytes::from_owned(json.into_bytes());
        unsafe {
            let manager: *mut ffi::WebKitUserContentManager =
                manager.map_or(std::ptr::null_mut(), |m| m.to_glib_full());
            let store = ffi::webkit_user_content_filter_store_new(dir.to_glib_none().0);
            ffi::webkit_user_content_filter_store_save(
                store,
                id.as_ptr(),
                rules.to_glib_none().0,
                std::ptr::null_mut(),
                Some(saved),
                manager as glib::ffi::gpointer,
            );
            // The pending operation keeps its own reference to the store.
            glib::gobject_ffi::g_object_unref(store as *mut _);
        }
    }

    /// Attaches the host list and, when the engine setting is on and they are compiled already,
    /// the full lists.
    pub fn install(webview: &webkit2gtk::WebView, store_dir: &Path) {
        let Some(manager) = webview.user_content_manager() else { return };
        save(store_dir, "aot-hosts", hosts_json(), Some(&manager));
        if !super::super::ENGINE_ENABLED.load(Ordering::Relaxed) || compiled_lists(store_dir).is_none() {
            return;
        }
        let (Some(dir), Ok(id)) = (store_dir.to_str(), CString::new(lists_id())) else { return };
        unsafe {
            let manager: *mut ffi::WebKitUserContentManager = manager.to_glib_full();
            let store = ffi::webkit_user_content_filter_store_new(dir.to_glib_none().0);
            ffi::webkit_user_content_filter_store_load(
                store,
                id.as_ptr(),
                std::ptr::null_mut(),
                Some(loaded),
                manager as glib::ffi::gpointer,
            );
            glib::gobject_ffi::g_object_unref(store as *mut _);
        }
    }

    fn list_files(store_dir: &Path) -> Vec<PathBuf> {
        let files = std::fs::read_dir(store_dir).into_iter().flatten().flatten().map(|f| f.path());
        files.filter(|p| p.to_string_lossy().contains("aot-lists-")).collect()
    }

    fn compiled_lists(store_dir: &Path) -> Option<PathBuf> {
        let id = lists_id();
        list_files(store_dir).into_iter().find(|p| p.to_string_lossy().contains(&id))
    }

    /// Compiles the lists unless this version of them is there already, a little after startup
    /// so it does not compete with it.
    pub fn prepare_in_background(app: tauri::AppHandle) {
        let Some(dir) = store_dir(&app) else { return };
        let work = move || {
            if compiled_lists(&dir).is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(6));
            for old in list_files(&dir) {
                let _ = std::fs::remove_file(old);
            }
            let lists = super::super::unzip(BUNDLED_GZ).map(|lists| super::super::lists::with_own_rules(&lists));
            let Some(json) = lists.and_then(|lists| lists_json(&lists)) else { return };
            let _ = app.run_on_main_thread(move || save(&dir, &lists_id(), json, None));
        };
        let _ = std::thread::Builder::new().name("adblock-lists".to_string()).spawn(work);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_list_becomes_one_rule_per_host() {
        let rules: Vec<serde_json::Value> = serde_json::from_str(&hosts_json()).unwrap();
        assert_eq!(rules.len(), BLOCKED_HOSTS.len());
        assert_eq!(rules[0]["trigger"]["url-filter"], r"^[a-z]+://([^/:]+\.)?doubleclick\.net[:/]");
        assert_eq!(rules[0]["action"]["type"], "block");
    }

    #[test]
    fn list_rules_keep_only_requests_and_let_the_streaming_hosts_through_last() {
        let json = lists_json("||ads.example^\nexample.com##.banner\n@@||ads.example/ok.js\n").unwrap();
        let rules: Vec<CbRule> = serde_json::from_str(&json).unwrap();
        assert!(rules.iter().all(|r| r.action.selector.is_none()));
        assert_eq!(rules[0].action.typ, CbType::Block);
        assert_eq!(rules.last().unwrap().action.typ, CbType::IgnorePreviousRules);
        // The block, its exception and the crate's own exception for first-party documents.
        assert_eq!(rules.len(), 3 + ALLOWED_HOSTS.len());
    }

    #[test]
    fn the_bundled_lists_fit_in_one_filter() {
        let json = lists_json(&super::super::lists::with_own_rules(&super::super::unzip(BUNDLED_GZ).unwrap())).unwrap();
        let rules = json.matches("\"trigger\"").count();
        assert!((50_000..=MAX_RULES).contains(&rules), "{rules}");
    }
}
