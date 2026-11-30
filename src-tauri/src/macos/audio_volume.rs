//! Input (microphone) volume of the default input device, via the CoreAudio
//! HAL (`AudioObjectGetPropertyData` / `AudioObjectSetPropertyData`).
//!
//! The built-in microphone usually exposes volume per channel (elements 1, 2)
//! rather than on the main element (0), so both are tried.

use std::ffi::c_void;
use std::mem::size_of;

#[repr(C)]
struct PropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

const fn fourcc(s: &[u8; 4]) -> u32 {
    ((s[0] as u32) << 24) | ((s[1] as u32) << 16) | ((s[2] as u32) << 8) | s[3] as u32
}

const SYSTEM_OBJECT: u32 = 1;
const DEFAULT_INPUT_DEVICE: u32 = fourcc(b"dIn ");
const SCOPE_GLOBAL: u32 = fourcc(b"glob");
const SCOPE_INPUT: u32 = fourcc(b"inpt");
const VOLUME_SCALAR: u32 = fourcc(b"volm");

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        data_size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn AudioObjectSetPropertyData(
        object: u32,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        data_size: u32,
        data: *const c_void,
    ) -> i32;
    fn AudioObjectHasProperty(object: u32, address: *const PropertyAddress) -> u8;
}

/// CoreAudio ID of the current default input device (cheap: one HAL property read).
pub fn default_input_device_id() -> Option<u32> {
    let addr = PropertyAddress { selector: DEFAULT_INPUT_DEVICE, scope: SCOPE_GLOBAL, element: 0 };
    let mut id = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: out-parameter sized for an AudioObjectID.
    let rc = unsafe { AudioObjectGetPropertyData(SYSTEM_OBJECT, &addr, 0, std::ptr::null(), &mut size, &mut id as *mut u32 as *mut c_void) };
    (rc == 0 && id != 0).then_some(id)
}

/// Elements that carry an input volume on this device.
fn volume_elements(device: u32) -> Vec<u32> {
    let has = |element: u32| {
        let addr = PropertyAddress { selector: VOLUME_SCALAR, scope: SCOPE_INPUT, element };
        unsafe { AudioObjectHasProperty(device, &addr) != 0 }
    };
    if has(0) {
        vec![0]
    } else {
        (1..=2).filter(|&e| has(e)).collect()
    }
}

/// Current input volume, 0.0–1.0 (average across channels), if adjustable.
pub fn input_volume() -> Option<f32> {
    let device = default_input_device_id()?;
    let values: Vec<f32> = volume_elements(device)
        .into_iter()
        .filter_map(|element| {
            let addr = PropertyAddress { selector: VOLUME_SCALAR, scope: SCOPE_INPUT, element };
            let mut v = 0f32;
            let mut size = size_of::<f32>() as u32;
            // SAFETY: out-parameter sized for a Float32.
            let rc = unsafe { AudioObjectGetPropertyData(device, &addr, 0, std::ptr::null(), &mut size, &mut v as *mut f32 as *mut c_void) };
            (rc == 0).then_some(v)
        })
        .collect();
    (!values.is_empty()).then(|| values.iter().sum::<f32>() / values.len() as f32)
}

/// Sets the input volume (0.0–1.0) on every channel of the default input device.
pub fn set_input_volume(volume: f32) -> Result<(), String> {
    let device = default_input_device_id().ok_or("No input device")?;
    let elements = volume_elements(device);
    if elements.is_empty() {
        return Err("This microphone's volume can't be changed".into());
    }
    let v = volume.clamp(0.0, 1.0);
    for element in elements {
        let addr = PropertyAddress { selector: VOLUME_SCALAR, scope: SCOPE_INPUT, element };
        // SAFETY: in-parameter is a Float32.
        let rc = unsafe { AudioObjectSetPropertyData(device, &addr, 0, std::ptr::null(), size_of::<f32>() as u32, &v as *const f32 as *const c_void) };
        if rc != 0 {
            return Err(format!("CoreAudio error {rc} while setting input volume"));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Output mute ("mute music while dictating")
// ---------------------------------------------------------------------------

const DEFAULT_OUTPUT_DEVICE: u32 = fourcc(b"dOut");
const SCOPE_OUTPUT: u32 = fourcc(b"outp");
const MUTE: u32 = fourcc(b"mute");
/// kAudioDevicePropertyDeviceIsRunningSomewhere: some process is playing audio.
const RUNNING_SOMEWHERE: u32 = fourcc(b"gone");

fn default_output_device() -> Option<u32> {
    let addr = PropertyAddress { selector: DEFAULT_OUTPUT_DEVICE, scope: SCOPE_GLOBAL, element: 0 };
    let mut id = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: out-parameter sized for an AudioObjectID.
    let rc = unsafe { AudioObjectGetPropertyData(SYSTEM_OBJECT, &addr, 0, std::ptr::null(), &mut size, &mut id as *mut u32 as *mut c_void) };
    (rc == 0 && id != 0).then_some(id)
}

fn get_u32(device: u32, selector: u32, scope: u32) -> Option<u32> {
    let addr = PropertyAddress { selector, scope, element: 0 };
    // SAFETY: plain property read into a u32.
    unsafe {
        if AudioObjectHasProperty(device, &addr) == 0 {
            return None;
        }
        let mut v = 0u32;
        let mut size = size_of::<u32>() as u32;
        let rc = AudioObjectGetPropertyData(device, &addr, 0, std::ptr::null(), &mut size, &mut v as *mut u32 as *mut c_void);
        (rc == 0).then_some(v)
    }
}

fn set_u32(device: u32, selector: u32, scope: u32, v: u32) -> bool {
    let addr = PropertyAddress { selector, scope, element: 0 };
    // SAFETY: plain property write of a u32.
    unsafe { AudioObjectSetPropertyData(device, &addr, 0, std::ptr::null(), size_of::<u32>() as u32, &v as *const u32 as *const c_void) == 0 }
}

/// Mutes the speakers if something is playing and they aren't muted yet.
/// Returns the device ID to unmute later, or None if nothing was changed.
pub fn mute_output_if_playing() -> Option<u32> {
    let device = default_output_device()?;
    let playing = get_u32(device, RUNNING_SOMEWHERE, SCOPE_GLOBAL)? != 0;
    let muted = get_u32(device, MUTE, SCOPE_OUTPUT)? != 0;
    (playing && !muted && set_u32(device, MUTE, SCOPE_OUTPUT, 1)).then_some(device)
}

/// Undoes `mute_output_if_playing`.
pub fn unmute_output(device: u32) {
    set_u32(device, MUTE, SCOPE_OUTPUT, 0);
}
