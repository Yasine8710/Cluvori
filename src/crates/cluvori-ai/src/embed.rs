//! Meaning vectors (issue #54): Gemini Embedding 2 turns a picture's description and the typed
//! sentence into vectors, so "puppy" finds a photo described as "a dog". Only text is sent: the
//! description Cluvori already wrote in look mode (spec 7.2) and the sentence a described search
//! already sends (spec 7.1). Never file names, paths or document text.

use crate::{AiError, Client};
use serde_json::{json, Value};

pub const MODEL: &str = "gemini-embedding-2";
/// 256 numbers a vector: about 256 bytes stored, enough to tell close meanings apart.
pub const DIMS: usize = 256;
/// Descriptions per batch request.
pub const BATCH: usize = 50;

/// The text embedded for one picture (the model's recommended document format). `tags` as
/// stored: space separated.
pub fn doc_text(caption: &str, tags: &str, text_in_image: &str) -> String {
    let mut t = format!("title: none | text: {caption}");
    if !tags.trim().is_empty() {
        t += &format!(
            " Tags: {}.",
            tags.split_whitespace().collect::<Vec<_>>().join(", ")
        );
    }
    if !text_in_image.is_empty() {
        t += &format!(" Text in image: {text_in_image}");
    }
    t
}

/// The text embedded for a typed sentence (the model's recommended query format).
pub fn query_text(sentence: &str) -> String {
    format!("task: search result | query: {sentence}")
}

fn request(text: &str) -> Value {
    json!({
        "model": format!("models/{MODEL}"),
        "content": { "parts": [{ "text": text }] },
        "outputDimensionality": DIMS
    })
}

fn values(v: &Value) -> Result<Vec<f32>, AiError> {
    let out: Vec<f32> = v["values"]
        .as_array()
        .ok_or_else(|| AiError::Unexpected("no values".into()))?
        .iter()
        .filter_map(Value::as_f64)
        .map(|x| x as f32)
        .collect();
    if out.len() != DIMS {
        return Err(AiError::Unexpected(format!("{} dims", out.len())));
    }
    Ok(out)
}

/// One vector for the typed sentence.
pub fn query(client: &Client, sentence: &str) -> Result<Vec<f32>, AiError> {
    let v = client.call(MODEL, "embedContent", &request(&query_text(sentence)))?;
    values(&v["embedding"])
}

/// One vector per text, in order. One request for up to `BATCH` texts.
pub fn docs(client: &Client, texts: &[String]) -> Result<Vec<Vec<f32>>, AiError> {
    let body = json!({ "requests": texts.iter().map(|t| request(t)).collect::<Vec<_>>() });
    let v = client.call(MODEL, "batchEmbedContents", &body)?;
    let list = v["embeddings"]
        .as_array()
        .ok_or_else(|| AiError::Unexpected("no embeddings".into()))?;
    if list.len() != texts.len() {
        return Err(AiError::Unexpected(format!(
            "{} of {}",
            list.len(),
            texts.len()
        )));
    }
    list.iter().map(values).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake;
    use std::time::Duration;

    fn vec_json(x: f64) -> Value {
        json!({ "values": vec![x; DIMS] })
    }

    #[test]
    fn texts_follow_the_model_formats() {
        assert_eq!(
            doc_text("A dog in a park.", "dog park", ""),
            "title: none | text: A dog in a park. Tags: dog, park."
        );
        assert_eq!(
            doc_text("A receipt.", "", "CAFE NOUR"),
            "title: none | text: A receipt. Text in image: CAFE NOUR"
        );
        assert_eq!(
            query_text("my puppy"),
            "task: search result | query: my puppy"
        );
    }

    #[test]
    fn query_sends_only_the_sentence() {
        let reply = json!({ "embedding": vec_json(0.1) }).to_string();
        let (base, rx) = fake::serve(vec![(200, reply)]);
        let c = Client::with_base(&base, "k", Duration::from_secs(5)).unwrap();
        let v = query(&c, "photo of my puppy").unwrap();
        assert_eq!(v.len(), DIMS);
        let (first, body, _) = rx.recv().unwrap();
        assert!(first.contains("/models/gemini-embedding-2:embedContent"));
        let b: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            b["content"]["parts"][0]["text"],
            "task: search result | query: photo of my puppy"
        );
        assert_eq!(b["outputDimensionality"], DIMS);
    }

    #[test]
    fn docs_keep_order_and_reject_short_answers() {
        let two = json!({ "embeddings": [vec_json(0.1), vec_json(0.2)] }).to_string();
        let one = json!({ "embeddings": [vec_json(0.1)] }).to_string();
        let bad = json!({ "embeddings": [{ "values": [0.1, 0.2] }] }).to_string();
        let (base, rx) = fake::serve(vec![(200, two), (200, one), (200, bad)]);
        let c = Client::with_base(&base, "k", Duration::from_secs(5)).unwrap();
        let texts = vec!["a".to_string(), "b".to_string()];
        let v = docs(&c, &texts).unwrap();
        assert!((v[1][0] - 0.2).abs() < 1e-6);
        let (first, body, _) = rx.recv().unwrap();
        assert!(first.contains(":batchEmbedContents"));
        let b: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(b["requests"][1]["content"]["parts"][0]["text"], "b");
        assert!(matches!(docs(&c, &texts), Err(AiError::Unexpected(_))));
        assert!(matches!(docs(&c, &texts[..1]), Err(AiError::Unexpected(_))));
    }
}
