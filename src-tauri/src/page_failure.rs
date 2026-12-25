//! When WebKitGTK says that the page of a window did not open: no connection, a refused one, a bad
//! certificate. It speaks of the page itself, not of its frames, and an answer with an error (403
//! of Cloudflare, 404) is a page like any other.

use webkit2gtk::{glib, NetworkError, PluginError, PolicyError, WebView, WebViewExt};

/// A load that somebody stopped, or that became a download: the page that was there stays.
fn is_stopped(error: &glib::Error) -> bool {
    error.matches(NetworkError::Cancelled)
        || error.matches(PolicyError::FrameLoadInterruptedByPolicyChange)
        || error.matches(PluginError::WillHandleLoad)
}

/// Calls `failed` with the address and the reason. It answers whether it has put something in the
/// place of the page; if not, WebKit shows its own text. Set it right after building the window, on
/// the main thread, so that no failure comes before.
pub fn on_page_failure(
    win: &tauri::WebviewWindow,
    failed: impl Fn(&WebView, &str, &glib::Error) -> bool + Send + 'static,
) -> tauri::Result<()> {
    win.with_webview(move |webview| {
        // Without a handler of its own, a bad certificate comes through here too.
        webview.inner().connect_load_failed(move |view, _, address, error| {
            !is_stopped(error) && failed(view, address, error)
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_load_is_not_a_failure() {
        let error = |stopped: bool, e: glib::Error| assert_eq!(is_stopped(&e), stopped, "{e:?}");
        error(true, glib::Error::new(NetworkError::Cancelled, "x"));
        error(true, glib::Error::new(PolicyError::FrameLoadInterruptedByPolicyChange, "x"));
        error(true, glib::Error::new(PluginError::WillHandleLoad, "x"));
        error(false, glib::Error::new(NetworkError::Failed, "x"));
        error(false, glib::Error::new(NetworkError::Transport, "x"));
        error(false, glib::Error::new(webkit2gtk::gio::ResolverError::NotFound, "x"));
        error(false, glib::Error::new(webkit2gtk::gio::IOErrorEnum::ConnectionRefused, "x"));
    }
}
