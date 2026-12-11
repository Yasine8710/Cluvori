// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod content;
mod looks;
mod names;
mod prefs;
mod search;
mod shortcut;
mod windows;

use cluvori_core::log::Log;
use cluvori_core::settings::Settings;
use cluvori_win::{autostart, folders};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, Manager, RunEvent};

pub struct AppState {
    pub settings: Mutex<Settings>,
    pub log: Log,
    /// Shown once in Settings: why the shortcut changed or is shared (spec 4.4).
    pub shortcut_problem: Mutex<Option<String>>,
    pub names: names::Names,
    pub results: search::Results,
    pub content: content::Content,
    pub looks: looks::Looks,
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
    let app = tauri::Builder::default()
        // A second launch exits at once; the running copy opens search.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            windows::show_search(app);
        }))
        .manage(AppState {
            settings: Mutex::new(settings),
            log,
            shortcut_problem: Mutex::new(None),
            names: names::Names::default(),
            results: search::Results::load(),
            content: content::Content::open(),
            looks: looks::Looks::default(),
        })
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            windows::search_hide,
            windows::search_resize,
            shortcut::shortcut_status,
            shortcut::shortcut_set,
            names::names_status,
            search::search,
            search::icons,
            search::result_act,
            search::drag_out,
            search::describe,
            search::search_without,
            search::wants_describe,
            search::thumbs,
            content::content_status,
            ai::key_status,
            ai::key_save,
            ai::key_remove,
            ai::open_link,
            looks::looks_status,
            looks::looks_info,
            looks::looks_enable,
            looks::looks_folders_set,
            looks::looks_clear,
            windows::pick_folder,
            prefs::settings_get,
            prefs::settings_set,
            prefs::appearance_get,
            prefs::folders_set,
            prefs::exclusions_set,
            prefs::rescan_now,
            prefs::index_delete,
            prefs::open_data_folder,
            windows::open_settings_at,
            windows::onboarding_done,
            prefs::update_check
        ])
        .setup(|app| {
            let state = app.state::<AppState>();
            let folders = lock(&state.settings).folders.len() as i64;
            state.log.event("start", &[("folders", folders)]);
            tray(app)?;
            windows::search_window(app.handle())?;
            shortcut::start(app.handle());
            shortcut::apply_saved(app.handle());
            names::watch(app.handle());
            names::rescan(app.handle());
            content::start(app.handle());
            looks::start(app.handle());
            if !lock(&app.state::<AppState>().settings).onboarded {
                windows::open_welcome(app.handle());
            }
            // Keep the Run entry pointing at this exe (it moves when Cluvori is updated).
            if lock(&app.state::<AppState>().settings).start_with_windows {
                let _ = autostart::set(true);
            }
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
    let search = MenuItem::with_id(app, "search", "Search", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let about = MenuItem::with_id(app, "about", "About Cluvori", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Cluvori", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&search, &settings, &about, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Cluvori")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            // Left click opens search; right click shows the menu.
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                windows::show_search(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "search" => windows::show_search(app),
            "settings" => windows::open_settings(app, "general"),
            "about" => windows::open_settings(app, "about"),
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
