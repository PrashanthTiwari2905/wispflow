//! Commands invoked from the React UI.

use std::sync::mpsc;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::controller::{Controller, Status};
use crate::db::{Db, Stats, Transcription};
use crate::macos::{audio_volume, objc, pasteboard, workspace};
use crate::metrics::{self, Metrics};
use crate::settings::{Settings, SettingsStore};
use crate::transcriber::{self, EngineStatus, ModelInfo, WorkerCmd, WorkerHandle};

type CmdResult<T> = Result<T, String>;

#[tauri::command]
pub fn get_status(controller: State<'_, Controller>) -> Status {
    controller.status()
}

#[tauri::command]
pub fn toggle_dictation(app: AppHandle, controller: State<'_, Controller>) {
    controller.toggle(&app, "button");
}

// ---------- settings ----------

#[tauri::command]
pub fn get_settings(store: State<'_, SettingsStore>) -> Settings {
    store.get()
}

#[tauri::command]
pub fn update_settings(app: AppHandle, settings: Settings) -> CmdResult<Settings> {
    let new = settings.sanitized();
    let store = app.state::<SettingsStore>();
    let old = store.get();
    if new.shortcut != old.shortcut {
        crate::register_shortcut(&app, &new.shortcut).map_err(|e| {
            // Put the previous shortcut back so the user is never left without one.
            let _ = crate::register_shortcut(&app, &old.shortcut);
            e
        })?;
    }
    app.state::<Db>().save_settings(&new)?;
    let model_changed = new.model != old.model;
    store.set(new.clone());
    if model_changed {
        crate::wlog!("speech model changed to {}", new.model);
        app.state::<transcriber::WorkerHandle>().send(transcriber::WorkerCmd::Reload);
    }
    Ok(new)
}

// ---------- history ----------

#[tauri::command]
pub fn list_history(db: State<'_, Db>, query: Option<String>, limit: Option<u32>, offset: Option<u32>) -> CmdResult<Vec<Transcription>> {
    db.list(query.as_deref(), limit.unwrap_or(50).min(200), offset.unwrap_or(0))
}

/// Interface diagnostics (focus and key events, never the typed text) into the log.
#[tauri::command]
pub fn ui_log(message: String) {
    let short: String = message.chars().take(200).collect();
    crate::wlog!("ui: {short}");
}

/// Called when a text field gains focus: make sure keystrokes reach the web view.
#[tauri::command]
pub fn focus_webview(app: tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    crate::focus_webview(&app);
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// The speech models Wispflow knows, with download state and command.
#[tauri::command]
pub fn list_models(app: AppHandle) -> Vec<transcriber::ModelChoice> {
    transcriber::model_choices(&app)
}

#[tauri::command]
pub fn get_stats(db: State<'_, Db>) -> CmdResult<Stats> {
    db.stats()
}

#[tauri::command]
pub fn delete_history_item(db: State<'_, Db>, id: i64) -> CmdResult<()> {
    db.delete(id)
}

#[tauri::command]
pub fn clear_history(db: State<'_, Db>) -> CmdResult<()> {
    db.clear()
}

#[tauri::command]
pub fn copy_text(text: String) -> CmdResult<()> {
    objc::autoreleasepool(|_| pasteboard::set_text(&text))
        .map(|_| ())
        .ok_or_else(|| "Could not access the clipboard".to_string())
}

// ---------- model ----------

#[tauri::command]
pub fn get_model_info(status: State<'_, EngineStatus>) -> ModelInfo {
    status.model()
}

#[tauri::command]
pub fn reload_model(worker: State<'_, WorkerHandle>) {
    worker.send(WorkerCmd::Reload);
}

/// Unloads the model from memory, then deletes the file.
#[tauri::command]
pub async fn delete_model(app: AppHandle) -> CmdResult<ModelInfo> {
    let (tx, rx) = mpsc::channel();
    app.state::<WorkerHandle>().send(WorkerCmd::Unload(tx));
    // The worker may be mid-transcription; wait for it to release the model.
    rx.recv_timeout(Duration::from_secs(30)).map_err(|_| "Model is busy; try again".to_string())?;
    let path = transcriber::model_path(&app);
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| format!("Could not delete {}: {e}", path.display()))?;
    }
    app.state::<WorkerHandle>().send(WorkerCmd::Reload); // refreshes status to "missing"
    Ok(app.state::<EngineStatus>().model())
}

#[tauri::command]
pub fn reveal_model_folder(app: AppHandle) -> CmdResult<()> {
    let dir = transcriber::models_dir(&app);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::process::Command::new("open").arg(&dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Downloads a speech model (only when the user clicks Download), then selects and loads it.
#[tauri::command]
pub fn download_model(app: AppHandle, file: String) -> CmdResult<()> {
    crate::download::start(&app, &file)
}

#[tauri::command]
pub fn cancel_download(app: AppHandle) {
    crate::download::cancel(&app);
}

#[tauri::command]
pub fn download_status(app: AppHandle) -> crate::download::DownloadStatus {
    app.state::<crate::download::Downloads>().status()
}

// ---------- permissions ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    pub accessibility: bool,
    pub microphone: &'static str,
    /// Mac input volume, 0–1 (System Preferences → Sound → Input), if adjustable.
    pub input_volume: Option<f32>,
}

#[tauri::command]
pub fn get_permissions() -> Permissions {
    Permissions {
        accessibility: workspace::accessibility_trusted(),
        microphone: workspace::microphone_status(),
        input_volume: audio_volume::input_volume(),
    }
}

/// Changes the Mac's microphone input volume (only when the user clicks the button).
#[tauri::command]
pub fn set_input_volume(volume: f32) -> CmdResult<()> {
    crate::wlog!("setting input volume to {:.0}%", volume * 100.0);
    audio_volume::set_input_volume(volume)
}

/// Shows the system prompt and opens the matching System Preferences pane.
#[tauri::command]
pub fn open_privacy_settings(kind: String) -> CmdResult<()> {
    let anchor = match kind.as_str() {
        "accessibility" => {
            workspace::request_accessibility();
            "Privacy_Accessibility"
        }
        "microphone" => "Privacy_Microphone",
        "input" => "Privacy_ListenEvent",
        _ => return Err("unknown permission".into()),
    };
    std::process::Command::new("open")
        .arg(format!("x-apple.systempreferences:com.apple.preference.security?{anchor}"))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Names of the connected microphones, for Settings.
#[tauri::command]
pub async fn list_input_devices() -> Vec<String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    cpal::default_host()
        .input_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

// ---------- metrics ----------

#[tauri::command]
pub async fn get_metrics(app: AppHandle) -> Metrics {
    metrics::snapshot(&app)
}
