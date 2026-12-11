//! The windows: search bar (made once, hidden between uses so it opens fast) and settings
//! (made when opened, destroyed when closed).

use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub const SEARCH: &str = "search";
pub const SETTINGS: &str = "settings";
const BAR_W: f64 = 720.0;
const BAR_H: f64 = 520.0;

pub fn search_window(app: &AppHandle) -> tauri::Result<()> {
    let win = WebviewWindowBuilder::new(app, SEARCH, WebviewUrl::App("search.html".into()))
        .title("Cluvori")
        .inner_size(BAR_W, BAR_H)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        // Rows are dragged out by Windows' own drag (drag_out); the webview's handler is off.
        .disable_drag_drop_handler()
        .build()?;
    let handle = app.clone();
    win.on_window_event(move |e| match e {
        // Focus loss closes the bar (spec 4.2), through the page so the close animation plays.
        WindowEvent::Focused(false) => close_search(&handle),
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            close_search(&handle);
        }
        _ => {}
    });
    Ok(())
}

/// Shows the bar at the top centre of the monitor with the pointer, focused.
pub fn show_search(app: &AppHandle) {
    let t = std::time::Instant::now();
    let Some(win) = app.get_webview_window(SEARCH) else {
        return;
    };
    if let Ok(p) = app.cursor_position() {
        if let Ok(Some(m)) = app.monitor_from_point(p.x, p.y) {
            let area = m.work_area();
            let scale = m.scale_factor();
            let w = (BAR_W * scale) as i32;
            let x = area.position.x + (area.size.width as i32 - w) / 2;
            let y = area.position.y + (area.size.height as f64 * 0.18) as i32;
            let _ = win.set_position(PhysicalPosition::new(x, y));
        }
    }
    let _ = win.show();
    let _ = win.set_focus();
    let _ = tauri::Emitter::emit(&win, "search-open", ());
    // The welcome window's "try it" box listens for this.
    let _ = tauri::Emitter::emit(app, "search-opened", ());
    app.state::<crate::AppState>()
        .log
        .event("open", &[("ms", t.elapsed().as_millis() as i64)]);
}

/// Asks the page to play its close and hide the window (`search_hide`). If the page has not
/// hidden it a second later, and it did not get focus back meanwhile, the window is hidden here.
fn close_search(app: &AppHandle) {
    let Some(win) = app.get_webview_window(SEARCH) else {
        return;
    };
    let _ = tauri::Emitter::emit(&win, "search-close", ());
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1000));
        if win.is_visible().unwrap_or(false) && !win.is_focused().unwrap_or(false) {
            let _ = win.hide();
        }
    });
}

pub fn hide_search(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(SEARCH) {
        let _ = win.hide();
    }
}

#[tauri::command]
pub fn search_hide(app: AppHandle) {
    hide_search(&app);
}

/// The bar's card changes height with its rows; the window follows so clicks around it pass
/// through to the desktop.
#[tauri::command]
pub fn search_resize(app: AppHandle, height: f64) {
    if let Some(win) = app.get_webview_window(SEARCH) {
        let h = height.clamp(80.0, BAR_H);
        let _ = win.set_size(tauri::LogicalSize::new(BAR_W, h));
    }
}

/// Settings window opened at a section (`general`, `about`, ...).
pub fn open_settings(app: &AppHandle, section: &str) {
    if let Some(win) = app.get_webview_window(SETTINGS) {
        let _ = tauri::Emitter::emit(&win, "settings-section", section);
        let _ = win.unminimize();
        let _ = win.set_focus();
        return;
    }
    let url = WebviewUrl::App(format!("settings.html#{section}").into());
    let _ = WebviewWindowBuilder::new(app, SETTINGS, url)
        .title("Cluvori settings")
        .inner_size(760.0, 600.0)
        .min_inner_size(600.0, 460.0)
        .center()
        .build();
}

/// A folder chosen in Windows' own folder picker.
#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let picked =
        tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
            .await
            .ok()
            .flatten()?;
    picked.into_path().ok().map(|p| p.display().to_string())
}

pub const WELCOME: &str = "welcome";

/// The first-start window (spec 4.1), shown once.
pub fn open_welcome(app: &AppHandle) {
    if app.get_webview_window(WELCOME).is_some() {
        return;
    }
    let _ = WebviewWindowBuilder::new(app, WELCOME, WebviewUrl::App("welcome.html".into()))
        .title("Welcome to Cluvori")
        .inner_size(680.0, 640.0)
        .resizable(false)
        .center()
        .build();
}

#[tauri::command]
pub fn open_settings_at(app: AppHandle, section: String) {
    let known = ["general", "folders", "describe", "photos", "data", "about"];
    if known.contains(&section.as_str()) {
        open_settings(&app, &section);
    }
}

/// Onboarding finished: remember it, set start with Windows, close the window.
#[tauri::command]
pub fn onboarding_done(app: AppHandle, start_with_windows: bool) {
    let state = app.state::<crate::AppState>();
    {
        let mut s = crate::lock(&state.settings);
        s.onboarded = true;
        if cluvori_win::autostart::set(start_with_windows).is_ok() {
            s.start_with_windows = start_with_windows;
        }
        let _ = s.save(&crate::settings_path());
    }
    state
        .log
        .event("onboarded", &[("autostart", start_with_windows as i64)]);
    if let Some(w) = app.get_webview_window(WELCOME) {
        let _ = w.close();
    }
}
