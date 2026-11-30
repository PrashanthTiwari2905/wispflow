// Wispflow: local voice dictation for macOS.
//
// Threads (all long-lived threads block on channels while idle → 0% CPU):
//   * main            – AppKit event loop: windows, tray, global shortcut, UI commands
//   * CoreAudio       – real-time input callback (owned by cpal) → lock-free ring
//   * wispflow-audio  – drains the ring, resamples to 16 kHz, owns the cpal stream
//   * wispflow-whisper– owns the single whisper.cpp model; transcribes, inserts text
// whisper.cpp additionally uses one compute thread per physical core during inference.
// `Controller` (controller.rs) is the state machine that coordinates them.

mod audio;
mod commands;
mod controller;
mod db;
mod download;
mod insert;
#[macro_use]
mod log;
mod macos;
mod metrics;
mod pill;
mod settings;
mod style;
#[cfg(test)]
mod tests;
mod textproc;
mod transcriber;
mod tray;

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use controller::Controller;
use settings::{Settings, SettingsStore};
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub const MAIN_WINDOW: &str = "main";
pub const DB_FILE: &str = "wispflow.db";

/// Shows the main window as a normal app (Dock icon, app menu). As a
/// menu-bar-only (Accessory) app, macOS can show the window without ever
/// giving it the keyboard, so text fields there can't be typed into.
pub fn show_main_window(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(win) = app.get_webview_window(MAIN_WINDOW) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
    #[cfg(target_os = "macos")]
    focus_webview(app);
}

/// Makes the web view the window's first responder, so typed keys reach text
/// fields. ⌘-shortcuts travel through the menu and work regardless, but plain
/// keystrokes go only to the first responder; if that is the window's own
/// content view instead of the WKWebView, typing silently does nothing.
#[cfg(target_os = "macos")]
pub fn focus_webview(app: &AppHandle) {
    let Some(win) = app.get_webview_window(MAIN_WINDOW) else { return };
    let _ = win.with_webview(|wv| {
        use objc2::{msg_send, runtime::AnyObject};
        // SAFETY: Tauri runs this on the main thread with live NSWindow / WKWebView pointers.
        unsafe {
            let window = wv.ns_window() as *mut AnyObject;
            let webview = wv.inner() as *mut AnyObject;
            if window.is_null() || webview.is_null() {
                return;
            }
            let window = &*window;
            let webview = &*webview;
            let before: *mut AnyObject = msg_send![window, firstResponder];
            let key: bool = msg_send![window, isKeyWindow];
            let name = class_name(before);
            if before != webview as *const AnyObject as *mut AnyObject {
                let ok: bool = msg_send![window, makeFirstResponder: webview];
                crate::wlog!("first responder was {name} (key window: {key}); web view now first responder: {ok}");
            } else {
                crate::wlog!("first responder is already the web view ({name}, key window: {key})");
            }
        }
    });
}

#[cfg(target_os = "macos")]
unsafe fn class_name(obj: *mut objc2::runtime::AnyObject) -> String {
    if obj.is_null() {
        return "nil".into();
    }
    (*obj).class().name().to_string_lossy().into_owned()
}

/// Replaces the global dictation shortcut. "Fn" means hold-Fn-to-talk (event tap).
pub fn register_shortcut(app: &AppHandle, spec: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    if settings::is_fn(spec) {
        let handle = app.clone();
        let ok = macos::fnkey::set_enabled(true, move || {
            let (a, b) = (handle.clone(), handle);
            macos::fnkey::Handlers {
                on_fn: Box::new(move |down| a.state::<Controller>().on_fn(&a, down)),
                on_chord: Box::new(move || b.state::<Controller>().on_fn_chord(&b)),
            }
        });
        if !ok {
            return Err("To use the fn key, allow Input Monitoring: System Preferences → Security & Privacy → Privacy → \
                        Input Monitoring (in development, allow the app you started Wispflow from), then choose fn again."
                .into());
        }
        let _ = gs.unregister_all();
    } else {
        let shortcut: Shortcut = spec.parse().map_err(|e| format!("Invalid shortcut '{spec}': {e}"))?;
        let _ = gs.unregister_all();
        gs.register(shortcut).map_err(|e| format!("Could not register '{spec}': {e}. Another app may be using it."))?;
        macos::fnkey::set_enabled(false, || unreachable!());
    }
    if let Err(e) = gs.register(controller::paste_last_shortcut()) {
        crate::wlog!("paste-last shortcut (⌃⌘V) unavailable: {e}");
    }
    app.state::<Controller>().set_shortcut_label(app, settings::pretty_shortcut(spec));
    crate::wlog!("shortcut: {spec}");
    Ok(())
}

