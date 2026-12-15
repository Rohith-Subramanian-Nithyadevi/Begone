//! Keeping Begone light while its windows are out of sight.
//!
//! Each window is a WebView2 page, and a page keeps its memory while hidden.
//! When one goes out of sight, WebView2 is told to trim it; Begone's own
//! window is also paused, so its pages stop working until it's opened again.
//! The bar is only trimmed, not paused, so the key still brings it up at once.

use tauri::WebviewWindow;

/// Out of sight: trim the page's memory, and pause it if `pause`.
pub fn rest(w: &WebviewWindow, pause: bool) {
    apply(w, true, pause);
}

/// Back in sight: full memory again, page running. Call before showing.
pub fn wake(w: &WebviewWindow) {
    apply(w, false, false);
}

#[cfg(windows)]
fn apply(w: &WebviewWindow, resting: bool, pause: bool) {
    let label = w.label().to_string();
    let _ = w.with_webview(move |pv| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, ICoreWebView2_3, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use webview2_com::TrySuspendCompletedHandler;
        use windows::core::Interface;
        // SAFETY: plain WebView2 COM calls on the webview's own thread.
        unsafe {
            let ctrl = pv.controller();
            if resting {
                let _ = ctrl.SetIsVisible(false);
            }
            let Ok(core) = ctrl.CoreWebView2() else {
                return;
            };
            if let Ok(c) = core.cast::<ICoreWebView2_19>() {
                let level = if resting {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                };
                let _ = c.SetMemoryUsageTargetLevel(level);
            }
            if let Ok(c) = core.cast::<ICoreWebView2_3>() {
                if resting && pause {
                    let name = label.clone();
                    let done = TrySuspendCompletedHandler::create(Box::new(move |_, paused| {
                        crate::log_line(&format!("lean: {name} paused={paused}"));
                        Ok(())
                    }));
                    let _ = c.TrySuspend(&done);
                } else if !resting {
                    let _ = c.Resume();
                }
            }
            if !resting {
                let _ = ctrl.SetIsVisible(true);
            }
        }
        crate::log_line(&format!(
            "lean: {label} {}",
            if resting { "resting" } else { "awake" }
        ));
    });
}

#[cfg(not(windows))]
fn apply(_: &WebviewWindow, _: bool, _: bool) {}

/// Hand memory the process freed back to Windows, after a big list is built.
#[cfg(windows)]
pub fn trim() {
    use windows::Win32::System::Memory::{GetProcessHeap, HeapCompact, HEAP_FLAGS};
    // SAFETY: compacting the process's own default heap.
    unsafe {
        if let Ok(h) = GetProcessHeap() {
            HeapCompact(h, HEAP_FLAGS(0));
        }
    }
}

#[cfg(not(windows))]
pub fn trim() {}
