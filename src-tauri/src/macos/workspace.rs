//! Frontmost application and permission status.

use std::ffi::c_void;

use core_foundation_sys::base::CFTypeRef;
use core_foundation_sys::dictionary::{
    kCFTypeDictionaryKeyCallBacks, kCFTypeDictionaryValueCallBacks, CFDictionaryCreate, CFDictionaryRef,
};
use core_foundation_sys::number::kCFBooleanTrue;
use core_foundation_sys::string::CFStringRef;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use serde::Serialize;

use super::{cf, objc};

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
    static kAXTrustedCheckOptionPrompt: CFStringRef;
}

#[derive(Clone, Debug, Serialize)]
pub struct FrontApp {
    pub name: String,
    pub pid: i32,
    /// e.g. "com.tinyspeck.slackmacgap" (empty if the app has none).
    pub bundle_id: String,
}

/// The app that currently has keyboard focus.
pub fn frontmost_app() -> Option<FrontApp> {
    objc::autoreleasepool(|_| unsafe {
        let ws: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: Option<Retained<AnyObject>> = msg_send![&*ws, frontmostApplication];
        let app = app?;
        let pid: i32 = msg_send![&*app, processIdentifier];
        let name: Option<Retained<AnyObject>> = msg_send![&*app, localizedName];
        let bundle: Option<Retained<AnyObject>> = msg_send![&*app, bundleIdentifier];
        Some(FrontApp {
            name: name.map(|n| objc::to_string(&n)).unwrap_or_default(),
            pid,
            bundle_id: bundle.map(|b| objc::to_string(&b)).unwrap_or_default(),
        })
    })
}

pub fn accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Shows the system "allow Accessibility" prompt if not yet trusted.
pub fn request_accessibility() -> bool {
    // SAFETY: builds a 1-entry CFDictionary {kAXTrustedCheckOptionPrompt: true}.
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt as *const c_void];
        let vals = [kCFBooleanTrue as *const c_void];
        let dict = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            vals.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        );
        let owned = cf::Owned::from_create(dict as CFTypeRef);
        let trusted = AXIsProcessTrustedWithOptions(dict) != 0;
        drop(owned);
        trusted
    }
}

/// AVCaptureDevice authorization for audio: "authorized" | "denied" | "restricted" | "notDetermined".
pub fn microphone_status() -> &'static str {
    objc::autoreleasepool(|_| {
        let Some(media) = objc::ns_string("soun") else { return "unknown" }; // AVMediaTypeAudio
        // SAFETY: class method taking an NSString, returning NSInteger.
        let status: isize = unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: &*media] };
        match status {
            0 => "notDetermined",
            1 => "restricted",
            2 => "denied",
            3 => "authorized",
            _ => "unknown",
        }
    })
}
