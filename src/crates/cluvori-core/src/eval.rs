//! Described-search test set (issue #52): tests/fixtures/described.json searched the way the
//! app searches (app search.rs `run_query`), so each change to described search is measured on
//! the same files and sentences. Used by the floor test and the live example.

use crate::names::{Entry, NameIndex};
use crate::query::{parse_day, FindQuery};
use crate::rank::{search_query, Ctx};
use crate::store::{LookRow, Store};
use crate::vector::{fuse, keep};
use serde_json::Value;
use std::collections::HashMap;
use std::time::Instant;

/// The app's result limit: content and look hits are fetched with the same caps.
const LIMIT: usize = 50;
/// A case counts as found when its file is in this many first rows.
pub const TOP: usize = 10;
/// Folder priors the app gives by folder name (search.rs `priors`).
const ROOTS: [(&str, i32); 6] = [
    ("Desktop", 3),
    ("Downloads", 3),
    ("Documents", 3),
    ("Pictures", 2),
    ("Videos", 2),
    ("Music", 1),
];

pub struct Case {
    pub group: String,
    pub q: String,
    pub want: String,
    /// The `find_files` arguments the fixture stands in for the model with.
    pub args: Value,
}

pub struct Set {
    pub today: String,
    /// Noon of `today`, Unix seconds.
    pub now: i64,
    pub cases: Vec<Case>,
    idx: NameIndex,
    store: Store,
    priors: Vec<i32>,
    /// Meaning vectors of the case sentences, when the vectors fixture is loaded.
    qvecs: HashMap<String, Vec<i8>>,
}

/// One case's outcome: 1-based place of the wanted file, if in the top `TOP`.
pub struct Row {
    pub group: String,
    pub q: String,
    pub place: Option<usize>,
    pub top: Vec<String>,
    pub ms: f64,
}

