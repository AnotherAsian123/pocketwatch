//! English text for Mercari listings, through Google Cloud Translation when a key is set.
//! Bunjang supplies its own English.
use crate::{store::Store, web::read_json};
use serde_json::{json, Value};

const URL: &str = "https://translation.googleapis.com/language/translate/v2";
/// Google's free allowance is 500,000 characters a month. Stopping short of it avoids any charge.
const MONTHLY_LIMIT: u64 = 450_000;

pub struct Translator {
    pub key: Option<String>,
}

impl Translator {
    /// The title and description in English, or `None` if not set up, over the limit or failed.
    pub fn english(&self, agent: &ureq::Agent, store: &Store, title: &str, description: &str) -> Option<(String, String)> {
        let key = self.key.as_ref()?;
        let month = format!("translated_{}", jiff::ZonedDateTime::now().strftime("%Y-%m"));
        let used: u64 = store.note(&month).and_then(|n| n.parse().ok()).unwrap_or(0);
        let size = (title.chars().count() + description.chars().count()) as u64;
        if used + size > MONTHLY_LIMIT {
            println!("Translation skipped: this month's free allowance is nearly used.");
            return None;
        }
        let response = agent
            .post(URL)
            .header("X-goog-api-key", key)
            .send_json(json!({"q": [title, description], "target": "en", "format": "text"}));
        match read_json(response).and_then(|v| parse(&v)) {
            Ok(english) => {
                store.set_note(&month, &(used + size).to_string());
                Some(english)
            }
            Err(e) => {
                println!("Translation failed: {e}");
                None
            }
        }
    }
}

fn parse(v: &Value) -> Result<(String, String), String> {
    let text = |i: usize| v["data"]["translations"][i]["translatedText"].as_str().map(str::to_string);
    text(0).zip(text(1)).ok_or_else(|| "reply has no translations".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_reply() {
        let v = json!({"data": {"translations": [{"translatedText": "a"}, {"translatedText": "b"}]}});
        assert_eq!(parse(&v).unwrap(), ("a".into(), "b".into()));
        assert!(parse(&json!({})).is_err());
    }
}
