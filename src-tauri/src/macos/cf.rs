//! Core Foundation helpers (manual reference counting, kept local to this module).

use std::ffi::{c_void, CStr};
use std::os::raw::c_char;

use core_foundation_sys::base::{kCFAllocatorDefault, CFGetTypeID, CFRelease, CFTypeRef};
use core_foundation_sys::dictionary::{
    CFDictionaryGetCount, CFDictionaryGetKeysAndValues, CFDictionaryGetTypeID, CFDictionaryRef,
};
use core_foundation_sys::number::{kCFNumberFloat64Type, CFNumberGetTypeID, CFNumberGetValue, CFNumberRef};
use core_foundation_sys::string::{
    kCFStringEncodingUTF8, CFStringCreateWithBytes, CFStringGetCString, CFStringGetTypeID, CFStringRef,
};

/// An owned CF object, released on drop.
pub struct Owned(pub CFTypeRef);

impl Owned {
    /// Takes ownership of a +1 reference (from a *Create* / *Copy* function).
    pub fn from_create(ptr: CFTypeRef) -> Option<Self> {
        (!ptr.is_null()).then_some(Self(ptr))
    }
    pub fn as_ptr(&self) -> CFTypeRef {
        self.0
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: we hold exactly one reference.
        unsafe { CFRelease(self.0) }
    }
}

/// Creates an owned CFString from Rust text.
pub fn string(s: &str) -> Owned {
    // SAFETY: bytes/len describe a valid UTF-8 buffer.
    let ptr = unsafe {
        CFStringCreateWithBytes(kCFAllocatorDefault, s.as_ptr(), s.len() as _, kCFStringEncodingUTF8, 0)
    };
    Owned::from_create(ptr as CFTypeRef).expect("CFStringCreateWithBytes failed")
}

/// Converts any CFStringRef to a Rust String.
pub fn to_string(s: CFStringRef) -> Option<String> {
    if s.is_null() {
        return None;
    }
    let mut buf = [0 as c_char; 512];
    // SAFETY: buffer is valid for its length; CF writes a NUL-terminated string.
    let ok = unsafe { CFStringGetCString(s, buf.as_mut_ptr(), buf.len() as _, kCFStringEncodingUTF8) };
    if ok == 0 {
        return None;
    }
    // SAFETY: CF guarantees NUL termination on success.
    Some(unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned())
}

pub fn is_string(v: CFTypeRef) -> bool {
    !v.is_null() && unsafe { CFGetTypeID(v) == CFStringGetTypeID() }
}
pub fn is_number(v: CFTypeRef) -> bool {
    !v.is_null() && unsafe { CFGetTypeID(v) == CFNumberGetTypeID() }
}
pub fn is_dictionary(v: CFTypeRef) -> bool {
    !v.is_null() && unsafe { CFGetTypeID(v) == CFDictionaryGetTypeID() }
}

pub fn number_f64(v: CFTypeRef) -> Option<f64> {
    if !is_number(v) {
        return None;
    }
    let mut out = 0f64;
    // SAFETY: v is a CFNumber; out is a valid f64.
    let ok = unsafe { CFNumberGetValue(v as CFNumberRef, kCFNumberFloat64Type, &mut out as *mut f64 as *mut c_void) };
    ok.then_some(out)
}

/// All (key, value) pairs of a CFDictionary whose keys are strings. Values are borrowed.
pub fn dictionary_entries(dict: CFDictionaryRef) -> Vec<(String, CFTypeRef)> {
    if !is_dictionary(dict as CFTypeRef) {
        return Vec::new();
    }
    // SAFETY: dict is a CFDictionary; buffers are sized to its count.
    unsafe {
        let n = CFDictionaryGetCount(dict) as usize;
        let mut keys = vec![std::ptr::null::<c_void>(); n];
        let mut vals = vec![std::ptr::null::<c_void>(); n];
        CFDictionaryGetKeysAndValues(dict, keys.as_mut_ptr(), vals.as_mut_ptr());
        keys.into_iter()
            .zip(vals)
            .filter(|(k, _)| is_string(*k))
            .filter_map(|(k, v)| to_string(k as CFStringRef).map(|k| (k, v as CFTypeRef)))
            .collect()
    }
}
