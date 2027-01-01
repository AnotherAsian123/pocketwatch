//! Writes and sends the emails.
use crate::{
    baseline::{Verdict, ENOUGH},
    judge::Mark,
    rates::Rates,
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
        self.send(subject, text.to_string(), page(subject, text, &card(&line("ink", 16, &escape(text).replace('\n', "<br>")))))
    }

    pub fn send_alerts(&self, digest: bool, alerts: &[Alert], gone: &[Gone], rates: Option<&Rates>) -> Result<(), String> {
        let (subject, text, html) = compose(digest, alerts, gone, rates);
        self.send(&subject, text, html)
    }
}

fn grouped(amount: u64) -> String {
    let digits = amount.to_string();
    digits.as_bytes().rchunks(3).rev().map(|c| std::str::from_utf8(c).expect("digits")).collect::<Vec<_>>().join(",")
}

/// Written A$, as the marketplaces also show US dollars.
fn dollars(amount: u64) -> String {
    format!("A${}", grouped(amount))
}

/// For example ¥74,000 or ₩1,000,000.
fn money(amount: u64, currency: &str) -> String {
    let sign = match currency {
        "JPY" => "¥",
        "KRW" => "₩",
        _ => "",
    };
    format!("{sign}{}", grouped(amount))
}

/// For example ¥74,000 (about A$790), at CommBank's cost.
fn with_dollars(amount: u64, currency: &str, rates: Option<&Rates>) -> String {
    let listed = money(amount, currency);
    match rates.and_then(|r| r.commbank(amount, currency)) {
        Some(d) => format!("{listed} (about {})", dollars(d)),
        None => listed,
    }
}

fn who(group: &str, members: &str) -> String {
    if members.is_empty() { format!("{group} (member not stated)") } else { format!("{group} {members}") }
}

