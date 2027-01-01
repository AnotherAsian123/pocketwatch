//! Writes and sends the emails.
use crate::{
    baseline::{Verdict, ENOUGH},
    judge::Mark,
    store::{Alert, Gone},
    Status,
};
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

    pub fn send_alerts(&self, digest: bool, alerts: &[Alert], gone: &[Gone]) -> Result<(), String> {
        let (subject, text, html) = compose(digest, alerts, gone);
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

fn who(group: &str, members: &str) -> String {
    if members.is_empty() { format!("{group} (member not stated)") } else { format!("{group} {members}") }
}

/// How the price compares with past sales.
fn check(a: &Alert) -> String {
    let Some(b) = &a.baseline else {
        return if a.members.is_empty() { String::new() } else { "Price check: none, as it shows more than one member".into() };
    };
    let money = |n| money(n, &a.currency);
    let verdict = match b.verdict(a.price) {
        Verdict::TooFewSales => format!("not enough sales to judge yet ({} of {ENOUGH} recorded)", b.sales),
        Verdict::Suspicious => "far below the usual price, so make sure it is genuine".into(),
        Verdict::Good => "good price".into(),
        Verdict::Typical => "usual price".into(),
        Verdict::High => "above the usual price".into(),
    };
    let genuine = if a.mark == Mark::Unclear && b.sales >= ENOUGH { ", if it is hand-signed" } else { "" };
    let mut line = format!("Price check: {verdict}{genuine}.");
    if b.sales >= ENOUGH {
        line += &format!(" {} sold on {} in the past year, mostly for {} to {}, middle {}.", b.sales, a.site, money(b.low), money(b.high), money(b.middle));
    }
    if b.taken_down > 0 {
        line += &format!(" {} more taken down unsold or sold elsewhere, last asking about {}.", b.taken_down, money(b.taken_down_middle));
    }
    line
}

/// For example "40 minutes", "5 hours" or "3 days".
fn length(seconds: i64) -> String {
    let (n, unit) = match seconds.max(0) / 60 {
        m if m < 90 => (m.max(1), "minute"),
        m if m < 48 * 60 => ((m + 30) / 60, "hour"),
        m => ((m + 720) / 1440, "day"),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

fn outcome(g: &Gone) -> String {
    let price = money(g.price, &g.currency);
    let what = if g.sold { format!("sold at {price}") } else { format!("taken down, last asking {price}") };
    let when = if g.after > 0 { format!("within {} of the email", length(g.after)) } else { "before the email reached you".into() };
    format!("{}: {what}, {when}", who(&g.group, &g.members))
}

fn change(a: &Alert) -> String {
    let now = money(a.price, &a.currency);
    let over = match a.over {
        Some(Status::Sold) => ", already sold",
        Some(_) => ", already taken down",
        None => "",
    };
    match a.was {
        Some(was) => format!("Price drop: {} to {now} ({}% less){over}", money(was, &a.currency), (was - a.price) * 100 / was),
        None => format!("New: {now}{over}"),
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

pub fn compose(digest: bool, alerts: &[Alert], gone: &[Gone]) -> (String, String, String) {
    let subject = match alerts {
        [a] if !digest => format!("{}: {}", who(&a.group, &a.members), change(a)),
        [] => format!("Daily summary: {} sold or taken down", gone.len()),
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
            [who(&a.group, &a.members), change(a), check(a), mark(a), english, a.title.clone(), a.site.clone(), description].into_iter().filter(|l| !l.is_empty()).collect();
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
    if !gone.is_empty() {
        const HEADING: &str = "Sold or taken down since you were emailed";
        text += &format!("{HEADING}\n\n");
        html += &format!("<h3>{HEADING}</h3>");
        for g in gone {
            let (outcome, title) = (outcome(g), shorten(&g.title, 120));
            text += &format!("{outcome}\n{title}\n{}\n\n", g.url);
            html += &format!("<p>{}<br><a href=\"{}\">{}</a></p>", escape(&outcome), escape(&g.url), escape(&title));
        }
    }
    (subject, text, page(&html))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baseline::Baseline;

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
            baseline: Some(Baseline::new(vec![60000, 70000, 80000, 90000, 100000], vec![])),
            over: None,
        }
    }

    #[test]
    fn writes_money() {
        assert_eq!(money(1_000_000, "KRW"), "₩1,000,000");
        assert_eq!(money(999, "JPY"), "¥999");
    }

    #[test]
    fn writes_an_alert_and_escapes_it() {
        let (subject, text, html) = compose(false, &[alert()], &[]);
        assert_eq!(subject, "TWICE Jihyo: Price drop: ¥80,000 to ¥74,000 (7% less)");
        assert!(text.contains("Hand-signed, says the seller (直筆)"));
        assert!(html.contains("&lt;b&gt;ジヒョ") && !html.contains("<b>ジヒョ"));
    }

    #[test]
    fn digest_subject_counts() {
        let new = Alert { was: None, ..alert() };
        assert_eq!(compose(true, &[alert(), new], &[]).0, "Daily summary, 2 signed polaroid alerts: 1 new, 1 price drops");
    }

    #[test]
    fn checks_the_price() {
        let b = |sold: &[u64], down: &[u64]| Some(Baseline::new(sold.to_vec(), down.to_vec()));
        assert_eq!(
            check(&alert()),
            "Price check: usual price. 5 sold on Mercari Japan in the past year, mostly for ¥70,000 to ¥90,000, middle ¥80,000."
        );
        let unclear = Alert { mark: Mark::Unclear, price: 65000, ..alert() };
        assert!(check(&unclear).starts_with("Price check: good price, if it is hand-signed."));
        assert_eq!(
            check(&Alert { baseline: b(&[1], &[50000]), ..alert() }),
            "Price check: not enough sales to judge yet (1 of 5 recorded). 1 more taken down unsold or sold elsewhere, last asking about ¥50,000."
        );
        assert_eq!(check(&Alert { baseline: None, members: "".into(), ..alert() }), "");
    }

    #[test]
    fn says_what_has_gone() {
        let gone = |sold, after| Gone {
            id: 1, sold, price: 74000, currency: "JPY".into(), site: "Mercari Japan".into(), url: "https://x".into(),
            title: "<i>".into(), group: "TWICE".into(), members: "Jihyo".into(), after,
        };
        assert_eq!(outcome(&gone(true, 2400)), "TWICE Jihyo: sold at ¥74,000, within 40 minutes of the email");
        assert_eq!(outcome(&gone(false, 3 * 86400)), "TWICE Jihyo: taken down, last asking ¥74,000, within 3 days of the email");
        let (subject, text, html) = compose(true, &[], &[gone(true, 1)]);
        assert_eq!(subject, "Daily summary: 1 sold or taken down");
        assert!(text.contains("within 1 minute of") && html.contains("&lt;i&gt;"));
    }
}
