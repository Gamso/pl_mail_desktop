//! Asks WebView2 to keep a small footprint while the mail window is in the tray.
//!
//! The page stays loaded and keeps running, so the window comes back at once and where it was:
//! WebView2 only drops its caches and lets Windows page the rest out.

use tauri::WebviewWindow;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    ICoreWebView2_19,
};
use windows_core::Interface;

/// `low` when the window leaves the screen, back to normal when it is shown again.
pub fn keep_low(window: &WebviewWindow, low: bool) {
    let _ = window.with_webview(move |webview| {
        let level = if low {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        let result = (|| unsafe {
            webview
                .controller()
                .CoreWebView2()?
                .cast::<ICoreWebView2_19>()?
                .SetMemoryUsageTargetLevel(level)
        })();
        // An older WebView2 does not know this setting: it simply uses more memory.
        if let Err(e) = result {
            log::debug!("could not set the memory level: {e}");
        }
    });
}
