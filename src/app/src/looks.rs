//! The look job (spec 7.2; architecture 5; issue #18): describes pictures and videos in the
//! chosen folders, a batch of thumbnails per request, newest first, within the daily limit.
//! Off until the person agrees; turning it off stops before the next request.

use crate::{lock, windows, AppState};
use cluvori_ai::describe::describe;
use cluvori_ai::embed;
use cluvori_ai::{AiError, Client};
use cluvori_core::query::{day_string, Kind};
use cluvori_core::store::LookRow;
use cluvori_core::vector;
use cluvori_win::{keys, power, thumb};
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// At most one request every 12 s (free tiers allow about 5 a minute).
const GAP: Duration = Duration::from_secs(12);
const IDLE: Duration = Duration::from_secs(600);

#[derive(Default)]
pub struct Looks {
    pub running: AtomicBool,
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    /// Unix time when describing may go on (daily limit), 0 when not paused.
    pub paused_until: AtomicI64,
    /// Why it stopped last: "", "limit", "key", "offline".
    pub reason: Mutex<&'static str>,
    wake: (Mutex<bool>, Condvar),
}

#[derive(Serialize, Clone)]
pub struct Progress {
    pub enabled: bool,
    pub running: bool,
    pub done: usize,
    pub total: usize,
    pub described: i64,
    pub skipped: i64,
    pub paused_until: i64,
    pub reason: String,
}

pub fn progress(app: &AppHandle) -> Progress {
    let state = app.state::<AppState>();
    let l = &state.looks;
    let (described, skipped) = lock(&state.content.store)
        .as_ref()
        .and_then(|s| s.look_counts().ok())
        .unwrap_or((0, 0));
    let reason = lock(&l.reason).to_string();
    let p = Progress {
        enabled: lock(&state.settings).look_enabled,
        running: l.running.load(Ordering::Relaxed),
        done: l.done.load(Ordering::Relaxed),
        total: l.total.load(Ordering::Relaxed),
        described,
        skipped,
        paused_until: l.paused_until.load(Ordering::Relaxed),
        reason,
    };
    p
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The API's day: it resets at midnight Pacific time (UTC-8 is used, so in summer the reset is
/// seen an hour late, never early).
pub fn api_day(t: i64) -> String {
    day_string(t - 8 * 3600)
}

/// Next reset: 08:00 UTC after `t`.
pub fn next_reset(t: i64) -> i64 {
    let shifted = t - 8 * 3600;
    (shifted.div_euclid(86_400) + 1) * 86_400 + 8 * 3600
}

fn ext_of(p: &str) -> String {
    Path::new(p)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn is_look_ext(ext: &str) -> bool {
    matches!(Kind::of(ext), Some(Kind::Picture | Kind::Video))
        && !matches!(
            ext,
            "svg" | "raw" | "cr2" | "nef" | "arw" | "dng" | "tif" | "tiff"
        )
}

pub fn wake(app: &AppHandle) {
    let l = &app.state::<AppState>().looks;
    *lock(&l.wake.0) = true;
    l.wake.1.notify_all();
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        power::background();
        loop {
            let state = app.state::<AppState>();
            let on = lock(&state.settings).look_enabled;
            let paused = state.looks.paused_until.load(Ordering::Relaxed);
            if paused != 0 && now() >= paused {
                state.looks.paused_until.store(0, Ordering::Relaxed);
            }
            if on
                && state.looks.paused_until.load(Ordering::Relaxed) == 0
                && !state.names.scanning.load(Ordering::Relaxed)
            {
                pass(&app);
            }
            let l = &state.looks;
            let mut woken = lock(&l.wake.0);
            if !*woken {
                woken = l
                    .wake
                    .1
                    .wait_timeout(woken, IDLE)
                    .map(|(g, _)| g)
                    .unwrap_or_else(|e| e.into_inner().0);
            }
            *woken = false;
        }
    });
}

fn enabled(app: &AppHandle) -> bool {
    lock(&app.state::<AppState>().settings).look_enabled
}

