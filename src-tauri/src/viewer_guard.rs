//! What a scraped page in a viewer window may ask of the computer: it may play its video, and
//! little else.

/// Refuses camera, microphone, location, notifications, clipboard and the rest without asking.
/// Autoplay stays as it is: the player needs it.
#[cfg(windows)]
pub fn deny_permissions(win: &tauri::WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY, COREWEBVIEW2_PERMISSION_STATE_DENY,
    };
    use webview2_com::PermissionRequestedEventHandler;

    let done = win.with_webview(|webview| {
        let handler = PermissionRequestedEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args {
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                // SAFETY: `args` is the event's own, alive during the call.
                unsafe {
                    args.PermissionKind(&mut kind)?;
                    if kind != COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY {
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    }
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        // SAFETY: on the main thread, where `with_webview` runs this.
        let added = unsafe {
            webview.controller().CoreWebView2().and_then(|core| core.add_PermissionRequested(&handler, &mut token))
        };
        if let Err(e) = added {
            crate::file_log::warn(&format!("viewer permissions not guarded: {e}"));
        }
    });
    if let Err(e) = done {
        crate::file_log::warn(&format!("viewer permissions not guarded: {e}"));
    }
}

#[cfg(not(windows))]
pub fn deny_permissions(_win: &tauri::WebviewWindow) {}
