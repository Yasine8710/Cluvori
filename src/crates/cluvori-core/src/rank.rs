//! Name matching and scoring (architecture 4; issue #7). Every typed word must match the name or
//! its folder; better matches score more: exact word > start of a word > inside a word > folder >
//! one-letter typo. Recency, the folder the file lives in, and files opened before add a little.

use crate::names::{Entry, NameIndex};
use crate::normalize::{fold, words};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    Name,
    /// Passed the described filters (kind, date, size) without a word match.
    Filters,
    /// What the picture shows matches (look mode).
    Look,
    Folder,
    Typo,
    Recent,
    /// The text inside the file matches.
    Content,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub ix: usize,
    pub score: i32,
    pub why: Why,
}

/// Context the score needs besides the entry.
pub struct Ctx<'a> {
    pub now: i64,
    /// Extra points per searched folder (by `Entry::root`).
    pub priors: &'a [i32],
    /// Times a file was opened from Cluvori.
    pub opened: &'a dyn Fn(&str) -> u32,
}

const EXACT: i32 = 30;
const PREFIX: i32 = 22;
const INSIDE: i32 = 14;
const FOLDER: i32 = 8;
const TYPO: i32 = 6;

/// Score of one query word against one entry, and why it matched. None: it does not match.
fn word_score(e: &Entry, w: &str) -> Option<(i32, Why)> {
    let mut best: Option<(i32, Why)> = None;
    let mut take = |s: i32, why: Why| {
        if best.is_none_or(|(b, _)| s > b) {
            best = Some((s, why));
        }
    };
    for t in &e.words {
        if t == w {
            take(EXACT, Why::Name);
        } else if t.starts_with(w) {
            take(PREFIX, Why::Name);
        } else if t.contains(w) {
            take(INSIDE, Why::Name);
        }
    }
    if best.is_some() {
        return best;
    }
    if e.folder_words.iter().any(|t| t == w || t.starts_with(w)) {
        return Some((FOLDER, Why::Folder));
    }
    // One wrong, missing, extra or swapped letter, for words long enough to be meant.
    if w.chars().count() >= 4 && e.words.iter().any(|t| typo1(t, w)) {
        return Some((TYPO, Why::Typo));
    }
    None
}

/// True when `typed` is within one edit of `word`, or of a start of `word` (still typing).
fn typo1(word: &str, typed: &str) -> bool {
    let a: Vec<char> = word.chars().collect();
    let b: Vec<char> = typed.chars().collect();
    if a.len() + 1 < b.len() {
        return false;
    }
    let n = b.len();
    // Whole word, or its first n-1, n or n+1 letters.
    [a.len(), n.saturating_sub(1), n, n + 1]
        .iter()
        .filter(|&&k| k <= a.len() && k > 0)
        .any(|&k| within1(&a[..k], &b))
}

/// Optimal string alignment distance <= 1.
fn within1(a: &[char], b: &[char]) -> bool {
    let (la, lb) = (a.len(), b.len());
    if la.abs_diff(lb) > 1 {
        return false;
    }
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[pre..], &b[pre..]);
    if a.is_empty() || b.is_empty() {
        return a.len() + b.len() <= 1;
    }
    a[1..] == b[1..] // substitution
        || a[1..] == *b // extra letter typed missing
        || *a == b[1..] // extra letter typed
        || (a.len() >= 2 && b.len() >= 2 && a[0] == b[1] && a[1] == b[0] && a[2..] == b[2..])
}

fn bonus(e: &Entry, ctx: &Ctx) -> i32 {
    let days = (ctx.now - e.mtime).max(0) / 86_400;
    let recent = match days {
        0..=1 => 8,
        2..=6 => 6,
        7..=29 => 4,
        30..=179 => 2,
        180..=364 => 1,
        _ => 0,
    };
    let prior = ctx.priors.get(e.root as usize).copied().unwrap_or(0);
    let opened = ((ctx.opened)(&e.path) as i32 * 4).min(12);
    let long = if e.name.chars().count() > 40 { -2 } else { 0 };
    recent + prior + opened + long
}

