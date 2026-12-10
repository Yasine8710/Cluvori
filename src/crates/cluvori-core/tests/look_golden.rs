//! Spec 9 look set, matching side (issue #19): with descriptions like the ones Gemini writes,
//! 10 look queries must find their picture in the top 5 for at least 8. The real captions are
//! checked live on the owner's 50 photos (issue #15).

use cluvori_core::names::{Entry, NameIndex};
use cluvori_core::rank::{merge, merge_looks, search, Ctx};
use cluvori_core::store::{LookRow, Store};

const NOW: i64 = 1_800_000_000;

const PICS: &[(&str, &str, &[&str], &str)] = &[
    (
        "IMG_4821.jpg",
        "A grey cat sleeping on a red sofa in a living room.",
        &["cat", "sofa", "red", "living room", "sleeping"],
        "",
    ),
    (
        "IMG_4822.jpg",
        "A paper receipt from a restaurant on a wooden table.",
        &["receipt", "restaurant", "paper", "table"],
        "CAFE NOUR TOTAL 42.500",
    ),
    (
        "IMG_4830.jpg",
        "A sandy beach at sunset with orange sky and calm sea.",
        &["beach", "sunset", "sea", "orange", "summer"],
        "",
    ),
    (
        "Screenshot 2026-03-02.png",
        "A screenshot of an error dialog saying the file could not be opened.",
        &["screenshot", "error", "dialog", "computer"],
        "The file could not be opened",
    ),
    (
        "IMG_5001.jpg",
        "A birthday cake with lit candles on a kitchen table.",
        &["cake", "birthday", "candles", "kitchen"],
        "HAPPY BIRTHDAY",
    ),
    (
        "IMG_5002.jpg",
        "A white car parked on a snowy street at night.",
        &["car", "snow", "street", "night", "winter", "white"],
        "",
    ),
    (
        "IMG_5010.jpg",
        "A handwritten shopping list on yellow paper.",
        &["list", "handwriting", "paper", "yellow"],
        "milk eggs bread",
    ),
    (
        "IMG_5011.jpg",
        "A brown dog running on green grass in a park.",
        &["dog", "grass", "park", "running", "green"],
        "",
    ),
    (
        "IMG_5020.jpg",
        "A whiteboard with a diagram and notes from a meeting.",
        &["whiteboard", "diagram", "meeting", "notes"],
        "Q3 roadmap",
    ),
    (
        "IMG_5030.jpg",
        "A passport photo page held in a hand.",
        &["passport", "document", "id"],
        "",
    ),
    (
        "IMG_5040.jpg",
        "A plate of couscous with vegetables and meat.",
        &["couscous", "food", "plate", "dinner"],
        "",
    ),
    (
        "IMG_5041.jpg",
        "A red sports car in a showroom.",
        &["car", "red", "showroom"],
        "",
    ),
];

const QUERIES: &[(&str, &str)] = &[
    ("cat on a red sofa", "IMG_4821.jpg"),
    ("receipt from the restaurant", "IMG_4822.jpg"),
    ("beach at sunset", "IMG_4830.jpg"),
    ("screenshot of an error", "Screenshot 2026-03-02.png"),
    ("birthday cake", "IMG_5001.jpg"),
    ("car in the snow", "IMG_5002.jpg"),
    ("shopping list", "IMG_5010.jpg"),
    ("dog in the park", "IMG_5011.jpg"),
    ("whiteboard from the meeting", "IMG_5020.jpg"),
    ("my passport", "IMG_5030.jpg"),
];

#[test]
fn eight_of_ten_look_queries_in_top_five() {
    let store = Store::in_memory().unwrap();
    let mut idx = NameIndex::default();
    for (i, (name, caption, tags, text)) in PICS.iter().enumerate() {
        let path = format!(r"C:\u\Pictures\{name}");
        idx.upsert(Entry::new(
            path.clone(),
            2_000_000,
            NOW - i as i64 * 3600,
            false,
            0,
        ));
        let row = LookRow {
            caption: caption.to_string(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            text_in_image: text.to_string(),
            kind: "photo".into(),
            model: "test".into(),
        };
        store
            .put_look(&path, 2_000_000, 0, Some(&row), NOW)
            .unwrap();
    }
    let none = |_: &str| 0;
    let ctx = Ctx {
        now: NOW,
        priors: &[0],
        opened: &none,
    };
    let mut good = 0;
    for (q, want) in QUERIES {
        let names = search(&idx, q, &ctx, 50);
        let merged = merge(&idx, names, &[], q, &ctx, 50);
        let looks: Vec<usize> = store
            .search_looks(q, 50)
            .unwrap()
            .iter()
            .filter_map(|h| idx.position(&h.path))
            .collect();
        let top: Vec<String> = merge_looks(&idx, merged, &looks, q, &ctx, 5)
            .iter()
            .map(|h| idx.entries()[h.ix].name.clone())
            .collect();
        let ok = top.iter().any(|n| n == want);
        println!("{} {q:?} -> {top:?}", if ok { "ok  " } else { "MISS" });
        good += usize::from(ok);
    }
    assert!(good >= 8, "{good}/10");
}