/// How the price compares with past sales.
fn check(a: &Alert, rates: Option<&Rates>) -> String {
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
        line += &format!(" {} sold on {} in the past year, mostly for {} to {}, middle {}.", b.sales, a.site, money(b.low), money(b.high), with_dollars(b.middle, &a.currency, rates));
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

fn outcome(g: &Gone, rates: Option<&Rates>) -> String {
    let price = with_dollars(g.price, &g.currency, rates);
    let what = if g.sold { format!("sold at {price}") } else { format!("taken down, last asking {price}") };
    let when = if g.after > 0 { format!("within {} of the email", length(g.after)) } else { "before the email reached you".into() };
    format!("{}: {what}, {when}", who(&g.group, &g.members))
}

fn change(a: &Alert, rates: Option<&Rates>) -> String {
    let now = with_dollars(a.price, &a.currency, rates);
    let over = match a.over {
        Some(Status::Sold) => ", already sold",
        Some(_) => ", already taken down",
        None => "",
    };
    match a.was {
        Some(was) => format!("Price drop: {} to {now}, {}% less{over}", money(was, &a.currency), (was - a.price) * 100 / was),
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

/// Gmail hides whatever comes after the first 102 KB of an email, so long ones are split.
pub fn per_email(digest: bool) -> usize {
    if digest { 20 } else { 12 }
}
pub const GONE_PER_EMAIL: usize = 40;

const FONT: &str = "font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif";

/// Extras for the apps that read them: a dark theme, and photos across the full width of a phone. Every
/// style that matters is also written on the element itself, as many apps drop this block. Gmail drops a
/// block over 8 KB or one with a background image.
const STYLE: &str = ":root{color-scheme:light dark;supported-color-schemes:light dark}\
a{text-decoration:none}\
@media (max-width:520px){.photo,.facts{max-width:100%!important;width:100%!important}.photo img{width:100%!important}\
.facts{padding-top:14px!important}.pad{padding-left:8px!important;padding-right:8px!important}}\
@media (prefers-color-scheme:dark){.bg{background:#16191d!important}.card{background:#22272d!important;border-color:#3a424b!important}\
.ink{color:#f1eee6!important}.soft{color:#b4bbc3!important}.line{border-color:#3a424b!important}.link{color:#7fc4c8!important}}\
[data-ogsc] .ink{color:#f1eee6!important}[data-ogsc] .soft{color:#b4bbc3!important}[data-ogsc] .link{color:#7fc4c8!important}";

/// The frame around every email. `preview` is the line that inboxes show after the subject. Layout is done
/// with tables because Outlook's older Windows app understands little else.
fn page(heading: &str, preview: &str, body: &str) -> String {
    let (heading, preview) = (escape(heading), escape(preview));
    format!(
        "<!DOCTYPE html><html lang=\"en\" dir=\"ltr\" xmlns:o=\"urn:schemas-microsoft-com:office:office\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta name=\"color-scheme\" content=\"light dark\"><meta name=\"supported-color-schemes\" content=\"light dark\">\
         <meta name=\"format-detection\" content=\"telephone=no,date=no,address=no,email=no\"><title>{heading}</title>\
         <!--[if mso]><xml><o:OfficeDocumentSettings><o:PixelsPerInch>96</o:PixelsPerInch></o:OfficeDocumentSettings></xml>\
         <style>td,p,h1,h2,a,span{{font-family:Arial,sans-serif!important}}</style><![endif]-->\
         <style>{STYLE}</style></head>\
         <body class=\"bg\" style=\"margin:0;padding:0;background:#f1eee6;-webkit-text-size-adjust:100%\">\
         <div style=\"display:none;max-height:0;overflow:hidden;mso-hide:all\">{preview}{}</div>\
         <table role=\"presentation\" class=\"bg\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"background:#f1eee6\"><tr>\
         <td class=\"pad\" align=\"center\" style=\"padding:20px 12px;{FONT};font-size:16px;line-height:1.5;text-align:left\">\
         <!--[if mso]><table role=\"presentation\" width=\"600\" align=\"center\" cellpadding=\"0\" cellspacing=\"0\"><tr><td><![endif]-->\
         <div style=\"max-width:600px;margin:0 auto\">\
         <p class=\"link\" style=\"margin:0 4px;font-size:13px;font-weight:bold;letter-spacing:1px;color:#2e6f73\">POCKETWATCH</p>\
         <h1 class=\"ink\" style=\"margin:0 4px 16px;font-size:22px;line-height:1.3;color:#23282d\">{heading}</h1>\
         {body}</div><!--[if mso]></td></tr></table><![endif]--></td></tr></table></body></html>",
        // Keeps the inbox from filling the rest of the preview with whatever comes next.
        "&#847;&zwnj;&nbsp;".repeat(40),
    )
}

fn card(inside: &str) -> String {
    format!(
        "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"margin:0 0 16px;border-collapse:separate\"><tr>\
         <td class=\"card\" style=\"padding:16px;background:#fffdf7;border:1px solid #ddd7c9;border-radius:14px\">{inside}</td></tr></table>"
    )
}

/// One paragraph. `class` is ink for main text or soft for the rest.
fn line(class: &str, size: u32, html: &str) -> String {
    let colour = if class == "ink" { "#23282d" } else { "#5b636b" };
    format!("<p class=\"{class}\" style=\"margin:0 0 8px;font-size:{size}px;color:{colour}\">{html}</p>")
}

fn chip(text: &str, colour: &str) -> String {
    format!("<span style=\"display:inline-block;margin:0 6px 8px 0;padding:3px 10px;border-radius:12px;background:{colour};color:#ffffff;font-size:13px;font-weight:bold\">{}</span> ", escape(text))
}

fn chips(a: &Alert) -> String {
    let mut all = match a.was {
        Some(was) => chip(&format!("Price drop, {}% less", (was - a.price) * 100 / was), "#c02c50"),
        None => chip("New", "#2e6f73"),
    };
    match a.over {
        Some(Status::Sold) => all += &chip("Already sold", "#5b636b"),
        Some(_) => all += &chip("Already taken down", "#5b636b"),
        None => {}
    }
    match a.baseline.as_ref().map(|b| b.verdict(a.price)) {
        Some(Verdict::Good) => all += &chip("Good price", "#2c7a3f"),
        Some(Verdict::Typical) => all += &chip("Usual price", "#4f5b7c"),
        Some(Verdict::High) => all += &chip("Above usual", "#96590a"),
        Some(Verdict::Suspicious) => all += &chip("Check it is genuine", "#b3261e"),
        Some(Verdict::TooFewSales) | None => {}
    }
    all
}

/// For example "CommBank A$790, PayPal A$794, Wise A$768".
fn costs(a: &Alert, rates: Option<&Rates>) -> String {
    let all = rates.map(|r| r.costs(a.price, &a.currency)).unwrap_or_default();
    all.iter().map(|c| format!("{} {}", c.name, dollars(c.dollars))).collect::<Vec<_>>().join(", ")
}

fn cost_table(a: &Alert, rates: &Rates) -> String {
    let all = rates.costs(a.price, &a.currency);
    let least = all.iter().map(|c| c.dollars).min();
    let rows: String = all
        .iter()
        .map(|c| {
            let (weight, note) = if Some(c.dollars) == least { ("bold", " (lowest)") } else { ("normal", "") };
            let cell = "padding:5px 0;border-top:1px solid #ddd7c9;font-size:15px;color:#23282d";
            format!(
                "<tr><th scope=\"row\" class=\"ink line\" align=\"left\" style=\"{cell};text-align:left;font-weight:{weight}\">{}{note}</th>\
                 <td class=\"ink line\" align=\"right\" style=\"{cell};text-align:right;font-weight:{weight}\">{}</td></tr>",
                c.name,
                dollars(c.dollars)
            )
        })
        .collect();
    format!("<table width=\"100%\" aria-label=\"Cost by way of paying\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"margin:0 0 12px;border-collapse:collapse\">{rows}</table>")
}

fn photo(a: &Alert, width: u32) -> String {
    if !a.photo.starts_with("https://") {
        return String::new();
    }
    format!(
        "<a href=\"{}\"><img src=\"{}\" alt=\"Seller's photo\" width=\"{width}\" style=\"display:block;width:{width}px;max-width:100%;height:auto;border:0;border-radius:10px\"></a>",
        escape(&a.url),
        escape(&a.photo)
    )
}

/// A listing in an email. The daily summary has many, so there each is smaller.
fn listing(a: &Alert, digest: bool, rates: Option<&Rates>) -> String {
    // Listing text and links come from strangers, so everything is escaped.
    let original = money(a.price, &a.currency);
    let cost = rates.and_then(|r| r.commbank(a.price, &a.currency));
    let was = a.was.map(|w| format!(", was {}", money(w, &a.currency))).unwrap_or_default();
    let (price, under) = match cost {
        Some(d) => (dollars(d), format!("estimate with CommBank. Listed at {original}{was}")),
        None => (original, format!("listed price{was}")),
    };
    let size = if digest { 22 } else { 30 };
    let mut top = format!(
        "{}<h2 class=\"ink\" style=\"margin:0;font-size:18px;line-height:1.3;color:#23282d\">{}</h2>\
         <p class=\"ink\" style=\"margin:4px 0 0;font-size:{size}px;line-height:1.2;font-weight:bold;color:#23282d\">{price}</p>{}",
        chips(a),
        escape(&who(&a.group, &a.members)),
        line("soft", 14, &escape(&under)),
    );
    if let Some(r) = rates.filter(|_| cost.is_some()) {
        top += &if digest {
            let others: Vec<_> = r.costs(a.price, &a.currency).iter().skip(1).map(|c| format!("{} {}", c.name, dollars(c.dollars))).collect();
            line("soft", 14, &others.join(", "))
        } else {
            cost_table(a, r)
        };
    }

    let language = if a.currency == "KRW" { "ko" } else { "ja" };
    let (english, title) = (shorten(&a.title_en, 200), shorten(&a.title, 200));
    let mut rest = String::new();
    let checked = check(a, rates);
    if !checked.is_empty() {
        rest += &line("ink", 15, &escape(&checked));
    }
    rest += &line("ink", 15, &escape(&mark(a)));
    if !english.is_empty() {
        rest += &line("ink", 15, &format!("<b>{}</b>", escape(&english)));
    }
    rest += &line("soft", 14, &format!("<span lang=\"{language}\">{}</span><br>{}", escape(&title), escape(&a.site)));
    let (description, language) = if a.description_en.is_empty() { (&a.description, language) } else { (&a.description_en, "en") };
    let description = shorten(description, if digest { 160 } else { 500 });
    if !description.is_empty() {
        rest += &line("soft", 14, &format!("<span lang=\"{language}\">{}</span>", escape(&description).replace('\n', "<br>")));
    }

    let url = escape(&a.url);
    if digest {
        let photo = photo(a, 96);
        let photo = if photo.is_empty() { photo } else { format!("<td width=\"96\" valign=\"top\" style=\"width:96px;padding:0 14px 0 0\">{photo}</td>") };
        let link = format!("<a class=\"link\" href=\"{url}\" style=\"display:inline-block;padding:10px 0;font-size:16px;font-weight:bold;color:#2e6f73;text-decoration:underline\">Open the listing</a>");
        return card(&format!(
            "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\"><tr>{photo}<td valign=\"top\">{top}</td></tr></table>\
             <div style=\"padding-top:8px\">{rest}{link}</div>"
        ));
    }
    // Two blocks that sit side by side when there is room and stack when there is not, without needing the
    // style block. Older Outlook gets real columns instead.
    let photo = photo(a, 190);
    let top = if photo.is_empty() {
        top
    } else {
        format!(
            "<div style=\"font-size:0\"><!--[if mso]><table role=\"presentation\" width=\"100%\"><tr><td width=\"206\" valign=\"top\"><![endif]-->\
             <div class=\"photo\" style=\"display:inline-block;vertical-align:top;width:100%;max-width:206px\">{photo}</div>\
             <!--[if mso]></td><td valign=\"top\"><![endif]-->\
             <div class=\"facts\" style=\"display:inline-block;vertical-align:top;width:100%;max-width:326px;font-size:16px\">{top}</div>\
             <!--[if mso]></td></tr></table><![endif]--></div>"
        )
    };
    card(&format!(
        "{top}<div style=\"padding-top:12px\">{rest}</div>\
         <table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\"><tr>\
         <td align=\"center\" bgcolor=\"#2e6f73\" style=\"background:#2e6f73;border-radius:10px\">\
         <a href=\"{url}\" style=\"display:block;padding:13px 20px;font-size:16px;font-weight:bold;color:#ffffff;text-decoration:none\">Open the listing</a></td></tr></table>"
    ))
}

/// "1 new polaroid", "3 price drops" and so on.
fn count(n: usize, thing: &str) -> String {
    format!("{n} {thing}{}", if n == 1 { "" } else { "s" })
}

/// Writes an email: its subject, plain text and HTML.
pub fn compose(digest: bool, alerts: &[Alert], gone: &[Gone], rates: Option<&Rates>) -> (String, String, String) {
    let drops = alerts.iter().filter(|a| a.was.is_some()).count();
    let parts: Vec<String> = [(alerts.len() - drops, "new polaroid"), (drops, "price drop")].into_iter().filter(|p| p.0 > 0).map(|(n, thing)| count(n, thing)).collect();
    let heading = match alerts {
        [a] if !digest => format!("{}: {}", who(&a.group, &a.members), change(a, rates)),
        [] => format!("{} sold or taken down", gone.len()),
        _ => parts.join(", "),
    };
    let subject = if digest { format!("Daily summary: {heading}") } else { heading.clone() };
    // The subject already gives the price, and so does the listing below.
    let heading = match alerts {
        [a] if !digest => format!("{}: {}", who(&a.group, &a.members), if a.was.is_some() { "price drop" } else { "new polaroid" }),
        _ => heading,
    };
    let preview = match alerts {
        [] => gone.iter().take(3).map(|g| outcome(g, rates)).collect::<Vec<_>>().join(". "),
        [a] if !digest => [costs(a, rates), mark(a), shorten(&a.title_en, 80)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(". "),
        _ => alerts.iter().take(3).map(|a| format!("{}: {}", who(&a.group, &a.members), change(a, rates))).collect::<Vec<_>>().join(". "),
    };
    let (mut text, mut html) = (String::new(), String::new());
    for a in alerts {
        let english = shorten(&a.title_en, 200);
        let description = shorten(if a.description_en.is_empty() { &a.description } else { &a.description_en }, 500);
        let lines: Vec<String> =
            [who(&a.group, &a.members), change(a, rates), costs(a, rates), check(a, rates), mark(a), english, shorten(&a.title, 200), a.site.clone(), description]
                .into_iter()
                .filter(|l| !l.is_empty())
                .collect();
        text += &format!("{}\n{}\n\n", lines.join("\n"), a.url);
        html += &listing(a, digest, rates);
    }
    if !gone.is_empty() {
        const HEADING: &str = "Sold or taken down since you were emailed";
        text += &format!("{HEADING}\n\n");
        let mut rows = format!("<h2 class=\"ink\" style=\"margin:0 0 12px;font-size:18px;line-height:1.3;color:#23282d\">{HEADING}</h2>");
        for g in gone {
            let (outcome, title) = (outcome(g, rates), shorten(&g.title, 120));
            text += &format!("{outcome}\n{title}\n{}\n\n", g.url);
            rows += &line(
                "ink",
                15,
                &format!("{}<br><a class=\"link\" href=\"{}\" style=\"color:#2e6f73;text-decoration:underline\">{}</a>", escape(&outcome), escape(&g.url), escape(&title)),
            );
        }
        html += &card(&rows);
    }
    if let Some(r) = rates {
        text += &r.explain();
        html += &format!("<div style=\"padding:0 4px\">{}</div>", line("soft", 13, &escape(&r.explain())));
    }
    (subject, text, page(&heading, &preview, &html))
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
        let (subject, text, html) = compose(false, &[alert()], &[], None);
        assert_eq!(subject, "TWICE Jihyo: Price drop: ¥80,000 to ¥74,000, 7% less");
        assert!(text.contains("Hand-signed, says the seller (直筆)"));
        assert!(html.contains("&lt;b&gt;ジヒョ") && !html.contains("<b>ジヒョ"));
    }

    #[test]
    fn digest_subject_counts() {
        let new = Alert { was: None, ..alert() };
        assert_eq!(compose(true, &[alert(), new], &[], None).0, "Daily summary: 1 new polaroid, 1 price drop");
    }

    #[test]
    fn checks_the_price() {
        let b = |sold: &[u64], down: &[u64]| Some(Baseline::new(sold.to_vec(), down.to_vec()));
        assert_eq!(
            check(&alert(), None),
            "Price check: usual price. 5 sold on Mercari Japan in the past year, mostly for ¥70,000 to ¥90,000, middle ¥80,000."
        );
        let unclear = Alert { mark: Mark::Unclear, price: 65000, ..alert() };
        assert!(check(&unclear, None).starts_with("Price check: good price, if it is hand-signed."));
        assert_eq!(
            check(&Alert { baseline: b(&[1], &[50000]), ..alert() }, None),
            "Price check: not enough sales to judge yet (1 of 5 recorded). 1 more taken down unsold or sold elsewhere, last asking about ¥50,000."
        );
        assert_eq!(check(&Alert { baseline: None, members: "".into(), ..alert() }, None), "");
    }

    #[test]
    fn says_what_has_gone() {
        let gone = |sold, after| Gone {
            id: 1, sold, price: 74000, currency: "JPY".into(), site: "Mercari Japan".into(), url: "https://x".into(),
            title: "<i>".into(), group: "TWICE".into(), members: "Jihyo".into(), after,
        };
        assert_eq!(outcome(&gone(true, 2400), None), "TWICE Jihyo: sold at ¥74,000, within 40 minutes of the email");
        assert_eq!(outcome(&gone(false, 3 * 86400), None), "TWICE Jihyo: taken down, last asking ¥74,000, within 3 days of the email");
        let (subject, text, html) = compose(true, &[], &[gone(true, 1)], None);
        assert_eq!(subject, "Daily summary: 1 sold or taken down");
        assert!(text.contains("within 1 minute of") && html.contains("&lt;i&gt;"));
    }

    fn rates() -> Rates {
        Rates::read(crate::rates::tests::XML, 3.5).unwrap()
    }

    #[test]
    fn shows_australian_dollars() {
        let (subject, text, html) = compose(false, &[alert()], &[], Some(&rates()));
        assert_eq!(subject, "TWICE Jihyo: Price drop: ¥80,000 to ¥74,000 (about A$766), 7% less");
        assert!(text.contains("CommBank A$766, PayPal A$770, Wise A$745, Revolut A$740, ING or Up A$740"));
        assert!(text.contains("middle ¥80,000 (about A$828)"));
        for s in [&text, &html] {
            assert!(s.contains("European Central Bank"));
        }
        assert!(html.contains(">A$766</p>") && html.contains("ING or Up (lowest)"));
        // Without rates the listed price stands alone.
        let html = compose(false, &[alert()], &[], None).2;
        assert!(html.contains(">¥74,000</p>") && !html.contains("A$"));
    }

    /// Set PREVIEW_DIR to save these emails and look at them in a browser.
    #[test]
    fn full_emails_stay_under_the_gmail_limit() {
        assert!(STYLE.len() < 8192);
        let a = |i: usize| Alert {
            was: (i % 2 == 1).then_some(80000),
            photo: format!("https://static.mercdn.net/item/detail/orig/photos/m{i:011}_1.jpg?1798000000"),
            title: "TWICE ジヒョ 直筆サイン入り チェキ ".repeat(8),
            title_en: "TWICE Jihyo hand-signed polaroid, won in a fansign draw ".repeat(3),
            description: "ご覧いただきありがとうございます。".repeat(30),
            ..alert()
        };
        let g = || Gone {
            id: 1, sold: true, price: 74000, currency: "JPY".into(), site: "Mercari Japan".into(), url: "https://jp.mercari.com/item/m12345678901".into(),
            title: "ジヒョ直筆サイン".repeat(15), group: "TWICE".into(), members: "Jihyo".into(), after: 9000,
        };
        for digest in [false, true] {
            let alerts: Vec<_> = (0..per_email(digest)).map(a).collect();
            let gone: Vec<_> = (0..if digest { GONE_PER_EMAIL } else { 0 }).map(|_| g()).collect();
            let html = compose(digest, &alerts, &gone, Some(&rates())).2;
            assert!(html.len() < 100_000, "{} bytes", html.len());
        }
        let Ok(folder) = std::env::var("PREVIEW_DIR") else { return };
        let single = Alert { title: "TWICE ジヒョ 直筆サイン入りチェキ".into(), title_en: "TWICE Jihyo hand-signed polaroid".into(), description_en: "Won at a fansign event. Kept in a sleeve and never displayed.\nPosted by tracked mail.".into(), photo: a(1).photo, ..alert() };
        let won = Alert { was: None, price: 450_000, currency: "KRW".into(), site: "Bunjang".into(), group: "Red Velvet".into(), members: "Joy".into(), mark: Mark::Unclear, evidence: "".into(), title: "레드벨벳 조이 싸인 폴라".into(), title_en: "Red Velvet Joy signed polaroid".into(), baseline: Some(Baseline::new(vec![], vec![])), ..single.clone() };
        let cheap = Alert { price: 60000, ..single.clone() };
        for (name, email) in [
            ("single", compose(false, std::slice::from_ref(&single), &[], Some(&rates()))),
            ("summary", compose(true, &[cheap, won.clone(), Alert { photo: "".into(), ..won }], &[g()], Some(&rates()))),
            ("plain", compose(false, &[single], &[], None)),
        ] {
            std::fs::write(format!("{folder}/{name}.html"), email.2).unwrap();
            std::fs::write(format!("{folder}/{name}.txt"), format!("{}\n\n{}", email.0, email.1)).unwrap();
        }
    }
}
