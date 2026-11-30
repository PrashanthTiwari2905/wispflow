//! Objective-C helpers on top of `objc2`.

use std::ffi::{CStr, CString};
use std::os::raw::c_char;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

pub use objc2::rc::autoreleasepool;

/// Creates an autoreleased-then-retained NSString.
pub fn ns_string(s: &str) -> Option<Retained<AnyObject>> {
    // NSString can't hold interior NULs through this API; drop them.
    let c = CString::new(s.replace('\0', "")).ok()?;
    // SAFETY: valid NUL-terminated UTF-8 pointer.
    unsafe { msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()] }
}

/// Reads an NSString into Rust.
pub fn to_string(ns: &AnyObject) -> String {
    // SAFETY: `ns` is an NSString; UTF8String lives as long as the autorelease pool.
    unsafe {
        let p: *const c_char = msg_send![ns, UTF8String];
        if p.is_null() {
            String::new()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}
