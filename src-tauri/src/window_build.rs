//! Building a window without hanging the app.
//!
//! Creating a WebView2 waits, on the main thread, for WebView2's own processes. Windows can run
//! what the main thread has queued while that thread is still answering a message *sent* by one of
//! those processes (the window changes size, goes full screen or takes the focus): the sender waits
//! for the answer, the build waits for the sender, and the app hangs for good. So a build that
//! finds itself in there is put off until the main thread is free.

use anyhow::{anyhow, Result};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};
use tauri::{AppHandle, WebviewWindow};

/// A build normally takes a tenth of a second; the interface never waits longer than this for one.
const TIMEOUT: Duration = Duration::from_secs(20);
const RETRY_AFTER: Duration = Duration::from_millis(15);

/// Runs `build` on the main thread (a window has to be built on the thread of the event loop) and
/// waits for it, at most `TIMEOUT`: a build that hangs all the same must not hold its caller.
/// Never call it from the main thread.
pub fn build_window<F>(app: &AppHandle, build: F) -> Result<WebviewWindow>
where
    F: FnOnce() -> Result<WebviewWindow> + Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel();
    let run = Box::new(move || {
        // Whoever asked may have given up meanwhile: a window nobody holds would stay there hidden.
        if let Err(std::sync::mpsc::SendError(Ok(window))) = tx.send(build()) {
            let _ = window.destroy();
        }
    });
    post(app, Instant::now() + TIMEOUT, run).map_err(|e| anyhow!("failed to queue window build on main thread: {e}"))?;
    match rx.recv_timeout(TIMEOUT) {
        Ok(built) => built.map_err(|e| anyhow!("window build failed: {e}")),
        Err(RecvTimeoutError::Timeout) => {
            Err(anyhow!("window build timed out after {TIMEOUT:?} (main thread likely stuck)"))
        }
        Err(RecvTimeoutError::Disconnected) => Err(anyhow!("window build given up: the main thread was never free")),
    }
}

fn post(app: &AppHandle, until: Instant, run: Box<dyn FnOnce() + Send>) -> tauri::Result<()> {
    let again = app.clone();
    app.run_on_main_thread(move || {
        // Nobody waits for it any more.
        if Instant::now() >= until {
            return;
        }
        if !answering_another_process() {
            return run();
        }
        std::thread::spawn(move || {
            std::thread::sleep(RETRY_AFTER);
            let _ = post(&again, until, run);
        });
    })
}

/// Whether this thread is inside a message sent by another thread that is still waiting for the answer.
#[cfg(windows)]
fn answering_another_process() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{InSendMessageEx, ISMEX_REPLIED, ISMEX_SEND};
    // SAFETY: takes no pointer and only reads the state of the calling thread.
    let state = unsafe { InSendMessageEx(None) };
    state & (ISMEX_SEND | ISMEX_REPLIED) == ISMEX_SEND
}

#[cfg(not(windows))]
fn answering_another_process() -> bool {
    false
}
