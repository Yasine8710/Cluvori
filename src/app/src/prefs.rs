//! The Settings window's commands (spec 4.4, 6, 7; issue #21).

use crate::{lock, names, settings_path, AppState};
use cluvori_win::{autostart, folders, shell};
use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Serialize)]
pub struct General {
    pub shortcut: String,
    pub ignore_fullscreen: bool,
    pub start_with_windows: bool,
    pub content_search: bool,
    pub folders: Vec<String>,
    pub exclusions: Vec<String>,
    pub version: String,
    /// Index numbers for "Your data".
    pub files: usize,
    pub documents: i64,
    pub described: i64,
    pub motion: String,
    pub theme: String,
    pub bar: String,
}

/// What every window needs to look right (issue #58): sent on change as the `appearance` event.
#[derive(Serialize, Clone)]
pub struct Appearance {
    pub motion: String,
    pub theme: String,
    pub bar: String,
}

#[tauri::command]
pub fn appearance_get(app: AppHandle) -> Appearance {
    let state = app.state::<AppState>();
    let s = lock(&state.settings).clone();
    Appearance {
        motion: s.motion,
        theme: s.theme,
        bar: s.bar,
    }
}

#[tauri::command]
pub fn settings_get(app: AppHandle) -> General {
    let state = app.state::<AppState>();
    let s = lock(&state.settings).clone();
    let (documents, described) = lock(&state.content.store)
        .as_ref()
        .map(|st| {
            (
                st.counts().map(|c| c.1).unwrap_or(0),
                st.look_counts().map(|c| c.0).unwrap_or(0),
            )
        })
        .unwrap_or((0, 0));
    General {
        shortcut: s.shortcut,
        ignore_fullscreen: s.ignore_fullscreen,
        start_with_windows: s.start_with_windows,
        content_search: s.content_search,
        folders: s.folders,
        exclusions: s.exclusions,
        version: env!("CARGO_PKG_VERSION").into(),
        files: names::progress(&state.names).files,
        documents,
        described,
        motion: s.motion,
        theme: s.theme,
        bar: s.bar,
    }
}

#[derive(Deserialize)]
pub struct Switches {
    pub ignore_fullscreen: Option<bool>,
    pub start_with_windows: Option<bool>,
    pub content_search: Option<bool>,
    pub motion: Option<String>,
    pub theme: Option<String>,
    pub bar: Option<String>,
}

/// On/off settings. Start with Windows writes the per-user Run entry.
#[tauri::command]
pub fn settings_set(app: AppHandle, set: Switches) -> Result<General, String> {
    let state = app.state::<AppState>();
    {
        let mut s = lock(&state.settings);
        if let Some(v) = set.start_with_windows {
            autostart::set(v).map_err(|_| "Windows did not accept the change.".to_string())?;
            s.start_with_windows = v;
        }
        if let Some(v) = set.ignore_fullscreen {
            s.ignore_fullscreen = v;
        }
        if let Some(v) = set.content_search {
            s.content_search = v;
        }
        if let Some(v) = &set.motion {
            if !cluvori_core::settings::MOTIONS.contains(&v.as_str()) {
                return Err("Unknown motion setting.".into());
            }
            s.motion = v.clone();
        }
        if let Some(v) = &set.theme {
            if !cluvori_core::settings::THEMES.contains(&v.as_str()) {
                return Err("Unknown theme.".into());
            }
            s.theme = v.clone();
        }
        if let Some(v) = &set.bar {
            if !cluvori_core::settings::BARS.contains(&v.as_str()) {
                return Err("Unknown search bar style.".into());
            }
            s.bar = v.clone();
        }
        let _ = s.save(&settings_path());
    }
    if set.motion.is_some() || set.theme.is_some() || set.bar.is_some() {
        let _ = app.emit("appearance", appearance_get(app.clone()));
    }
    if set.content_search == Some(true) {
        crate::content::wake(&app);
    }
    Ok(settings_get(app))
}

/// New folder list: watched again and walked again. Only folders that exist are kept.
#[tauri::command]
pub fn folders_set(app: AppHandle, folders: Vec<String>) -> General {
    let state = app.state::<AppState>();
    {
        let mut s = lock(&state.settings);
        let keep: Vec<String> = folders
            .into_iter()
            .filter(|f| Path::new(f).is_dir())
            .take(64)
            .collect();
        // An empty list would search nothing; keep the defaults instead.
        s.folders = if keep.is_empty() {
            cluvori_win::folders::default_folders()
        } else {
            keep
        };
        let _ = s.save(&settings_path());
    }
    names::watch(&app);
    names::rescan(&app);
    settings_get(app)
}

/// New exclusions (folder or file names, one per line): walked again.
#[tauri::command]
pub fn exclusions_set(app: AppHandle, exclusions: Vec<String>) -> General {
    let state = app.state::<AppState>();
    {
        let mut s = lock(&state.settings);
        s.exclusions = exclusions
            .into_iter()
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty() && x.len() <= 120)
            .take(200)
            .collect();
        let _ = s.save(&settings_path());
    }
    names::watch(&app);
    names::rescan(&app);
    settings_get(app)
}

/// Rescan now: walk the folders again (the text job follows).
#[tauri::command]
pub fn rescan_now(app: AppHandle) {
    names::rescan(&app);
}

/// Delete index: every stored text and description goes; the list is rebuilt from the disk.
#[tauri::command]
pub fn index_delete(app: AppHandle) -> General {
    let state = app.state::<AppState>();
    if let Some(st) = lock(&state.content.store).as_ref() {
        let _ = st.clear();
    }
    state.log.event("index_deleted", &[]);
    names::rescan(&app);
    settings_get(app)
}

/// Opens %LocalAppData%\Cluvori in Explorer (the log and index live there).
#[tauri::command]
pub fn open_data_folder() -> bool {
    shell::open(&folders::data_dir())
}

#[derive(Serialize)]
pub struct Update {
    /// Plain words for About.
    pub message: String,
    pub newer: bool,
}

/// "1.2.10" > "1.2.9"; a leading `v` is ignored.
pub fn newer(latest: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim()
            .trim_start_matches('v')
            .split(['.', '-'])
            .map_while(|p| p.parse().ok())
            .collect()
    };
    parse(latest) > parse(current)
}

/// About > Check for updates: asks GitHub Releases, notifies only (issue #23).
#[tauri::command]
pub async fn update_check() -> Update {
    let current = env!("CARGO_PKG_VERSION");
    let got = tauri::async_runtime::spawn_blocking(|| {
        reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(8))
            .user_agent("Cluvori")
            .build()
            .ok()?
            .get("https://api.github.com/repos/Yasine8710/Cluvori/releases/latest")
            .send()
            .ok()
            .filter(|r| r.status().is_success())?
            .json::<serde_json::Value>()
            .ok()?["tag_name"]
            .as_str()
            .map(str::to_string)
    })
    .await
    .ok()
    .flatten();
    match got {
        Some(tag) if newer(&tag, current) => Update {
            message: format!(
                "Cluvori {} is out. You have {current}.",
                tag.trim_start_matches('v')
            ),
            newer: true,
        },
        Some(_) => Update {
            message: format!("You have the latest version ({current})."),
            newer: false,
        },
        None => Update {
            message: "Cluvori could not check for updates right now.".into(),
            newer: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("v0.1.10", "0.1.9"));
        assert!(newer("0.2.0", "0.1.9"));
        assert!(!newer("v0.1.0", "0.1.0"));
        assert!(!newer("0.0.9", "0.1.0"));
        assert!(!newer("garbage", "0.1.0"));
    }
}
