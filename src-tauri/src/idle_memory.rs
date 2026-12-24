//! Gives memory back while nobody looks at the app.
//!
//! WebView2 keeps the pictures and pages it may need again: most of what the app takes. Told that
//! the memory is wanted elsewhere it lets go of them, and draws them again when the window is
//! used, which is noticed as little as it is because it only happens after a while away.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::{WebviewWindow, WindowEvent};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows::core::Interface;

/// Behind another window (the player, most of the time) for this long.
const AWAY: Duration = Duration::from_secs(30);
const MINIMIZED: Duration = Duration::from_secs(3);

pub fn watch(win: &WebviewWindow) {
    // Every change of focus is a new visit: a wait started in an older one does nothing.
    let visit = std::sync::Arc::new(AtomicU64::new(0));
    let window = win.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::Focused(true) => {
            visit.fetch_add(1, Ordering::SeqCst);
            set_level(&window, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, || true);
        }
        WindowEvent::Focused(false) => {
            let this = visit.fetch_add(1, Ordering::SeqCst) + 1;
            let (visit, window) = (visit.clone(), window.clone());
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(MINIMIZED).await;
                if !window.is_minimized().unwrap_or(false) {
                    tokio::time::sleep(AWAY - MINIMIZED).await;
                }
                let front = window.clone();
                set_level(&window, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, move || {
                    visit.load(Ordering::SeqCst) == this && !is_in_front(&front)
                });
            });
        }
        _ => {}
    });
}

/// Asked to Windows: the events also come when the focus only moves inside the window.
fn is_in_front(win: &WebviewWindow) -> bool {
    let front = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    win.hwnd().is_ok_and(|hwnd| hwnd.0 == front.0)
}

/// `still` is asked on the window's own thread, where the focus events arrive: asked earlier, the
/// window could come to the front in between and stay on low while in use. Runtimes older than
/// the setting go on as before.
fn set_level(
    win: &WebviewWindow,
    level: COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL,
    still: impl FnOnce() -> bool + Send + 'static,
) {
    let _ = win.with_webview(move |platform| unsafe {
        if !still() {
            return;
        }
        let _ = platform
            .controller()
            .CoreWebView2()
            .and_then(|core| core.cast::<ICoreWebView2_19>())
            .and_then(|core| core.SetMemoryUsageTargetLevel(level));
    });
}
