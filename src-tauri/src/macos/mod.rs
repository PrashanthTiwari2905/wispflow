//! Thin, safe wrappers over the native macOS APIs Wispflow uses directly.
//!
//! | module       | frameworks                         | purpose                                   |
//! |--------------|------------------------------------|-------------------------------------------|
//! | `audio_volume` | CoreAudio HAL                   | mic input volume, speaker mute            |
//! | `cf`         | CoreFoundation                     | CFString / CFNumber / CFDictionary helpers |
//! | `objc`       | Foundation (Objective-C runtime)   | NSString helpers, autorelease pools        |
//! | `pasteboard` | AppKit (NSPasteboard)              | save / set / restore the clipboard         |
//! | `input`      | CoreGraphics, ApplicationServices  | synthetic ⌘V, Accessibility text insertion |
//! | `workspace`  | AppKit, AVFoundation, AX           | frontmost app, permission status           |
//! | `system`     | Mach kernel, libproc, sysctl       | CPU / memory / process usage               |
//! | `gpu`        | IOKit, Metal                       | best-effort GPU information                |
//! | `fnkey`      | CoreGraphics event tap             | hold-Fn-to-talk                            |
//! | `sound`      | AppKit (NSSound)                   | start / stop sounds                        |

pub mod audio_volume;
pub mod cf;
pub mod fnkey;
pub mod gpu;
pub mod input;
pub mod objc;
pub mod pasteboard;
pub mod sound;
pub mod system;
pub mod workspace;
