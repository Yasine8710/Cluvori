//! Describing pictures (spec 7.2; issue #18): several 512 px thumbnails per request, each tagged
//! with a short id, never the file name. The reply is JSON, one entry per id, checked here.

use crate::{first_text, AiError, Client};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    pub id: String,
    /// One plain English sentence.
    pub caption: String,
    pub tags: Vec<String>,
    /// Words readable in the picture, if any.
    pub text_in_image: String,
    /// photo, screenshot, document, drawing or other.
    pub kind: String,
}

const SYSTEM: &str = "You describe pictures so a person can find them later by typing what they \
remember. For each image, identified by the id written before it, return one JSON object: \
caption (one plain English sentence: main subject, setting, notable colors), tags (up to 12 \
lowercase English words: objects, animals, places, activities, colors, season, and the general word \
for each, like dog and animal, roses and flowers, car and vehicle), text_in_image \
(words clearly readable in the picture, else empty), kind (photo, screenshot, document, drawing \
or other). An image made of several frames in a grid is one video, frames in reading order: \
describe what happens across them. Do not guess names of people. Return a JSON array with one object per image.";

const KINDS: &[&str] = &["photo", "screenshot", "document", "drawing", "other"];

/// The request body for one batch. Public so the privacy test sees exactly what is sent.
pub fn body(images: &[(String, Vec<u8>)]) -> Value {
    body_at(images, "MEDIA_RESOLUTION_LOW")
}

/// Same, at another media resolution (the #15 measuring tool compares LOW and MEDIUM).
pub fn body_at(images: &[(String, Vec<u8>)], resolution: &str) -> Value {
    let mut parts = Vec::with_capacity(images.len() * 2);
    for (id, jpeg) in images {
        parts.push(json!({ "text": format!("id: {id}") }));
        parts.push(json!({ "inlineData": {
            "mimeType": "image/jpeg",
            "data": base64::engine::general_purpose::STANDARD.encode(jpeg)
        }}));
    }
    json!({
        "systemInstruction": { "parts": [{ "text": SYSTEM }] },
        "contents": [{ "role": "user", "parts": parts }],
        "generationConfig": {
            "temperature": 0.2,
            "responseMimeType": "application/json",
            // Low image resolution: about 280 tokens a picture on Gemini 3 (architecture 5).
            "mediaResolution": resolution,
            "responseSchema": {
                "type": "ARRAY",
                "items": {
                    "type": "OBJECT",
                    "properties": {
                        "id": { "type": "STRING" },
                        "caption": { "type": "STRING" },
                        "tags": { "type": "ARRAY", "items": { "type": "STRING" } },
                        "text_in_image": { "type": "STRING" },
                        "kind": { "type": "STRING", "enum": KINDS }
                    },
                    "required": ["id", "caption", "tags", "kind"]
                }
            }
        }
    })
}

fn clip(s: &str, n: usize) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(n)
        .collect()
}