/// Waits while on battery or searching; false when look mode was turned off meanwhile.
fn polite_wait(app: &AppHandle) -> bool {
    loop {
        if !enabled(app) {
            return false;
        }
        let bar_open = app
            .get_webview_window(windows::SEARCH)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false);
        if power::on_battery() {
            std::thread::sleep(Duration::from_secs(30));
        } else if bar_open {
            std::thread::sleep(Duration::from_millis(500));
        } else {
            return true;
        }
    }
}

fn stop(app: &AppHandle, reason: &'static str, until: i64) {
    let l = &app.state::<AppState>().looks;
    *lock(&l.reason) = reason;
    l.paused_until.store(until, Ordering::Relaxed);
}

fn pass(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (folders, model, batch, cap) = {
        let s = lock(&state.settings);
        (
            s.look_folders.clone(),
            s.model.clone(),
            s.look_batch.clamp(1, 16),
            s.look_daily_cap,
        )
    };
    let Some(key) = keys::read_key() else {
        stop(app, "key", 0);
        return;
    };
    let Ok(client) = Client::new(&key, Duration::from_secs(90)) else {
        return;
    };
    let roots: Vec<std::path::PathBuf> = folders.iter().map(std::path::PathBuf::from).collect();
    let mut want: Vec<(String, u64, i64)> = match state.names.index.read() {
        Ok(idx) => idx
            .entries()
            .iter()
            .filter(|e| !e.cloud && is_look_ext(&e.ext))
            .filter(|e| roots.iter().any(|r| Path::new(&e.path).starts_with(r)))
            .map(|e| (e.path.clone(), e.size, e.mtime))
            .collect(),
        Err(_) => return,
    };
    want.sort_by_key(|w| std::cmp::Reverse(w.2));
    let known = match lock(&state.content.store)
        .as_ref()
        .and_then(|s| s.known().ok())
    {
        Some(k) => k,
        None => return,
    };
    let todo: Vec<_> = want
        .into_iter()
        .filter(|(p, size, mtime)| {
            known
                .get(&p.to_lowercase())
                .is_none_or(|k| k.look_state == 0 || k.size != *size || k.mtime != *mtime)
        })
        .collect();
    if todo.is_empty() {
        embed_all(app, &client, cap);
        return;
    }
    let l = &state.looks;
    l.running.store(true, Ordering::Relaxed);
    l.done.store(0, Ordering::Relaxed);
    l.total.store(todo.len(), Ordering::Relaxed);
    *lock(&l.reason) = "";
    let _ = app.emit("looks-progress", progress(app));
    let t = Instant::now();
    let (mut described, mut requests) = (0i64, 0i64);
    let mut last = Instant::now() - GAP;
    'batches: for chunk in todo.chunks(batch) {
        if !polite_wait(app) {
            break;
        }
        let day = api_day(now());
        let used = lock(&state.content.store)
            .as_ref()
            .and_then(|s| s.quota(&day).ok())
            .map_or(0, |q| q.0);
        if used >= cap {
            stop(app, "limit", next_reset(now()));
            break;
        }
        // Thumbnails first; files without one are recorded and never sent.
        let mut imgs = Vec::new();
        let mut files = Vec::new();
        for (i, (p, size, mtime)) in chunk.iter().enumerate() {
            let is_video = matches!(Kind::of(&ext_of(p)), Some(Kind::Video));
            let pic = if is_video {
                thumb::video_sheet(Path::new(p))
            } else {
                thumb::jpeg(Path::new(p))
            };
            match pic {
                Some(j) => {
                    imgs.push((format!("a{}", i + 1), j));
                    files.push((p, *size, *mtime));
                }
                None => {
                    if let Some(s) = lock(&state.content.store).as_ref() {
                        let _ = s.put_look(p, *size, *mtime, None, now());
                    }
                }
            }
        }
        if imgs.is_empty() {
            l.done.fetch_add(chunk.len(), Ordering::Relaxed);
            continue;
        }
        let wait = GAP.saturating_sub(last.elapsed());
        std::thread::sleep(wait);
        // Turned off while waiting: send nothing more (spec 7.2).
        if !enabled(app) {
            break;
        }
        let mut answer = describe(&client, &model, &imgs);
        last = Instant::now();
        requests += 1;
        if let Err(AiError::Quota {
            retry_after: Some(d),
        }) = &answer
        {
            // A per-minute limit: wait once, then try the same batch again.
            if *d <= Duration::from_secs(120) && enabled(app) {
                std::thread::sleep(*d);
                answer = describe(&client, &model, &imgs);
                last = Instant::now();
                requests += 1;
            }
        }
        let (looks, tokens) = match answer {
            Ok(v) => v,
            Err(AiError::Quota { .. }) => {
                stop(app, "limit", next_reset(now()));
                break 'batches;
            }
            Err(AiError::BadKey) => {
                stop(app, "key", 0);
                break 'batches;
            }
            Err(e) => {
                state
                    .log
                    .event(e.kind(), &[("look_batch", imgs.len() as i64)]);
                stop(app, "offline", now() + 300);
                break 'batches;
            }
        };
        if let Some(s) = lock(&state.content.store).as_ref() {
            let _ = s.add_quota(&day, 1, tokens);
            // shortcut: a picture the model leaves out stays undescribed and is sent again next
            // pass; add an attempt count if logs show repeats.
            for look in &looks {
                let Some(ix) = imgs.iter().position(|(id, _)| *id == look.id) else {
                    continue;
                };
                let (p, size, mtime) = files[ix];
                let row = LookRow {
                    caption: look.caption.clone(),
                    tags: look.tags.clone(),
                    text_in_image: look.text_in_image.clone(),
                    kind: look.kind.clone(),
                    model: model.clone(),
                };
                if s.put_look(p, size, mtime, Some(&row), now()).is_ok() {
                    described += 1;
                }
            }
        }
        l.done.fetch_add(chunk.len(), Ordering::Relaxed);
        let _ = app.emit("looks-progress", progress(app));
    }
    l.running.store(false, Ordering::Relaxed);
    let _ = app.emit("looks-progress", progress(app));
    state.log.event(
        "look_pass",
        &[
            ("described", described),
            ("requests", requests),
            ("ms", t.elapsed().as_millis() as i64),
        ],
    );
    embed_all(app, &client, cap);
}

