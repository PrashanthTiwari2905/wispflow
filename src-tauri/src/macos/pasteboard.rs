//! NSPasteboard: save the user's clipboard, put our text on it, restore it afterwards.
//!
//! Every pasteboard item and every type it carries (text, RTF, images, file URLs…)
//! is copied, so restoring is lossless for ordinary clipboard content.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

use super::objc::ns_string;

/// The UTI behind `NSPasteboardTypeString`.
const UTF8_TEXT: &str = "public.utf8-plain-text";
/// Don't snapshot huge clipboards (e.g. a copied 4K image) on an 8 GB machine.
const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;

pub struct Snapshot {
    items: Vec<Vec<(Retained<AnyObject>, Retained<AnyObject>)>>, // (type, NSData) per item
}

fn general() -> Option<Retained<AnyObject>> {
    // SAFETY: class method returning an autoreleased singleton.
    unsafe { msg_send![class!(NSPasteboard), generalPasteboard] }
}

pub fn change_count() -> isize {
    general().map(|pb| unsafe { msg_send![&*pb, changeCount] }).unwrap_or(-1)
}

/// Copies the current clipboard. Returns None if it is empty or too large.
pub fn snapshot() -> Option<Snapshot> {
    let pb = general()?;
    let mut total = 0usize;
    let mut items = Vec::new();
    // SAFETY: standard NSPasteboard / NSArray / NSPasteboardItem messages.
    unsafe {
        let arr: Option<Retained<AnyObject>> = msg_send![&*pb, pasteboardItems];
        let arr = arr?;
        let n: usize = msg_send![&*arr, count];
        for i in 0..n {
            let item: Retained<AnyObject> = msg_send![&*arr, objectAtIndex: i];
            let types: Retained<AnyObject> = msg_send![&*item, types];
            let tn: usize = msg_send![&*types, count];
            let mut entries = Vec::with_capacity(tn);
            for j in 0..tn {
                let ty: Retained<AnyObject> = msg_send![&*types, objectAtIndex: j];
                let data: Option<Retained<AnyObject>> = msg_send![&*item, dataForType: &*ty];
                if let Some(data) = data {
                    let len: usize = msg_send![&*data, length];
                    total += len;
                    if total > MAX_SNAPSHOT_BYTES {
                        return None;
                    }
                    entries.push((ty, data));
                }
            }
            items.push(entries);
        }
    }
    (!items.is_empty()).then_some(Snapshot { items })
}

/// Replaces the clipboard with plain text. Returns the new change count.
pub fn set_text(text: &str) -> Option<isize> {
    let pb = general()?;
    let s = ns_string(text)?;
    let ty = ns_string(UTF8_TEXT)?;
    // SAFETY: standard NSPasteboard messages.
    unsafe {
        let _: isize = msg_send![&*pb, clearContents];
        let ok: bool = msg_send![&*pb, setString: &*s, forType: &*ty];
        ok.then(|| msg_send![&*pb, changeCount])
    }
}

pub fn restore(snapshot: Snapshot) {
    let Some(pb) = general() else { return };
    // SAFETY: rebuilding NSPasteboardItems from the saved (type, data) pairs.
    unsafe {
        let objects: Retained<AnyObject> = msg_send![class!(NSMutableArray), new];
        for entries in &snapshot.items {
            let item: Retained<AnyObject> = msg_send![class!(NSPasteboardItem), new];
            for (ty, data) in entries {
                let _: bool = msg_send![&*item, setData: &**data, forType: &**ty];
            }
            let _: () = msg_send![&*objects, addObject: &*item];
        }
        let _: isize = msg_send![&*pb, clearContents];
        let _: bool = msg_send![&*pb, writeObjects: &*objects];
    }
}