/// Checks a reply: only ids that were sent, each once, lengths bounded.
pub fn parse(text: &str, ids: &[String]) -> Result<Vec<Look>, AiError> {
    let v: Value =
        serde_json::from_str(text).map_err(|_| AiError::Unexpected("not JSON".into()))?;
    let items = v
        .as_array()
        .ok_or_else(|| AiError::Unexpected("not an array".into()))?;
    let mut out: Vec<Look> = Vec::new();
    for it in items {
        let id = it["id"].as_str().unwrap_or("").trim().to_string();
        if !ids.contains(&id) || out.iter().any(|l| l.id == id) {
            continue;
        }
        let caption = clip(it["caption"].as_str().unwrap_or(""), 300);
        if caption.is_empty() {
            continue;
        }
        let tags = it["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|t| clip(t, 40).to_lowercase())
            .filter(|t| !t.is_empty())
            .take(12)
            .collect();
        let kind = it["kind"]
            .as_str()
            .filter(|k| KINDS.contains(k))
            .unwrap_or("other");
        out.push(Look {
            id,
            caption,
            tags,
            text_in_image: clip(it["text_in_image"].as_str().unwrap_or(""), 300),
            kind: kind.to_string(),
        });
    }
    Ok(out)
}

/// Token use the API reports for a reply (for the daily count).
pub fn tokens(v: &Value) -> i64 {
    v["usageMetadata"]["totalTokenCount"].as_i64().unwrap_or(0)
}

/// Describes one batch. Returns the looks found and the tokens used.
pub fn describe(
    client: &Client,
    model: &str,
    images: &[(String, Vec<u8>)],
) -> Result<(Vec<Look>, i64), AiError> {
    describe_at(client, model, images, "MEDIA_RESOLUTION_LOW")
}

pub fn describe_at(
    client: &Client,
    model: &str,
    images: &[(String, Vec<u8>)],
    resolution: &str,
) -> Result<(Vec<Look>, i64), AiError> {
    let v = client.generate(model, &body_at(images, resolution))?;
    let text = first_text(&v).ok_or_else(|| AiError::Unexpected("no text".into()))?;
    let ids: Vec<String> = images.iter().map(|(id, _)| id.clone()).collect();
    Ok((parse(text, &ids)?, tokens(&v)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake;
    use std::time::Duration;

    fn imgs() -> Vec<(String, Vec<u8>)> {
        vec![
            ("a1".into(), vec![0xFF, 0xD8, 1, 2]),
            ("a2".into(), vec![0xFF, 0xD8, 3, 4]),
        ]
    }

    #[test]
    fn the_request_holds_ids_and_pictures_only() {
        let b = body(&imgs());
        let parts = b["contents"][0]["parts"].as_array().unwrap();
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[0], json!({"text": "id: a1"}));
        assert_eq!(parts[1]["inlineData"]["mimeType"], "image/jpeg");
        let all = b.to_string();
        assert!(
            !all.contains(".jpg") && !all.contains("Users"),
            "no names, no paths"
        );
        assert_eq!(
            b["generationConfig"]["mediaResolution"],
            "MEDIA_RESOLUTION_LOW"
        );
    }

    #[test]
    fn replies_are_checked() {
        let ids = vec!["a1".to_string(), "a2".to_string()];
        let reply = json!([
            {"id": "a1", "caption": "A grey cat  on a red sofa.", "tags": ["cat", "Sofa", "red", ""], "kind": "photo"},
            {"id": "a1", "caption": "duplicate", "tags": [], "kind": "photo"},
            {"id": "zz", "caption": "not asked for", "tags": [], "kind": "photo"},
            {"id": "a2", "caption": "", "tags": [], "kind": "photo"}
        ]);
        let looks = parse(&reply.to_string(), &ids).unwrap();
        assert_eq!(looks.len(), 1);
        assert_eq!(looks[0].caption, "A grey cat on a red sofa.");
        assert_eq!(looks[0].tags, vec!["cat", "sofa", "red"]);
        assert!(parse("oops", &ids).is_err());
        assert!(parse("{}", &ids).is_err());
        let odd = json!([{"id": "a2", "caption": "x", "tags": [], "kind": "hologram"}]);
        assert_eq!(parse(&odd.to_string(), &ids).unwrap()[0].kind, "other");
    }

    #[test]
    fn a_batch_round_trip_with_token_count() {
        let text = json!([{"id": "a2", "caption": "A beach at sunset.", "tags": ["beach"], "kind": "photo"}]).to_string();
        let reply = json!({"candidates": [{"content": {"parts": [{"text": text}]}}], "usageMetadata": {"totalTokenCount": 777}});
        let (base, rx) = fake::serve(vec![(200, reply.to_string()), (429, "{}".into())]);
        let c = Client::with_base(&base, "k", Duration::from_secs(5)).unwrap();
        let (looks, used) = describe(&c, "gemini-3.8-flash", &imgs()).unwrap();
        assert_eq!((looks.len(), used), (1, 777));
        let (_, sent, _) = rx.recv().unwrap();
        assert!(sent.contains("id: a1") && sent.contains("id: a2"));
        assert!(matches!(
            describe(&c, "m", &imgs()),
            Err(AiError::Quota { .. })
        ));
    }
}
