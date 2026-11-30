//! Text insertion into other apps.
//!
//! * `post_paste` synthesises ⌘V with Core Graphics events (needs Accessibility).
//! * `ax_insert_text` sets `AXSelectedText` on the focused UI element, which
//!   replaces the selection / inserts at the caret in apps that support it.

use std::ffi::c_void;

use core_foundation_sys::base::{CFRelease, CFTypeRef};
use core_foundation_sys::string::CFStringRef;

use super::cf;

type CGEventRef = *mut c_void;
type CGEventSourceRef = *mut c_void;
type AXUIElementRef = *mut c_void;

const K_CG_EVENT_SOURCE_STATE_HID: i32 = 1;
const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_EVENT_FLAG_COMMAND: u64 = 1 << 20;
const KVK_ANSI_V: u16 = 9;
const KVK_DELETE: u16 = 51;
const K_AX_ERROR_SUCCESS: i32 = 0;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn CGEventSourceCreate(state: i32) -> CGEventSourceRef;
    fn CGEventCreateKeyboardEvent(source: CGEventSourceRef, key: u16, down: bool) -> CGEventRef;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventPost(tap: u32, event: CGEventRef);
    fn CGEventSourceFlagsState(state: i32) -> u64;

    fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(el: AXUIElementRef, attr: CFStringRef, out: *mut CFTypeRef) -> i32;
    fn AXUIElementSetAttributeValue(el: AXUIElementRef, attr: CFStringRef, value: CFTypeRef) -> i32;
}

/// Waits (up to `timeout`) until ⌘ ⌥ ⌃ ⇧ are physically released, so a synthetic
/// ⌘V isn't merged with keys the user is still holding from a shortcut.
pub fn wait_modifiers_released(timeout: std::time::Duration) {
    const MODS: u64 = 0x0010_0000 | 0x0008_0000 | 0x0004_0000 | 0x0002_0000;
    let t0 = std::time::Instant::now();
    // SAFETY: reads the global HID modifier state.
    while unsafe { CGEventSourceFlagsState(K_CG_EVENT_SOURCE_STATE_HID) } & MODS != 0 && t0.elapsed() < timeout {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

/// Posts ⌘V (key down + key up) to the frontmost app.
pub fn post_paste() -> bool {
    // SAFETY: CG event objects are created, posted and released here.
    unsafe {
        let src = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_HID);
        let down = CGEventCreateKeyboardEvent(src, KVK_ANSI_V, true);
        let up = CGEventCreateKeyboardEvent(src, KVK_ANSI_V, false);
        if down.is_null() || up.is_null() {
            return false;
        }
        CGEventSetFlags(down, K_CG_EVENT_FLAG_COMMAND);
        CGEventSetFlags(up, K_CG_EVENT_FLAG_COMMAND);
        CGEventPost(K_CG_HID_EVENT_TAP, down);
        CGEventPost(K_CG_HID_EVENT_TAP, up);
        CFRelease(down as CFTypeRef);
        CFRelease(up as CFTypeRef);
        if !src.is_null() {
            CFRelease(src as CFTypeRef);
        }
        true
    }
}

/// Presses Delete (backspace) `n` times in the frontmost app, e.g. to remove
/// a phrase the user retracted with "scratch that".
pub fn post_backspaces(n: usize) -> bool {
    // SAFETY: as in `post_paste`.
    unsafe {
        let src = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_HID);
        for i in 0..n.min(2000) {
            let down = CGEventCreateKeyboardEvent(src, KVK_DELETE, true);
            let up = CGEventCreateKeyboardEvent(src, KVK_DELETE, false);
            if down.is_null() || up.is_null() {
                return false;
            }
            // No modifiers, even if the user is still holding the shortcut's ⌥.
            CGEventSetFlags(down, 0);
            CGEventSetFlags(up, 0);
            CGEventPost(K_CG_HID_EVENT_TAP, down);
            CGEventPost(K_CG_HID_EVENT_TAP, up);
            CFRelease(down as CFTypeRef);
            CFRelease(up as CFTypeRef);
            // Let slower apps (Electron, browsers) keep up.
            if i % 10 == 9 {
                std::thread::sleep(std::time::Duration::from_millis(4));
            }
        }
        if !src.is_null() {
            CFRelease(src as CFTypeRef);
        }
        true
    }
}

/// Inserts text at the caret of the focused element via the Accessibility API.
pub fn ax_insert_text(text: &str) -> Result<(), String> {
    // SAFETY: AX objects are released via `cf::Owned`.
    unsafe {
        let system = cf::Owned::from_create(AXUIElementCreateSystemWide() as CFTypeRef)
            .ok_or("AXUIElementCreateSystemWide failed")?;
        let focused_attr = cf::string("AXFocusedUIElement");
        let mut focused: CFTypeRef = std::ptr::null();
        let err = AXUIElementCopyAttributeValue(
            system.as_ptr() as AXUIElementRef,
            focused_attr.as_ptr() as CFStringRef,
            &mut focused,
        );
        let focused = cf::Owned::from_create(focused)
            .ok_or_else(|| format!("no focused text element (AXError {err})"))?;
        let value = cf::string(text);
        let attr = cf::string("AXSelectedText");
        let err = AXUIElementSetAttributeValue(
            focused.as_ptr() as AXUIElementRef,
            attr.as_ptr() as CFStringRef,
            value.as_ptr(),
        );
        if err == K_AX_ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("focused element rejected text (AXError {err})"))
        }
    }
}
