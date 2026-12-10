// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cluvori_core::log::Log;
use cluvori_core::settings::Settings;
use cluvori_win::folders;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{App, RunEvent};

pub struct AppState {
    pub settings: Mutex<Settings>,
    pub log: Log,
}

pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn settings_path() -> PathBuf {
    folders::data_dir().join("settings.json")
}

fn main() {
    let defaults =
        Settings::with_folders(folders::default_folders(), folders::default_look_folders());
    let settings = Settings::load(&settings_path(), defaults);
    let log = Log::new(&folders::data_dir());
    log.event("start", &[("folders", settings.folders.len() as i64)]);
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _args, _cwd| {}))
        .manage(AppState {
            settings: Mutex::new(settings),
            log,
        })
        .setup(|app| {
            tray(app)?;
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            eprintln!("Cluvori could not start: {e}");
            std::process::exit(1);
        }
    };
    app.run(|_app, event| {
        // Cluvori lives in the tray: closing a window must not quit it. Only Quit does.
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
        }
    });
}

fn tray(app: &App) -> tauri::Result<()> {
    let quit = MenuItem::with_id(app, "quit", "Quit Cluvori", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&quit])?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Cluvori")
        .menu(&menu)
        .on_menu_event(|app, event| {
            if event.id().as_ref() == "quit" {
                app.exit(0);
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