impl Set {
    pub fn from_json(text: &str) -> Set {
        let v: Value = serde_json::from_str(text).expect("fixture is JSON");
        let today = v["today"].as_str().expect("today").to_string();
        let now = parse_day(&today).expect("today is a day") + 43_200;
        let store = Store::in_memory().expect("store");
        let mut idx = NameIndex::default();
        for f in v["files"].as_array().expect("files") {
            let path = f["path"].as_str().expect("path");
            let size = f["size"].as_u64().unwrap_or(1000);
            let mtime = parse_day(f["date"].as_str().expect("date")).expect("date") + 43_200;
            let root = ROOTS
                .iter()
                .position(|(r, _)| path.contains(&format!(r"\{r}\")))
                .unwrap_or(0) as u8;
            idx.upsert(Entry::new(path.to_string(), size, mtime, false, root));
            if let Some(t) = f["text"].as_str() {
                store.put_text(path, size, mtime, Some(t)).expect("text");
            }
            if !f["look"].is_null() {
                let l = &f["look"];
                let row = LookRow {
                    caption: l["caption"].as_str().unwrap_or("").into(),
                    tags: strs(&l["tags"]),
                    text_in_image: l["text"].as_str().unwrap_or("").into(),
                    kind: "photo".into(),
                    model: "fixture".into(),
                };
                store
                    .put_look(path, size, mtime, Some(&row), now)
                    .expect("look");
            }
        }
        let cases = v["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .map(|c| Case {
                group: c["group"].as_str().unwrap_or("").into(),
                q: c["q"].as_str().unwrap_or("").into(),
                want: c["want"].as_str().unwrap_or("").into(),
                args: c["args"].clone(),
            })
            .collect();
        Set {
            today,
            now,
            cases,
            idx,
            store,
            priors: ROOTS.iter().map(|r| r.1).collect(),
            qvecs: HashMap::new(),
        }
    }

    /// Loads `described_vectors.json` (written by the live example): picture and sentence
    /// vectors, so meaning search is measured without calling the model.
    pub fn with_vectors(mut self, text: &str) -> Set {
        let v: Value = serde_json::from_str(text).expect("vectors are JSON");
        let bytes = |x: &Value| -> Vec<i8> {
            x.as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
                .map(|b| b as i8)
                .collect()
        };
        for (path, vec) in v["files"].as_object().expect("files") {
            let id: i64 = self
                .store
                .conn()
                .query_row("SELECT id FROM files WHERE path = ?1", [path], |r| r.get(0))
                .expect("vector for a fixture file");
            self.store.put_vec(id, &bytes(vec)).expect("put vec");
        }
        for (q, vec) in v["cases"].as_object().expect("cases") {
            self.qvecs.insert(q.clone(), bytes(vec));
        }
        self
    }

    /// The case sentence's vector, if loaded.
    pub fn qvec(&self, q: &str) -> Option<&[i8]> {
        self.qvecs.get(q).map(Vec::as_slice)
    }

    /// File names of the first `n` results, searched like the app's described search. `qvec` is
    /// the sentence's meaning vector, when there is one.
    pub fn top(&self, q: &FindQuery, qvec: Option<&[i8]>, n: usize) -> Vec<String> {
        let ix = |paths: &[String]| -> Vec<usize> {
            paths.iter().filter_map(|p| self.idx.position(p)).collect()
        };
        let text = q.text_words();
        let content: Vec<String> = if text.trim().is_empty() {
            Vec::new()
        } else {
            hits(self.store.search_content(&text, LIMIT * 2))
        };
        let look = q.look_words();
        let words: Vec<String> = if look.trim().is_empty() {
            Vec::new()
        } else {
            hits(self.store.search_looks(&look, LIMIT))
        };
        let meaning = qvec
            .and_then(|v| self.store.nearest(v, LIMIT).ok())
            .map(|near| keep(&near))
            .unwrap_or_default();
        let none = |_: &str| 0;
        let ctx = Ctx {
            now: self.now,
            priors: &self.priors,
            opened: &none,
        };
        let looks = fuse(&words, &meaning);
        search_query(&self.idx, q, &ctx, &ix(&content), &ix(&looks), n)
            .into_iter()
            .map(|h| self.idx.entries()[h.ix].name.clone())
            .collect()
    }

    /// Runs every case; `ask` turns a case into a query (fixture args, or the live model).
    /// `None` (the model failed) counts as not found.
    pub fn run(&self, mut ask: impl FnMut(&Case) -> Option<FindQuery>) -> Vec<Row> {
        self.cases
            .iter()
            .map(|c| {
                // As cluvori-ai's `find` does with every model answer.
                let q = ask(c).map(|q| q.visual_unless_named(&c.q));
                let t = Instant::now();
                let top = q
                    .map(|q| self.top(&q, self.qvec(&c.q), TOP))
                    .unwrap_or_default();
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                let place = top.iter().position(|n| *n == c.want).map(|p| p + 1);
                Row {
                    group: c.group.clone(),
                    q: c.q.clone(),
                    place,
                    top,
                    ms,
                }
            })
            .collect()
    }
}

/// Found in the top `TOP`, out of all rows.
pub fn found(rows: &[Row]) -> usize {
    rows.iter().filter(|r| r.place.is_some()).count()
}

/// A Markdown table: recall per group and overall, and the local search time.
pub fn table(rows: &[Row]) -> String {
    let mut groups: Vec<&str> = Vec::new();
    for r in rows {
        if !groups.contains(&r.group.as_str()) {
            groups.push(&r.group);
        }
    }
    let mut out = format!("| group | found in top {TOP} |\n|---|---|\n");
    for g in groups {
        let of: Vec<&Row> = rows.iter().filter(|r| r.group == g).collect();
        let n = of.iter().filter(|r| r.place.is_some()).count();
        out += &format!("| {g} | {n}/{} |\n", of.len());
    }
    let mut ms: Vec<f64> = rows.iter().map(|r| r.ms).collect();
    ms.sort_by(f64::total_cmp);
    let p95 = ms.get((ms.len() * 95 / 100).min(ms.len().saturating_sub(1)));
    out += &format!(
        "| all | {}/{} |\n\nLocal search p95: {:.1} ms\n",
        found(rows),
        rows.len(),
        p95.copied().unwrap_or(0.0)
    );
    out
}

fn hits(h: rusqlite::Result<Vec<crate::store::ContentHit>>) -> Vec<String> {
    h.unwrap_or_default().into_iter().map(|h| h.path).collect()
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINI: &str = r#"{"today":"2026-12-10","files":[
        {"path":"C:\\u\\Documents\\a.pdf","date":"2026-03-01","text":"water leak in the ceiling"},
        {"path":"C:\\u\\Pictures\\b.jpg","date":"2026-03-02","look":{"caption":"A dog in a park.","tags":["dog"]}}],
        "cases":[
        {"group":"doc","q":"leak","want":"a.pdf","args":{"content_terms":["leak"]}},
        {"group":"photo","q":"dog","want":"b.jpg","args":{"look_terms":["dog"]}},
        {"group":"photo","q":"cat","want":"b.jpg","args":{"look_terms":["cat"]}}]}"#;

    #[test]
    fn scores_found_and_missed() {
        let set = Set::from_json(MINI);
        let rows = set.run(|c| Some(FindQuery::from_args(&c.args, set.now)));
        let places: Vec<Option<usize>> = rows.iter().map(|r| r.place).collect();
        assert_eq!(places, [Some(1), Some(1), None]);
        assert_eq!(found(&rows), 2);
        let t = table(&rows);
        assert!(
            t.contains("| doc | 1/1 |")
                && t.contains("| photo | 1/2 |")
                && t.contains("| all | 2/3 |")
        );
    }

    #[test]
    fn failed_model_is_a_miss() {
        let set = Set::from_json(MINI);
        assert_eq!(found(&set.run(|_| None)), 0);
    }
}
