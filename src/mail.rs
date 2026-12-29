//! Writes and sends the emails.
use crate::{judge::Mark, store::Alert};
use lettre::{
    message::{Mailbox, MultiPart},
    transport::smtp::authentication::Credentials,
    Message, SmtpTransport, Transport,
};
use std::time::Duration;

pub struct Mailer {
    transport: SmtpTransport,
    from: Mailbox,
    to: Mailbox,
}

pub struct Settings {
    pub host: String,
    pub port: u16,
    pub security: String,
    pub user: String,
    pub password: String,
    pub from: String,
    pub to: String,
}

impl Mailer {
    pub fn new(s: &Settings) -> Result<Self, String> {
        let address = |name: &str, a: &str| a.parse::<Mailbox>().map_err(|e| format!("{name} is not an email address: {e}"));
        let builder = match s.security.as_str() {
            "starttls" => SmtpTransport::starttls_relay(&s.host).map_err(|e| e.to_string())?,
            "tls" => SmtpTransport::relay(&s.host).map_err(|e| e.to_string())?,
            "none" => SmtpTransport::builder_dangerous(&s.host),
            other => return Err(format!("SMTP_SECURITY must be starttls, tls or none, not {other}")),
        };
        let mut builder = builder.port(s.port).timeout(Some(Duration::from_secs(30)));
        if !s.user.is_empty() {
            builder = builder.credentials(Credentials::new(s.user.clone(), s.password.clone()));
        }
        let mut from = address("SMTP_FROM", &s.from)?;
        from.name.get_or_insert_with(|| "Pocketwatch".into());
        Ok(Self { transport: builder.build(), from, to: address("EMAIL_TO", &s.to)? })
    }

    pub fn send(&self, subject: &str, text: String, html: String) -> Result<(), String> {
        let message = Message::builder()
            .from(self.from.clone())
            .to(self.to.clone())
            .subject(subject)
            .multipart(MultiPart::alternative_plain_html(text, html))
            .map_err(|e| e.to_string())?;
        self.transport.send(&message).map(drop).map_err(|e| e.to_string())
    }

    pub fn send_note(&self, subject: &str, text: &str) -> Result<(), String> {
        self.send(subject, text.to_string(), page(&format!("<p>{}</p>", escape(text).replace('\n', "<br>"))))
    }

    pub fn send_alerts(&self, digest: bool, alerts: &[Alert]) -> Result<(), String> {
        let (subject, text, html) = compose(digest, alerts);
        self.send(&subject, text, html)
    }
}

/// For example ¥74,000 or ₩1,000,000.
fn money(amount: u64, currency: &str) -> String {
    let digits = amount.to_string();
    let grouped: Vec<&str> = digits.as_bytes().rchunks(3).rev().map(|c| std::str::from_utf8(c).expect("digits")).collect();
    let sign = match currency {
        "JPY" => "¥",
        "KRW" => "₩",
        _ => "",
    };
    format!("{sign}{}", grouped.join(","))
}

fn who(a: &Alert) -> String {
    if a.members.is_empty() { format!("{} (member not stated)", a.group) } else { format!("{} {}", a.group, a.members) }
}

fn change(a: &Alert) -> String {
    let now = money(a.price, &a.currency);
    match a.was {
        Some(was) => format!("Price drop: {} to {now} ({}% less)", money(was, &a.currency), (was - a.price) * 100 / was),
        None => format!("New: {now}"),
    }
}

fn mark(a: &Alert) -> String {
    let label = match a.mark {
        Mark::Hand => "Hand-signed, says the seller",
        Mark::Printed => "Printed signature",
        Mark::Unclear if a.evidence.is_empty() && a.description.is_empty() => "Unclear: only the title could be read",
        Mark::Unclear if a.evidence.is_empty() => "Unclear: the seller does not say if it is hand-signed",
        Mark::Unclear => "Unclear: the seller's words point both ways",
    };
    if a.evidence.is_empty() { label.into() } else { format!("{label} ({})", a.evidence) }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn shorten(s: &str, limit: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= limit { s.into() } else { s.chars().take(limit).chain(['…']).collect() }
}

fn page(body: &str) -> String {
    format!("<html><body style=\"font-family:sans-serif;font-size:15px;line-height:1.45;max-width:640px\">{body}</body></html>")
}

pub fn compose(digest: bool, alerts: &[Alert]) -> (String, String, String) {
    let subject = match alerts {
        [a] if !digest => format!("{}: {}", who(a), change(a)),
        _ => format!(
            "{}{} signed polaroid alerts: {} new, {} price drops",
            if digest { "Daily summary, " } else { "" },
            alerts.len(),
            alerts.iter().filter(|a| a.was.is_none()).count(),
            alerts.iter().filter(|a| a.was.is_some()).count()
        ),
    };
    let (mut text, mut html) = (String::new(), String::new());
    for a in alerts {
        let english = if a.title_en.is_empty() { String::new() } else { shorten(&a.title_en, 200) };
        let description = shorten(if a.description_en.is_empty() { &a.description } else { &a.description_en }, 500);
        let lines: Vec<String> =
            [who(a), change(a), mark(a), english, a.title.clone(), a.site.clone(), description].into_iter().filter(|l| !l.is_empty()).collect();
        text += &format!("{}\n{}\n\n", lines.join("\n"), a.url);

        // Listing text and links come from strangers, so everything is escaped.
        let photo = if a.photo.starts_with("https://") {
            format!("<img src=\"{}\" alt=\"\" width=\"200\" style=\"border-radius:6px\"><br>", escape(&a.photo))
        } else {
            String::new()
        };
        let rest: String = lines[1..].iter().map(|l| format!("{}<br>", escape(l).replace('\n', "<br>"))).collect();
        html += &format!(
            "<div style=\"margin:0 0 28px\">{photo}<b>{}</b><br>{rest}<a href=\"{}\">Open the listing</a></div>",
            escape(&lines[0]),
            escape(&a.url)
        );
    }
    (subject, text, page(&html))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert() -> Alert {
        Alert {
            id: 1,
            was: Some(80000),
            price: 74000,
            currency: "JPY".into(),
            site: "Mercari Japan".into(),
            url: "https://jp.mercari.com/item/m1".into(),
            title: "<b>ジヒョ</b>".into(),
            title_en: "".into(),
            photo: "".into(),
            group: "TWICE".into(),
            members: "Jihyo".into(),
            mark: Mark::Hand,
            evidence: "直筆".into(),
            description: "".into(),
            description_en: "".into(),
        }
    }

    #[test]
    fn writes_money() {
        assert_eq!(money(1_000_000, "KRW"), "₩1,000,000");
        assert_eq!(money(999, "JPY"), "¥999");
    }

    #[test]
    fn writes_an_alert_and_escapes_it() {
        let (subject, text, html) = compose(false, &[alert()]);
        assert_eq!(subject, "TWICE Jihyo: Price drop: ¥80,000 to ¥74,000 (7% less)");
        assert!(text.contains("Hand-signed, says the seller (直筆)"));
        assert!(html.contains("&lt;b&gt;ジヒョ") && !html.contains("<b>ジヒョ"));
    }

    #[test]
    fn digest_subject_counts() {
        let new = Alert { was: None, ..alert() };
        assert_eq!(compose(true, &[alert(), new]).0, "Daily summary, 2 signed polaroid alerts: 1 new, 1 price drops");
    }
}