/// Meaning vectors for descriptions that have none (issue #54), a batch of descriptions per
/// request, within the same daily cap and pauses as describing. Sends description text only,
/// never a picture again. A failure here never stops describing, except the daily limit or a bad key.
fn embed_all(app: &AppHandle, client: &Client, cap: i64) {
    let state = app.state::<AppState>();
    let mut last = Instant::now() - GAP;
    let mut done = 0i64;
    loop {
        if state.looks.paused_until.load(Ordering::Relaxed) != 0 || !polite_wait(app) {
            break;
        }
        let todo = match lock(&state.content.store)
            .as_ref()
            .and_then(|s| s.pending_vecs(embed::BATCH).ok())
        {
            Some(t) if !t.is_empty() => t,
            _ => break,
        };
        let day = api_day(now());
        let used = lock(&state.content.store)
            .as_ref()
            .and_then(|s| s.quota(&day).ok())
            .map_or(0, |q| q.0);
        if used >= cap {
            stop(app, "limit", next_reset(now()));
            break;
        }
        std::thread::sleep(GAP.saturating_sub(last.elapsed()));
        if !enabled(app) {
            break;
        }
        let texts: Vec<String> = todo
            .iter()
            .map(|(_, caption, tags, text)| embed::doc_text(caption, tags, text))
            .collect();
        let mut answer = embed::docs(client, &texts);
        last = Instant::now();
        if let Err(AiError::Quota {
            retry_after: Some(d),
        }) = &answer
        {
            if *d <= Duration::from_secs(120) && enabled(app) {
                std::thread::sleep(*d);
                answer = embed::docs(client, &texts);
                last = Instant::now();
            }
        }
        match answer {
            Ok(vecs) => {
                if let Some(s) = lock(&state.content.store).as_ref() {
                    let _ = s.add_quota(&day, 1, 0);
                    for ((id, ..), v) in todo.iter().zip(&vecs) {
                        let _ = s.put_vec(*id, &vector::quantize(v));
                    }
                }
                done += vecs.len() as i64;
            }
            Err(AiError::Quota { .. }) => {
                stop(app, "limit", next_reset(now()));
                break;
            }
            Err(AiError::BadKey) => {
                stop(app, "key", 0);
                break;
            }
            Err(e) => {
                state
                    .log
                    .event(e.kind(), &[("embed_batch", texts.len() as i64)]);
                break;
            }
        }
    }
    if done > 0 {
        state.log.event("embed_pass", &[("embedded", done)]);
    }
}

