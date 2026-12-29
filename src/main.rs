//! Pocketwatch: watches Mercari Japan and Bunjang for signed K-pop polaroids and emails its owner.
mod artists;
mod bunjang;
mod judge;
mod mail;
mod mercari;
mod store;
mod translate;
mod web;

use artists::GROUPS;
use judge::Mark;
use mail::{Mailer, Settings};
use std::{
    collections::{HashMap, VecDeque},
    env,
    process::ExitCode,
    sync::{atomic::AtomicBool, Arc},
    thread::sleep,
    time::{Duration, Instant},
};
use store::{Facts, Store};
use translate::Translator;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    OnSale,
    Reserved,
    Sold,
    Unknown,
}

impl Status {
    pub fn code(self) -> &'static str {
        match self {
            Status::OnSale => "on sale",
            Status::Reserved => "reserved",
            Status::Sold => "sold",
            Status::Unknown => "unknown",
        }
    }
}

#[derive(Debug)]
pub struct Listing {
    pub site: &'static str,
    pub id: String,
    pub url: String,
    pub title: String,
    pub title_en: String,
    pub price: u64,
    pub currency: &'static str,
    pub status: Status,
    pub photo: String,
    pub listed_at: Option<i64>,
}

const MINUTE: u64 = 60;
/// Full sweeps also read sold listings and older pages.
const SWEEP: Duration = Duration::from_secs(6 * 60 * MINUTE);
/// A listing older than this that turns up late is recorded without an email.
const NEW_FOR: i64 = 3 * 24 * 60 * 60;
/// After this many failures in a row a site is left alone for a while.
const FAILURES: u32 = 3;
const REST: Duration = Duration::from_secs(60 * MINUTE);
/// The owner is told once a site has failed for this long.
const TELL_AFTER: Duration = Duration::from_secs(6 * 60 * MINUTE);

/// The model Hana uses. If it is not loaded, the closest one is used.
const MODEL: &str = "Gemma4-12B-QAT-Uncensored-HauhauCS-Balanced-Q4_K_M";

const MERCARI: &str = "Mercari Japan";
const BUNJANG: &str = "Bunjang";

struct Search {
    site: &'static str,
    words: String,
    sold: bool,
    pages: u32,
}

/// How a site has been answering.
#[derive(Default)]
struct Health {
    failures: u32,
    failing_since: Option<Instant>,
    rest_until: Option<Instant>,
    told: bool,
}

struct Watcher {
    agent: ureq::Agent,
    mercari: mercari::Client,
    store: Store,
    translator: Translator,
    mailer: Option<Mailer>,
    health: HashMap<&'static str, Health>,
}

fn setting(name: &str, default: &str) -> String {
    env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).unwrap_or_else(|| default.into())
}

