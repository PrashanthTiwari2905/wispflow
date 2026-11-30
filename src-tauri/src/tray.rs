//! Menu-bar (status bar) icon and its menu.

use tauri::{
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle, Manager, Wry,
};

use crate::controller::{Controller, Phase};

const TRAY_ID: &str = "wispflow";

/// Kept in managed state so the label can follow the dictation phase.
struct TrayMenu {
    toggle: MenuItem<Wry>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let toggle = MenuItem::with_id(app, "toggle", "Start Dictation", true, None::<&str>)?;
    let paste_last = MenuItem::with_id(app, "paste_last", "Paste Last Transcript", true, Some("Ctrl+Cmd+V"))?;
    let open = MenuItem::with_id(app, "open", "Open Wispflow…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Wispflow", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&toggle, &paste_last, &separator, &open, &quit])?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        // Template images are recoloured by macOS for light/dark menu bars.
        .icon_as_template(true)
        .tooltip("Wispflow")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" => app.state::<Controller>().toggle(app, "menu"),
            "paste_last" => app.state::<Controller>().paste_last(app),
            "open" => crate::show_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;

    app.manage(TrayMenu { toggle });
    Ok(())
}

pub fn sync(app: &AppHandle, phase: Phase) {
    let Some(menu) = app.try_state::<TrayMenu>() else { return };
    let (label, enabled) = match phase {
        Phase::Idle | Phase::Done | Phase::Error => ("Start Dictation", true),
        Phase::Recording => ("Stop Dictation", true),
        Phase::Transcribing => ("Transcribing…", false),
        Phase::Pasting => ("Inserting text…", false),
    };
    let _ = menu.toggle.set_text(label);
    let _ = menu.toggle.set_enabled(enabled);
}
