//! `cluvori.db` (architecture 3; issue #10): which files were read, their text for content search,
//! and later photo descriptions. SQLite with FTS5; text is matched in folded form (our `fold`:
//! case, accents, Arabic forms) and the original is kept, deflated, for snippets.

use crate::normalize::{fold, fold_map, words};
use rusqlite::types::ValueRef;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::Path;

const SCHEMA_VERSION: i64 = 2;

pub struct Store {
    db: Connection,
}

/// Read state of a file's text.
pub const CONTENT_OK: i64 = 1;
/// Read, but no text (scanned PDF, empty, broken, encrypted, too slow).
pub const CONTENT_NONE: i64 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub id: i64,
    pub size: u64,
    pub mtime: i64,
    pub content_state: i64,
    pub look_state: i64,
}

/// Described (look mode).
pub const LOOK_OK: i64 = 1;
/// No thumbnail could be made (no codec): not sent, not retried until the file changes.
pub const LOOK_NONE: i64 = 2;

/// A stored picture description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookRow {
    pub caption: String,
    pub tags: Vec<String>,
    pub text_in_image: String,
    pub kind: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContentHit {
    pub path: String,
    /// bm25: lower is better.
    pub rank: f64,
}

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Store> {
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> rusqlite::Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> rusqlite::Result<Store> {
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=ON;
             PRAGMA journal_size_limit=1048576;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )?;
        let v: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v < 1 {
            // Migration 1: the first schema.
            db.execute_batch(
                "CREATE TABLE IF NOT EXISTS files(
                    id INTEGER PRIMARY KEY,
                    path TEXT NOT NULL UNIQUE COLLATE NOCASE,
                    size INTEGER NOT NULL,
                    mtime INTEGER NOT NULL,
                    content_state INTEGER NOT NULL DEFAULT 0,
                    look_state INTEGER NOT NULL DEFAULT 0);
                 CREATE TABLE IF NOT EXISTS texts(
                    file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
                    raw TEXT NOT NULL);
                 CREATE VIRTUAL TABLE IF NOT EXISTS content USING fts5(
                    folded, tokenize = 'unicode61 remove_diacritics 0');
                 CREATE TABLE IF NOT EXISTS looks(
                    file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
                    caption TEXT NOT NULL, tags TEXT NOT NULL, text_in_image TEXT NOT NULL,
                    kind TEXT NOT NULL, model TEXT NOT NULL, described_at INTEGER NOT NULL);
                 CREATE VIRTUAL TABLE IF NOT EXISTS looks_fts USING fts5(
                    folded, tokenize = 'unicode61 remove_diacritics 0');
                 CREATE TABLE IF NOT EXISTS quota(
                    day TEXT PRIMARY KEY, requests INTEGER NOT NULL, tokens INTEGER NOT NULL);
                 PRAGMA user_version = 1;",
            )?;
        }
        if v < 2 && migrate_2(&db).is_err() {
            // Plain rows stay readable (`unpack`): the next start tries again.
            let _ = db.execute_batch("ROLLBACK");
        }
        // Meaning vectors of picture descriptions (issue #54): an added table, no rewrite.
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS look_vecs(
                file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
                v BLOB NOT NULL);",
        )?;
        debug_assert_eq!(SCHEMA_VERSION, 2);
        Ok(Store { db })
    }

    pub fn conn(&self) -> &Connection {
        &self.db
    }

    /// What the store knows, by lower-case path, to skip unchanged files.
    pub fn known(&self) -> rusqlite::Result<HashMap<String, Known>> {
        let mut st = self
            .db
            .prepare("SELECT id, path, size, mtime, content_state, look_state FROM files")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(1)?.to_lowercase(),
                Known {
                    id: r.get(0)?,
                    size: r.get::<_, i64>(2)? as u64,
                    mtime: r.get(3)?,
                    content_state: r.get(4)?,
                    look_state: r.get(5)?,
                },
            ))
        })?;
        rows.collect()
    }

    fn file_id(&self, path: &str, size: u64, mtime: i64) -> rusqlite::Result<i64> {
        self.db.execute(
            // A changed file must be read and described again by both jobs.
            "INSERT INTO files(path, size, mtime) VALUES(?1, ?2, ?3)
             ON CONFLICT(path) DO UPDATE SET
               content_state = CASE WHEN size != excluded.size OR mtime != excluded.mtime
                                    THEN 0 ELSE content_state END,
               look_state = CASE WHEN size != excluded.size OR mtime != excluded.mtime
                                 THEN 0 ELSE look_state END,
               size = excluded.size, mtime = excluded.mtime",
            params![path, size as i64, mtime],
        )?;
        self.db
            .query_row("SELECT id FROM files WHERE path = ?1", [path], |r| r.get(0))
    }

    /// Stores (or replaces) the text of a file; `None` records that it has no text.
    pub fn put_text(
        &self,
        path: &str,
        size: u64,
        mtime: i64,
        text: Option<&str>,
    ) -> rusqlite::Result<()> {
        let id = self.file_id(path, size, mtime)?;
        self.db
            .execute("DELETE FROM content WHERE rowid = ?1", [id])?;
        self.db
            .execute("DELETE FROM texts WHERE file_id = ?1", [id])?;
        let state = match text {
            Some(t) => {
                self.db.execute(
                    "INSERT INTO content(rowid, folded) VALUES(?1, ?2)",
                    params![id, fold(t)],
                )?;
                self.db.execute(
                    "INSERT INTO texts(file_id, raw) VALUES(?1, ?2)",
                    params![id, pack(t)],
                )?;
                CONTENT_OK
            }
            None => CONTENT_NONE,
        };
        self.db.execute(
            "UPDATE files SET content_state = ?2 WHERE id = ?1",
            params![id, state],
        )?;
        Ok(())
    }

    /// Stores (or replaces) a picture's description; `None`: no thumbnail could be made.
    pub fn put_look(
        &self,
        path: &str,
        size: u64,
        mtime: i64,
        look: Option<&LookRow>,
        now: i64,
    ) -> rusqlite::Result<()> {
        let id = self.file_id(path, size, mtime)?;
        self.db
            .execute("DELETE FROM looks_fts WHERE rowid = ?1", [id])?;
        self.db
            .execute("DELETE FROM looks WHERE file_id = ?1", [id])?;
        self.db
            .execute("DELETE FROM look_vecs WHERE file_id = ?1", [id])?;
        let state = match look {
            Some(l) => {
                let tags = l.tags.join(" ");
                self.db.execute(
                    "INSERT INTO looks(file_id, caption, tags, text_in_image, kind, model, described_at)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![id, l.caption, tags, l.text_in_image, l.kind, l.model, now],
                )?;
                let folded = fold(&format!(
                    "{} {} {} {}",
                    l.caption, tags, l.text_in_image, l.kind
                ));
                self.db.execute(
                    "INSERT INTO looks_fts(rowid, folded) VALUES(?1, ?2)",
                    params![id, folded],
                )?;
                LOOK_OK
            }
            None => LOOK_NONE,
        };
        self.db.execute(
            "UPDATE files SET look_state = ?2 WHERE id = ?1",
            params![id, state],
        )?;
        Ok(())
    }

    /// Pictures whose description holds the words (all first, then any), best first.
    pub fn search_looks(&self, query: &str, limit: usize) -> rusqlite::Result<Vec<ContentHit>> {
        let run = |m: &str| -> rusqlite::Result<Vec<ContentHit>> {
            let mut st = self.db.prepare(
                "SELECT f.path, bm25(looks_fts) AS r FROM looks_fts
                 JOIN files f ON f.id = looks_fts.rowid
                 WHERE looks_fts MATCH ?1 ORDER BY r LIMIT ?2",
            )?;
            let rows = st.query_map(params![m, limit as i64], |r| {
                Ok(ContentHit {
                    path: r.get(0)?,
                    rank: r.get(1)?,
                })
            })?;
            rows.collect()
        };
        let Some(all) = match_expr(query, " AND ") else {
            return Ok(Vec::new());
        };
        let mut hits = run(&all)?;
        if hits.len() < 5 {
            if let Some(any) = match_expr(query, " OR ") {
                for h in run(&any)? {
                    if hits.len() < limit && !hits.iter().any(|x| x.path == h.path) {
                        hits.push(h);
                    }
                }
            }
        }
        Ok(hits)
    }

    /// The description shown under a picture result.
    pub fn caption(&self, path: &str) -> rusqlite::Result<Option<String>> {
        self.db
            .query_row(
                "SELECT l.caption FROM looks l JOIN files f ON f.id = l.file_id WHERE f.path = ?1",
                [path],
                |r| r.get(0),
            )
            .optional()
    }

    /// Requests and tokens used on `day` (YYYY-MM-DD, Pacific time like the API's reset).
    pub fn quota(&self, day: &str) -> rusqlite::Result<(i64, i64)> {
        Ok(self
            .db
            .query_row(
                "SELECT requests, tokens FROM quota WHERE day = ?1",
                [day],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .unwrap_or((0, 0)))
    }

    pub fn add_quota(&self, day: &str, requests: i64, tokens: i64) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO quota(day, requests, tokens) VALUES(?1, ?2, ?3)
             ON CONFLICT(day) DO UPDATE SET requests = requests + ?2, tokens = tokens + ?3",
            params![day, requests, tokens],
        )?;
        Ok(())
    }

    /// Numbers for Settings: described, could not be described.
    pub fn look_counts(&self) -> rusqlite::Result<(i64, i64)> {
        self.db.query_row(
            "SELECT COALESCE(SUM(look_state = 1), 0), COALESCE(SUM(look_state = 2), 0) FROM files",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }

    /// Settings > Delete descriptions (spec 7.2).
    pub fn clear_looks(&self) -> rusqlite::Result<()> {
        self.db.execute_batch(
            "DELETE FROM look_vecs; DELETE FROM looks_fts; DELETE FROM looks;
             UPDATE files SET look_state = 0;",
        )
    }

    /// Descriptions without a meaning vector yet, newest first: (file id, caption, tags, text).
    pub fn pending_vecs(
        &self,
        limit: usize,
    ) -> rusqlite::Result<Vec<(i64, String, String, String)>> {
        let mut st = self.db.prepare(
            "SELECT l.file_id, l.caption, l.tags, l.text_in_image FROM looks l
             LEFT JOIN look_vecs v ON v.file_id = l.file_id
             WHERE v.file_id IS NULL ORDER BY l.described_at DESC LIMIT ?1",
        )?;
        let rows = st.query_map([limit as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        rows.collect()
    }

    /// Whether any picture has a meaning vector (else a sentence is not embedded at all).
    pub fn has_vecs(&self) -> bool {
        self.db
            .query_row("SELECT EXISTS(SELECT 1 FROM look_vecs)", [], |r| r.get(0))
            .unwrap_or(false)
    }

    pub fn put_vec(&self, file_id: i64, v: &[i8]) -> rusqlite::Result<()> {
        let bytes: Vec<u8> = v.iter().map(|&x| x as u8).collect();
        self.db.execute(
            "INSERT OR REPLACE INTO look_vecs(file_id, v) VALUES(?1, ?2)",
            params![file_id, bytes],
        )?;
        Ok(())
    }

    /// Pictures whose description is closest in meaning to `q`, closest first, with similarity.
    /// shortcut: scans every vector (about 8 MB at 30k pictures); add an index past 200k.
    pub fn nearest(&self, q: &[i8], limit: usize) -> rusqlite::Result<Vec<(String, f32)>> {
        let mut st = self
            .db
            .prepare("SELECT f.path, v.v FROM look_vecs v JOIN files f ON f.id = v.file_id")?;
        let mut out: Vec<(String, f32)> = st
            .query_map([], |r| {
                let b: Vec<u8> = r.get(1)?;
                let v: Vec<i8> = b.into_iter().map(|x| x as i8).collect();
                Ok((r.get::<_, String>(0)?, crate::vector::similarity(q, &v)))
            })?
            .collect::<rusqlite::Result<_>>()?;
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out.truncate(limit);
        Ok(out)
    }

    /// Forgets a file: its row, text and description.
    pub fn forget(&self, path: &str) -> rusqlite::Result<()> {
        let id: Option<i64> = self
            .db
            .query_row("SELECT id FROM files WHERE path = ?1", [path], |r| r.get(0))
            .optional()?;
        if let Some(id) = id {
            self.db
                .execute("DELETE FROM content WHERE rowid = ?1", [id])?;
            self.db
                .execute("DELETE FROM looks_fts WHERE rowid = ?1", [id])?;
            self.db.execute("DELETE FROM files WHERE id = ?1", [id])?;
        }
        Ok(())
    }

    /// Files whose text holds every word (prefix match), best first; when that finds few, files
    /// holding some of the words follow (a sentence rarely matches word for word).
    pub fn search_content(&self, query: &str, limit: usize) -> rusqlite::Result<Vec<ContentHit>> {
        let Some(all) = match_expr(query, " AND ") else {
            return Ok(Vec::new());
        };
        let mut hits = self.run_match(&all, limit)?;
        if hits.len() < 5 {
            if let Some(any) = match_expr(query, " OR ") {
                for h in self.run_match(&any, limit)? {
                    if hits.len() >= limit {
                        break;
                    }
                    if !hits.iter().any(|x| x.path == h.path) {
                        hits.push(h);
                    }
                }
            }
        }
        Ok(hits)
    }

    fn run_match(&self, m: &str, limit: usize) -> rusqlite::Result<Vec<ContentHit>> {
        let mut st = self.db.prepare(
            "SELECT f.path, bm25(content) AS r FROM content
             JOIN files f ON f.id = content.rowid
             WHERE content MATCH ?1 ORDER BY r LIMIT ?2",
        )?;
        let rows = st.query_map(params![m, limit as i64], |r| {
            Ok(ContentHit {
                path: r.get(0)?,
                rank: r.get(1)?,
            })
        })?;
        rows.collect()
    }

    /// A short piece of the file's text around the first typed word, in its original form.
    pub fn snippet(&self, path: &str, query: &str) -> rusqlite::Result<Option<String>> {
        let raw: Option<String> = self
            .db
            .query_row(
                "SELECT t.raw FROM texts t JOIN files f ON f.id = t.file_id WHERE f.path = ?1",
                [path],
                |r| Ok(unpack(r.get_ref(0)?)),
            )
            .optional()?
            .flatten();
        Ok(raw.and_then(|raw| snippet_of(&raw, query)))
    }

    /// Snippets for several files, using the folded copy FTS keeps to find the match fast.
    pub fn snippets(&self, paths: &[String], query: &str) -> HashMap<String, String> {
        let mut out = HashMap::new();
        let Ok(mut st) = self.db.prepare(
            "SELECT c.folded, t.raw FROM files f JOIN content c ON c.rowid = f.id
             JOIN texts t ON t.file_id = f.id WHERE f.path = ?1",
        ) else {
            return out;
        };
        for p in paths {
            let row: Option<(String, String)> = st
                .query_row([p], |r| {
                    let folded: String = r.get(0)?;
                    Ok(unpack(r.get_ref(1)?).map(|raw| (folded, raw)))
                })
                .optional()
                .ok()
                .flatten()
                .flatten();
            if let Some(s) = row.and_then(|(folded, raw)| snippet_fast(&folded, &raw, query)) {
                out.insert(p.clone(), s);
            }
        }
        out
    }

    pub fn counts(&self) -> rusqlite::Result<(i64, i64)> {
        self.db.query_row(
            "SELECT COUNT(*), COALESCE(SUM(content_state = 1), 0) FROM files",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }

    /// Runs `f` in one transaction (the indexer writes in batches).
    pub fn batch<T>(
        &mut self,
        f: impl FnOnce(&Store) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        self.db.execute_batch("BEGIN")?;
        match f(self) {
            Ok(v) => {
                self.db.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.db.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    /// Empties everything (Settings > Delete index).
    pub fn clear(&self) -> rusqlite::Result<()> {
        self.db.execute_batch(
            "DELETE FROM content; DELETE FROM looks_fts; DELETE FROM texts; DELETE FROM looks;
             DELETE FROM files; DELETE FROM quota; VACUUM;",
        )
    }
}

/// Migration 2: original texts deflated (about a third of their size), then the file is rewritten
/// so the freed pages go back to the disk (owner index 2026-12-11: 39.1 -> 27.9 MB, 1.3 s once).
fn migrate_2(db: &Connection) -> rusqlite::Result<()> {
    let rows: Vec<(i64, String)> = db
        .prepare("SELECT file_id, raw FROM texts WHERE typeof(raw) = 'text'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    db.execute_batch("BEGIN")?;
    for (id, raw) in &rows {
        db.execute(
            "UPDATE texts SET raw = ?2 WHERE file_id = ?1",
            params![id, pack(raw)],
        )?;
    }
    db.execute_batch("PRAGMA user_version = 2; COMMIT;")?;
    if !rows.is_empty() {
        // VACUUM goes through the WAL: without the truncate it keeps a copy as big as the base.
        db.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
    }
    Ok(())
}

/// The stored form of a file's original text: deflated UTF-8.
fn pack(text: &str) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6)
}

/// Reads a stored text: deflated (schema 2) or plain (a row written before it).
fn unpack(v: ValueRef<'_>) -> Option<String> {
    match v {
        ValueRef::Text(t) => String::from_utf8(t.to_vec()).ok(),
        ValueRef::Blob(b) => {
            let limit = 4 * crate::extract::MAX_TEXT;
            let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(b, limit).ok()?;
            String::from_utf8(raw).ok()
        }
        _ => None,
    }
}

/// Little words that say nothing about a file (English, French, Arabic), dropped from content
/// queries unless nothing else is left.
const STOP: &[&str] = &[
    "the", "a", "an", "of", "with", "to", "in", "on", "for", "from", "that", "this", "is", "are",
    "was", "about", "my", "and", "or", "it", "which", "where", "at", "by", "as", "be", "i", "me",
    "le", "la", "les", "de", "des", "du", "un", "une", "et", "en", "pour", "avec", "que", "qui",
    "sur", "dans", "mon", "ma", "mes", "au", "aux", "في", "من", "على", "الى", "عن", "مع", "هذه",
    "هذا", "التي", "الذي", "و",
];

/// `the 30 day notice` -> `"30"* AND "day"* AND "notice"*` (or joined with OR). None when no words.
/// Plurals drop their ending first, so `mountains` also finds `mountain` (`"mountain"*`).
pub fn match_expr(query: &str, join: &str) -> Option<String> {
    let f = fold(query);
    let all: Vec<&str> = words(&f).take(20).collect();
    let kept: Vec<&str> = all.iter().copied().filter(|w| !STOP.contains(w)).collect();
    let mut terms: Vec<String> = Vec::new();
    for w in if kept.is_empty() { all } else { kept } {
        let t = format!("\"{}\"*", singular(w).replace('"', ""));
        if !terms.contains(&t) {
            terms.push(t);
        }
    }
    (!terms.is_empty()).then(|| terms.join(join))
}

/// English and French plural endings off (`expenses` -> `expense`, `gateaux` -> `gateau`), so the
/// prefix match also finds the singular. Short words and `ss` are left alone.
fn singular(w: &str) -> &str {
    if w.chars().count() < 4 || w.ends_with("ss") {
        return w;
    }
    match w.strip_suffix('s') {
        Some(s) => s,
        None if w.ends_with("aux") || w.ends_with("eux") => &w[..w.len() - 1],
        None => w,
    }
}

/// Like `snippet_of`, but finds the match in the stored folded text and folds the original only
/// up to that point.
pub fn snippet_fast(folded: &str, raw: &str, query: &str) -> Option<String> {
    let fq = fold(query);
    let at = words(&fq).filter_map(|w| folded.find(w)).min()?;
    // Walk the original until its folded length reaches the match.
    let mut len = 0;
    let mut buf = [0u8; 4];
    let mut raw_at = raw.len();
    for (i, c) in raw.char_indices() {
        if len >= at {
            raw_at = i;
            break;
        }
        len += fold(c.encode_utf8(&mut buf)).len();
    }
    window(raw, raw_at)
}

fn window(raw: &str, at: usize) -> Option<String> {
    let mut start = at.saturating_sub(60);
    while !raw.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (at + 100).min(raw.len());
    while !raw.is_char_boundary(end) {
        end += 1;
    }
    let mut s: String = raw[start..end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if s.is_empty() {
        return None;
    }
    if start > 0 {
        s.insert(0, '…');
    }
    if end < raw.len() {
        s.push('…');
    }
    Some(s)
}

/// About 160 characters of `raw` around the first word of `query` that occurs.
pub fn snippet_of(raw: &str, query: &str) -> Option<String> {
    let (folded, map) = fold_map(raw);
    let fq = fold(query);
    let at = words(&fq).filter_map(|w| folded.find(w)).min()?;
    window(raw, map[at])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_stored_deflated_and_old_plain_rows_still_read() {
        let s = Store::in_memory().unwrap();
        let long = "Le contrat prévoit un préavis de 30 jours. ".repeat(50);
        let p = r"C:\d\a.txt";
        s.put_text(p, 1, 1, Some(&long)).unwrap();
        let (kind, len): (String, i64) =
            s.db.query_row("SELECT typeof(raw), length(raw) FROM texts", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(kind, "blob");
        assert!((len as usize) < long.len() / 4, "{len} of {}", long.len());
        assert!(s
            .snippet(p, "preavis")
            .unwrap()
            .unwrap()
            .contains("préavis"));
        // A row from schema 1 (plain text) keeps working until the migration rewrites it.
        s.db.execute("UPDATE texts SET raw = ?1", [&long]).unwrap();
        assert!(s.snippets(&[p.to_string()], "preavis")[p].contains("préavis"));
    }

    #[test]
    fn migration_2_deflates_existing_texts() {
        let dir = std::env::temp_dir().join(format!("cluvori-mig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("c.db");
        let p = r"C:\d\b.txt";
        let s = Store::open(&path).unwrap();
        s.put_text(p, 1, 1, Some("x")).unwrap();
        s.db.execute_batch(
            "UPDATE texts SET raw = 'ancien texte, facture de mars'; PRAGMA user_version = 1;",
        )
        .unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        let kind: String =
            s.db.query_row("SELECT typeof(raw) FROM texts", [], |r| r.get(0))
                .unwrap();
        assert_eq!(kind, "blob");
        assert!(s
            .snippet(p, "facture")
            .unwrap()
            .unwrap()
            .contains("facture"));
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vectors_follow_their_description() {
        let s = Store::in_memory().unwrap();
        let row = |c: &str| LookRow {
            caption: c.into(),
            tags: vec!["dog".into()],
            text_in_image: String::new(),
            kind: "photo".into(),
            model: "m".into(),
        };
        s.put_look(r"C:\p\a.jpg", 1, 0, Some(&row("A dog.")), 10)
            .unwrap();
        s.put_look(r"C:\p\b.jpg", 1, 0, Some(&row("A cat.")), 20)
            .unwrap();
        let todo = s.pending_vecs(10).unwrap();
        assert_eq!(todo.len(), 2);
        assert_eq!(todo[0].1, "A cat.");
        assert!(!s.has_vecs());
        s.put_vec(todo[0].0, &[0, 127]).unwrap();
        s.put_vec(todo[1].0, &[127, 0]).unwrap();
        assert!(s.pending_vecs(10).unwrap().is_empty() && s.has_vecs());
        let near = s.nearest(&[127, 0], 5).unwrap();
        assert_eq!(near[0].0, r"C:\p\a.jpg");
        assert!(near[0].1 > 0.99 && near[1].1.abs() < 0.01);
        // A new description drops the old vector; forgetting the file drops it too.
        s.put_look(r"C:\p\a.jpg", 1, 0, Some(&row("A puppy.")), 30)
            .unwrap();
        assert_eq!(s.pending_vecs(10).unwrap().len(), 1);
        s.forget(r"C:\p\b.jpg").unwrap();
        assert!(s.nearest(&[127, 0], 5).unwrap().is_empty());
        s.put_vec(s.pending_vecs(1).unwrap()[0].0, &[1, 1]).unwrap();
        s.clear_looks().unwrap();
        assert!(s.nearest(&[127, 0], 5).unwrap().is_empty());
    }

    #[test]
    fn plurals_find_the_singular() {
        assert_eq!(singular("mountains"), "mountain");
        assert_eq!(singular("expenses"), "expense");
        assert_eq!(singular("gateaux"), "gateau");
        assert_eq!(singular("glass"), "glass");
        assert_eq!(singular("bus"), "bus");
        assert_eq!(
            match_expr("the mountains mountain", " OR ").as_deref(),
            Some("\"mountain\"*")
        );
        let st = Store::in_memory().unwrap();
        st.put_text(r"C:\a.txt", 1, 0, Some("A walk up the mountain."))
            .unwrap();
        let hits = st.search_content("mountains", 5).unwrap();
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn text_is_found_by_folded_prefix_words() {
        let s = Store::in_memory().unwrap();
        s.put_text(
            r"C:\d\contrat.pdf",
            10,
            1,
            Some("Le contrat prévoit un préavis de 30 jours."),
        )
        .unwrap();
        s.put_text(r"C:\d\other.txt", 10, 1, Some("Nothing here about that"))
            .unwrap();
        s.put_text(r"C:\d\scan.pdf", 10, 1, None).unwrap();
        let hits = s.search_content("preavis 30", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, r"C:\d\contrat.pdf");
        assert_eq!(s.search_content("contr", 10).unwrap().len(), 1, "prefix");
        assert!(s
            .search_content("\"; DROP TABLE files; --", 10)
            .unwrap()
            .is_empty());
        assert_eq!(s.counts().unwrap(), (3, 2), "two with text, one without");
    }

    #[test]
    fn arabic_text_matches_without_marks() {
        let s = Store::in_memory().unwrap();
        s.put_text(r"C:\d\a.docx", 1, 1, Some("هذه فاتورةُ الكهرباء"))
            .unwrap();
        assert_eq!(s.search_content("فاتوره", 10).unwrap().len(), 1);
    }

    #[test]
    fn replacing_and_forgetting_leave_no_stale_text() {
        let s = Store::in_memory().unwrap();
        let p = r"C:\d\note.txt";
        s.put_text(p, 1, 1, Some("old words")).unwrap();
        s.put_text(p, 2, 2, Some("new words")).unwrap();
        assert!(s.search_content("old", 10).unwrap().is_empty());
        assert_eq!(s.search_content("new", 10).unwrap().len(), 1);
        let k = s.known().unwrap();
        assert_eq!(k[&p.to_lowercase()].mtime, 2);
        s.forget(p).unwrap();
        assert!(s.search_content("new", 10).unwrap().is_empty());
        assert!(s.known().unwrap().is_empty());
    }

    #[test]
    fn snippet_shows_the_original_around_the_match() {
        let raw = format!(
            "{} Le contrat prévoit un Préavis de 30 jours. {}",
            "x ".repeat(60),
            "y ".repeat(80)
        );
        let sn = snippet_of(&raw, "preavis").unwrap();
        assert!(sn.contains("Préavis de 30 jours"), "{sn}");
        assert!(sn.starts_with('…') && sn.ends_with('…'));
        assert!(sn.chars().count() < 200);
    }

    #[test]
    fn fast_snippet_matches_the_slow_one() {
        let raw = format!(
            "{} Ça coûte 30 € — le PRÉAVIS est de 30 jours. {}",
            "ß ".repeat(50),
            "z ".repeat(50)
        );
        let fast = snippet_fast(&fold(&raw), &raw, "preavis").unwrap();
        assert_eq!(fast, snippet_of(&raw, "preavis").unwrap());
        assert!(fast.contains("PRÉAVIS"), "{fast}");
    }

    #[test]
    fn looks_are_stored_searched_and_cleared() {
        let s = Store::in_memory().unwrap();
        let cat = LookRow {
            caption: "A grey cat sleeping on a red sofa.".into(),
            tags: vec!["cat".into(), "sofa".into(), "red".into()],
            text_in_image: String::new(),
            kind: "photo".into(),
            model: "m".into(),
        };
        s.put_look(r"C:\p\IMG_1.jpg", 1, 1, Some(&cat), 5).unwrap();
        s.put_look(r"C:\p\IMG_2.heic", 1, 1, None, 5).unwrap();
        assert_eq!(
            s.search_looks("cat on a red sofa", 10).unwrap()[0].path,
            r"C:\p\IMG_1.jpg"
        );
        assert_eq!(
            s.search_looks("sleeping cats", 10).unwrap().len(),
            1,
            "any-word fallback"
        );
        assert_eq!(s.look_counts().unwrap(), (1, 1));
        assert_eq!(
            s.caption(r"C:\p\IMG_1.jpg").unwrap().as_deref(),
            Some(cat.caption.as_str())
        );
        s.clear_looks().unwrap();
        assert!(s.search_looks("cat", 10).unwrap().is_empty());
        assert_eq!(s.look_counts().unwrap(), (0, 0));
    }

    #[test]
    fn a_changed_file_must_be_read_and_described_again() {
        let s = Store::in_memory().unwrap();
        let p = r"C:\p\scan.png";
        s.put_text(p, 1, 1, Some("old")).unwrap();
        let look = LookRow {
            caption: "x".into(),
            tags: vec![],
            text_in_image: String::new(),
            kind: "photo".into(),
            model: "m".into(),
        };
        s.put_look(p, 1, 1, Some(&look), 1).unwrap();
        let k = &s.known().unwrap()[&p.to_lowercase()];
        assert_eq!((k.content_state, k.look_state), (CONTENT_OK, LOOK_OK));
        // Same file, new size: the look job saw it first; text must be read again too.
        s.put_look(p, 2, 2, Some(&look), 2).unwrap();
        let k = &s.known().unwrap()[&p.to_lowercase()];
        assert_eq!((k.content_state, k.look_state), (0, LOOK_OK));
    }

    #[test]
    fn quota_adds_up_per_day() {
        let s = Store::in_memory().unwrap();
        s.add_quota("2026-12-10", 1, 900).unwrap();
        s.add_quota("2026-12-10", 1, 1100).unwrap();
        assert_eq!(s.quota("2026-12-10").unwrap(), (2, 2000));
        assert_eq!(s.quota("2026-12-11").unwrap(), (0, 0));
    }

    #[test]
    fn batch_rolls_back_on_error() {
        let mut s = Store::in_memory().unwrap();
        let r: rusqlite::Result<()> = s.batch(|s| {
            s.put_text(r"C:\d\a.txt", 1, 1, Some("kept?"))?;
            Err(rusqlite::Error::InvalidQuery)
        });
        assert!(r.is_err());
        assert_eq!(s.counts().unwrap().0, 0);
    }
}
