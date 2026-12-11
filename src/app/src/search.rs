//! The search command and what can be done with a result (spec 4.2; issues #7, #8).

use crate::{lock, AppState};
use base64::Engine;
use cluvori_core::names::Entry;
use cluvori_core::query::{day_string, Chip, FindQuery};
use cluvori_core::rank::{self, Ctx, Why};
use cluvori_core::vector;
use cluvori_win::{folders, shell};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;
use tauri::{AppHandle, Manager};

const LIMIT: usize = 50;
const RECENT: usize = 12;

#[derive(Default)]
pub struct Results {
    /// Paths of the rows on screen: open, reveal, copy and drag accept only these.
    pub shown: Mutex<HashSet<String>>,
    /// Times each file was opened from Cluvori (ranking boost), kept in opened.json.
    pub opened: Mutex<HashMap<String, u32>>,
    pub icons: Mutex<HashMap<String, String>>,
    /// The last described sentence's meaning vector, reused when a chip is removed.
    pub qvec: Mutex<Option<Vec<i8>>>,
}

impl Results {
    pub fn load() -> Self {
        let opened = std::fs::read_to_string(opened_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self {
            opened: Mutex::new(opened),
            ..Default::default()
        }
    }
}

fn opened_path() -> PathBuf {
    folders::data_dir().join("opened.json")
}

#[derive(Serialize, Clone)]
pub struct Row {
    pub path: String,
    pub name: String,
    /// "Documents › Invoices"
    pub place: String,
    pub ext: String,
    pub size: u64,
    pub mtime: i64,
    pub why: Why,
    pub cloud: bool,
    /// Words from inside the file around the match.
    pub snippet: Option<String>,
    /// What a picture shows, when look mode described it and that matched.
    pub caption: Option<String>,
    /// A picture or video (the bar shows a grid when most rows are).
    pub visual: bool,
}

#[derive(Serialize, Default)]
pub struct Found {
    pub rows: Vec<Row>,
    /// How the AI understood a described search (kept by the page for chip edits).
    pub query: Option<FindQuery>,
    pub chips: Vec<Chip>,
    /// Plain words when the AI could not help (no key, offline, busy); local rows stay.
    pub note: Option<String>,
    pub ms: u64,
    pub recent: bool,
    pub scanning: bool,
    pub files: usize,
    pub about: usize,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Desktop, Downloads and Documents first; Pictures and Videos next; others after.
fn priors(folders: &[String]) -> Vec<i32> {
    folders
        .iter()
        .map(|f| {
            let last = Path::new(f)
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            match last.as_str() {
                "desktop" | "downloads" | "documents" => 3,
                "pictures" | "videos" => 2,
                _ => 1,
            }
        })
        .collect()
}

/// Where a file lives, said simply: the searched folder's name, then the folders below it.
fn place(e: &Entry, roots: &[String]) -> String {
    let dir = Path::new(&e.path).parent().unwrap_or(Path::new(""));
    let Some(root) = roots.get(e.root as usize).map(Path::new) else {
        return dir.display().to_string();
    };
    let mut parts: Vec<String> = root
        .file_name()
        .map(|n| vec![n.to_string_lossy().to_string()])
        .unwrap_or_default();
    if let Ok(rel) = dir.strip_prefix(root) {
        parts.extend(rel.iter().map(|c| c.to_string_lossy().to_string()));
    }
    parts.join(" › ")
}

pub fn row(e: &Entry, why: Why, roots: &[String]) -> Row {
    Row {
        path: e.path.clone(),
        name: e.name.clone(),
        place: place(e, roots),
        ext: e.ext.clone(),
        size: e.size,
        mtime: e.mtime,
        why,
        cloud: e.cloud,
        snippet: None,
        caption: None,
        visual: crate::looks::is_look_ext(&e.ext),
    }
}

/// Pictures whose stored description matches `text` (English words).
fn look_paths(state: &AppState, text: &str) -> Vec<String> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    lock(&state.content.store)
        .as_ref()
        .and_then(|st| st.search_looks(text, LIMIT).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|h| h.path)
        .collect()
}

/// Pictures closest in meaning to the sentence, when it has a vector (issue #54).
fn near_paths(state: &AppState, qvec: Option<&[i8]>) -> Vec<String> {
    let Some(v) = qvec else {
        return Vec::new();
    };
    lock(&state.content.store)
        .as_ref()
        .and_then(|st| st.nearest(v, LIMIT).ok())
        .map(|near| vector::keep(&near))
        .unwrap_or_default()
}

/// Adds the description under rows that were found by what they show.
fn add_captions(state: &AppState, rows: &mut [Row], looked: &[String]) {
    let set: HashSet<&String> = looked.iter().collect();
    if let Some(st) = lock(&state.content.store).as_ref() {
        for r in rows.iter_mut().filter(|r| set.contains(&r.path)).take(20) {
            r.caption = st.caption(&r.path).ok().flatten();
        }
    }
}

#[tauri::command]
pub fn search(app: AppHandle, text: String) -> Found {
    let t = Instant::now();
    let state = app.state::<AppState>();
    let text: String = text.chars().take(300).collect();
    let roots = lock(&state.settings).folders.clone();
    let pri = priors(&roots);
    let opened = lock(&state.results.opened).clone();
    let opened_fn = |p: &str| opened.get(p).copied().unwrap_or(0);
    let ctx = Ctx {
        now: now(),
        priors: &pri,
        opened: &opened_fn,
    };
    let recent = text.trim().is_empty();
    // Text inside documents (spec 5): looked up before taking the name list's lock.
    // One or two letters match half of every document: names only until a word is longer.
    let short = text.split_whitespace().all(|w| w.chars().count() < 3);
    let content_paths: Vec<String> = if recent || short {
        Vec::new()
    } else {
        lock(&state.content.store)
            .as_ref()
            .and_then(|st| st.search_content(&text, LIMIT).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|h| h.path)
            .collect()
    };
    let looked: Vec<String> = if recent || short {
        Vec::new()
    } else {
        look_paths(&state, &text)
    };
    let mut rows: Vec<Row> = match state.names.index.read() {
        Ok(idx) => {
            let names = rank::search(&idx, &text, &ctx, if recent { RECENT } else { LIMIT });
            let content: Vec<usize> = content_paths
                .iter()
                .filter_map(|p| idx.position(p))
                .collect();
            let looks: Vec<usize> = looked.iter().filter_map(|p| idx.position(p)).collect();
            let merged = rank::merge(&idx, names, &content, &text, &ctx, LIMIT);
            rank::merge_looks(&idx, merged, &looks, &text, &ctx, LIMIT)
                .into_iter()
                .map(|h| row(&idx.entries()[h.ix], h.why, &roots))
                .collect()
        }
        Err(_) => Vec::new(),
    };
    add_captions(&state, &mut rows, &looked);
    // Snippets for the first rows whose text matched.
    let in_text: HashSet<&String> = content_paths.iter().collect();
    let want: Vec<String> = rows
        .iter()
        .filter(|r| in_text.contains(&r.path))
        .take(10)
        .map(|r| r.path.clone())
        .collect();
    if !want.is_empty() {
        if let Some(st) = lock(&state.content.store).as_ref() {
            let mut sn = st.snippets(&want, &text);
            for r in rows.iter_mut() {
                r.snippet = sn.remove(&r.path);
            }
        }
    }
    *lock(&state.results.shown) = rows.iter().map(|r| r.path.clone()).collect();
    let p = crate::names::progress(&state.names);
    let ms = t.elapsed().as_millis() as u64;
    state
        .log
        .event("search", &[("rows", rows.len() as i64), ("ms", ms as i64)]);
    Found {
        rows,
        ms,
        recent,
        scanning: p.scanning,
        files: p.files,
        about: p.about,
        ..Default::default()
    }
}

/// Runs a described query locally: filters, names, synonyms, text (and later picture looks).
fn run_query(app: &AppHandle, q: &FindQuery, qvec: Option<&[i8]>, t: Instant) -> Found {
    let state = app.state::<AppState>();
    let roots = lock(&state.settings).folders.clone();
    let pri = priors(&roots);
    let opened = lock(&state.results.opened).clone();
    let opened_fn = |p: &str| opened.get(p).copied().unwrap_or(0);
    let ctx = Ctx {
        now: now(),
        priors: &pri,
        opened: &opened_fn,
    };
    let joined = q.text_words();
    let content_paths: Vec<String> = if joined.trim().is_empty() {
        Vec::new()
    } else {
        lock(&state.content.store)
            .as_ref()
            .and_then(|st| st.search_content(&joined, LIMIT * 2).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|h| h.path)
            .collect()
    };
    let look_words = q.look_words();
    let looked = vector::fuse(&look_paths(&state, &look_words), &near_paths(&state, qvec));
    let mut rows: Vec<Row> = match state.names.index.read() {
        Ok(idx) => {
            let content: Vec<usize> = content_paths
                .iter()
                .filter_map(|p| idx.position(p))
                .collect();
            let looks: Vec<usize> = looked.iter().filter_map(|p| idx.position(p)).collect();
            rank::search_query(&idx, q, &ctx, &content, &looks, LIMIT)
                .into_iter()
                .map(|h| row(&idx.entries()[h.ix], h.why, &roots))
                .collect()
        }
        Err(_) => Vec::new(),
    };
    let in_text: HashSet<&String> = content_paths.iter().collect();
    let want: Vec<String> = rows
        .iter()
        .filter(|r| in_text.contains(&r.path))
        .take(10)
        .map(|r| r.path.clone())
        .collect();
    if !want.is_empty() {
        if let Some(st) = lock(&state.content.store).as_ref() {
            let mut sn = st.snippets(&want, &joined);
            for r in rows.iter_mut() {
                r.snippet = sn.remove(&r.path);
            }
        }
    }
    add_captions(&state, &mut rows, &looked);
    *lock(&state.results.shown) = rows.iter().map(|r| r.path.clone()).collect();
    let p = crate::names::progress(&state.names);
    Found {
        rows,
        chips: q.chips(now()),
        query: Some(q.clone()),
        ms: t.elapsed().as_millis() as u64,
        scanning: p.scanning,
        files: p.files,
        about: p.about,
        ..Default::default()
    }
}

/// A described search (spec 4.2 step 3): one AI call turns the sentence into filters, then the
/// search runs locally. When the AI cannot help, the plain search runs and `note` says why.
#[tauri::command]
pub async fn describe(app: AppHandle, text: String, locale: String) -> Found {
    let t = Instant::now();
    let text: String = text.chars().take(300).collect();
    let locale: String = locale
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(20)
        .collect();
    let model = cluvori_core::SEARCH_MODEL.to_string();
    let today = day_string(now());
    let n = now();
    let sentence = text.clone();
    // The sentence's meaning vector, asked at the same time as the filters, only when pictures
    // have vectors (look mode). It sends the same sentence, nothing else (spec 7.1).
    let has_vecs = lock(&app.state::<AppState>().content.store)
        .as_ref()
        .is_some_and(|s| s.has_vecs());
    let to_embed = text.clone();
    let embedded = tauri::async_runtime::spawn_blocking(move || -> Option<Vec<i8>> {
        if !has_vecs {
            return None;
        }
        let key = cluvori_win::keys::read_key()?;
        let c = cluvori_ai::Client::new(&key, std::time::Duration::from_secs(4)).ok()?;
        let v = cluvori_ai::embed::query(&c, &to_embed).ok()?;
        Some(vector::quantize(&v))
    });
    let asked = tauri::async_runtime::spawn_blocking(move || {
        let key = cluvori_win::keys::read_key().ok_or(cluvori_ai::AiError::BadKey)?;
        let c = cluvori_ai::Client::new(&key, std::time::Duration::from_secs(4))?;
        cluvori_ai::find::find(&c, &model, &sentence, &today, &locale, n)
    })
    .await
    .unwrap_or(Err(cluvori_ai::AiError::Network));
    let qvec = embedded.await.ok().flatten();
    let ai_ms = t.elapsed().as_millis() as i64;
    let state = app.state::<AppState>();
    *lock(&state.results.qvec) = qvec.clone();
    match asked {
        Ok(q) => {
            let found = run_query(&app, &q, qvec.as_deref(), t);
            state.log.event(
                "describe",
                &[
                    ("ai_ms", ai_ms),
                    ("rows", found.rows.len() as i64),
                    ("chips", found.chips.len() as i64),
                    ("vec", i64::from(qvec.is_some())),
                ],
            );
            found
        }
        Err(e) => {
            state.log.event(e.kind(), &[("ai_ms", ai_ms)]);
            let mut found = search(app.clone(), text);
            found.note = Some(match e {
                cluvori_ai::AiError::BadKey if cluvori_win::keys::read_key().is_none() => {
                    "Add a free Gemini key in Settings to search by describing.".into()
                }
                other => format!("{} Showing plain matches.", other.message()),
            });
            found
        }
    }
}

/// The page removed a chip: run the query without it locally, no AI. The query comes back from
/// the page, so it is validated again.
#[tauri::command]
pub fn search_without(app: AppHandle, query: FindQuery, field: String, value: String) -> Found {
    let q = query.without(&field, &value).sanitized(now());
    let qvec = lock(&app.state::<AppState>().results.qvec).clone();
    run_query(&app, &q, qvec.as_deref(), Instant::now())
}

/// Whether a described search is possible and the text reads like one.
#[tauri::command]
pub fn wants_describe(text: String) -> bool {
    cluvori_core::query::looks_like_description(&text) && cluvori_win::keys::read_key().is_some()
}

/// Icons for these extensions, as data URIs, from Windows (cached per extension).
#[tauri::command]
pub fn icons(app: AppHandle, exts: Vec<String>) -> HashMap<String, String> {
    let state = app.state::<AppState>();
    let mut cache = lock(&state.results.icons);
    for ext in exts.into_iter().take(64) {
        let ext: String = ext
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(12)
            .collect();
        if cache.contains_key(&ext) {
            continue;
        }
        let uri = shell::icon_png(if ext.is_empty() { "file" } else { &ext })
            .map(|png| {
                format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(png)
                )
            })
            .unwrap_or_default();
        cache.insert(ext, uri);
    }
    cache.clone()
}

