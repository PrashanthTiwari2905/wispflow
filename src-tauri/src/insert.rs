//! Puts transcribed text into the app the user is working in.

use std::time::Duration;

use crate::macos::{input, objc, pasteboard, workspace};
use crate::settings::InsertMethod;

/// How long the target app gets to read the clipboard before we restore it.
const PASTE_SETTLE: Duration = Duration::from_millis(300);

#[derive(Debug)]
pub enum Inserted {
    /// ⌘V posted with our text on the clipboard.
    Pasted,
    /// Inserted through the Accessibility API.
    Accessibility,
    /// Text left on the clipboard; the reason says why it wasn't inserted.
    Copied(String),
}

impl Inserted {
    pub fn code(&self) -> &'static str {
        match self {
            Inserted::Pasted => "pasted",
            Inserted::Accessibility => "inserted",
            Inserted::Copied(_) => "copied",
        }
    }
}

/// Puts text on the clipboard (no paste).
pub fn copy(text: &str) -> bool {
    objc::autoreleasepool(|_| pasteboard::set_text(text).is_some())
}

pub fn insert(text: &str, method: InsertMethod, restore_clipboard: bool) -> Inserted {
    objc::autoreleasepool(|_| insert_inner(text, method, restore_clipboard))
}

fn insert_inner(text: &str, method: InsertMethod, restore_clipboard: bool) -> Inserted {
    let copy_only = |reason: &str| {
        pasteboard::set_text(text);
        Inserted::Copied(reason.to_string())
    };

    if method == InsertMethod::Clipboard {
        return copy_only("Copied to the clipboard.");
    }
    // Synthetic key events and AX both require the Accessibility permission.
    if !workspace::accessibility_trusted() {
        return copy_only("Accessibility permission is needed to insert text. It's on the clipboard; press ⌘V.");
    }
    // Never paste into ourselves (e.g. dictation started from Wispflow's own window).
    let own_pid = std::process::id() as i32;
    if workspace::frontmost_app().map(|a| a.pid) == Some(own_pid) {
        return copy_only("Wispflow itself was focused, so the text was copied. Press ⌘V where you want it.");
    }

    if method == InsertMethod::Accessibility {
        match input::ax_insert_text(text) {
            Ok(()) => return Inserted::Accessibility,
            Err(e) => crate::wlog!("AX insert failed ({e}); falling back to paste"),
        }
    }

    let saved = if restore_clipboard { pasteboard::snapshot() } else { None };
    let Some(our_change) = pasteboard::set_text(text) else {
        return Inserted::Copied("Could not access the clipboard.".into());
    };
    if !input::post_paste() {
        return Inserted::Copied("Could not send ⌘V. The text is on the clipboard.".into());
    }
    std::thread::sleep(PASTE_SETTLE);
    // Restore only if nobody else changed the clipboard in the meantime.
    if let Some(saved) = saved {
        if pasteboard::change_count() == our_change {
            pasteboard::restore(saved);
        }
    }
    Inserted::Pasted
}
