//! Issue #52: the described-search test set with the real model instead of the fixture's answers.
//!
//! cargo run --release -p cluvori --example described_live -- [model] [locale]
//!
//! Uses the key saved in Cluvori (Credential Manager). Sends only the 40 test sentences, the
//! fixture's date and the locale, like the app; one request every 5 s for free-tier limits.
//! Prints the model's filters per case, each result, the recall table and the model's p50/p95
//! answer time (the app gives up after 4 s).

use cluvori_ai::find::find;
use cluvori_ai::Client;
use cluvori_core::eval::{table, Set};
use std::time::{Duration, Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let model = args
        .next()
        .unwrap_or_else(|| cluvori_core::SEARCH_MODEL.to_string());
    let locale = args.next().unwrap_or_else(|| "en".to_string());
    let Some(key) = cluvori_win::keys::read_key() else {
        eprintln!("No key: add one in Cluvori > Settings > Describing first.");
        std::process::exit(2);
    };
    let client = Client::new(&key, Duration::from_secs(10)).unwrap_or_else(|e| {
        eprintln!("{}", e.message());
        std::process::exit(1);
    });
    let set = Set::from_json(include_str!("../../../tests/fixtures/described.json"));
    let mut ai_ms: Vec<u128> = Vec::new();
    let mut first = true;
    let rows = set.run(|c| {
        if !first {
            std::thread::sleep(Duration::from_secs(5));
        }
        first = false;
        let t = Instant::now();
        let r = find(&client, &model, &c.q, &set.today, &locale, set.now);
        ai_ms.push(t.elapsed().as_millis());
        match r {
            Ok(q) => {
                let w = |v: &Vec<String>| v.join(", ");
                eprintln!(
                    "  {:?}: look [{}] text [{}] names [{}] syn [{}] kinds {:?} dates {:?}-{:?}",
                    c.q,
                    w(&q.look_terms),
                    w(&q.content_terms),
                    w(&q.name_terms),
                    w(&q.synonyms),
                    q.kinds,
                    q.after,
                    q.before
                );
                Some(q)
            }
            Err(e) => {
                eprintln!("  model failed on {:?}: {}", c.q, e.kind());
                None
            }
        }
    });
    for r in &rows {
        let mark = r.place.map_or("MISS".to_string(), |p| format!("#{p}  "));
        let top: Vec<&String> = r.top.iter().take(3).collect();
        println!("{mark} [{}] {:?} -> {top:?}", r.group, r.q);
    }
    println!("\nModel {model}, locale {locale}\n\n{}", table(&rows));
    ai_ms.sort_unstable();
    let at = |p: usize| ai_ms[(ai_ms.len() * p / 100).min(ai_ms.len() - 1)];
    println!("Model answer p50: {} ms, p95: {} ms", at(50), at(95));
}
