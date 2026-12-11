//! Issue #52: the described-search test set with the real model instead of the fixture's answers.
//!
//! cargo run --release -p cluvori --example described_live -- [model] [locale]
//! cargo run --release -p cluvori --example described_live -- --vectors
//!
//! `--vectors` embeds the fixture's picture descriptions and the 40 sentences with Gemini
//! Embedding 2 and writes tests/fixtures/described_vectors.json, which the floor test loads.
//!
//! Uses the key saved in Cluvori (Credential Manager). Sends only the 40 test sentences, the
//! fixture's date and the locale, like the app; one request every 5 s for free-tier limits.
//! Prints the model's filters per case, each result, the recall table and the model's p50/p95
//! answer time (the app gives up after 4 s).

use cluvori_ai::find::find;
use cluvori_ai::Client;
use cluvori_core::eval::{table, Set};
use std::time::{Duration, Instant};

const FIXTURE: &str = include_str!("../../../tests/fixtures/described.json");
const VECTORS: &str = include_str!("../../../tests/fixtures/described_vectors.json");

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--vectors") {
        return write_vectors();
    }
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
    let set = Set::from_json(FIXTURE).with_vectors(VECTORS);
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

fn client() -> Client {
    let Some(key) = cluvori_win::keys::read_key() else {
        eprintln!("No key: add one in Cluvori > Settings > Describing first.");
        std::process::exit(2);
    };
    Client::new(&key, Duration::from_secs(60)).unwrap_or_else(|e| {
        eprintln!("{}", e.message());
        std::process::exit(1);
    })
}

/// Embeds every picture description and sentence of the fixture, one batch each, 5 s apart.
fn write_vectors() {
    use cluvori_ai::embed::{doc_text, docs, query_text, BATCH, MODEL};
    use serde_json::{json, Map, Value};
    let c = client();
    let v: Value = serde_json::from_str(FIXTURE).expect("fixture");
    let mut keys: Vec<String> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    for f in v["files"].as_array().expect("files") {
        let l = &f["look"];
        if l.is_null() {
            continue;
        }
        let tags: Vec<&str> = l["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        keys.push(format!("f{}", f["path"].as_str().expect("path")));
        texts.push(doc_text(
            l["caption"].as_str().unwrap_or(""),
            &tags.join(" "),
            l["text"].as_str().unwrap_or(""),
        ));
    }
    for k in v["cases"].as_array().expect("cases") {
        let q = k["q"].as_str().expect("q");
        keys.push(format!("q{q}"));
        texts.push(query_text(q));
    }
    let mut files = Map::new();
    let mut cases = Map::new();
    let t = Instant::now();
    for (i, chunk) in texts.chunks(BATCH).enumerate() {
        if i > 0 {
            std::thread::sleep(Duration::from_secs(5));
        }
        let vecs = docs(&c, chunk).unwrap_or_else(|e| {
            eprintln!("{}: {}", e.kind(), e.message());
            std::process::exit(1);
        });
        for (j, vec) in vecs.iter().enumerate() {
            let q = cluvori_core::vector::quantize(vec);
            let key = &keys[i * BATCH + j];
            let (map, name) = if let Some(p) = key.strip_prefix('f') {
                (&mut files, p)
            } else {
                (&mut cases, &key[1..])
            };
            map.insert(name.to_string(), json!(q));
        }
    }
    let out =
        json!({ "model": MODEL, "dims": cluvori_ai::embed::DIMS, "files": files, "cases": cases });
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/described_vectors.json"
    );
    std::fs::write(path, serde_json::to_string(&out).expect("json") + "\n").expect("write");
    println!(
        "{} vectors in {} ms -> {path}",
        keys.len(),
        t.elapsed().as_millis()
    );
}
