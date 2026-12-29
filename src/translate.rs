//! English text for Mercari listings from the owner's own LocalAI server, called the same way as
//! in Hana. Bunjang supplies its own English.
use crate::{
    artists,
    web::{read_json, read_text},
};
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    thread::sleep,
    time::{Duration, Instant},
};

const MAX_TOKENS: u32 = 1024;
/// Extra room if the model reasons before answering, although asked not to.
const REASONING_TOKENS: u32 = 1024;
/// Longer descriptions are cut before translating; the rest is usually shipping terms and tags.
const LONGEST: usize = 1500;
/// After a failure LocalAI is left alone this long, so a stopped server does not delay alerts.
const REST: Duration = Duration::from_secs(30 * 60);

const TITLE: &str = "You translate titles of second-hand K-pop listings into natural English. Translate faithfully, \
without adding commentary. Reply with the English title only, on one line.";
const DESCRIPTION: &str = "You translate descriptions of second-hand K-pop listings into natural English. Translate \
faithfully; do not summarise or add commentary. Reply with the English text only.";
const TERMS: &str = "チェキ and ポラ = polaroid, 直筆サイン = hand-signed, サイン会 = fansign event, 当選 = won in a draw, \
自引き = pulled by the seller, くじ = lottery, タワレコ = Tower Records, シーグリ = Season's Greetings, ラントレ = random trading card, \
トレカ = photocard, 即購入 = immediate purchase";
const INSIST: &str = " The answer MUST be written in English (Latin letters) only.";

pub struct Translator {
    agent: ureq::Agent,
    url: String,
    key: String,
    wanted: String,
    model: RefCell<Option<String>>,
    /// Whether the server accepts the switch that turns reasoning off.
    switch_works: Cell<bool>,
    reasons: Cell<bool>,
    rest_until: Cell<Option<Instant>>,
}

impl Translator {
    /// `url` ends in /v1. An empty one turns translation off.
    pub fn new(url: &str, key: &str, model: &str) -> Self {
        // A server on the home network is never reached through a proxy.
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(120)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            agent,
            url: url.trim_end_matches('/').into(),
            key: key.into(),
            wanted: model.into(),
            model: RefCell::new(None),
            switch_works: Cell::new(true),
            reasons: Cell::new(false),
            rest_until: Cell::new(None),
        }
    }

    pub fn ready(&self) -> bool {
        !self.url.is_empty() && self.rest_until.get().is_none_or(|t| Instant::now() >= t)
    }

    /// Finds the server and model, for the log at start.
    pub fn check(&self) -> String {
        if self.url.is_empty() {
            return "Translation is off, so Mercari listings stay in Japanese. Set LOCALAI_URL to turn it on.".into();
        }
        match self.model() {
            Ok(m) => format!("Translating with LocalAI at {}, model {m}", self.url),
            Err(e) => {
                self.rest_until.set(Some(Instant::now() + REST));
                format!("LocalAI at {} is not answering: {e}. Check LOCALAI_URL. Alerts still arrive, in Japanese, and it is tried again every 30 minutes.", self.url)
            }
        }
    }

    /// The title and description in English. `None` if LocalAI is off, resting or failed; a part it
    /// could not turn into English comes back empty.
    pub fn english(&self, title: &str, description: &str) -> Option<(String, String)> {
        if !self.ready() {
            return None;
        }
        let both = self.translate(TITLE, title, 160).and_then(|t| Ok((t.lines().next().unwrap_or_default().trim().into(), self.translate(DESCRIPTION, description, MAX_TOKENS)?)));
        match both {
            Ok(b) => Some(b),
            Err(e) => {
                println!("LocalAI failed: {e}. Leaving it alone for 30 minutes.");
                self.model.replace(None);
                self.rest_until.set(Some(Instant::now() + REST));
                None
            }
        }
    }

    fn translate(&self, instructions: &str, text: &str, tokens: u32) -> Result<String, String> {
        let text: String = text.trim().chars().take(LONGEST).collect();
        if !is_foreign(&text, 0) {
            return Ok(text);
        }
        let mut prompt = format!("{instructions} Terms: {TERMS}.");
        let names = artists::glossary(&text);
        if !names.is_empty() {
            prompt += &format!(" Names: {}.", names.join(", "));
        }
        // A stray tag or name in a long description is acceptable; in a title it is not.
        let allowed = text.chars().count() / 40;
        let mut english = self.ask(&prompt, &text, tokens)?;
        if english.is_empty() || is_foreign(&english, allowed) {
            english = self.ask(&(prompt + INSIST), &text, tokens)?;
        }
        Ok(if is_foreign(&english, allowed) { String::new() } else { english })
    }

    fn model(&self) -> Result<String, String> {
        if let Some(m) = &*self.model.borrow() {
            return Ok(m.clone());
        }
        let reply = read_json(self.agent.get(format!("{}/models", self.url)).header("Authorization", format!("Bearer {}", self.key)).call())?;
        let models: Vec<&str> = reply["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str()).collect();
        let picked = pick_model(&self.wanted, &models);
        if picked != self.wanted {
            println!("Model {} is not loaded in LocalAI; using {picked}", self.wanted);
        }
        self.model.replace(Some(picked.clone()));
        Ok(picked)
    }

    /// One question, with the instructions in the user's turn because Gemma has no system role.
    fn ask(&self, instructions: &str, text: &str, tokens: u32) -> Result<String, String> {
        let model = self.model()?;
        let mut budget = tokens + if self.reasons.get() { REASONING_TOKENS } else { 0 };
        let (mut retried, mut extended) = (false, false);
        loop {
            let mut body = json!({
                "model": model,
                "messages": [{"role": "user", "content": format!("{instructions}\n\n{text}")}],
                "temperature": 0.1,
                "max_tokens": budget,
                "stream": false,
            });
            if self.switch_works.get() {
                body["chat_template_kwargs"] = json!({"enable_thinking": false});
            }
            let response = self.agent.post(format!("{}/chat/completions", self.url)).header("Authorization", format!("Bearer {}", self.key)).send_json(&body);
            let reply = match read_text(response) {
                Ok(t) => serde_json::from_str::<Value>(&t).map_err(|e| format!("reply was not JSON: {e}"))?,
                Err(e) if self.switch_works.get() && (e.starts_with("HTTP 400") || e.starts_with("HTTP 422")) => {
                    self.switch_works.set(false);
                    continue;
                }
                Err(e) if !retried && !e.starts_with("HTTP 4") => {
                    retried = true;
                    sleep(Duration::from_secs(2));
                    continue;
                }
                Err(e) => return Err(e),
            };
            let choice = &reply["choices"][0];
            let content = choice["message"]["content"].as_str().unwrap_or_default();
            let reasoned = ["reasoning", "reasoning_content"].iter().any(|k| choice["message"][k].as_str().is_some_and(|r| !r.is_empty()));
            if reasoned || content.to_lowercase().contains("<think") {
                self.reasons.set(true);
            }
            let answer = clean(content);
            if answer.is_empty() && choice["finish_reason"] == "length" && !extended {
                extended = true;
                budget += REASONING_TOKENS;
                continue;
            }
            return Ok(answer);
        }
    }
}

