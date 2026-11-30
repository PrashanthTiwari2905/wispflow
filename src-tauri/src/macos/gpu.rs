//! Best-effort GPU information.
//!
//! * Static device facts come from Metal (`MTLCreateSystemDefaultDevice`).
//! * Live utilisation comes from the IOAccelerator `PerformanceStatistics`
//!   dictionary in the IOKit registry. Its keys are driver-specific and not a
//!   stable public API, so anything missing is reported as unavailable.

use std::os::raw::c_char;

use core_foundation_sys::base::{kCFAllocatorDefault, CFAllocatorRef, CFTypeRef};
use core_foundation_sys::dictionary::CFDictionaryRef;
use core_foundation_sys::string::CFStringRef;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::msg_send;
use serde::Serialize;

use super::{cf, objc};

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOServiceMatching(name: *const c_char) -> CFDictionaryRef;
    fn IOServiceGetMatchingServices(main_port: u32, matching: CFDictionaryRef, existing: *mut u32) -> i32;
    fn IOIteratorNext(iterator: u32) -> u32;
    fn IORegistryEntryCreateCFProperty(entry: u32, key: CFStringRef, alloc: CFAllocatorRef, options: u32) -> CFTypeRef;
    fn IOObjectRelease(object: u32) -> i32;
}

#[link(name = "Metal", kind = "framework")]
extern "C" {
    fn MTLCreateSystemDefaultDevice() -> *mut AnyObject;
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuStatic {
    pub name: Option<String>,
    pub low_power: Option<bool>,
    pub unified_memory: Option<bool>,
    /// Metal's recommended working-set budget (shared system memory on this Mac).
    pub recommended_working_set_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuLive {
    pub utilization_percent: Option<f64>,
    pub in_use_memory_bytes: Option<u64>,
    /// Every numeric statistic the driver reported, for transparency.
    pub raw: Vec<(String, f64)>,
}

/// Queries Metal once. Loads the Metal driver into the process, so callers cache it.
pub fn device_info() -> GpuStatic {
    objc::autoreleasepool(|_| unsafe {
        // SAFETY: MTLCreateSystemDefaultDevice returns a +1 object (or null).
        let Some(dev) = Retained::<AnyObject>::from_raw(MTLCreateSystemDefaultDevice()) else {
            return GpuStatic::default();
        };
        let name: Option<Retained<AnyObject>> = msg_send![&*dev, name];
        let low_power: bool = msg_send![&*dev, isLowPower];
        let unified: bool = msg_send![&*dev, hasUnifiedMemory];
        let ws: u64 = msg_send![&*dev, recommendedMaxWorkingSetSize];
        GpuStatic {
            name: name.map(|n| objc::to_string(&n)),
            low_power: Some(low_power),
            unified_memory: Some(unified),
            recommended_working_set_bytes: (ws > 0).then_some(ws),
        }
    })
}

/// Reads `PerformanceStatistics` from the first IOAccelerator that has them.
pub fn live_stats() -> GpuLive {
    let mut out = GpuLive::default();
    // SAFETY: IOKit registry traversal; every object/iterator is released.
    unsafe {
        let matching = IOServiceMatching(b"IOAccelerator\0".as_ptr() as *const c_char);
        if matching.is_null() {
            return out;
        }
        let mut iter = 0u32;
        // Consumes `matching`.
        if IOServiceGetMatchingServices(0, matching, &mut iter) != 0 {
            return out;
        }
        let key = cf::string("PerformanceStatistics");
        loop {
            let entry = IOIteratorNext(iter);
            if entry == 0 {
                break;
            }
            let props = IORegistryEntryCreateCFProperty(entry, key.as_ptr() as CFStringRef, kCFAllocatorDefault, 0);
            IOObjectRelease(entry);
            let Some(props) = cf::Owned::from_create(props) else { continue };
            for (k, v) in cf::dictionary_entries(props.as_ptr() as CFDictionaryRef) {
                if let Some(n) = cf::number_f64(v) {
                    out.raw.push((k, n));
                }
            }
            if !out.raw.is_empty() {
                break;
            }
        }
        IOObjectRelease(iter);
    }
    out.raw.sort_by(|a, b| a.0.cmp(&b.0));
    let find = |names: &[&str]| out.raw.iter().find(|(k, _)| names.contains(&k.as_str())).map(|(_, v)| *v);
    out.utilization_percent = find(&["Device Utilization %", "GPU Activity(%)", "GPU Core Utilization"]);
    out.in_use_memory_bytes = find(&["inUseSysMemoryBytes", "In use system memory", "inUseSystemMemory", "inUseVidMemoryBytes", "vramUsedBytes"]).map(|v| v as u64);
    out
}
