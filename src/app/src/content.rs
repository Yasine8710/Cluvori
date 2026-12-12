//! The content job (spec 5, 6; issue #10): reads the text inside documents into `cluvori.db` in
//! the background. Low priority, pauses on battery and while the bar is open, re-reads only files
//! whose size or date changed, resumes after a restart, and forgets files that are gone.

use crate::{lock, windows, AppState};
use cluvori_core::extract::{extract, read_limit, readable};
use cluvori_core::store::Store;
use cluvori_win::{folders, power};
use serde::Serialize;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Files bigger than this are found by name only (spec 6).
const MAX_FILE: u64 = 300 * 1024 * 1024;
/// A file that takes longer than this to read is skipped (issue #11).
const PER_FILE: Duration = Duration::from_secs(10);
const BATCH: usize = 25;
/// Even with no change reported, look again this often.
const IDLE: Duration = Duration::from_secs(600);

#[derive(Default)]
pub struct Content {
    pub store: Mutex<Option<Store>>,
    pub running: AtomicBool,
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    wake: (Mutex<bool>, Condvar),
}

#[derive(Serialize, Clone)]
pub struct Progress {
    pub running: bool,
    pub done: usize,
    pub total: usize,
}

pub fn progress(c: &Content) -> Progress {
    Progress {
        running: c.running.load(Ordering::Relaxed),
        done: c.done.load(Ordering::Relaxed),
        total: c.total.load(Ordering::Relaxed),
    }
}

impl Content {
    pub fn open() -> Self {
        Self {
            store: Mutex::new(Store::open(&folders::data_dir().join("cluvori.db")).ok()),
            ..Default::default()
        }
    }
}

/// Asks the job to look again now (files changed, folders changed).
pub fn wake(app: &AppHandle) {
    let c = &app.state::<AppState>().content;
    *lock(&c.wake.0) = true;
    c.wake.1.notify_all();
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        power::background();
        loop {
            let state = app.state::<AppState>();
            let enabled = lock(&state.settings).content_search;
            if enabled && !state.names.scanning.load(Ordering::Relaxed) {
                pass(&app);
            }
            let c = &state.content;
            let mut woken = lock(&c.wake.0);
            if !*woken {
                woken = c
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

/// Waits while the PC is on battery or the person is searching.
fn polite_wait(app: &AppHandle) {
    loop {
        let bar_open = app
            .get_webview_window(windows::SEARCH)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false);
        if power::on_battery() {
            std::thread::sleep(Duration::from_secs(30));
        } else if bar_open {
            std::thread::sleep(Duration::from_millis(500));
        } else {
            return;
        }
    }
}

/// Reads one file on its own thread so a stuck file cannot stop the job.
fn read_text(path: String, ext: String) -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let text = std::fs::File::open(&path)
            .and_then(|f| f.take(read_limit(&ext)).read_to_end(&mut bytes))
            .ok()
            .and_then(|_| extract(&ext, &bytes));
        let _ = tx.send(text);
    });
    rx.recv_timeout(PER_FILE).ok().flatten()
}

fn pass(app: &AppHandle) {
    let state = app.state::<AppState>();
    let c = &state.content;
    let t = Instant::now();
    // What should be read: readable, local, not huge. Documents, Desktop, Downloads first.
    let roots = lock(&state.settings).folders.clone();
    let mut want: Vec<(String, String, u64, i64, i32)> = match state.names.index.read() {
        Ok(idx) => idx
            .entries()
            .iter()
            .filter(|e| readable(&e.ext) && !e.cloud && e.size <= MAX_FILE)
            .map(|e| {
                let order = roots
                    .get(e.root as usize)
                    .and_then(|r| std::path::Path::new(r).file_name())
                    .map(|n| match n.to_string_lossy().to_lowercase().as_str() {
                        "documents" => 0,
                        "desktop" => 1,
                        "downloads" => 2,
                        _ => 3,
                    })
                    .unwrap_or(3);
                (e.path.clone(), e.ext.clone(), e.size, e.mtime, order)
            })
            .collect(),
        Err(_) => return,
    };
    want.sort_by_key(|w| (w.4, std::cmp::Reverse(w.3)));
    let known = {
        let guard = lock(&c.store);
        let Some(store) = guard.as_ref() else { return };
        store.known().unwrap_or_default()
    };
    // Files gone from the name list (deleted, excluded, folder removed) are forgotten, with
    // their text and description. Pictures stay: the look job owns them.
    let listed: std::collections::HashSet<String> = match state.names.index.read() {
        Ok(idx) => idx
            .entries()
            .iter()
            .map(|e| e.path.to_lowercase())
            .collect(),
        Err(_) => return,
    };
    let gone: Vec<String> = known
        .keys()
        .filter(|k| !listed.contains(*k))
        .cloned()
        .collect();
    let todo: Vec<_> = want
        .into_iter()
        .filter(|(p, _, size, mtime, _)| {
            known
                .get(&p.to_lowercase())
                .is_none_or(|k| k.size != *size || k.mtime != *mtime || k.content_state == 0)
        })
        .collect();
    if todo.is_empty() && gone.is_empty() {
        return;
    }
    c.running.store(true, Ordering::Relaxed);
    c.done.store(0, Ordering::Relaxed);
    c.total.store(todo.len(), Ordering::Relaxed);
    let _ = app.emit("content-progress", progress(c));
    if !gone.is_empty() {
        let mut guard = lock(&c.store);
        if let Some(store) = guard.as_mut() {
            let _ = store.batch(|s| gone.iter().try_for_each(|p| s.forget(p)));
        }
    }
    let (mut with_text, mut without) = (0i64, 0i64);
    for chunk in todo.chunks(BATCH) {
        if !lock(&state.settings).content_search {
            break;
        }
        let mut read = Vec::with_capacity(chunk.len());
        for (path, ext, size, mtime, _) in chunk {
            polite_wait(app);
            let text = read_text(path.clone(), ext.clone());
            if text.is_some() {
                with_text += 1;
            } else {
                without += 1;
            }
            read.push((path, *size, *mtime, text));
        }
        {
            let mut guard = lock(&c.store);
            let Some(store) = guard.as_mut() else { break };
            let _ = store.batch(|s| {
                read.iter().try_for_each(|(p, size, mtime, text)| {
                    s.put_text(p, *size, *mtime, text.as_deref())
                })
            });
        }
        c.done.fetch_add(chunk.len(), Ordering::Relaxed);
        let _ = app.emit("content-progress", progress(c));
    }
    c.running.store(false, Ordering::Relaxed);
    let _ = app.emit("content-progress", progress(c));
    state.log.event(
        "content_pass",
        &[
            ("read", with_text),
            ("no_text", without),
            ("forgotten", gone.len() as i64),
            ("ms", t.elapsed().as_millis() as i64),
        ],
    );
}

#[tauri::command]
pub fn content_status(state: tauri::State<'_, AppState>) -> Progress {
    progress(&state.content)
}