fn allowed(app: &AppHandle, path: &str) -> Result<PathBuf, String> {
    if lock(&app.state::<AppState>().results.shown).contains(path) {
        Ok(PathBuf::from(path))
    } else {
        Err("not a result".into())
    }
}

/// `open`, `reveal` or `copy` a result. Only paths on screen are accepted.
#[tauri::command]
pub fn result_act(app: AppHandle, path: String, action: String) -> Result<(), String> {
    let p = allowed(&app, &path)?;
    let state = app.state::<AppState>();
    let ok = match action.as_str() {
        "open" => {
            let ok = shell::open(&p);
            if ok {
                let mut o = lock(&state.results.opened);
                *o.entry(path.clone()).or_default() += 1;
                if o.len() > 500 {
                    // Forget the least opened so the file stays small.
                    let mut v: Vec<_> = o.drain().collect();
                    v.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
                    v.truncate(400);
                    o.extend(v);
                }
                let _ = std::fs::write(
                    opened_path(),
                    serde_json::to_string(&*o).unwrap_or_default(),
                );
            } else if !p.exists() {
                // Moved or deleted since the walk: drop it (architecture 8).
                if let Ok(mut idx) = state.names.index.write() {
                    idx.remove(&path);
                }
                return Err("gone".into());
            }
            ok
        }
        "reveal" => shell::reveal(&p),
        "copy" => shell::copy_text(&path),
        _ => return Err("unknown action".into()),
    };
    state.log.event("act", &[("ok", ok as i64)]);
    if ok {
        Ok(())
    } else {
        Err("failed".into())
    }
}

