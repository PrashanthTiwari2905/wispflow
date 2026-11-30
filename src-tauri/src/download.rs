//! Speech model download.
//!
//! * First launch (`setup`): the user already chose to install Wispflow, so the
//!   default model downloads by itself in the background ("Setting up"), and
//!   keeps retrying every 20 s while offline. No extra click, no Terminal.
//! * Settings: other models download when the user clicks "Download and use".
//!
//! The file comes from the whisper.cpp model repository on Hugging Face
//! through macOS's own `/usr/bin/curl`, so no HTTP library is added. It is
//! written to `<name>.part` and resumed if a previous attempt was cut off.
//! Before it is used, it is checked: it must be the expected size and start
//! with the ggml model signature. Then it is renamed into place, selected, and
//! loaded, so dictation works right away with no further steps.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::db::Db;
use crate::settings::SettingsStore;
use crate::transcriber::{self, WorkerCmd, WorkerHandle};

pub const EVENT: &str = "model-download";
/// First four bytes of a whisper.cpp ggml model (the magic 0x67676d6c, little-endian).
const GGML_MAGIC: &[u8; 4] = b"lmgg";

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadStatus {
    /// Model file being downloaded (or last downloaded).
    pub file: Option<String>,
    pub active: bool,
    pub received: u64,
    pub total: u64,
    /// Bytes per second over the last few seconds.
    pub speed: u64,
    pub done: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Downloads {
    status: Mutex<DownloadStatus>,
    child: Mutex<Option<Child>>,
}

impl Downloads {
    pub fn status(&self) -> DownloadStatus {
        self.status.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
    fn update(&self, app: &AppHandle, f: impl FnOnce(&mut DownloadStatus)) {
        let snapshot = {
            let mut s = self.status.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut s);
            s.clone()
        };
        let _ = app.emit(EVENT, snapshot);
    }
}

/// First launch: if the selected model isn't here, fetch it in the background,
/// retrying while there's no internet, then select and load it.
pub fn setup(app: &AppHandle) {
    let file = transcriber::model_spec(&app.state::<SettingsStore>().read().model).file;
    if transcriber::models_dir(app).join(file).exists() {
        return;
    }
    crate::wlog!("first launch: setting up {file} in the background");
    let app = app.clone();
    let _ = std::thread::Builder::new().name("wispflow-setup".into()).spawn(move || loop {
        if transcriber::models_dir(&app).join(file).exists() {
            return;
        }
        let downloads = app.state::<Downloads>();
        if !downloads.status().active {
            let _ = start(&app, file);
        }
        // Wait for this attempt to end; stop if it worked or the user cancelled.
        while downloads.status().active {
            std::thread::sleep(Duration::from_millis(500));
        }
        let s = downloads.status();
        if s.done || s.error.as_deref() == Some("Download cancelled.") {
            return;
        }
        std::thread::sleep(Duration::from_secs(20));
    });
}

/// Starts downloading `file` (one of `transcriber::MODELS`) in the background.
pub fn start(app: &AppHandle, file: &str) -> Result<(), String> {
    let spec = transcriber::MODELS.iter().find(|m| m.file == file).ok_or("Unknown model")?;
    let downloads = app.state::<Downloads>();
    {
        let mut s = downloads.status.lock().unwrap_or_else(|p| p.into_inner());
        if s.active {
            return Err("A download is already running.".into());
        }
        *s = DownloadStatus { file: Some(spec.file.into()), active: true, total: spec.mb as u64 * 1024 * 1024, ..Default::default() };
    }
    let app = app.clone();
    let file = spec.file.to_string();
    std::thread::Builder::new()
        .name("wispflow-download".into())
        .spawn(move || {
            let result = run(&app, &file);
            let downloads = app.state::<Downloads>();
            match result {
                Ok(()) => downloads.update(&app, |s| {
                    s.active = false;
                    s.done = true;
                    s.received = s.total;
                }),
                Err(e) => {
                    crate::wlog!("model download failed: {e}");
                    downloads.update(&app, |s| {
                        s.active = false;
                        s.error = Some(e);
                    });
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Stops a running download and deletes the partial file.
pub fn cancel(app: &AppHandle) {
    let downloads = app.state::<Downloads>();
    if let Some(mut child) = downloads.child.lock().unwrap_or_else(|p| p.into_inner()).take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(file) = downloads.status().file {
        let _ = std::fs::remove_file(part_path(app, &file));
    }
    downloads.update(app, |s| {
        s.active = false;
        s.error = Some("Download cancelled.".into());
    });
    crate::wlog!("model download cancelled");
}

fn part_path(app: &AppHandle, file: &str) -> std::path::PathBuf {
    transcriber::models_dir(app).join(format!("{file}.part"))
}

fn url(file: &str) -> String {
    format!("{}{file}", transcriber::MODEL_BASE_URL)
}

/// The file's exact size from the server (follows the redirect to the CDN).
fn remote_size(url: &str) -> Option<u64> {
    let out = Command::new("/usr/bin/curl")
        .args(["-sIL", "--connect-timeout", "8", "--max-time", "20", url])
        .output()
        .ok()?;
    let headers = String::from_utf8_lossy(&out.stdout);
    // With redirects there are several header blocks; the last length is the file's.
    headers
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<u64>().ok()).flatten()
        })
        .filter(|&n| n > 1_000_000)
        .last()
}

fn run(app: &AppHandle, file: &str) -> Result<(), String> {
    let dir = transcriber::models_dir(app);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let dest = dir.join(file);
    let part = part_path(app, file);
    let url = url(file);
    let downloads = app.state::<Downloads>();

    if !dest.exists() {
        let total = remote_size(&url).ok_or("No internet connection. Wispflow will continue as soon as you're online.")?;
        downloads.update(app, |s| s.total = total);
        let have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        if have > total {
            let _ = std::fs::remove_file(&part); // not the same file: start over
        }
        crate::wlog!("downloading {file} ({total} bytes, {} already here)", have.min(total));
    }
    if !dest.exists() && std::fs::metadata(&part).map(|m| m.len()).ok() != Some(downloads.status().total) {
        // -C -: resume a partial file from an earlier attempt.
        let mut child = Command::new("/usr/bin/curl")
            .args(["-L", "--fail", "-sS", "--connect-timeout", "10", "--retry", "3", "--retry-delay", "2", "-C", "-", "-o"])
            .arg(&part)
            .arg(&url)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Could not start the download: {e}"))?;
        let mut stderr = child.stderr.take();
        *downloads.child.lock().unwrap_or_else(|p| p.into_inner()) = Some(child);

        // Progress: poll the partial file's size.
        let mut window: Vec<(Instant, u64)> = Vec::new();
        let status = loop {
            std::thread::sleep(Duration::from_millis(250));
            let received = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            let now = Instant::now();
            window.push((now, received));
            window.retain(|(t, _)| now.duration_since(*t) <= Duration::from_secs(3));
            let speed = match (window.first(), window.last()) {
                (Some(a), Some(b)) if b.0 > a.0 => ((b.1 - a.1.min(b.1)) as f64 / (b.0 - a.0).as_secs_f64()) as u64,
                _ => 0,
            };
            downloads.update(app, |s| {
                s.received = received.min(s.total);
                s.speed = speed;
            });
            let mut guard = downloads.child.lock().unwrap_or_else(|p| p.into_inner());
            let Some(child) = guard.as_mut() else {
                return Err("Download cancelled.".into()); // `cancel` took it
            };
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                guard.take();
                break status;
            }
        };
        if !status.success() {
            let mut msg = String::new();
            if let Some(e) = stderr.as_mut() {
                let _ = e.read_to_string(&mut msg);
            }
            return Err(match status.code() {
                Some(6) | Some(7) => "No internet connection. Wispflow will continue as soon as you're online.".to_string(),
                Some(28) | Some(56) | Some(18) => "The connection dropped. Wispflow will continue where it stopped.".to_string(),
                Some(23) => "Not enough free disk space (about 60 MB is needed).".to_string(),
                _ => format!("Download failed: {}", msg.trim()),
            });
        }
    }
    if !dest.exists() {
        verify(&part, downloads.status().total)?;
        std::fs::rename(&part, &dest).map_err(|e| format!("Could not save the model: {e}"))?;
        crate::wlog!("model {file} downloaded and verified");
    }

    // Select it and load it: dictation works as soon as this returns.
    let store = app.state::<SettingsStore>();
    let mut settings = store.get();
    settings.model = file.to_string();
    app.state::<Db>().save_settings(&settings)?;
    store.set(settings);
    app.state::<WorkerHandle>().send(WorkerCmd::Reload);
    Ok(())
}

/// Size and signature check, so a cut-off or wrong file is never loaded.
fn verify(path: &Path, expected: u64) -> Result<(), String> {
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut magic = [0u8; 4];
    let ok_magic = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok() && &magic == GGML_MAGIC;
    if len != expected || !ok_magic {
        let _ = std::fs::remove_file(path);
        return Err(format!("The download was damaged ({len} of {expected} bytes) and will be fetched again."));
    }
    Ok(())
}