fn number_setting(name: &str, default: u64, least: u64, most: u64) -> Result<u64, String> {
    let v = setting(name, &default.to_string());
    v.parse().ok().filter(|n| (least..=most).contains(n)).ok_or(format!("{name} must be a number from {least} to {most}, not {v}"))
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

fn top_searches() -> Vec<Search> {
    let mut all = vec![];
    for g in GROUPS {
        for m in g.members.iter().filter(|m| m.top) {
            let (japanese, korean) = (m.spellings[0], m.spellings[1]);
            all.push(Search { site: MERCARI, words: format!("{} {japanese} サイン チェキ", g.japanese_search), sold: false, pages: 1 });
            all.push(Search { site: BUNJANG, words: format!("{} {korean} 싸인 폴라", g.korean_search), sold: false, pages: 1 });
        }
    }
    all
}

/// One search per group finds every member, which is far lighter than one per member.
fn group_searches(sweep: bool) -> Vec<Search> {
    let mut all = vec![];
    for g in GROUPS {
        for item in ["チェキ", "ポラ"] {
            let words = format!("{} サイン {item}", g.japanese_search);
            all.push(Search { site: MERCARI, words: words.clone(), sold: false, pages: if sweep { 5 } else { 1 } });
            if sweep {
                all.push(Search { site: MERCARI, words, sold: true, pages: 3 });
            }
        }
        all.push(Search { site: BUNJANG, words: format!("{} 싸인 폴라", g.korean_search), sold: false, pages: 1 });
    }
    all
}

impl Watcher {
    fn run(&mut self, searches: &[Search]) {
        for s in searches {
            let health = self.health.entry(s.site).or_default();
            if health.rest_until.is_some_and(|t| Instant::now() < t) {
                continue;
            }
            match self.search(s) {
                Ok(()) => {
                    if self.health.insert(s.site, Health::default()).is_some_and(|h| h.told) {
                        self.tell(&format!("{} is answering again", s.site), "Pocketwatch can read it again and has carried on.");
                    }
                }
                Err(e) => self.failed(s, &e),
            }
        }
    }

    fn failed(&mut self, s: &Search, error: &str) {
        println!("{}: search \"{}\" failed: {error}", s.site, s.words);
        let h = self.health.entry(s.site).or_default();
        h.failures += 1;
        let since = *h.failing_since.get_or_insert_with(Instant::now);
        if h.failures < FAILURES {
            return;
        }
        h.failures = 0;
        h.rest_until = Some(Instant::now() + REST);
        println!("{}: leaving it alone for an hour", s.site);
        if !h.told && since.elapsed() >= TELL_AFTER {
            h.told = true;
            self.tell(
                &format!("{} has stopped answering", s.site),
                &format!("Pocketwatch has not been able to read {} for several hours. It will keep trying every hour.\nLast error: {error}", s.site),
            );
        }
    }

    fn tell(&self, subject: &str, text: &str) {
        println!("{subject}. {text}");
        if let Some(Err(e)) = self.mailer.as_ref().map(|m| m.send_note(subject, text)) {
            println!("Email failed: {e}");
        }
    }

    fn search(&mut self, s: &Search) -> Result<(), String> {
        let found = match s.site {
            MERCARI => self.mercari.search(&self.agent, &s.words, s.sold, s.pages)?,
            _ => bunjang::search(&self.agent, &s.words)?,
        };
        // The first time a search runs, everything it finds is old news.
        let done = format!("searched {} {} {}", s.site, s.sold, s.words);
        let first = self.store.note(&done).is_none();
        let mut added = 0;
        for l in &found {
            added += u32::from(self.take(l, first)?);
        }
        if first {
            self.store.set_note(&done, "yes");
        }
        if added > 0 {
            println!("{}: \"{}\"{}: {added} added", s.site, s.words, if s.sold { " (sold)" } else { "" });
        }
        Ok(())
    }

    /// Records one search result. Returns whether it was added.
    fn take(&mut self, l: &Listing, first: bool) -> Result<bool, String> {
        let db = |e: rusqlite::Error| format!("database: {e}");
        if self.store.update(l, now()).map_err(db)? {
            return Ok(false);
        }
        if !judge::is_signed_polaroid(&l.title) || !artists::could_match(&l.title) || self.store.is_passed_over(l).map_err(db)? {
            return Ok(false);
        }
        let read = match l.site {
            MERCARI => self.mercari.description(&self.agent, &l.id).map(|d| (d, String::new())),
            _ => bunjang::description(&self.agent, &l.id),
        };
        let (description, mut description_en) = match read {
            // Taken down since the search.
            Err(e) if e.starts_with("HTTP 404") => {
                self.store.pass_over(l).map_err(db)?;
                return Ok(false);
            }
            other => other?,
        };
        let who = artists::identify(&l.title, &description);
        let Some(group) = who.group else {
            self.store.pass_over(l).map_err(db)?;
            return Ok(false);
        };
        let (mark, evidence) = judge::judge(&l.title, &description);
        let recent = l.listed_at.is_none_or(|t| now() - t < NEW_FOR);
        let alert = !first && recent && l.status == Status::OnSale && mark != Mark::Printed;
        let mut title_en = l.title_en.clone();
        // Alerts are translated before they go out. Everything else waits for a quiet moment.
        if alert && title_en.is_empty() {
            if let Some(english) = self.translator.english(&l.title, &description) {
                (title_en, description_en) = english;
            }
        }
        let l = Listing { title_en, url: l.url.clone(), id: l.id.clone(), title: l.title.clone(), photo: l.photo.clone(), ..*l };
        let facts = Facts { group, members: who.members, top: who.top, mark, evidence, description, description_en };
        self.store.add(&l, &facts, now(), alert).map_err(db)?;
        Ok(true)
    }

    /// Sends waiting alerts. Any that fail stay waiting for the next try.
    fn send(&mut self, digest: bool) -> Result<(), String> {
        let alerts = self.store.waiting(!digest).map_err(|e| e.to_string())?;
        // Many alerts at once are split so no email grows too long.
        for batch in alerts.chunks(40) {
            match &self.mailer {
                Some(m) => m.send_alerts(digest, batch)?,
                None => println!("Email is not set up. {}", mail::compose(digest, batch).1),
            }
            self.store.mark_sent(batch, now()).map_err(|e| e.to_string())?;
        }
        if !alerts.is_empty() {
            println!("{} alerts sent", alerts.len());
        }
        Ok(())
    }

    /// Translates one listing that has no English yet. Returns whether there was one to do.
    fn translate_one(&self) -> bool {
        if !self.translator.ready() {
            return false;
        }
        let result = self.store.untranslated().and_then(|next| {
            let Some((id, title, description)) = next else { return Ok(false) };
            match self.translator.english(&title, &description) {
                Some((t, d)) => self.store.set_english(id, &t, &d).map(|()| true),
                None => Ok(false),
            }
        });
        result.unwrap_or_else(|e| {
            println!("Could not translate: database: {e}");
            false
        })
    }

    /// Sends the daily summary once the hour has come, at most once a day.
    fn digest(&mut self, hour: u64) {
        let here = jiff::ZonedDateTime::now();
        let today = here.date().to_string();
        if (here.hour() as u64) < hour || self.store.note("digest").as_deref() == Some(&today) {
            return;
        }
        match self.send(true) {
            Ok(()) => self.store.set_note("digest", &today),
            Err(e) => println!("Daily summary failed, will try again: {e}"),
        }
    }
}

fn mailer() -> Result<Option<(Mailer, String)>, String> {
    let (host, to) = (setting("SMTP_HOST", ""), setting("EMAIL_TO", ""));
    if host.is_empty() || to.is_empty() {
        return Ok(None);
    }
    let security = setting("SMTP_SECURITY", "starttls").to_lowercase();
    let port = number_setting("SMTP_PORT", if security == "tls" { 465 } else { 587 }, 1, 65535)? as u16;
    let user = setting("SMTP_USER", "");
    let from = setting("SMTP_FROM", if user.contains('@') { &user } else { &to });
    let summary = format!("{host} {port} {user} {from} {to}");
    Ok(Some((Mailer::new(&Settings { host, port, security, user, password: setting("SMTP_PASSWORD", ""), from, to })?, summary)))
}

fn start() -> Result<(), String> {
    let top_every = Duration::from_secs(number_setting("TOP_MINUTES", 15, 5, 1440)? * MINUTE);
    let other_every = Duration::from_secs(number_setting("OTHER_MINUTES", 30, 5, 1440)? * MINUTE);
    let digest_hour = number_setting("DIGEST_HOUR", 8, 0, 23)?;
    let mailer = mailer()?;
    let folder = setting("DATA_DIR", "/data");
    let store = Store::open(&format!("{folder}/pocketwatch.db"))
        .map_err(|e| format!("cannot open the database in {folder}: {e}. Check that the folder exists and that user 99 (nobody) can write to it"))?;
    // The same server and model as Hana. LOCALAI_URL=off turns translation off.
    let url = setting("LOCALAI_URL", "http://192.168.1.10:8080/v1");
    let url = if url.eq_ignore_ascii_case("off") { "" } else { &url };
    let translator = Translator::new(url, &setting("LOCALAI_KEY", "not-needed"), &setting("LOCALAI_MODEL", MODEL));

    println!("Pocketwatch {}, local time {}", env!("CARGO_PKG_VERSION"), jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M %Z"));
    match &mailer {
        None => println!("Email is not set up, so alerts will appear only in this log. Set SMTP_HOST and EMAIL_TO."),
        Some((m, summary)) if store.note("greeted").as_deref() != Some(summary) => {
            match m.send_note("Pocketwatch is running", "Your email settings work. The first look through both marketplaces is recorded without alerts. After that you will hear about new polaroids and price drops.") {
                Ok(()) => {
                    println!("Test email sent");
                    store.set_note("greeted", summary);
                }
                Err(e) => println!("Test email failed: {e}. Check the SMTP settings. Alerts will wait until email works."),
            }
        }
        Some(_) => {}
    }
    println!("{}", translator.check());

    let mut w = Watcher {
        agent: web::agent(),
        mercari: mercari::Client::new(),
        store,
        translator,
        mailer: mailer.map(|(m, _)| m),
        health: HashMap::new(),
    };
    let (mut top_due, mut other_due, mut sweep_due) = (Instant::now(), Instant::now(), Instant::now());
    // Group searches wait here and run one at a time, so that a long sweep never holds up the top priority.
    let mut queue = VecDeque::new();
    loop {
        let t = Instant::now();
        if t >= other_due && queue.is_empty() {
            let sweep = t >= sweep_due;
            queue.extend(group_searches(sweep));
            other_due = t + other_every;
            if sweep {
                sweep_due = t + SWEEP;
            }
        }
        let finished = if t >= top_due {
            w.run(&top_searches());
            top_due = t + top_every;
            true
        } else if let Some(s) = queue.pop_front() {
            w.run(&[s]);
            queue.is_empty()
        } else if w.translate_one() {
            false
        } else {
            sleep(Duration::from_secs(20));
            false
        };
        if let Err(e) = w.send(false) {
            println!("Email failed, will try again: {e}");
            sleep(Duration::from_secs(MINUTE));
        }
        if finished {
            if let Ok((hand, printed, unclear)) = w.store.counts() {
                println!("{} Checked. Held: {hand} hand-signed, {printed} printed, {unclear} unclear", jiff::ZonedDateTime::now().strftime("%H:%M"));
            }
        }
        w.digest(digest_hour);
    }
}

fn main() -> ExitCode {
    // Stop at once when the container is stopped; the database is safe to interrupt.
    for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT] {
        if let Err(e) = signal_hook::flag::register_conditional_shutdown(signal, 0, Arc::new(AtomicBool::new(true))) {
            println!("Could not listen for stop signals: {e}");
        }
    }
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            println!("Pocketwatch cannot start: {e}");
            ExitCode::FAILURE
        }
    }
}
