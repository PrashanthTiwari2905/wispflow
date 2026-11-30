//! Hold-**Fn**-to-talk, like Wispr Flow.
//!
//! The Fn key never reaches `RegisterEventHotKey` (the global-shortcut plugin),
//! so it is read from a listen-only Core Graphics event tap on its own thread.
//! The tap only receives `flagsChanged` and `keyDown` events, so it costs
//! nothing measurable; the thread sleeps in its run loop between events.
//!
//! * Fn down → `on_fn(true)`, Fn up → `on_fn(false)`.
//! * A key pressed while Fn is held (Fn+arrow, Fn+F5 …) means Fn was used as a
//!   modifier, not to dictate: `on_chord()` lets the controller cancel quietly.
//!
//! Needs the Input Monitoring permission (System Preferences → Security &
//! Privacy → Input Monitoring); without it the tap can't be created.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

type CFMachPortRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFRunLoopRef = *mut c_void;
type CGEventRef = *mut c_void;
type CGEventTapProxy = *mut c_void;
type CFStringRef = *const c_void;

const K_CG_SESSION_EVENT_TAP: u32 = 1;
const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
const K_CG_EVENT_TAP_OPTION_LISTEN_ONLY: u32 = 1;
const K_CG_EVENT_KEY_DOWN: u32 = 10;
const K_CG_EVENT_FLAGS_CHANGED: u32 = 12;
const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;
const K_CG_EVENT_FLAG_SECONDARY_FN: u64 = 0x0080_0000;
/// ⌘ ⌥ ⌃ ⇧: Fn together with these is a shortcut, not dictation.
const OTHER_MODIFIERS: u64 = 0x0010_0000 | 0x0008_0000 | 0x0004_0000 | 0x0002_0000;

type TapCallback = extern "C" fn(CGEventTapProxy, u32, CGEventRef, *mut c_void) -> CGEventRef;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, callback: TapCallback, user_info: *mut c_void) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetFlags(event: CGEventRef) -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFMachPortCreateRunLoopSource(alloc: *const c_void, port: CFMachPortRef, order: isize) -> CFRunLoopSourceRef;
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFRunLoopRun();
    static kCFRunLoopCommonModes: CFStringRef;
}

pub struct Handlers {
    pub on_fn: Box<dyn Fn(bool) + Send + Sync>,
    pub on_chord: Box<dyn Fn() + Send + Sync>,
}

static HANDLERS: OnceLock<Handlers> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static FN_DOWN: AtomicBool = AtomicBool::new(false);
/// The tap itself, for re-enabling after macOS disables it on a timeout.
static TAP: OnceLock<usize> = OnceLock::new();

extern "C" fn callback(_proxy: CGEventTapProxy, kind: u32, event: CGEventRef, _info: *mut c_void) -> CGEventRef {
    if kind == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT || kind == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT {
        if let Some(&tap) = TAP.get() {
            // SAFETY: the tap lives for the whole process.
            unsafe { CGEventTapEnable(tap as CFMachPortRef, true) };
        }
        return event;
    }
    if !ENABLED.load(Ordering::Relaxed) {
        return event;
    }
    let Some(h) = HANDLERS.get() else { return event };
    // SAFETY: valid event for the duration of the callback.
    let flags = unsafe { CGEventGetFlags(event) };
    match kind {
        K_CG_EVENT_FLAGS_CHANGED => {
            let down = flags & K_CG_EVENT_FLAG_SECONDARY_FN != 0 && flags & OTHER_MODIFIERS == 0;
            if down != FN_DOWN.swap(down, Ordering::Relaxed) {
                (h.on_fn)(down);
            }
        }
        K_CG_EVENT_KEY_DOWN if FN_DOWN.load(Ordering::Relaxed) => (h.on_chord)(),
        _ => {}
    }
    event // listen-only: events are never modified or swallowed
}

/// Turns Fn dictation on or off. Starts the tap thread on first use.
/// Returns false if the tap could not be created (Input Monitoring not granted).
pub fn set_enabled(on: bool, handlers: impl FnOnce() -> Handlers) -> bool {
    ENABLED.store(on, Ordering::Relaxed);
    if !on || STARTED.load(Ordering::Relaxed) {
        return true;
    }
    let _ = HANDLERS.set(handlers());
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("wispflow-fnkey".into()).spawn(move || {
        let mask = (1u64 << K_CG_EVENT_FLAGS_CHANGED) | (1u64 << K_CG_EVENT_KEY_DOWN);
        // SAFETY: plain C calls; the tap and run-loop source live until the process exits.
        unsafe {
            let tap = CGEventTapCreate(K_CG_SESSION_EVENT_TAP, K_CG_HEAD_INSERT_EVENT_TAP, K_CG_EVENT_TAP_OPTION_LISTEN_ONLY, mask, callback, std::ptr::null_mut());
            if tap.is_null() {
                let _ = tx.send(false);
                return;
            }
            let _ = TAP.set(tap as usize);
            let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
            CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);
            let _ = tx.send(true);
            CFRunLoopRun();
        }
    });
    let ok = spawned.is_ok() && rx.recv().unwrap_or(false);
    STARTED.store(ok, Ordering::Relaxed);
    if !ok {
        ENABLED.store(false, Ordering::Relaxed);
    }
    ok
}