/// The best `limit` matches for `query`. An empty query gives the most recent files.
pub fn search(idx: &NameIndex, query: &str, ctx: &Ctx, limit: usize) -> Vec<Hit> {
    let folded = fold(query);
    let terms: Vec<&str> = words(&folded).collect();
    let mut hits: Vec<Hit> = Vec::new();
    for (ix, e) in idx.entries().iter().enumerate() {
        if terms.is_empty() {
            hits.push(Hit {
                ix,
                score: e.mtime.clamp(0, i32::MAX as i64) as i32,
                why: Why::Recent,
            });
            continue;
        }
        let mut total = 0;
        let mut why = Why::Name;
        let mut ok = true;
        for w in &terms {
            match word_score(e, w) {
                Some((s, y)) => {
                    total += s;
                    if y != Why::Name {
                        why = y;
                    }
                }
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            hits.push(Hit {
                ix,
                score: total + bonus(e, ctx),
                why,
            });
        }
    }
    let entries = idx.entries();
    let by = |h: &Hit| {
        (
            std::cmp::Reverse(h.score),
            std::cmp::Reverse(entries[h.ix].mtime),
        )
    };
    if hits.len() > limit {
        hits.select_nth_unstable_by_key(limit, by);
        hits.truncate(limit);
    }
    hits.sort_by_key(by);
    hits
}

/// Points for a content match per typed word: below an exact name word, above a typo.
const CONTENT: i32 = 12;
/// A file whose name and text both match.
const BOTH: i32 = 10;

/// Merges name hits with content hits (positions in `idx`, best first) into one list.
pub fn merge(
    idx: &NameIndex,
    names: Vec<Hit>,
    content: &[usize],
    query: &str,
    ctx: &Ctx,
    limit: usize,
) -> Vec<Hit> {
    let terms = words(&fold(query)).count().max(1) as i32;
    let mut by_ix: std::collections::HashMap<usize, Hit> =
        names.into_iter().map(|h| (h.ix, h)).collect();
    for (rank, &ix) in content.iter().enumerate() {
        let Some(e) = idx.entries().get(ix) else {
            continue;
        };
        // bm25 order: the first content hits get a little more.
        let order = (10 - rank as i32).max(0) / 2;
        match by_ix.get_mut(&ix) {
            Some(h) => h.score += BOTH + order,
            None => {
                by_ix.insert(
                    ix,
                    Hit {
                        ix,
                        score: CONTENT * terms + order + bonus(e, ctx),
                        why: Why::Content,
                    },
                );
            }
        }
    }
    let entries = idx.entries();
    let mut all: Vec<Hit> = by_ix.into_values().collect();
    all.sort_by_key(|h| {
        (
            std::cmp::Reverse(h.score),
            std::cmp::Reverse(entries[h.ix].mtime),
        )
    });
    all.truncate(limit);
    all
}

/// A described search (issue #14): hard filters first, then any name term, synonym, text match
/// or picture description scores. With no words at all, everything that passes the filters is
/// listed, in the order asked for.
pub fn search_query(
    idx: &NameIndex,
    q: &crate::query::FindQuery,
    ctx: &Ctx,
    content: &[usize],
    looks: &[usize],
    limit: usize,
) -> Vec<Hit> {
    use crate::query::Sort;
    let terms: Vec<Vec<String>> = q
        .name_words()
        .iter()
        .map(|t| words(t).map(str::to_string).collect::<Vec<_>>())
        .filter(|t| !t.is_empty())
        .collect();
    let has_words = !terms.is_empty() || !q.content_terms.is_empty() || !q.look_terms.is_empty();
    let rank_of = |list: &[usize]| -> std::collections::HashMap<usize, i32> {
        list.iter()
            .enumerate()
            .map(|(r, &ix)| (ix, (10 - r as i32).max(0) / 2))
            .collect()
    };
    let (content, looks) = (rank_of(content), rank_of(looks));
    let mut hits = Vec::new();
    for (ix, e) in idx.entries().iter().enumerate() {
        if !q.passes(&e.ext, e.size, e.mtime, &e.path) {
            continue;
        }
        // Best single term (all its words must match), plus a little per extra term matched.
        let mut best = 0;
        let mut matched = 0;
        for t in &terms {
            let s: Option<i32> = t.iter().map(|w| word_score(e, w).map(|(s, _)| s)).sum();
            if let Some(s) = s {
                best = best.max(s);
                matched += 1;
            }
        }
        let name = if matched > 0 {
            best + (matched - 1) * 5
        } else {
            0
        };
        let c = content.get(&ix).map(|o| CONTENT * 2 + o);
        let l = looks.get(&ix).map(|o| CONTENT * 2 + o);
        if has_words && name == 0 && c.is_none() && l.is_none() {
            continue;
        }
        let why = if l.is_some() && name == 0 {
            Why::Look
        } else if c.is_some() && name == 0 {
            Why::Content
        } else if name > 0 {
            Why::Name
        } else {
            Why::Filters
        };
        hits.push(Hit {
            ix,
            score: name + c.unwrap_or(0) + l.unwrap_or(0) + bonus(e, ctx),
            why,
        });
    }
    let es = idx.entries();
    match q.sort {
        Sort::Relevance => hits.sort_by_key(|h| {
            (
                std::cmp::Reverse(h.score),
                std::cmp::Reverse(es[h.ix].mtime),
            )
        }),
        Sort::Newest => hits.sort_by_key(|h| std::cmp::Reverse(es[h.ix].mtime)),
        Sort::Oldest => hits.sort_by_key(|h| es[h.ix].mtime),
        Sort::Largest => hits.sort_by_key(|h| std::cmp::Reverse(es[h.ix].size)),
    }
    hits.truncate(limit);
    hits
}

/// Adds pictures whose description matches (look mode) to an already merged list.
pub fn merge_looks(
    idx: &NameIndex,
    hits: Vec<Hit>,
    looks: &[usize],
    query: &str,
    ctx: &Ctx,
    limit: usize,
) -> Vec<Hit> {
    let terms = words(&fold(query)).count().max(1) as i32;
    let mut by_ix: std::collections::HashMap<usize, Hit> =
        hits.into_iter().map(|h| (h.ix, h)).collect();
    for (rank, &ix) in looks.iter().enumerate() {
        let Some(e) = idx.entries().get(ix) else {
            continue;
        };
        let order = (10 - rank as i32).max(0) / 2;
        match by_ix.get_mut(&ix) {
            Some(h) => h.score += BOTH + order,
            None => {
                by_ix.insert(
                    ix,
                    Hit {
                        ix,
                        score: CONTENT * terms + order + bonus(e, ctx),
                        why: Why::Look,
                    },
                );
            }
        }
    }
    let entries = idx.entries();
    let mut all: Vec<Hit> = by_ix.into_values().collect();
    all.sort_by_key(|h| {
        (
            std::cmp::Reverse(h.score),
            std::cmp::Reverse(entries[h.ix].mtime),
        )
    });
    all.truncate(limit);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;
    const NOW: i64 = 1_800_000_000;

    fn idx(files: &[(&str, i64)]) -> NameIndex {
        let mut n = NameIndex::default();
        for (p, age_days) in files {
            n.upsert(Entry::new(p.to_string(), 1, NOW - age_days * DAY, false, 0));
        }
        n
    }

    fn names(n: &NameIndex, q: &str) -> Vec<String> {
        let none = |_: &str| 0;
        let ctx = Ctx {
            now: NOW,
            priors: &[0],
            opened: &none,
        };
        search(n, q, &ctx, 10)
            .iter()
            .map(|h| n.entries()[h.ix].name.clone())
            .collect()
    }

    #[test]
    fn accents_and_typos_are_forgiven() {
        let n = idx(&[
            (r"C:\d\résumé.pdf", 100),
            (r"C:\d\budget.xlsx", 100),
            (r"C:\d\notes.txt", 1),
        ]);
        assert_eq!(names(&n, "resume"), vec!["résumé.pdf"]);
        assert_eq!(names(&n, "budjet"), vec!["budget.xlsx"], "one wrong letter");
        assert_eq!(
            names(&n, "bugdet"),
            vec!["budget.xlsx"],
            "two letters swapped"
        );
        assert_eq!(
            names(&n, "budgt"),
            vec!["budget.xlsx"],
            "one letter missing"
        );
        assert!(names(&n, "bxdxet").is_empty(), "two edits is too far");
        assert!(
            names(&n, "bu").contains(&"budget.xlsx".to_string()),
            "start of a word"
        );
    }

    #[test]
    fn exact_word_beats_prefix_beats_inside() {
        let n = idx(&[
            (r"C:\d\reports.docx", 10),
            (r"C:\d\annual-report.docx", 10),
            (r"C:\d\misreported.txt", 10),
        ]);
        assert_eq!(
            names(&n, "report"),
            vec!["annual-report.docx", "reports.docx", "misreported.txt"]
        );
    }

    #[test]
    fn every_word_must_match_name_or_folder() {
        let n = idx(&[
            (r"C:\d\Invoices\march.pdf", 10),
            (r"C:\d\march-plan.pdf", 10),
            (r"C:\d\Invoices\april.pdf", 10),
        ]);
        assert_eq!(names(&n, "invoices march"), vec!["march.pdf"]);
        assert_eq!(
            names(&n, "march pdf").len(),
            2,
            "extension counts as a word"
        );
    }

    #[test]
    fn arabic_and_french_names() {
        let n = idx(&[
            (r"C:\d\فاتورة الكهرباء.pdf", 10),
            (r"C:\d\Facture_Électricité.pdf", 10),
        ]);
        assert_eq!(names(&n, "فاتوره"), vec!["فاتورة الكهرباء.pdf"]);
        assert_eq!(names(&n, "electricite"), vec!["Facture_Électricité.pdf"]);
    }

    #[test]
    fn newer_wins_a_tie_and_empty_query_lists_recent() {
        let n = idx(&[(r"C:\d\cv-old.pdf", 400), (r"C:\d\cv-new.pdf", 1)]);
        assert_eq!(names(&n, "cv"), vec!["cv-new.pdf", "cv-old.pdf"]);
        assert_eq!(names(&n, ""), vec!["cv-new.pdf", "cv-old.pdf"]);
    }

    #[test]
    fn opened_before_is_boosted() {
        let n = idx(&[(r"C:\d\plan-a.txt", 10), (r"C:\d\plan-b.txt", 10)]);
        let opened = |p: &str| u32::from(p.ends_with("plan-b.txt")) * 3;
        let ctx = Ctx {
            now: NOW,
            priors: &[0],
            opened: &opened,
        };
        let top = search(&n, "plan", &ctx, 1)[0];
        assert_eq!(n.entries()[top.ix].name, "plan-b.txt");
    }

    #[test]
    fn described_search_filters_then_scores() {
        use crate::query::{FindQuery, Kind, Sort};
        let n = idx(&[
            (r"C:\d\Facture_Orange_mars.pdf", 270),
            (r"C:\d\invoice-orange.pdf", 280),
            (r"C:\d\Facture_Orange_mars.docx", 270),
            (r"C:\d\random.pdf", 275),
            (r"C:\d\old-facture.pdf", 900),
        ]);
        let none = |_: &str| 0;
        let ctx = Ctx {
            now: NOW,
            priors: &[0],
            opened: &none,
        };
        let q = FindQuery {
            name_terms: vec!["facture orange".into()],
            synonyms: vec!["invoice".into()],
            kinds: vec![Kind::Pdf],
            after: Some(NOW - 300 * DAY),
            ..Default::default()
        };
        let got: Vec<String> = search_query(&n, &q, &ctx, &[], &[], 10)
            .iter()
            .map(|h| n.entries()[h.ix].name.clone())
            .collect();
        assert_eq!(
            got,
            vec!["Facture_Orange_mars.pdf", "invoice-orange.pdf"],
            "docx, old and unrelated files out"
        );
        // Only filters: everything that passes, newest first.
        let q = FindQuery {
            kinds: vec![Kind::Pdf],
            sort: Sort::Newest,
            ..Default::default()
        };
        let all = search_query(&n, &q, &ctx, &[], &[], 10);
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].why, Why::Filters);
        // A text match counts even without a name match.
        let random = n.position(r"C:\d\random.pdf").unwrap();
        let q = FindQuery {
            content_terms: vec!["notice".into()],
            ..Default::default()
        };
        let hit = search_query(&n, &q, &ctx, &[random], &[], 10);
        assert_eq!((hit.len(), hit[0].why), (1, Why::Content));
    }

    #[test]
    fn thirty_thousand_names_under_budget() {
        let mut n = NameIndex::default();
        let words = [
            "budget", "report", "photo", "invoice", "notes", "draft", "final", "scan",
        ];
        for i in 0..30_000 {
            let p = format!(
                r"C:\Users\a\Folder{}\{}_{}_{}.pdf",
                i % 300,
                words[i % 8],
                words[(i / 8) % 8],
                i
            );
            n.upsert(Entry::new(p, 1, NOW - (i as i64) * 600, false, 0));
        }
        let none = |_: &str| 0;
        let ctx = Ctx {
            now: NOW,
            priors: &[0],
            opened: &none,
        };
        let mut times = Vec::new();
        for q in [
            "b",
            "bu",
            "bud",
            "budj",
            "budje",
            "budjet",
            "report final",
            "inv 2999",
            "zzzz",
        ] {
            let t = std::time::Instant::now();
            let _ = search(&n, q, &ctx, 50);
            times.push(t.elapsed().as_millis());
        }
        times.sort();
        let worst = *times.last().unwrap_or(&0);
        // Budget is 50 ms in release (spec 1); debug builds are several times slower.
        let budget = if cfg!(debug_assertions) { 400 } else { 50 };
        println!("30k names, worst keystroke: {worst} ms");
        assert!(worst < budget, "{times:?}");
    }
}
