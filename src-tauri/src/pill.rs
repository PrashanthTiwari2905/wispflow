//! The floating pill: a small borderless, transparent, always-on-top window.
//!
//! It must never take keyboard focus, otherwise the transcript would be pasted
//! into Wispflow instead of the app the user was typing in. So:
//!   * it ignores mouse events (clicks fall through to the app underneath), and
//!   * it is shown with `orderFrontRegardless`, which puts it on screen without
//!     making it the key window or activating Wispflow.

use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewWindow};

pub const LABEL: &str = "pill";
// Room for the live-caption bubble above the pill. Transparent areas are
// invisible and click-through, so the larger window never gets in the way.
const WIDTH: f64 = 560.0;
const HEIGHT: f64 = 150.0;
const BOTTOM_MARGIN: f64 = 96.0;

pub fn configure(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.set_ignore_cursor_events(true);
        let _ = win.set_size(LogicalSize::new(WIDTH, HEIGHT));
    }
}

pub fn show(app: &AppHandle) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    place_bottom_center(&win);
    let _ = app.run_on_main_thread(move || order_front_without_focus(&win));
}

pub fn hide(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
    }
}

fn place_bottom_center(win: &WebviewWindow) {
    // Prefer the screen the pill was last on, fall back to the primary screen.
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());
    let Some(m) = monitor else { return };
    let scale = m.scale_factor();
    let size = m.size().to_logical::<f64>(scale);
    let origin = m.position().to_logical::<f64>(scale);
    let x = origin.x + (size.width - WIDTH) / 2.0;
    let y = origin.y + size.height - HEIGHT - BOTTOM_MARGIN;
    let _ = win.set_position(LogicalPosition::new(x, y));
}

#[cfg(target_os = "macos")]
fn order_front_without_focus(win: &WebviewWindow) {
    use objc2::{msg_send, runtime::AnyObject};
    match win.ns_window() {
        Ok(ptr) if !ptr.is_null() => unsafe {
            // SAFETY: Tauri hands us a live NSWindow*, and we are on the main thread.
            let ns_window = &*(ptr as *mut AnyObject);
            let _: () = msg_send![ns_window, orderFrontRegardless];
        },
        _ => {
            let _ = win.show();
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn order_front_without_focus(win: &WebviewWindow) {
    let _ = win.show();
}
