//! Sentence to filters (architecture 4; issue #14): one call, one declared function. Sends the
//! sentence, today's date and the locale; nothing from the file list (spec 7.1).

use crate::{AiError, Client};
use cluvori_core::query::{declaration, system, FindQuery};
use serde_json::{json, Value};

/// The request body. Public so the privacy test can see exactly what leaves the PC.
pub fn body(model: &str, sentence: &str, today: &str, locale: &str) -> Value {
    let mut gen = json!({ "temperature": 0 });
    // Gemini 3 lite models answer faster with minimal thinking. Full flash models refuse
    // "minimal" (HTTP 400) and older ones do not know the field: they keep their default.
    if model.starts_with("gemini-3") && model.contains("flash-lite") {
        gen["thinkingConfig"] = json!({ "thinkingLevel": "minimal" });
    }
    json!({
        "systemInstruction": { "parts": [{ "text": system(today, locale) }] },
        "contents": [{ "role": "user", "parts": [{ "text": sentence }] }],
        "tools": [{ "functionDeclarations": [declaration()] }],
        "toolConfig": { "functionCallingConfig": { "mode": "ANY", "allowedFunctionNames": ["find_files"] } },
        "generationConfig": gen
    })
}

/// Asks once. A reply without a usable `find_files` call is `Unexpected`.
pub fn find(
    client: &Client,
    model: &str,
    sentence: &str,
    today: &str,
    locale: &str,
    now: i64,
) -> Result<FindQuery, AiError> {
    let v = client.generate(model, &body(model, sentence, today, locale))?;
    let parts = v["candidates"][0]["content"]["parts"]
        .as_array()
        .ok_or_else(|| AiError::Unexpected("no parts".into()))?;
    let call = parts
        .iter()
        .find(|p| p["functionCall"]["name"] == "find_files")
        .ok_or_else(|| AiError::Unexpected("no find_files call".into()))?;
    let q = FindQuery::from_args(&call["functionCall"]["args"], now).visual_unless_named(sentence);
    if q == FindQuery::default() {
        return Err(AiError::Unexpected("empty filters".into()));
    }
    Ok(q)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake;
    use cluvori_core::query::Kind;
    use std::time::Duration;

    const NOW: i64 = 1_796_860_800 + 43_200;

    fn call(args: Value) -> (u16, String) {
        let v = json!({"candidates": [{"content": {"parts": [{"functionCall": {"name": "find_files", "args": args}}]}}]});
        (200, v.to_string())
    }

    #[test]
    fn a_call_becomes_a_validated_query() {
        let (base, rx) = fake::serve(vec![call(json!({
            "name_terms": ["facture"], "synonyms": ["invoice"], "kinds": ["pdf"],
            "modified_after": "2026-03-01", "modified_before": "2026-03-31"
        }))]);
        let c = Client::with_base(&base, "k", Duration::from_secs(4)).unwrap();
        let q = find(
            &c,
            "gemini-3.1-flash-lite",
            "la facture de mars en pdf",
            "2026-12-10",
            "fr-FR",
            NOW,
        )
        .unwrap();
        assert_eq!(q.kinds, vec![Kind::Pdf]);
        assert_eq!(q.synonyms, vec!["invoice"]);
        let (first, body, _) = rx.recv().unwrap();
        assert!(first.starts_with("POST /models/gemini-3.1-flash-lite:generateContent"));
        let b: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            b["generationConfig"]["thinkingConfig"]["thinkingLevel"],
            "minimal"
        );
    }

    #[test]
    fn the_request_holds_the_sentence_date_and_locale_only() {
        let b = body("gemini-2.5-flash", "my contract", "2026-12-10", "en-US");
        let keys: Vec<&String> = b.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 5, "{keys:?}");
        let parts = b["contents"].as_array().unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0]["parts"], json!([{ "text": "my contract" }]));
        let sys = b["systemInstruction"]["parts"][0]["text"].as_str().unwrap();
        assert!(sys.contains("2026-12-10") && sys.contains("en-US"));
        assert!(
            !sys.contains('\\') && !sys.contains(":/"),
            "no paths in the prompt"
        );
        assert!(
            b["generationConfig"].get("thinkingConfig").is_none(),
            "older models: no thinking field"
        );
        let full = body("gemini-3.8-flash", "my contract", "2026-12-10", "en-US");
        assert!(
            full["generationConfig"].get("thinkingConfig").is_none(),
            "full flash models refuse minimal thinking"
        );
    }

    #[test]
    fn bad_replies_are_errors_not_guesses() {
        let text_only =
            json!({"candidates": [{"content": {"parts": [{"text": "I think you mean..."}]}}]});
        let (base, _rx) = fake::serve(vec![
            (200, text_only.to_string()),
            (200, "not json".into()),
            call(json!({"kinds": ["hologram"], "modified_after": "soon"})),
            (
                429,
                json!({"error": {"status": "RESOURCE_EXHAUSTED"}}).to_string(),
            ),
        ]);
        let c = Client::with_base(&base, "k", Duration::from_secs(4)).unwrap();
        let ask = || find(&c, "m", "x y z w", "2026-12-10", "en", NOW);
        assert!(matches!(ask(), Err(AiError::Unexpected(_))));
        assert!(matches!(ask(), Err(AiError::Unexpected(_))));
        assert!(
            matches!(ask(), Err(AiError::Unexpected(_))),
            "nothing usable left after validation"
        );
        assert!(matches!(ask(), Err(AiError::Quota { .. })));
    }

    #[test]
    fn a_slow_server_times_out() {
        let (base, _rx) = fake::serve_slow(
            vec![call(json!({"kinds": ["pdf"]}))],
            Duration::from_secs(3),
        );
        let c = Client::with_base(&base, "k", Duration::from_millis(500)).unwrap();
        let t = std::time::Instant::now();
        assert_eq!(
            find(&c, "m", "pdf from march", "d", "en", NOW),
            Err(AiError::Network)
        );
        assert!(t.elapsed() < Duration::from_secs(2));
    }
}
