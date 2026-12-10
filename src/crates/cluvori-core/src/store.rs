//! `cluvori.db` (architecture 3; issue #10): which files were read, their text for content search,
//! and later photo descriptions. SQLite with FTS5; text is matched in folded form (our `fold`:
//! case, accents, Arabic forms) and the original is kept for snippets.

use crate::normalize::{fold, fold_map, words};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::Path;

const SCHEMA_VERSION: i64 = 1;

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
             PRAGMA foreign_keys=ON;",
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
        debug_assert_eq!(SCHEMA_VERSION, 1);
        Ok(Store { db })
    }

    pub fn conn(&self) -> &Connection {
        &self.db
    }

    /// What the store knows, by lower-case path, to skip unchanged files.
    pub fn known(&self) -> rusqlite::Result<HashMap<String, Known>> {
        let mut st = self
            .db
            .prepare("SELECT id, path, size, mtime, content_state FROM files")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(1)?.to_lowercase(),
                Known {
                    id: r.get(0)?,
                    size: r.get::<_, i64>(2)? as u64,
                    mtime: r.get(3)?,
                    content_state: r.get(4)?,
                },
            ))
        })?;
        rows.collect()
    }

    fn file_id(&self, path: &str, size: u64, mtime: i64) -> rusqlite::Result<i64> {
        self.db.execute(
            "INSERT INTO files(path, size, mtime) VALUES(?1, ?2, ?3)
             ON CONFLICT(path) DO UPDATE SET size = excluded.size, mtime = excluded.mtime",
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
                    params![id, t],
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

    /// Files with readable text whose words all appear (prefix match), best first.
    pub fn search_content(&self, query: &str, limit: usize) -> rusqlite::Result<Vec<ContentHit>> {
        let Some(m) = match_expr(query) else {
            return Ok(Vec::new());
        };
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
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|raw| snippet_of(&raw, query)))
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

/// `30 day notice` -> `"30"* AND "day"* AND "notice"*`. None when no words.
pub fn match_expr(query: &str) -> Option<String> {
    let f = fold(query);
    let terms: Vec<String> = words(&f)
        .take(12)
        .map(|w| format!("\"{}\"*", w.replace('"', "")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" AND "))
}

/// About 160 characters of `raw` around the first word of `query` that occurs.
pub fn snippet_of(raw: &str, query: &str) -> Option<String> {
    let (folded, map) = fold_map(raw);
    let fq = fold(query);
    let at = words(&fq).filter_map(|w| folded.find(w)).min()?;
    let start_raw = map[at];
    let mut start = start_raw.saturating_sub(60);
    while !raw.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (start_raw + 100).min(raw.len());
    while !raw.is_char_boundary(end) {
        end += 1;
    }
    let mut s: String = raw[start..end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if start > 0 {
        s.insert(0, '…');
    }
    if end < raw.len() {
        s.push('…');
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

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