#[tauri::command]
pub fn looks_status(app: AppHandle) -> Progress {
    progress(&app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_day_and_reset_follow_pacific_midnight() {
        // 2026-12-10 07:59 UTC is still Dec 9 in California; 08:00 is Dec 10.
        let d10 = 1_796_860_800;
        assert_eq!(api_day(d10 + 7 * 3600 + 3599), "2026-12-09");
        assert_eq!(api_day(d10 + 8 * 3600), "2026-12-10");
        assert_eq!(next_reset(d10 + 3600), d10 + 8 * 3600);
        assert_eq!(next_reset(d10 + 9 * 3600), d10 + 86_400 + 8 * 3600);
    }

    #[test]
    fn look_extensions() {
        for e in [
            "jpg", "jpeg", "png", "heic", "webp", "gif", "bmp", "mp4", "mov", "mkv", "avi", "wmv",
        ] {
            assert!(is_look_ext(e), "{e}");
        }
        for e in ["pdf", "svg", "dng", "txt", "mp3"] {
            assert!(!is_look_ext(e), "{e}");
        }
    }
}

#[derive(Serialize)]
pub struct Info {
    #[serde(flatten)]
    pub progress: Progress,
    pub folders: Vec<String>,
    /// Pictures and videos in the look folders not described yet.
    pub pending: usize,
    /// About how many days that takes at the daily cap.
    pub days: i64,
    pub key: bool,
}

/// Everything the Photos section and the consent screen show (spec 7.2).
#[tauri::command]
pub fn looks_info(app: AppHandle) -> Info {
    let state = app.state::<AppState>();
    let (folders, batch, cap) = {
        let s = lock(&state.settings);
        (
            s.look_folders.clone(),
            s.look_batch.max(1),
            s.look_daily_cap.max(1),
        )
    };
    let roots: Vec<std::path::PathBuf> = folders.iter().map(std::path::PathBuf::from).collect();
    let known = lock(&state.content.store)
        .as_ref()
        .and_then(|s| s.known().ok())
        .unwrap_or_default();
    let pending = state.names.index.read().map_or(0, |idx| {
        idx.entries()
            .iter()
            .filter(|e| !e.cloud && is_look_ext(&e.ext))
            .filter(|e| roots.iter().any(|r| Path::new(&e.path).starts_with(r)))
            .filter(|e| {
                known
                    .get(&e.path.to_lowercase())
                    .is_none_or(|k| k.look_state == 0)
            })
            .count()
    });
    let per_day = (batch as i64) * cap;
    Info {
        progress: progress(&app),
        folders,
        pending,
        days: (pending as i64 + per_day - 1) / per_day,
        key: keys::read_key().is_some(),
    }
}

/// Turns look mode on (only after the consent screen) or off (stops before the next request).
#[tauri::command]
pub fn looks_enable(app: AppHandle, on: bool) -> Info {
    let state = app.state::<AppState>();
    {
        let mut s = lock(&state.settings);
        s.look_enabled = on;
        let _ = s.save(&crate::settings_path());
    }
    state.log.event("look_mode", &[("on", on as i64)]);
    if on {
        state.looks.paused_until.store(0, Ordering::Relaxed);
        wake(&app);
    }
    looks_info(app)
}

/// Sets which folders look mode describes. Folders must exist.
#[tauri::command]
pub fn looks_folders_set(app: AppHandle, folders: Vec<String>) -> Info {
    let state = app.state::<AppState>();
    {
        let mut s = lock(&state.settings);
        s.look_folders = folders
            .into_iter()
            .filter(|f| Path::new(f).is_dir())
            .take(32)
            .collect();
        let _ = s.save(&crate::settings_path());
    }
    wake(&app);
    looks_info(app)
}

/// Settings > Delete descriptions: removes every stored description (spec 7.2).
#[tauri::command]
pub fn looks_clear(app: AppHandle) -> Info {
    if let Some(s) = lock(&app.state::<AppState>().content.store).as_ref() {
        let _ = s.clear_looks();
    }
    looks_info(app)
}
