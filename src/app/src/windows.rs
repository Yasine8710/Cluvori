//! The windows: search bar (made on each open and destroyed when it closes, so an idle Cluvori
//! holds no browser engine: owner's choice, low idle RAM over an instant open) and settings
//! (made when opened, destroyed when closed).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use tauri::{
    AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};

pub const SEARCH: &str = "search";
pub const SETTINGS: &str = "settings";
const BAR_W: f64 = 720.0;
/// Every window must pass the same flags (they share one WebView2 browser). Tauri's own default
/// is kept; page tiles are drawn on the CPU, compositing stays on the GPU so animations stay
/// smooth: about 20 MB less in the GPU process after a few searches (2026-12-11).
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
                            --disable-gpu-rasterization";
const BAR_H: f64 = 520.0;

/// The bar's page has loaded and listens (`search_ready`); false while it loads.
static READY: AtomicBool = AtomicBool::new(false);
/// The bar is on screen: from then on, focus loss closes it.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// When the open was asked, for the `open` log line (it includes the page load).
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);

fn search_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let win = WebviewWindowBuilder::new(app, SEARCH, WebviewUrl::App("search.html".into()))
        .title("Cluvori")
        .additional_browser_args(BROWSER_ARGS)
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
        // A new window reports focus loss while it is made: only a shown bar closes on it.
        WindowEvent::Focused(false) if SHOWN.load(Ordering::SeqCst) => close_search(&handle),
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            close_search(&handle);
        }
        _ => {}
    });
    Ok(win)
}

/// Shows the bar at the top centre of the monitor with the pointer, focused. With no bar yet,
/// makes it; its page calls `search_ready` once loaded, which shows it.
pub fn show_search(app: &AppHandle) {
    let win = match app.get_webview_window(SEARCH) {
        Some(w) if READY.load(Ordering::SeqCst) => w,
        // Still loading: it shows itself when ready.
        Some(_) => return,
        None => {
            *crate::lock(&ASKED) = Some(Instant::now());
            if search_window(app).is_err() {
                crate::lock(&ASKED).take();
            }
            return;
        }
    };
    let t = crate::lock(&ASKED).take().unwrap_or_else(Instant::now);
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
    SHOWN.store(true, Ordering::SeqCst);
    let _ = tauri::Emitter::emit(&win, "search-open", ());
    // The welcome window's "try it" box listens for this.
    let _ = tauri::Emitter::emit(app, "search-opened", ());
    app.state::<crate::AppState>()
        .log
        .event("open", &[("ms", t.elapsed().as_millis() as i64)]);
}

/// The bar's page has loaded and its listeners are in place: show it.
#[tauri::command]
pub fn search_ready(app: AppHandle) {
    READY.store(true, Ordering::SeqCst);
    show_search(&app);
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
            hide(&win);
        }
    });
}

pub fn hide_search(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(SEARCH) {
        hide(&win);
    }
}

/// Closing destroys the bar: with no page left, WebView2's processes end and their memory goes
/// back to Windows.
fn hide(win: &WebviewWindow) {
    READY.store(false, Ordering::SeqCst);
    SHOWN.store(false, Ordering::SeqCst);
    let _ = win.hide();
    let _ = win.destroy();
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
        .additional_browser_args(BROWSER_ARGS)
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
        .additional_browser_args(BROWSER_ARGS)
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
