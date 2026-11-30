//! Minimal logger: every line goes to stderr and to
//! ~/Library/Logs/Wispflow/wispflow.log (truncated at startup when > 1 MB),
//! so problems can be diagnosed after the fact without a terminal.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const MAX_BYTES: u64 = 1024 * 1024;

static FILE: OnceLock<Option<Mutex<File>>> = OnceLock::new();

pub fn path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Logs/Wispflow/wispflow.log"))
}

fn file() -> &'static Option<Mutex<File>> {
    FILE.get_or_init(|| {
        let p = path()?;
        std::fs::create_dir_all(p.parent()?).ok()?;
        let too_big = std::fs::metadata(&p).map(|m| m.len() > MAX_BYTES).unwrap_or(false);
        let f = OpenOptions::new().create(true).append(!too_big).write(true).truncate(too_big).open(&p).ok()?;
        Some(Mutex::new(f))
    })
}

fn timestamp() -> String {
    // SAFETY: localtime_r writes into our stack `tm`.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
}

pub fn write(msg: std::fmt::Arguments) {
    let line = format!("{} [wispflow] {}", timestamp(), msg);
    eprintln!("{line}");
    if let Some(f) = file() {
        if let Ok(mut f) = f.lock() {
            let _ = writeln!(f, "{line}");
        }
    }
}

#[macro_export]
macro_rules! wlog {
    ($($arg:tt)*) => { $crate::log::write(format_args!($($arg)*)) };
}
