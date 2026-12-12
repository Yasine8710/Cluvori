//! A described search (architecture 4; issue #14): the AI turns a sentence into a `FindQuery`
//! through one function call; it is validated here, shown as chips, and run locally. The model
//! never writes SQL or paths.

use crate::normalize::{fold, words};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const DAY: i64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Document,
    Pdf,
    Spreadsheet,
    Presentation,
    Picture,
    Video,
    Audio,
    Archive,
    Code,
    Text,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::Document,
        Kind::Pdf,
        Kind::Spreadsheet,
        Kind::Presentation,
        Kind::Picture,
        Kind::Video,
        Kind::Audio,
        Kind::Archive,
        Kind::Code,
        Kind::Text,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Document => "document",
            Kind::Pdf => "pdf",
            Kind::Spreadsheet => "spreadsheet",
            Kind::Presentation => "presentation",
            Kind::Picture => "picture",
            Kind::Video => "video",
            Kind::Audio => "audio",
            Kind::Archive => "archive",
            Kind::Code => "code",
            Kind::Text => "text",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Document => "Documents",
            Kind::Pdf => "PDF",
            Kind::Spreadsheet => "Spreadsheets",
            Kind::Presentation => "Slides",
            Kind::Picture => "Photos and pictures",
            Kind::Video => "Videos",
            Kind::Audio => "Audio",
            Kind::Archive => "Archives",
            Kind::Code => "Code",
            Kind::Text => "Text files",
        }
    }

    pub fn from_name(s: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|k| k.name() == s.trim().to_lowercase())
    }

    pub fn exts(self) -> &'static [&'static str] {
        match self {
            Kind::Document => &["doc", "docx", "odt", "rtf", "pdf", "pages", "txt", "md"],
            Kind::Pdf => &["pdf"],
            Kind::Spreadsheet => &["xls", "xlsx", "xlsm", "ods", "csv", "numbers"],
            Kind::Presentation => &["ppt", "pptx", "odp", "key"],
            Kind::Picture => &[
                "jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "heif", "tif", "tiff", "svg",
                "raw", "cr2", "nef", "arw", "dng",
            ],
            Kind::Video => &["mp4", "mov", "mkv", "avi", "wmv", "webm", "m4v", "3gp"],
            Kind::Audio => &["mp3", "wav", "m4a", "aac", "flac", "ogg", "wma", "opus"],
            Kind::Archive => &["zip", "rar", "7z", "tar", "gz", "iso"],
            Kind::Code => &[
                "rs", "py", "js", "ts", "java", "c", "cpp", "h", "cs", "go", "php", "rb", "html",
                "css", "json", "sql", "sh", "ps1",
            ],
            Kind::Text => &["txt", "md", "log", "rtf"],
        }
    }

    /// The kind a file of this extension belongs to first (for icons and grids).
    pub fn of(ext: &str) -> Option<Kind> {
        [
            Kind::Picture,
            Kind::Video,
            Kind::Audio,
            Kind::Pdf,
            Kind::Spreadsheet,
            Kind::Presentation,
            Kind::Archive,
            Kind::Document,
            Kind::Text,
            Kind::Code,
        ]
        .into_iter()
        .find(|k| k.exts().contains(&ext))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Relevance,
    Newest,
    Oldest,
    Largest,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FindQuery {
    pub name_terms: Vec<String>,
    pub content_terms: Vec<String>,
    /// English words for what a picture shows (descriptions are stored in English).
    pub look_terms: Vec<String>,
    pub synonyms: Vec<String>,
    pub kinds: Vec<Kind>,
    pub extensions: Vec<String>,
    /// Unix seconds, inclusive.
    pub after: Option<i64>,
    /// Unix seconds, exclusive.
    pub before: Option<i64>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub folder_hints: Vec<String>,
    pub sort: Sort,
}

fn strings(v: &Value, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in v.as_array().into_iter().flatten().filter_map(Value::as_str) {
        let s: String = s.trim().chars().take(60).collect();
        if !s.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&s)) && out.len() < max {
            out.push(s);
        }
    }
    out
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `(year, month, day)` of a unix time (UTC).
pub fn civil(secs: i64) -> (i64, i64, i64) {
    let z = secs.div_euclid(DAY) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

pub fn day_string(secs: i64) -> String {
    let (y, m, d) = civil(secs);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `YYYY-MM-DD` (or `YYYY-MM`, `YYYY`) to unix seconds at the start of that day.
pub fn parse_day(s: &str) -> Option<i64> {
    let mut it = s.trim().split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next().map_or(Ok(1), str::parse).ok()?;
    let d: i64 = it
        .next()
        .map_or(Ok(1), |x| x.get(..2).unwrap_or(x).parse())
        .ok()?;
    ((1970..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d))
        .then(|| days_from_civil(y, m, d) * DAY)
}

impl FindQuery {
    /// Plain words, as typed (no AI).
    pub fn words(text: &str) -> FindQuery {
        FindQuery {
            name_terms: vec![text.trim().to_string()],
            ..Default::default()
        }
    }

    /// From the AI's `find_files` arguments, validated: unknown kinds and bad dates are dropped,
    /// dates after today are clamped, inverted ranges swapped, sizes and lists bounded.
    pub fn from_args(v: &Value, now: i64) -> FindQuery {
        let tomorrow = (now.div_euclid(DAY) + 1) * DAY;
        let mut after = v["modified_after"].as_str().and_then(parse_day);
        // "before" is inclusive in words ("before March 3" covers March 2); exclusive here.
        let mut before = v["modified_before"]
            .as_str()
            .and_then(parse_day)
            .map(|b| b + DAY);
        if let (Some(a), Some(b)) = (after, before) {
            if a > b {
                (after, before) = (Some(b - DAY), Some(a + DAY));
            }
        }
        if after.is_some_and(|a| a >= tomorrow) {
            after = None;
        }
        before = before.map(|b| b.min(tomorrow));
        let size = |k: &str| {
            v[k].as_f64()
                .filter(|x| x.is_finite() && *x >= 0.0)
                .map(|x| (x as u64).min(1 << 44))
        };
        let mut kinds: Vec<Kind> = v["kinds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(Kind::from_name)
            .collect();
        kinds.dedup();
        FindQuery {
            name_terms: strings(&v["name_terms"], 8),
            content_terms: strings(&v["content_terms"], 8),
            look_terms: strings(&v["look_terms"], 8),
            synonyms: strings(&v["synonyms"], 12),
            kinds,
            extensions: strings(&v["extensions"], 12)
                .into_iter()
                .map(|e| e.trim_start_matches('.').to_lowercase())
                .filter(|e| e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()))
                .collect(),
            after,
            before,
            min_size: size("min_size"),
            max_size: size("max_size"),
            folder_hints: strings(&v["folder_hints"], 4),
            sort: match v["sort"].as_str() {
                Some("newest") => Sort::Newest,
                Some("oldest") => Sort::Oldest,
                Some("largest") => Sort::Largest,
                _ => Sort::Relevance,
            },
        }
    }

    /// Re-validates a query the page sends back after a chip was removed.
    pub fn sanitized(self, now: i64) -> FindQuery {
        let v = serde_json::to_value(&self).unwrap_or(Value::Null);
        let mut q = FindQuery::from_args(
            &json!({
                "name_terms": v["name_terms"], "content_terms": v["content_terms"],
                "look_terms": v["look_terms"], "synonyms": v["synonyms"], "kinds": v["kinds"],
                "extensions": v["extensions"], "folder_hints": v["folder_hints"],
                "min_size": v["min_size"], "max_size": v["max_size"], "sort": v["sort"],
            }),
            now,
        );
        let tomorrow = (now.div_euclid(DAY) + 1) * DAY;
        q.after = self.after.filter(|a| *a >= 0 && *a < tomorrow);
        q.before = self.before.map(|b| b.clamp(0, tomorrow));
        q
    }

    pub fn has_filters(&self) -> bool {
        !self.kinds.is_empty()
            || !self.extensions.is_empty()
            || self.after.is_some()
            || self.before.is_some()
            || self.min_size.is_some()
            || self.max_size.is_some()
            || !self.folder_hints.is_empty()
    }

    /// Every extension the kinds and extensions allow; empty means any.
    pub fn allowed_exts(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self
            .kinds
            .iter()
            .flat_map(|k| k.exts().iter().copied())
            .collect();
        v.extend(self.extensions.iter().map(String::as_str));
        v
    }

    /// Hard filters: a file that fails one is not shown (they do not score).
    pub fn passes(&self, ext: &str, size: u64, mtime: i64, path: &str) -> bool {
        let exts = self.allowed_exts();
        (exts.is_empty() || exts.contains(&ext))
            && self.after.is_none_or(|a| mtime >= a)
            && self.before.is_none_or(|b| mtime < b)
            && self.min_size.is_none_or(|m| size >= m)
            && self.max_size.is_none_or(|m| size <= m)
            && (self.folder_hints.is_empty() || {
                let p = fold(path);
                self.folder_hints.iter().any(|h| p.contains(&fold(h)))
            })
    }

    /// Words to look for in names: name terms and synonyms (any may match).
    pub fn name_words(&self) -> Vec<String> {
        self.name_terms
            .iter()
            .chain(&self.synonyms)
            .map(|t| fold(t))
            .collect()
    }

    /// Photos and videos as one kind when the sentence names neither (issue #66): the model
    /// often reads "fireworks on new year's eve" as a photo and would hide the video. A filter
    /// the person asked for ("photos of...", "vidéo de...") stays as it is.
    pub fn visual_unless_named(mut self, sentence: &str) -> FindQuery {
        let visual = |k: &Kind| matches!(k, Kind::Picture | Kind::Video);
        if self.kinds.is_empty() || !self.kinds.iter().all(visual) {
            return self;
        }
        let f = fold(sentence);
        let named = f
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| VISUAL_WORDS.iter().any(|v| w.starts_with(v)));
        if !named {
            self.kinds = vec![Kind::Picture, Kind::Video];
        }
        self
    }

    /// Words searched in document text (content, name terms, synonyms), one string.
    pub fn text_words(&self) -> String {
        let w: Vec<&str> = self
            .content_terms
            .iter()
            .chain(&self.name_terms)
            .chain(&self.synonyms)
            .map(String::as_str)
            .collect();
        w.join(" ")
    }

    /// Words searched in picture descriptions (look terms, name terms, synonyms), one string.
    pub fn look_words(&self) -> String {
        let w: Vec<&str> = self
            .look_terms
            .iter()
            .chain(&self.name_terms)
            .chain(&self.synonyms)
            .map(String::as_str)
            .collect();
        w.join(" ")
    }

    /// How the AI understood the sentence, as removable chips.
    pub fn chips(&self, now: i64) -> Vec<Chip> {
        let mut c = Vec::new();
        for k in &self.kinds {
            c.push(Chip::new("kinds", k.name(), k.label()));
        }
        for e in &self.extensions {
            c.push(Chip::new("extensions", e, &format!(".{e}")));
        }
        if self.after.is_some() || self.before.is_some() {
            c.push(Chip::new(
                "dates",
                "",
                &date_label(self.after, self.before, now),
            ));
        }
        // The model often puts one word in name, content and look terms: one chip for it.
        let mut seen = Vec::new();
        for t in self
            .name_terms
            .iter()
            .chain(&self.content_terms)
            .chain(&self.look_terms)
        {
            let f = fold(t);
            if !seen.contains(&f) {
                seen.push(f);
                c.push(Chip::new("terms", t, &format!("“{t}”")));
            }
        }
        for h in &self.folder_hints {
            c.push(Chip::new("folder_hints", h, &format!("in {h}")));
        }
        if let Some(m) = self.min_size {
            c.push(Chip::new(
                "min_size",
                "",
                &format!("over {}", size_label(m)),
            ));
        }
        if let Some(m) = self.max_size {
            c.push(Chip::new(
                "max_size",
                "",
                &format!("under {}", size_label(m)),
            ));
        }
        c
    }

    /// The query without one chip.
    pub fn without(mut self, field: &str, value: &str) -> FindQuery {
        let value = fold(value);
        let drop = |v: &mut Vec<String>| v.retain(|x| fold(x) != value);
        match field {
            "kinds" => self.kinds.retain(|k| k.name() != value),
            "extensions" => drop(&mut self.extensions),
            "dates" => (self.after, self.before) = (None, None),
            "terms" => {
                drop(&mut self.name_terms);
                drop(&mut self.content_terms);
                drop(&mut self.look_terms);
            }
            "folder_hints" => drop(&mut self.folder_hints),
            "min_size" => self.min_size = None,
            "max_size" => self.max_size = None,
            _ => {}
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chip {
    pub field: String,
    pub value: String,
    pub label: String,
}

impl Chip {
    fn new(field: &str, value: &str, label: &str) -> Chip {
        Chip {
            field: field.into(),
            value: value.into(),
            label: label.into(),
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn short_day(secs: i64, now: i64) -> String {
    let (y, m, d) = civil(secs);
    let (ny, _, _) = civil(now);
    if y == ny {
        format!("{} {d}", MONTHS[(m - 1) as usize])
    } else {
        format!("{} {d}, {y}", MONTHS[(m - 1) as usize])
    }
}

fn date_label(after: Option<i64>, before: Option<i64>, now: i64) -> String {
    match (after, before) {
        (Some(a), Some(b)) => {
            let (ay, am, ad) = civil(a);
            let (by, bm, bd) = civil(b - DAY);
            if ad == 1 && (by, bm) == (ay, am) && civil(b).2 == 1 {
                format!("{} {ay}", MONTHS[(am - 1) as usize])
            } else if (am, ad) == (1, 1) && (bm, bd) == (12, 31) && ay == by {
                format!("{ay}")
            } else {
                format!("{} – {}", short_day(a, now), short_day(b - DAY, now))
            }
        }
        (Some(a), None) => format!("since {}", short_day(a, now)),
        (None, Some(b)) => format!("before {}", short_day(b, now)),
        (None, None) => String::new(),
    }
}

fn size_label(n: u64) -> String {
    if n >= 1 << 30 {
        format!("{:.1} GB", n as f64 / (1u64 << 30) as f64)
    } else if n >= 1 << 20 {
        format!("{} MB", n >> 20)
    } else {
        format!("{} KB", (n >> 10).max(1))
    }
}

/// Words that make a search a description worth asking the AI about (EN, FR, AR).
const HINTS: &[&str] = &[
    "today",
    "yesterday",
    "last",
    "week",
    "month",
    "year",
    "ago",
    "recent",
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "summer",
    "winter",
    "spring",
    "autumn",
    "photo",
    "photos",
    "picture",
    "pictures",
    "image",
    "images",
    "video",
    "videos",
    "screenshot",
    "pdf",
    "document",
    "documents",
    "spreadsheet",
    "slides",
    "presentation",
    "song",
    "music",
    "recording",
    "big",
    "large",
    "small",
    "hier",
    "aujourd",
    "semaine",
    "mois",
    "annee",
    "dernier",
    "derniere",
    "janvier",
    "fevrier",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "aout",
    "septembre",
    "octobre",
    "novembre",
    "decembre",
    "ete",
    "hiver",
    "video",
    "musique",
    "امس",
    "اليوم",
    "الاسبوع",
    "الشهر",
    "السنه",
    "صوره",
    "صور",
    "فيديو",
    "ملف",
];

/// True when the text reads like a description: four or more words, a date or kind word, or a
/// year. Plain names (`budget 2025` excepted) stay local.
pub fn looks_like_description(text: &str) -> bool {
    let f = fold(text);
    let w: Vec<&str> = words(&f).collect();
    w.len() >= 4
        || w.iter().any(|x| HINTS.contains(x))
        || (w.len() >= 2
            && w.iter().any(|x| {
                x.len() == 4 && x.parse::<u32>().is_ok_and(|y| (1990..=2100).contains(&y))
            })
            && w.len() >= 3)
}

/// Word starts that name a picture or a video kind (English, French, Arabic), folded.
const VISUAL_WORDS: &[&str] = &[
    "photo",
    "picture",
    "pic",
    "image",
    "img",
    "screenshot",
    "selfie",
    "video",
    "clip",
    "film",
    "movie",
    "recording",
    "capture",
    "صور",
    "فيديو",
    "مقطع",
    "تسجيل",
];

/// The one function the AI may call (architecture 4).
pub fn declaration() -> Value {
    let list = |d: &str| json!({"type": "ARRAY", "items": {"type": "STRING"}, "description": d});
    let kinds: Vec<&str> = Kind::ALL.iter().map(|k| k.name()).collect();
    json!({
        "name": "find_files",
        "description": "Search the person's own files with filters. Use only what the sentence says.",
        "parameters": {
            "type": "OBJECT",
            "properties": {
                "name_terms": list("Words likely in the file name, in the sentence's language."),
                "content_terms": list("Words likely written inside the document, plus words such a document usually holds (monthly expenses: rent, groceries, budget)."),
                "look_terms": list("In English: what a photo or video shows (objects, scene, colors, text visible). Give the general and the specific word (puppy, dog; flowers, roses, bouquet; hiking, mountain, trail)."),
                "synonyms": list("Translations and variants of the terms in English, French and Arabic (invoice, facture, فاتورة)."),
                "kinds": {"type": "ARRAY", "items": {"type": "STRING", "enum": kinds}},
                "extensions": list("File extensions without dot, only if named (pdf, docx)."),
                "modified_after": {"type": "STRING", "description": "YYYY-MM-DD, first day included."},
                "modified_before": {"type": "STRING", "description": "YYYY-MM-DD, last day included."},
                "min_size": {"type": "NUMBER", "description": "Bytes."},
                "max_size": {"type": "NUMBER", "description": "Bytes."},
                "folder_hints": list("Folder names the person mentions (Downloads, Desktop)."),
                "sort": {"type": "STRING", "enum": ["relevance", "newest", "oldest", "largest"]}
            }
        }
    })
}

/// System prompt: today's date and the person's language, nothing else about them.
pub fn system(today: &str, locale: &str) -> String {
    format!(
        "You turn a person's description of a file on their own PC into filters by calling \
find_files once. Today is {today}. Their language is {locale}. Resolve relative dates \
(last March, this summer, two weeks ago) to exact days. Photos, screenshots and images are kind \
picture. Put what a picture shows into look_terms in English. Put words the file name may hold into \
name_terms and words written inside a document into content_terms. Add translations to synonyms. \
A description uses other words than the person: add close variants (a puppy is described as a dog, \
flowers as roses or a bouquet, a resume as a CV). \
Never invent dates, sizes or folders the sentence does not mention."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_796_860_800 + 43_200; // 2026-12-10 noon UTC

    #[test]
    fn photos_and_videos_are_one_kind_unless_named() {
        let q = |kinds: Vec<Kind>| FindQuery {
            kinds,
            ..Default::default()
        };
        let both = vec![Kind::Picture, Kind::Video];
        assert_eq!(
            q(vec![Kind::Picture])
                .visual_unless_named("fireworks on new year's eve")
                .kinds,
            both
        );
        assert_eq!(
            q(vec![Kind::Video])
                .visual_unless_named("kids at the beach")
                .kinds,
            both
        );
        for named in [
            "photos from the wedding",
            "my screenshots",
            "vidéo de l'enfant",
            "صورة الكسكسي",
            "the IMG of the cat",
        ] {
            assert_eq!(
                q(vec![Kind::Picture]).visual_unless_named(named).kinds,
                vec![Kind::Picture],
                "{named}"
            );
        }
        // Other kinds, or a mix, are left alone.
        assert_eq!(
            q(vec![Kind::Pdf]).visual_unless_named("fireworks").kinds,
            vec![Kind::Pdf]
        );
        assert_eq!(
            q(vec![Kind::Picture, Kind::Pdf])
                .visual_unless_named("fireworks")
                .kinds,
            vec![Kind::Picture, Kind::Pdf]
        );
        assert!(q(vec![]).visual_unless_named("fireworks").kinds.is_empty());
    }

    #[test]
    fn civil_dates_round_trip() {
        assert_eq!(day_string(NOW), "2026-12-10");
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(
            days_from_civil(2024, 2, 29) * DAY,
            parse_day("2024-02-29").unwrap()
        );
        for d in [0, 59, 60, 365, 10_957, 20_797] {
            let (y, m, dd) = civil(d * DAY);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
    }

    #[test]
    fn args_are_validated() {
        let v = json!({
            "name_terms": ["facture", "", "Facture", "x".repeat(200)],
            "kinds": ["pdf", "hologram"],
            "extensions": [".PDF", "exe;rm", "docx"],
            "modified_after": "2026-03-01",
            "modified_before": "2026-03-31",
            "min_size": -5,
            "max_size": 2e6,
            "sort": "newest",
            "extra": "ignored"
        });
        let q = FindQuery::from_args(&v, NOW);
        assert_eq!(q.name_terms.len(), 2, "blank and duplicates dropped");
        assert_eq!(q.name_terms[1].chars().count(), 60);
        assert_eq!(q.kinds, vec![Kind::Pdf]);
        assert_eq!(q.extensions, vec!["pdf", "docx"]);
        assert_eq!(q.after.map(day_string).as_deref(), Some("2026-03-01"));
        assert_eq!(
            q.before.map(day_string).as_deref(),
            Some("2026-04-01"),
            "last day included"
        );
        assert_eq!((q.min_size, q.max_size), (None, Some(2_000_000)));
        assert_eq!(q.sort, Sort::Newest);
    }

    #[test]
    fn future_and_inverted_dates_are_fixed() {
        let q = FindQuery::from_args(&json!({"modified_after": "2030-01-01"}), NOW);
        assert_eq!(q.after, None, "a start in the future is dropped");
        let q = FindQuery::from_args(&json!({"modified_before": "2031-05-05"}), NOW);
        assert_eq!(
            q.before.map(day_string).as_deref(),
            Some("2026-12-11"),
            "clamped to today"
        );
        let q = FindQuery::from_args(
            &json!({"modified_after": "2026-05-31", "modified_before": "2026-05-01"}),
            NOW,
        );
        assert!(q.after.unwrap() < q.before.unwrap(), "swapped");
        let q = FindQuery::from_args(&json!({"modified_after": "March"}), NOW);
        assert_eq!(q.after, None, "not a date");
    }

    #[test]
    fn filters_pass_and_fail() {
        let q = FindQuery {
            kinds: vec![Kind::Pdf],
            after: parse_day("2026-03-01"),
            before: parse_day("2026-04-01"),
            folder_hints: vec!["Downloads".into()],
            ..Default::default()
        };
        let march = parse_day("2026-03-15").unwrap();
        assert!(q.passes("pdf", 10, march, r"C:\u\Downloads\a.pdf"));
        assert!(!q.passes("docx", 10, march, r"C:\u\Downloads\a.docx"));
        assert!(!q.passes(
            "pdf",
            10,
            parse_day("2026-04-01").unwrap(),
            r"C:\u\Downloads\a.pdf"
        ));
        assert!(!q.passes("pdf", 10, march, r"C:\u\Desktop\a.pdf"));
    }

    #[test]
    fn chips_label_and_remove() {
        let q = FindQuery {
            kinds: vec![Kind::Pdf],
            after: parse_day("2026-03-01"),
            before: parse_day("2026-04-01"),
            name_terms: vec!["invoice".into()],
            ..Default::default()
        };
        let labels: Vec<String> = q.chips(NOW).into_iter().map(|c| c.label).collect();
        assert_eq!(labels, vec!["PDF", "Mar 2026", "“invoice”"]);
        let q2 = q.clone().without("dates", "");
        assert_eq!((q2.after, q2.before), (None, None));
        assert!(q.without("kinds", "pdf").kinds.is_empty());
        let y = FindQuery {
            after: parse_day("2025-01-01"),
            before: parse_day("2026-01-01"),
            ..Default::default()
        };
        assert_eq!(y.chips(NOW)[0].label, "2025");
    }

    #[test]
    fn a_term_in_several_lists_is_one_chip() {
        let q = FindQuery {
            name_terms: vec!["CV".into(), "résumé".into()],
            content_terms: vec!["cv".into(), "Résumé".into()],
            look_terms: vec!["CV".into()],
            ..Default::default()
        };
        let labels: Vec<String> = q.chips(NOW).into_iter().map(|c| c.label).collect();
        assert_eq!(labels, vec!["“CV”", "“résumé”"]);
        let q = q.without("terms", "CV");
        assert_eq!(q.name_terms, vec!["résumé"]);
        assert_eq!(q.content_terms, vec!["Résumé"]);
        assert!(q.look_terms.is_empty());
    }

    #[test]
    fn descriptions_are_told_from_names() {
        for d in [
            "the pdf from last march",
            "photo of a cat on a red sofa",
            "facture orange mars",
            "صور الشهر الماضي",
            "invoice from 2024 orange",
        ] {
            assert!(looks_like_description(d), "{d}");
        }
        for n in ["budget", "budget 2025", "resume", "IMG_4821", "notes txt"] {
            assert!(!looks_like_description(n), "{n}");
        }
    }

    #[test]
    fn sanitized_keeps_valid_and_drops_bad() {
        let mut q = FindQuery {
            extensions: vec!["pdf".into(), "../x".into()],
            after: Some(NOW + 10 * DAY),
            ..Default::default()
        };
        q.kinds = vec![Kind::Video];
        let s = q.sanitized(NOW);
        assert_eq!(s.extensions, vec!["pdf"]);
        assert_eq!(s.after, None);
        assert_eq!(s.kinds, vec![Kind::Video]);
    }

    #[test]
    fn declaration_lists_every_kind() {
        let d = declaration();
        assert_eq!(d["name"], "find_files");
        assert_eq!(
            d["parameters"]["properties"]["kinds"]["items"]["enum"]
                .as_array()
                .unwrap()
                .len(),
            10
        );
        assert!(system("2026-12-10", "fr-FR").contains("Today is 2026-12-10"));
    }
}
