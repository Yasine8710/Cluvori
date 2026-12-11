//! Gemini calls (architecture 4, 5): key check, models, and the two uses of the AI: turning a
//! sentence into filters (`find`) and describing photos (`describe`). Blocking: callers run it on
//! their own thread. Shape follows Pointly's client.

use serde_json::Value;
use std::time::Duration;

pub const GEMINI: &str = "https://generativelanguage.googleapis.com/v1beta";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiError {
    /// The key is wrong, revoked or not allowed for this API.
    BadKey,
    /// Free quota used up. `retry_after` when the API says when it resets.
    Quota { retry_after: Option<Duration> },
    /// Server busy or down.
    Busy,
    /// No connection, timeout.
    Network,
    /// A reply we could not use.
    Unexpected(String),
}

impl AiError {
    /// Plain words for the person (spec 2).
    pub fn message(&self) -> String {
        match self {
            AiError::BadKey => {
                "This Gemini key did not work. Check it, or get a new free key.".into()
            }
            AiError::Quota {
                retry_after: Some(d),
            } => format!(
                "You have used the free Gemini requests for now. Try again in {}.",
                human(*d)
            ),
            AiError::Quota { retry_after: None } => {
                "You have used the free Gemini requests for now. Try again later.".into()
            }
            AiError::Busy => "Gemini is busy right now. Try again in a moment.".into(),
            AiError::Network => {
                "Cluvori could not reach Gemini. Check your internet connection.".into()
            }
            AiError::Unexpected(_) => "Gemini gave an answer Cluvori could not use.".into(),
        }
    }

    /// Short kind for the log (never the message text).
    pub fn kind(&self) -> &'static str {
        match self {
            AiError::BadKey => "bad_key",
            AiError::Quota { .. } => "quota",
            AiError::Busy => "busy",
            AiError::Network => "network",
            AiError::Unexpected(_) => "unexpected",
        }
    }
}

fn human(d: Duration) -> String {
    let s = d.as_secs().max(1);
    match s {
        0..=59 => format!("{s} seconds"),
        60..=3599 => format!("{} minutes", s.div_ceil(60)),
        _ => format!("{} hours", s.div_ceil(3600)),
    }
}

pub struct Client {
    pub(crate) base: String,
    pub(crate) key: String,
    pub(crate) http: reqwest::blocking::Client,
}

impl Client {
    /// `timeout` covers the whole request (4 s for a search, longer for photo batches).
    pub fn new(key: &str, timeout: Duration) -> Result<Client, AiError> {
        Client::with_base(GEMINI, key, timeout)
    }

    /// For tests against a local fake server.
    pub fn with_base(base: &str, key: &str, timeout: Duration) -> Result<Client, AiError> {
        let http = reqwest::blocking::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|e| AiError::Unexpected(e.to_string()))?;
        Ok(Client {
            base: base.trim_end_matches('/').to_string(),
            key: key.trim().to_string(),
            http,
        })
    }

    /// Model ids that can generate text, e.g. `gemini-3.8-flash`.
    pub fn models(&self) -> Result<Vec<String>, AiError> {
        let v = self.send(
            self.http
                .get(format!("{}/models?pageSize=1000", self.base))
                .header("x-goog-api-key", &self.key),
        )?;
        Ok(chat_models(&v))
    }

    /// Live check for onboarding and Settings: Ok means the key works.
    pub fn check_key(&self) -> Result<Vec<String>, AiError> {
        if self.key.is_empty() {
            return Err(AiError::BadKey);
        }
        let m = self.models()?;
        if m.is_empty() {
            return Err(AiError::Unexpected("no models".into()));
        }
        Ok(m)
    }

    /// One generateContent call. No retry: callers decide (spec: no retry storms).
    pub fn generate(&self, model: &str, body: &Value) -> Result<Value, AiError> {
        self.call(model, "generateContent", body)
    }

    /// One POST to `models/{model}:{method}`.
    pub fn call(&self, model: &str, method: &str, body: &Value) -> Result<Value, AiError> {
        let model = model.trim().trim_start_matches("models/");
        self.send(
            self.http
                .post(format!("{}/models/{model}:{method}", self.base))
                .header("x-goog-api-key", &self.key)
                .json(body),
        )
    }

    fn send(&self, req: reqwest::blocking::RequestBuilder) -> Result<Value, AiError> {
        let res = req.send().map_err(|_| AiError::Network)?;
        let status = res.status().as_u16();
        let v: Value = res.json().unwrap_or(Value::Null);
        match status {
            200..=299 => Ok(v),
            _ => Err(error_from(status, &v)),
        }
    }
}

