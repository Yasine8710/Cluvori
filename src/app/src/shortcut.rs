//! Applies the shortcut setting (spec 4.4; issue #4): a double tap through the hook, a recorded
//! combo through RegisterHotKey (the global-shortcut plugin), or off. The tray always works.

use crate::{lock, settings_path, windows, AppState};
use cluvori_core::settings::{DOUBLE_CTRL, OFF};
use cluvori_core::shortcut::{normalize, plugin_name, ComboError};
use cluvori_core::tap::Mod;
use cluvori_win::{hook, process};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Starts the hook thread and the thread that opens the bar on each double tap.
pub fn start(app: &AppHandle) {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    hook::start(tx);
    let app = app.clone();
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            let ignore = lock(&app.state::<AppState>().settings).ignore_fullscreen;
            if ignore && hook::fullscreen_in_front() {
                app.state::<AppState>()
                    .log
                    .event("tap_ignored_fullscreen", &[]);
                continue;
            }
            let a = app.clone();
            let _ = app.run_on_main_thread(move || windows::show_search(&a));
        }
    });
}

/// Turns `value` on. Err holds a plain message for Settings.
pub fn apply(app: &AppHandle, value: &str) -> Result<String, String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    if value == OFF {
        hook::set_mode(None);
        return Ok(OFF.into());
    }
    if let Some(m) = Mod::from_setting(value) {
        hook::set_mode(Some(m));
        return Ok(value.into());
    }
    hook::set_mode(None);
    let combo = normalize(value).map_err(|e| match e {
        ComboError::Blocked => {
            format!("{value} is needed for typing or by Windows. Choose another.")
        }
        ComboError::NoModifier => {
            "Add Ctrl, Alt or Win so the bar does not open while you type.".into()
        }
        ComboError::Invalid => format!("{value} is not a shortcut Cluvori understands."),
    })?;
    gs.on_shortcut(plugin_name(&combo).as_str(), |app, _s, e| {
        if e.state == ShortcutState::Pressed {
            windows::show_search(app);
        }
    })
    .map_err(|_| {
        format!("{combo} is already used by Windows or another program. Choose another.")
    })?;
    Ok(combo)
}

/// At start: apply the saved shortcut; if it fails, fall back to the double tap and say why.
pub fn apply_saved(app: &AppHandle) {
    let state = app.state::<AppState>();
    let value = lock(&state.settings).shortcut.clone();
    if let Err(problem) = apply(app, &value) {
        *lock(&state.shortcut_problem) = Some(problem);
        let _ = apply(app, DOUBLE_CTRL);
        windows::open_settings(app, "general");
        return;
    }
    // Listary opens on the same double Ctrl: say so once (spec 4.4).
    let warn = {
        let s = lock(&state.settings);
        s.shortcut == DOUBLE_CTRL && !s.listary_warned
    };
    if warn && process::running("Listary.exe") {
        *lock(&state.shortcut_problem) = Some(
            "Listary also opens when you tap Ctrl twice. Tap Shift twice for Cluvori instead?"
                .into(),
        );
        let mut s = lock(&state.settings);
        s.listary_warned = true;
        let _ = s.save(&settings_path());
        drop(s);
        windows::open_settings(app, "general");
    }
}

#[derive(Serialize)]
pub struct Status {
    value: String,
    problem: Option<String>,
}

#[tauri::command]
pub fn shortcut_status(state: tauri::State<'_, AppState>) -> Status {
    Status {
        value: lock(&state.settings).shortcut.clone(),
        problem: lock(&state.shortcut_problem).take(),
    }
}

/// Settings: try the new shortcut; keep the old one when it cannot be used.
#[tauri::command]
pub fn shortcut_set(app: AppHandle, value: String) -> Result<String, String> {
    let state = app.state::<AppState>();
    let old = lock(&state.settings).shortcut.clone();
    match apply(&app, value.trim()) {
        Ok(v) => {
            let mut s = lock(&state.settings);
            s.shortcut = v.clone();
            let _ = s.save(&settings_path());
            Ok(v)
        }
        Err(e) => {
            let _ = apply(&app, &old);
            Err(e)
        }
    }
}