/// Starts dragging a result out of the bar into another app.
#[tauri::command]
pub fn drag_out(app: AppHandle, path: String) -> Result<(), String> {
    let p = allowed(&app, &path)?;
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let Some(win) = app.get_webview_window(crate::windows::SEARCH) else {
        return Err("no window".into());
    };
    let image = shell::icon_png(&ext).unwrap_or_default();
    let w = win.clone();
    app.run_on_main_thread(move || {
        let _ = drag::start_drag(
            &w,
            drag::DragItem::Files(vec![p]),
            drag::Image::Raw(image),
            |_, _| {},
            drag::Options::default(),
        );
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_is_root_name_then_subfolders() {
        let roots = vec![r"C:\Users\a\Documents".to_string()];
        let e = Entry::new(
            r"C:\Users\a\Documents\Invoices\2025\x.pdf".into(),
            1,
            0,
            false,
            0,
        );
        assert_eq!(place(&e, &roots), "Documents › Invoices › 2025");
        let top = Entry::new(r"C:\Users\a\Documents\x.pdf".into(), 1, 0, false, 0);
        assert_eq!(place(&top, &roots), "Documents");
    }

    #[test]
    fn priors_by_folder_name() {
        let f = [r"C:\u\Desktop", r"C:\u\Pictures", r"D:\Work"].map(String::from);
        assert_eq!(priors(&f), vec![3, 2, 1]);
    }
}

/// Small thumbnails (160 px) of picture results, as data URIs. Only rows on screen.
#[tauri::command]
pub async fn thumbs(app: AppHandle, paths: Vec<String>) -> HashMap<String, String> {
    let shown = lock(&app.state::<AppState>().results.shown).clone();
    let paths: Vec<String> = paths
        .into_iter()
        .filter(|p| shown.contains(p))
        .take(60)
        .collect();
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .into_iter()
            .filter_map(|p| {
                let jpeg = cluvori_win::thumb::small(Path::new(&p), 160)?;
                let uri = format!(
                    "data:image/jpeg;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(jpeg)
                );
                Some((p, uri))
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}
