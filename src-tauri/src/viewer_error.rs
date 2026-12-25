//! What a viewer window shows when its page does not open: no connection, or a site that is down.
//! The browser's own error page is technical, in the system's language and without a way back.

use crate::skip_times::ErrorLabels;

/// Any text as the content of an element or of a quoted attribute.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The page, which tries again by itself when the connection is back. `None` for an address that
/// is not a site's, or before the app has handed over its words.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn page(address: &str, labels: &ErrorLabels) -> Option<String> {
    let url = url::Url::parse(address).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let host = url.host_str()?.trim_start_matches("www.");
    if labels.title.is_empty() {
        return None;
    }
    Some(
        include_str!("viewer_error.html")
            .replace("__TITLE__", &escaped(&labels.title.replace("{site}", host)))
            .replace("__TEXT__", &escaped(&labels.text))
            .replace("__RETRY__", &escaped(&labels.retry))
            .replace("__URL__", &escaped(url.as_str())),
    )
}

/// Must be there before the first navigation. Only the page of the window counts, not its frames.
#[cfg(windows)]
pub fn show_on_failure(win: &tauri::WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{take_pwstr, NavigationCompletedEventHandler};
    use windows::core::{BOOL, HSTRING, PWSTR};

    // A page that answers with an error (403 of Cloudflare, 404) is the site's to show, and a
    // cancelled navigation leaves the page that was there.
    const NO_ANSWER: [COREWEBVIEW2_WEB_ERROR_STATUS; 8] = [
        COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE,
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT,
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED,
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET,
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED,
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT,
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED,
        COREWEBVIEW2_WEB_ERROR_STATUS_REDIRECT_FAILED,
    ];

    let done = win.with_webview(|webview| {
        let handler = NavigationCompletedEventHandler::create(Box::new(|core, args| {
            let (Some(core), Some(args)) = (core, args) else {
                return Ok(());
            };
            let mut ok = BOOL::default();
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
            let mut address = PWSTR::null();
            // SAFETY: both are the event's own, alive during the call, on the window's thread.
            unsafe {
                args.IsSuccess(&mut ok)?;
                args.WebErrorStatus(&mut status)?;
                if ok.as_bool() || !NO_ANSWER.contains(&status) {
                    return Ok(());
                }
                core.Source(&mut address)?;
                let address = take_pwstr(address);
                if let Some(html) = crate::skip_times::error_labels().and_then(|l| page(&address, &l)) {
                    core.NavigateToString(&HSTRING::from(html))?;
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        // SAFETY: on the main thread, where `with_webview` runs this.
        let added = unsafe {
            webview.controller().CoreWebView2().and_then(|core| core.add_NavigationCompleted(&handler, &mut token))
        };
        if let Err(e) = added {
            crate::file_log::warn(&format!("viewer error page not set: {e}"));
        }
    });
    if let Err(e) = done {
        crate::file_log::warn(&format!("viewer error page not set: {e}"));
    }
}

/// The page takes the address of the one that failed, so that reloading the window tries it again
/// too. Set it while the window is being built: on Linux it is already on its way to the page.
#[cfg(target_os = "linux")]
pub fn show_on_failure(win: &tauri::WebviewWindow) {
    use webkit2gtk::WebViewExt;

    let done = crate::page_failure::on_page_failure(win, |view, address, _| {
        let Some(html) = crate::skip_times::error_labels().and_then(|l| page(address, &l)) else {
            return false;
        };
        view.load_alternate_html(&html, address, None);
        true
    });
    if let Err(e) = done {
        crate::file_log::warn(&format!("viewer error page not set: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels() -> ErrorLabels {
        ErrorLabels { title: "{site} no responde".into(), text: "a < b".into(), retry: "Otra vez".into() }
    }

    #[test]
    fn names_the_site_and_goes_back_to_the_same_page() {
        let html = page("https://www.site.example/ver/x-1?a=1&b=2", &labels()).unwrap();
        assert!(html.contains("site.example no responde"));
        assert!(html.contains(r#"href="https://www.site.example/ver/x-1?a=1&amp;b=2""#));
        assert!(html.contains("a &lt; b") && html.contains("Otra vez"));
        assert!(["__TITLE__", "__TEXT__", "__RETRY__", "__URL__"].iter().all(|gap| !html.contains(gap)));
    }

    #[test]
    fn an_address_cannot_write_in_the_page() {
        let html = page("https://site.example/\"><script>x</script>", &labels()).unwrap();
        assert!(!html.contains("<script>x") && !html.contains("/\">"));
    }

    #[test]
    fn the_veil_of_the_opening_does_not_stay_over_it() {
        assert!(page("https://site.example/", &labels()).unwrap().contains("window.__aotUnveil()"));
        assert!(crate::clean_player::GUARD_SCRIPT.contains("window.__aotUnveil="), "the name the page calls");
    }

    #[test]
    fn nothing_to_show_without_words_or_a_site() {
        assert_eq!(page("https://site.example/", &ErrorLabels::default()), None);
        assert_eq!(page("about:blank", &labels()), None);
        assert_eq!(page("data:text/html,x", &labels()), None);
    }
}