/// Whether more than `allowed` characters are Japanese, Chinese or Korean.
fn is_foreign(text: &str, allowed: usize) -> bool {
    let foreign = |c: &char| matches!(c, '\u{3040}'..='\u{30fa}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}');
    text.chars().filter(foreign).count() > allowed
}

/// Drops reasoning, code fences, lead-ins and wrapping quotes.
fn clean(reply: &str) -> String {
    let mut s = reply.to_string();
    for tag in ["think", "thinking", "reasoning"] {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        while let Some(from) = s.find(&open) {
            // A block cut off before its end takes the rest of the reply with it.
            let to = s[from..].find(&close).map_or(s.len(), |i| from + i + close.len());
            s.replace_range(from..to, "");
        }
    }
    let mut s = s.trim();
    if let Some(inner) = s.strip_prefix("```") {
        s = inner.trim_start_matches(|c: char| c.is_ascii_alphabetic()).trim_end().trim_end_matches("```").trim();
    }
    for lead in ["English translation:", "Translation:", "English:", "Title:"] {
        s = s.strip_prefix(lead).unwrap_or(s).trim_start();
    }
    s.trim_matches(['"', '“', '”', '「', '」']).trim().into()
}

/// The loaded model closest in name to `want`.
fn pick_model(want: &str, models: &[&str]) -> String {
    let plain = |s: &str| s.to_lowercase().trim_end_matches(".gguf").chars().filter(char::is_ascii_alphanumeric).collect::<String>();
    if let Some(same) = models.iter().find(|m| plain(m) == plain(want)) {
        return same.to_string();
    }
    let want_lower = want.to_lowercase();
    let parts: Vec<&str> = want_lower.split(|c: char| !c.is_ascii_alphanumeric()).filter(|p| p.len() > 1).collect();
    let score = |m: &str| parts.iter().filter(|p| m.to_lowercase().contains(**p)).count();
    models.iter().copied().max_by_key(|m| (score(m), std::cmp::Reverse(m.len()))).filter(|m| score(m) > 0).unwrap_or(want).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_replies() {
        assert_eq!(clean("<think>hm\nhm</think>\n\"TWICE Jihyo polaroid\""), "TWICE Jihyo polaroid");
        assert_eq!(clean("```text\nTitle: Signed polaroid\n```"), "Signed polaroid");
        assert_eq!(clean("<think>cut off"), "");
    }

    #[test]
    fn picks_the_closest_model() {
        assert_eq!(pick_model("Gemma4-12B-Q4", &["bert", "gemma4-12b-q4.gguf"]), "gemma4-12b-q4.gguf");
        assert_eq!(pick_model("Gemma4-12B-Q4", &["bert-embeddings", "gemma4-27b"]), "gemma4-27b");
        assert_eq!(pick_model("Gemma4-12B", &[]), "Gemma4-12B");
    }

    #[test]
    fn spots_untranslated_text() {
        assert!(is_foreign("Jihyo チェキ", 0));
        assert!(!is_foreign("Jihyo polaroid ♡・ー", 0));
        assert!(!is_foreign("A long text with one 印", 1));
    }
}