/// Maps a Gemini error reply to what the person needs to know.
fn error_from(status: u16, v: &Value) -> AiError {
    let e = &v["error"];
    let state = e["status"].as_str().unwrap_or("");
    let text = e.to_string();
    match status {
        429 => AiError::Quota {
            retry_after: retry_delay(e),
        },
        500 | 502 | 503 | 504 => AiError::Busy,
        401 | 403 => AiError::BadKey,
        400 if text.contains("API_KEY_INVALID") || state == "UNAUTHENTICATED" => AiError::BadKey,
        _ => AiError::Unexpected(format!("HTTP {status} {state}")),
    }
}

/// `RetryInfo.retryDelay`, e.g. `"35s"`.
fn retry_delay(error: &Value) -> Option<Duration> {
    error["details"].as_array()?.iter().find_map(|d| {
        let s = d["retryDelay"].as_str()?.strip_suffix('s')?;
        s.parse::<f64>().ok().map(Duration::from_secs_f64)
    })
}

/// Text-capable Gemini model ids from a `models.list` reply.
fn chat_models(v: &Value) -> Vec<String> {
    const NOT_CHAT: &[&str] = &[
        "embedding",
        "tts",
        "image",
        "audio",
        "live",
        "aqa",
        "imagen",
        "veo",
    ];
    v["models"]
        .as_array()
        .map(|models| {
            models
                .iter()
                .filter(|m| {
                    m["supportedGenerationMethods"]
                        .as_array()
                        .is_some_and(|ms| ms.iter().any(|x| x == "generateContent"))
                })
                .filter_map(|m| m["name"].as_str())
                .map(|n| n.trim_start_matches("models/").to_string())
                .filter(|n| n.starts_with("gemini") && !NOT_CHAT.iter().any(|w| n.contains(w)))
                .collect()
        })
        .unwrap_or_default()
}

/// The newest stable Flash model in the list, else any Flash, else the first.
pub fn default_model(models: &[String]) -> Option<String> {
    let version = |m: &str| {
        m.strip_prefix("gemini-")?
            .strip_suffix("-flash")?
            .parse::<f64>()
            .ok()
    };
    models
        .iter()
        .filter_map(|m| version(m).map(|v| (v, m)))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, m)| m.clone())
        .or_else(|| models.iter().find(|m| m.contains("flash")).cloned())
        .or_else(|| models.first().cloned())
}

/// The text of the first part of the first candidate.
pub(crate) fn first_text(v: &Value) -> Option<&str> {
    v["candidates"][0]["content"]["parts"][0]["text"].as_str()
}

pub mod describe;
pub mod embed;
#[cfg(test)]
pub(crate) mod fake;
pub mod find;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn key_check_lists_text_models_and_picks_flash() {
        let models = json!({"models": [
            {"name": "models/gemini-3.8-flash", "supportedGenerationMethods": ["generateContent"]},
            {"name": "models/gemini-2.5-flash", "supportedGenerationMethods": ["generateContent"]},
            {"name": "models/gemini-embedding-001", "supportedGenerationMethods": ["embedContent"]},
            {"name": "models/gemini-3.8-flash-image", "supportedGenerationMethods": ["generateContent"]}
        ]});
        let (base, rx) = fake::serve(vec![(200, models.to_string())]);
        let c = Client::with_base(&base, "k", Duration::from_secs(5)).unwrap();
        let m = c.check_key().unwrap();
        assert_eq!(m, vec!["gemini-3.8-flash", "gemini-2.5-flash"]);
        assert_eq!(default_model(&m).as_deref(), Some("gemini-3.8-flash"));
        let (first, _, headers) = rx.recv().unwrap();
        assert!(first.starts_with("GET /models"));
        assert!(
            headers.contains("x-goog-api-key: k"),
            "key goes in a header, never the URL"
        );
    }

    #[test]
    fn errors_become_plain_kinds() {
        let quota =
            json!({"error": {"status": "RESOURCE_EXHAUSTED", "details": [{"retryDelay": "35s"}]}});
        let bad = json!({"error": {"status": "INVALID_ARGUMENT", "message": "API_KEY_INVALID"}});
        let (base, _rx) = fake::serve(vec![
            (429, quota.to_string()),
            (400, bad.to_string()),
            (503, "{}".into()),
            (200, "{\"models\": []}".into()),
        ]);
        let c = Client::with_base(&base, "k", Duration::from_secs(5)).unwrap();
        assert_eq!(
            c.check_key(),
            Err(AiError::Quota {
                retry_after: Some(Duration::from_secs(35))
            })
        );
        assert_eq!(c.check_key(), Err(AiError::BadKey));
        assert_eq!(c.check_key(), Err(AiError::Busy));
        assert!(matches!(c.check_key(), Err(AiError::Unexpected(_))));
        assert!(
            Client::with_base(&base, " ", Duration::from_secs(1))
                .unwrap()
                .check_key()
                == Err(AiError::BadKey)
        );
    }

    #[test]
    fn no_server_is_network() {
        let c = Client::with_base("http://127.0.0.1:9", "k", Duration::from_secs(2)).unwrap();
        assert_eq!(c.check_key(), Err(AiError::Network));
    }
}
