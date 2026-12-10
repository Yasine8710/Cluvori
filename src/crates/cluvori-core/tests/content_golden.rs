//! Spec 9 content set: 10 queries about what files say; the right file must be in the top 5 for
//! at least 8 (issue #12). Names are deliberately unhelpful, like real downloads.

use cluvori_core::names::{Entry, NameIndex};
use cluvori_core::rank::{merge, search, Ctx};
use cluvori_core::store::Store;

const NOW: i64 = 1_800_000_000;

const DOCS: &[(&str, &str)] = &[
    (r"C:\u\Downloads\agreement.pdf", "Service agreement. Either party may end this agreement with a 30 day notice in writing. Payment terms: net 45."),
    (r"C:\u\Documents\scan0012.pdf", "Orange Tunisie. Facture mensuelle. Montant à payer: 89,500 DT. Échéance 15 mars."),
    (r"C:\u\Documents\budget.xlsx", "Category Amount Rent 1200 Groceries 430 Internet 45 Gym membership 30"),
    (r"C:\u\Desktop\deck-final.pptx", "Quarterly review Q3 revenue grew 18 percent Churn fell to 2.1 percent Next steps hiring two engineers"),
    (r"C:\u\Documents\Document1.docx", "Dear landlord, I am writing to report a water leak in the bathroom ceiling of apartment 4B."),
    (r"C:\u\Downloads\notes.txt", "Wifi password for the cabin is pinecone2024. Check-out at 11am. Trash goes out on Tuesday."),
    (r"C:\u\Documents\contrat.docx", "Contrat de location. Le préavis de départ est de trois mois. Le dépôt de garantie est de deux loyers."),
    (r"C:\u\Downloads\file (3).pdf", "Boarding pass. Flight TU 712 from Tunis to Paris Orly. Gate B12. Seat 14A. Boarding 07:40."),
    (r"C:\u\Documents\رسالة.docx", "السلام عليكم، نرجو منكم إرسال شهادة العمل قبل نهاية الشهر. مع الشكر."),
    (r"C:\u\Desktop\recipe.md", "Grandma's lemon cake: 3 eggs, 200 g sugar, zest of two lemons, bake 35 minutes at 180 degrees."),
    (r"C:\u\Documents\report.docx", "Annual report. The committee approved the budget for the new library wing."),
    (r"C:\u\Downloads\invoice.pdf", "Invoice from Amazon for a USB-C charger. Total 24.99 EUR."),
];

const QUERIES: &[(&str, &str)] = &[
    ("30 day notice", "agreement.pdf"),
    ("facture orange", "scan0012.pdf"),
    ("gym membership", "budget.xlsx"),
    ("revenue churn", "deck-final.pptx"),
    ("water leak ceiling", "Document1.docx"),
    ("wifi password cabin", "notes.txt"),
    ("preavis trois mois", "contrat.docx"),
    ("boarding pass paris", "file (3).pdf"),
    ("شهادة العمل", "رسالة.docx"),
    ("lemon cake", "recipe.md"),
];

/// Whole sentences, as people type them.
const SENTENCES: &[(&str, &str)] = &[
    ("the contract with the 30 day notice", "agreement.pdf"),
    ("the letter to my landlord about the leak", "Document1.docx"),
    ("la facture de orange", "scan0012.pdf"),
    ("my flight to paris", "file (3).pdf"),
];

#[test]
fn eight_of_ten_content_queries_in_top_five() {
    let store = Store::in_memory().unwrap();
    let mut idx = NameIndex::default();
    for (i, (path, text)) in DOCS.iter().enumerate() {
        idx.upsert(Entry::new(
            path.to_string(),
            1000,
            NOW - i as i64 * 86_400,
            false,
            0,
        ));
        store.put_text(path, 1000, 0, Some(text)).unwrap();
    }
    let none = |_: &str| 0;
    let ctx = Ctx {
        now: NOW,
        priors: &[0],
        opened: &none,
    };
    let mut good = 0;
    for (q, want) in QUERIES.iter().chain(SENTENCES) {
        let names = search(&idx, q, &ctx, 50);
        let content: Vec<usize> = store
            .search_content(q, 50)
            .unwrap()
            .iter()
            .filter_map(|h| idx.position(&h.path))
            .collect();
        let top: Vec<String> = merge(&idx, names, &content, q, &ctx, 5)
            .iter()
            .map(|h| idx.entries()[h.ix].name.clone())
            .collect();
        let ok = top.iter().any(|n| n == want);
        println!("{} {q:?} -> {top:?}", if ok { "ok  " } else { "MISS" });
        good += usize::from(ok);
    }
    assert!(good >= 11, "{good}/14");
}

/// Times content queries on this PC's real index (counts only):
/// `cargo test -p cluvori-core --release --test content_golden -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_index_query_times() {
    let p =
        std::path::Path::new(&std::env::var("LOCALAPPDATA").unwrap()).join(r"Cluvori\cluvori.db");
    let store = Store::open(&p).unwrap();
    let mut times = Vec::new();
    for q in [
        "invoice",
        "the contract with the 30 day notice",
        "rapport",
        "password",
        "a",
        "meeting notes march",
        "zzzzqx",
    ] {
        let t = std::time::Instant::now();
        let n = store.search_content(q, 50).unwrap().len();
        let paths: Vec<String> = store
            .search_content(q, 10)
            .unwrap()
            .into_iter()
            .map(|h| h.path)
            .collect();
        let _ = store.snippets(&paths, q);
        times.push(t.elapsed().as_millis());
        println!(
            "{n:>3} hits, {} ms (query + 10 snippets)",
            t.elapsed().as_millis()
        );
    }
    times.sort();
    println!("worst {} ms", times.last().unwrap());
}
