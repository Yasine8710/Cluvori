//! Meaning vectors (issue #54): stored as 256 signed bytes, compared by dot product, and merged
//! with word matches so a picture found either way ranks well.

/// Unit length, then each number as a byte (-127..=127): 4x smaller than floats, same order.
pub fn quantize(v: &[f32]) -> Vec<i8> {
    let n = v
        .iter()
        .map(|x| x * x)
        .sum::<f32>()
        .sqrt()
        .max(f32::MIN_POSITIVE);
    v.iter()
        .map(|x| (x / n * 127.0).round().clamp(-127.0, 127.0) as i8)
        .collect()
}

/// Cosine similarity of two quantized unit vectors, about -1..=1.
pub fn similarity(a: &[i8], b: &[i8]) -> f32 {
    let dot: i32 = a.iter().zip(b).map(|(&x, &y)| x as i32 * y as i32).sum();
    dot as f32 / (127.0 * 127.0)
}

/// Close enough to show: at least `MIN` and within `MARGIN` of the closest picture. Measured on
/// the #52 set (gemini-embedding-2, 256 dims): right pictures score 0.62-0.81, the best unrelated
/// one for a document sentence 0.51-0.62.
pub const MIN: f32 = 0.62;
pub const MARGIN: f32 = 0.06;

/// The paths of `near` (closest first) worth showing.
pub fn keep(near: &[(String, f32)]) -> Vec<String> {
    let Some(best) = near.first().map(|n| n.1) else {
        return Vec::new();
    };
    near.iter()
        .take_while(|n| n.1 >= MIN && n.1 >= best - MARGIN)
        .map(|n| n.0.clone())
        .collect()
}

/// One list from word hits and meaning hits (reciprocal rank fusion): a picture high in either
/// list ranks high, one in both ranks highest.
pub fn fuse(words: &[String], meaning: &[String]) -> Vec<String> {
    let mut score: Vec<(String, f32)> = Vec::new();
    for list in [words, meaning] {
        for (r, p) in list.iter().enumerate() {
            let s = 1.0 / (10.0 + r as f32);
            match score.iter_mut().find(|x| x.0 == *p) {
                Some(x) => x.1 += s,
                None => score.push((p.clone(), s)),
            }
        }
    }
    score.sort_by(|a, b| b.1.total_cmp(&a.1));
    score.into_iter().map(|x| x.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantized_similarity_matches_cosine() {
        let a = quantize(&[3.0, 4.0]);
        assert_eq!(a, vec![76, 102]);
        assert!((similarity(&a, &a) - 1.0).abs() < 0.02);
        let b = quantize(&[-4.0, 3.0]);
        assert!(similarity(&a, &b).abs() < 0.02);
        assert_eq!(quantize(&[0.0, 0.0]), vec![0, 0]);
    }

    #[test]
    fn keeps_only_close_hits() {
        let n = |v: &[(&str, f32)]| -> Vec<(String, f32)> {
            v.iter().map(|(p, s)| (p.to_string(), *s)).collect()
        };
        assert_eq!(
            keep(&n(&[("a", 0.72), ("b", 0.67), ("c", 0.65)])),
            ["a", "b"]
        );
        assert!(keep(&n(&[("a", 0.6)])).is_empty());
        assert!(keep(&[]).is_empty());
    }

    #[test]
    fn fuse_puts_shared_hits_first() {
        let s = |v: &[&str]| -> Vec<String> { v.iter().map(|x| x.to_string()).collect() };
        assert_eq!(fuse(&s(&["a", "b"]), &s(&["b", "c"])), ["b", "a", "c"]);
        assert_eq!(fuse(&s(&[]), &s(&["c"])), ["c"]);
    }
}
