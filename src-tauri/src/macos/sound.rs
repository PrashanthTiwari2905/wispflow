//! Short system sounds (NSSound) for start / stop feedback.

use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

use super::objc;

/// Plays a built-in macOS sound by name ("Tink", "Pop", "Morse" …) at `volume` (0–1).
/// NSSound caches named sounds, so repeated calls don't reload the file.
pub fn play(name: &str, volume: f32) {
    objc::autoreleasepool(|_| {
        let Some(ns_name) = objc::ns_string(name) else { return };
        // SAFETY: +soundNamed: returns a shared, cached NSSound or nil.
        unsafe {
            let sound: *mut AnyObject = msg_send![class!(NSSound), soundNamed: &*ns_name];
            if sound.is_null() {
                return;
            }
            let sound = &*sound;
            let _: () = msg_send![sound, stop]; // restart if still playing
            let _: () = msg_send![sound, setVolume: volume];
            let _: bool = msg_send![sound, play];
        }
    });
}
