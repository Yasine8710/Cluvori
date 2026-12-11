//! Issue #52: the described-search test set with the fixture's stand-in model answers. The floor
//! is the measured baseline; later issues (#53-#56) raise it, never lower it.

use cluvori_core::eval::{found, table, Set};
use cluvori_core::query::FindQuery;

/// 36 measured on 2026-12-11 before any change; 37 with plural forms (#53); 38 with meaning
/// vectors for pictures (#54).
const FLOOR: usize = 38;

#[test]
fn described_set_does_not_drop_below_the_floor() {
    let set = Set::from_json(include_str!("../../../../tests/fixtures/described.json"))
        .with_vectors(include_str!(
            "../../../../tests/fixtures/described_vectors.json"
        ));
    assert_eq!(set.cases.len(), 40);
    let rows = set.run(|c| Some(FindQuery::from_args(&c.args, set.now)));
    for r in &rows {
        let mark = r.place.map_or("MISS".to_string(), |p| format!("#{p}  "));
        println!(
            "{mark} [{}] {:?} -> {:?}",
            r.group,
            r.q,
            r.top.iter().take(3).collect::<Vec<_>>()
        );
    }
    println!("{}", table(&rows));
    assert!(found(&rows) >= FLOOR, "{}/{}", found(&rows), rows.len());
}
