//! The Gemini key (spec 4.1, 7.1; issue #13): checked live, stored in Credential Manager, never
//! in settings or the log.

use crate::{lock, settings_path, AppState};
use cluvori_ai::{default_model, AiError, Client};
use cluvori_win::{keys, shell};
use serde::Serialize;
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Where "Get a free key" goes.
pub const KEY_PAGE: &str = "https://aistudio.google.com/apikey";

#[derive(Serialize)]
pub struct KeyStatus {
    pub set: bool,
    /// Last 4 characters, so the person can tell which key it is.
    pub tail: String,
    pub model: String,
}

#[tauri::command]
pub fn key_status(state: tauri::State<'_, AppState>) -> KeyStatus {
    let key = keys::read_key().unwrap_or_default();
    KeyStatus {
        set: !key.is_empty(),
        tail: key
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect(),
        model: lock(&state.settings).model.clone(),
    }
}

/// Checks the key with Gemini, then stores it. Err holds plain words.
#[tauri::command]
pub async fn key_save(app: AppHandle, key: String) -> Result<KeyStatus, String> {
    let key = key.trim().to_string();
    if key.is_empty() || key.len() > 200 {
        return Err(AiError::BadKey.message());
    }
    let k = key.clone();
    let models = tauri::async_runtime::spawn_blocking(move || {
        Client::new(&k, Duration::from_secs(10)).and_then(|c| c.check_key())
    })
    .await
    .map_err(|_| AiError::Network.message())?;
    let state = app.state::<AppState>();
    let models = match models {
        Ok(m) => m,
        Err(e) => {
            state.log.event("key_check_failed", &[]);
            return Err(e.message());
        }
    };
    keys::save_key(&key).map_err(|_| "Windows could not store the key.".to_string())?;
    {
        let mut s = lock(&state.settings);
        if !models.contains(&s.model) {
            if let Some(m) = default_model(&models) {
                s.model = m;
            }
        }
        let _ = s.save(&settings_path());
    }
    state
        .log
        .event("key_saved", &[("models", models.len() as i64)]);
    Ok(key_status(state))
}

#[tauri::command]
pub fn key_remove(state: tauri::State<'_, AppState>) -> KeyStatus {
    let _ = keys::remove_key();
    key_status(state)
}

/// Opens one of Cluvori's own links in the browser. Only known pages.
#[tauri::command]
pub fn open_link(which: String) -> bool {
    let url = match which.as_str() {
        "key" => KEY_PAGE,
        "teko" => "https://teko-site-theta.vercel.app",
        "repo" => "https://github.com/Yasine8710/Cluvori",
        "releases" => "https://github.com/Yasine8710/Cluvori/releases/latest",
        "terms" => "https://ai.google.dev/gemini-api/terms",
        _ => return false,
    };
    shell::open(std::path::Path::new(url))
}
