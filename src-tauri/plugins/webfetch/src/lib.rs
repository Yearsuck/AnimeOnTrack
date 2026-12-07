//! Android-only Tauri plugin: load a URL in an off-screen `android.webkit.WebView`,
//! wait until the page has really rendered (same probe as the desktop scraper), and
//! hand the HTML back to Rust. AnimeOnTrack's `scraper_engine` uses it on Android in
//! place of the hidden WebView2 window it opens on Windows (Android has no hidden
//! windows: a `WebviewWindowBuilder` window covers the whole app there).
//!
//! Also provides the Android Keystore-wrapped data key for `secure_store`.
//!
//! The app depends on this crate only for `target_os = "android"`.

use serde::{Deserialize, Serialize};
use tauri::{
    plugin::{Builder, PluginHandle, TauriPlugin},
    Manager, Runtime,
};

/// One fetch request. Field names match `FetchArgs` in `WebFetchPlugin.kt`.
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FetchRequest {
    pub url: String,
    /// How long to wait for the page to become ready.
    pub timeout_ms: u64,
    /// How long reading the ready page's HTML may take.
    pub read_timeout_ms: u64,
    /// Synchronous script run on the loaded page after its HTML is captured;
    /// its (string) value comes back in `FetchResponse::extra`.
    pub extra_script: Option<String>,
    pub extra_timeout_ms: u64,
    /// Attach the WebView as a 1x1 view (renders like a foreground tab) instead of detached.
    pub attach: bool,
}

/// What the Kotlin side resolves with. `ok == false` carries `error`
/// (`"timeout"`, `"html read timed out"`, a main-frame network/TLS error, a renderer
/// crash, ...). The Kotlin side always answers: one deadline is armed until it does.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FetchResponse {
    pub ok: bool,
    pub error: String,
    pub html: String,
    pub has_extra: bool,
    pub extra: String,
    pub title: String,
    pub final_url: String,
    pub elapsed_ms: i64,
    pub ready_ms: i64,
    pub polls: i64,
}

#[derive(Deserialize)]
struct SecretsKeyResponse {
    key: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LocalVideoArgs<'a> {
    path: &'a str,
}

#[derive(Deserialize)]
struct MeteredStatusResponse {
    metered: bool,
}

pub struct WebFetch<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> WebFetch<R> {
    /// Blocking: waits until the Kotlin side resolves. Call it from a worker
    /// thread (`spawn_blocking`), never from the main thread or an async task.
    pub fn fetch_rendered(&self, request: FetchRequest) -> Result<FetchResponse, String> {
        self.0
            .run_mobile_plugin("fetchRendered", request)
            .map_err(|e| e.to_string())
    }

    /// Blocking: fetches the data key wrapped by Android KeyStore. Call it from a
    /// worker thread (`std::thread::spawn` / `spawn_blocking`), never from the main
    /// thread or an async task.
    pub fn secrets_key(&self) -> Result<String, String> {
        let res: SecretsKeyResponse = self
            .0
            .run_mobile_plugin("secretsKey", ())
            .map_err(|e| e.to_string())?;
        Ok(res.key)
    }

    pub fn open_downloaded_video(&self, path: &str) -> Result<(), String> {
        let _: serde_json::Value = self
            .0
            .run_mobile_plugin("openDownloadedVideo", LocalVideoArgs { path })
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn is_active_network_metered(&self) -> Result<bool, String> {
        let response: MeteredStatusResponse = self
            .0
            .run_mobile_plugin("isActiveNetworkMetered", ())
            .map_err(|e| e.to_string())?;
        Ok(response.metered)
    }

    /// Blocking: starts the foreground scan service. Call it from a worker
    /// thread (`spawn_blocking`), never from the main thread or an async task.
    pub fn start_scan_service(&self) -> Result<(), String> {
        let _: serde_json::Value = self
            .0
            .run_mobile_plugin("startScanService", ())
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Blocking: stops the foreground scan service. Call it from a worker
    /// thread (`spawn_blocking`), never from the main thread or an async task.
    pub fn stop_scan_service(&self) -> Result<(), String> {
        let _: serde_json::Value = self
            .0
            .run_mobile_plugin("stopScanService", ())
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("webfetch")
        .setup(|app, api| {
            let handle = api.register_android_plugin("com.animeontrack.webfetch", "WebFetchPlugin")?;
            app.manage(WebFetch(handle));
            Ok(())
        })
        .build()
}