/// Waits for a worker thread to exit, but never hangs app shutdown.
pub fn join_with_timeout(handle: Option<JoinHandle<()>>, timeout: Duration) {
    let Some(handle) = handle else { return };
    let t0 = Instant::now();
    while !handle.is_finished() && t0.elapsed() < timeout {
        std::thread::sleep(Duration::from_millis(10));
    }
    if handle.is_finished() {
        let _ = handle.join();
    } else {
        crate::wlog!("worker '{}' did not stop within {timeout:?}", handle.thread().name().unwrap_or("?"));
    }
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    wlog!("starting Wispflow {} (pid {})", env!("CARGO_PKG_VERSION"), std::process::id());
    // Menu-bar app: no Dock icon while the window is closed. `show_main_window`
    // (called at the end of setup) makes it a regular app while the window is open.

    let handle = app.handle().clone();

    // Storage: ~/Library/Application Support/com.wispflow.app/{wispflow.db, models/}
    let data_dir = app.path().app_data_dir()?;
    std::fs::create_dir_all(transcriber::models_dir(&handle))?;
    let db = db::Db::open(&data_dir.join(DB_FILE))?;
    let settings = db.load_settings().unwrap_or_default().sanitized();
    app.manage(db);
    app.manage(SettingsStore::new(settings.clone()));
    app.manage(transcriber::initial_status(&handle));
    app.manage(metrics::MetricsState::default());
    app.manage(download::Downloads::default());

    // Worker threads. The whisper worker starts loading the model immediately.
    app.manage(audio::spawn(handle.clone()));
    app.manage(transcriber::spawn(handle.clone()));
    // Build the microphone stream now (then pause it), so the first dictation
    // starts in ~35 ms instead of ~700 ms. Only if access was already granted:
    // never trigger the permission prompt at launch.
    if macos::workspace::microphone_status() == "authorized" {
        app.state::<audio::AudioHandle>().send(audio::AudioCmd::Prewarm);
    }

    // First launch: fetch the speech model in the background, so Wispflow is
    // ready without any setup steps.
    download::setup(&handle);

    tray::create(&handle)?;
    pill::configure(&handle);

    if let Err(e) = register_shortcut(&handle, &settings.shortcut) {
        crate::wlog!("{e}; falling back to the default shortcut");
        let default = Settings::default().shortcut;
        if let Err(e) = register_shortcut(&handle, &default) {
            crate::wlog!("{e}");
            app.state::<Controller>().set_shortcut_label(&handle, "none (set one in Settings)".into());
        }
    }

    // As an Accessory app we are never activated automatically, so bring the
    // window forward once at launch; afterwards it appears only on request.
    show_main_window(&handle);
    Ok(())
}

fn shutdown(app: &AppHandle) {
    crate::wlog!("shutting down");
    let _ = app.global_shortcut().unregister_all();
    macos::fnkey::set_enabled(false, || unreachable!());
    controller::restore_output(app);
    // Audio first (stops the microphone immediately), then the model.
    app.state::<audio::AudioHandle>().shutdown(Duration::from_secs(1));
    app.state::<transcriber::WorkerHandle>().shutdown(Duration::from_secs(3));
}

fn main() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    // Fires on key-down and key-up (hold-to-talk uses both).
                    let pressed = event.state() == ShortcutState::Pressed;
                    if shortcut.id() == controller::cancel_shortcut().id() {
                        if pressed {
                            app.state::<Controller>().cancel(app);
                        }
                        return;
                    }
                    if shortcut.id() == controller::paste_last_shortcut().id() {
                        if pressed {
                            app.state::<Controller>().paste_last(app);
                        }
                        return;
                    }
                    app.state::<Controller>().on_shortcut(app, pressed);
                })
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .manage(Controller::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::toggle_dictation,
            commands::get_settings,
            commands::update_settings,
            commands::list_history,
            commands::delete_history_item,
            commands::clear_history,
            commands::copy_text,
            commands::get_model_info,
            commands::reload_model,
            commands::delete_model,
            commands::reveal_model_folder,
            commands::get_permissions,
            commands::open_privacy_settings,
            commands::set_input_volume,
            commands::get_metrics,
            commands::get_stats,
            commands::ui_log,
            commands::list_models,
            commands::focus_webview,
            commands::list_input_devices,
            commands::download_model,
            commands::cancel_download,
            commands::download_status,
        ])
        .setup(setup)
        .on_window_event(|window, event| {
            // Closing the main window only hides it; the app keeps running in the menu bar.
            if let WindowEvent::Focused(focused) = event {
                if window.label() == MAIN_WINDOW {
                    crate::wlog!("main window {}", if *focused { "focused" } else { "lost focus" });
                    #[cfg(target_os = "macos")]
                    if *focused {
                        focus_webview(window.app_handle());
                    }
                }
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == MAIN_WINDOW {
                    api.prevent_close();
                    let _ = window.hide();
                    // Back to menu-bar only: no Dock icon.
                    #[cfg(target_os = "macos")]
                    let _ = window.app_handle().set_activation_policy(tauri::ActivationPolicy::Accessory);
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build Wispflow")
        .run(|app, event| match event {
            // `code == None` means "last window closed": stay alive in the menu bar.
            // Quit (app.exit) arrives with Some(code).
            RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            RunEvent::Exit => shutdown(app),
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => show_main_window(app),
            _ => {}
        });
}
