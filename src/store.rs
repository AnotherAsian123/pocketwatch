//! The database: listings, every price seen, and alerts waiting to be sent.
use crate::{judge::Mark, Listing, Status};
use rusqlite::{params, Connection, OptionalExtension, Row};

/// A drop must be at least this much below the last price we told the owner about, so that
/// sellers who shave off a few yen each day do not cause an email each time.
const DROP_PERCENT: u64 = 3;

pub struct Store {
    db: Connection,
}

/// What we worked out about a listing.
pub struct Facts {
    pub group: &'static str,
    pub members: Vec<&'static str>,
    pub top: bool,
    pub mark: Mark,
    pub evidence: Vec<&'static str>,
    pub description: String,
    pub description_en: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub id: i64,
    /// The earlier price, for a price drop.
    pub was: Option<u64>,
    pub price: u64,
    pub currency: String,
    pub site: String,
    pub url: String,
    pub title: String,
    pub title_en: String,
    pub photo: String,
    pub group: String,
    pub members: String,
    pub mark: Mark,
    pub evidence: String,
    pub description: String,
    pub description_en: String,
}

type Result<T> = rusqlite::Result<T>;

impl Store {
    pub fn open(path: &str) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS listings (
                 id INTEGER PRIMARY KEY, site TEXT NOT NULL, site_id TEXT NOT NULL, url TEXT NOT NULL,
                 title TEXT NOT NULL, title_en TEXT NOT NULL, description TEXT NOT NULL, description_en TEXT NOT NULL,
                 photo TEXT NOT NULL, price INTEGER NOT NULL, currency TEXT NOT NULL, status TEXT NOT NULL,
                 artist TEXT NOT NULL, members TEXT NOT NULL, top INTEGER NOT NULL, mark TEXT NOT NULL,
                 evidence TEXT NOT NULL, listed_at INTEGER, first_seen INTEGER NOT NULL, last_seen INTEGER NOT NULL,
                 sold_seen INTEGER, told_price INTEGER NOT NULL, UNIQUE (site, site_id));
             CREATE TABLE IF NOT EXISTS prices (
                 listing INTEGER NOT NULL REFERENCES listings (id), at INTEGER NOT NULL,
                 price INTEGER NOT NULL, status TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS prices_listing ON prices (listing, at);
             CREATE TABLE IF NOT EXISTS alerts (
                 id INTEGER PRIMARY KEY, listing INTEGER NOT NULL REFERENCES listings (id), at INTEGER NOT NULL,
                 was INTEGER, price INTEGER NOT NULL, urgent INTEGER NOT NULL, sent INTEGER);
             CREATE TABLE IF NOT EXISTS passed_over (site TEXT, site_id TEXT, PRIMARY KEY (site, site_id));
             CREATE TABLE IF NOT EXISTS notes (name TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        // Added in 0.3.
        if !db.prepare("SELECT 1 FROM pragma_table_info('listings') WHERE name = 'tries'")?.exists([])? {
            db.execute_batch("ALTER TABLE listings ADD COLUMN tries INTEGER NOT NULL DEFAULT 0")?;
        }
        Ok(Self { db })
    }

    pub fn note(&self, name: &str) -> Option<String> {
        self.db.query_row("SELECT value FROM notes WHERE name = ?", [name], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn set_note(&self, name: &str, value: &str) {
        if let Err(e) = self.db.execute("INSERT OR REPLACE INTO notes VALUES (?, ?)", [name, value]) {
            println!("Could not save {name}: {e}");
        }
    }

    pub fn pass_over(&self, l: &Listing) -> Result<()> {
        self.db.execute("INSERT OR IGNORE INTO passed_over VALUES (?, ?)", params![l.site, l.id]).map(drop)
    }

    pub fn is_passed_over(&self, l: &Listing) -> Result<bool> {
        self.db.query_row("SELECT EXISTS (SELECT 1 FROM passed_over WHERE site = ? AND site_id = ?)", params![l.site, l.id], |r| r.get(0))
    }

    pub fn add(&mut self, l: &Listing, f: &Facts, now: i64, alert: bool) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO listings (site, site_id, url, title, title_en, description, description_en, photo, price, currency,
                 status, artist, members, top, mark, evidence, listed_at, first_seen, last_seen, sold_seen, told_price)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?18, ?19, ?9)",
            params![
                l.site, l.id, l.url, l.title, l.title_en, f.description, f.description_en, l.photo, l.price as i64, l.currency,
                l.status.code(), f.group, f.members.join(", "), f.top, f.mark.code(), f.evidence.join(", "), l.listed_at, now,
                (l.status == Status::Sold).then_some(now),
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute("INSERT INTO prices VALUES (?, ?, ?, ?)", params![id, now, l.price as i64, l.status.code()])?;
        if alert {
            tx.execute("INSERT INTO alerts (listing, at, price, urgent) VALUES (?, ?, ?, ?)", params![id, now, l.price as i64, f.top])?;
        }
        tx.commit()
    }

    /// Records the latest price and status of a listing already held. Returns false if it is not held.
    pub fn update(&mut self, l: &Listing, now: i64) -> Result<bool> {
        let tx = self.db.transaction()?;
        let held = tx
            .query_row(
                "SELECT id, price, status, told_price, top, mark FROM listings WHERE site = ? AND site_id = ?",
                params![l.site, l.id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as u64, r.get::<_, String>(2)?, r.get::<_, i64>(3)? as u64, r.get::<_, bool>(4)?, r.get::<_, String>(5)?)),
            )
            .optional()?;
        let Some((id, price, status, told, top, mark)) = held else { return Ok(false) };
        if price != l.price || status != l.status.code() {
            tx.execute("INSERT INTO prices VALUES (?, ?, ?, ?)", params![id, now, l.price as i64, l.status.code()])?;
        }
        let dropped = l.status == Status::OnSale && l.price * 100 <= told * (100 - DROP_PERCENT);
        if dropped && Mark::from_code(&mark) != Mark::Printed {
            tx.execute("INSERT INTO alerts (listing, at, was, price, urgent) VALUES (?, ?, ?, ?, ?)", params![id, now, told as i64, l.price as i64, top])?;
        }
        let told = if dropped || l.price > told { l.price } else { told };
        tx.execute(
            "UPDATE listings SET price = ?2, status = ?3, last_seen = ?4, told_price = ?5,
                 sold_seen = CASE WHEN ?3 = 'sold' THEN COALESCE(sold_seen, ?4) END WHERE id = ?1",
            params![id, l.price as i64, l.status.code(), now, told as i64],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Alerts not yet sent: top-priority members' only, or the rest.
    pub fn waiting(&self, urgent: bool) -> Result<Vec<Alert>> {
        let mut q = self.db.prepare(
            "SELECT a.id, a.was, a.price, l.currency, l.site, l.url, l.title, l.title_en, l.photo, l.artist, l.members, l.mark,
                 l.evidence, l.description, l.description_en
             FROM alerts a JOIN listings l ON l.id = a.listing WHERE a.sent IS NULL AND a.urgent = ? ORDER BY a.id",
        )?;
        let read = |r: &Row| {
            Ok(Alert {
                id: r.get(0)?,
                was: r.get::<_, Option<i64>>(1)?.map(|n| n as u64),
                price: r.get::<_, i64>(2)? as u64,
                currency: r.get(3)?,
                site: r.get(4)?,
                url: r.get(5)?,
                title: r.get(6)?,
                title_en: r.get(7)?,
                photo: r.get(8)?,
                group: r.get(9)?,
                members: r.get(10)?,
                mark: Mark::from_code(&r.get::<_, String>(11)?),
                evidence: r.get(12)?,
                description: r.get(13)?,
                description_en: r.get(14)?,
            })
        };
        let alerts = q.query_map([urgent], read)?.collect();
        alerts
    }

    pub fn mark_sent(&mut self, alerts: &[Alert], now: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        for a in alerts {
            tx.execute("UPDATE alerts SET sent = ? WHERE id = ?", params![now, a.id])?;
        }
        tx.commit()
    }

    /// The next listing without English, top priority and newest first: id, title, description.
    pub fn untranslated(&self) -> Result<Option<(i64, String, String)>> {
        self.db
            .query_row(
                "SELECT id, title, description FROM listings WHERE title_en = '' AND tries < 3 ORDER BY top DESC, first_seen DESC, id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
    }

    /// Saves English text. An empty title counts as a failed try, and three of those are enough.
    pub fn set_english(&self, id: i64, title: &str, description: &str) -> Result<()> {
        self.db
            .execute("UPDATE listings SET title_en = ?, description_en = ?, tries = tries + 1 WHERE id = ?", params![title, description, id])
            .map(drop)
    }

    /// Listings held: hand-signed, printed, unclear.
    pub fn counts(&self) -> Result<(i64, i64, i64)> {
        self.db.query_row(
            "SELECT COUNT(*) FILTER (WHERE mark = 'hand'), COUNT(*) FILTER (WHERE mark = 'printed'),
                 COUNT(*) FILTER (WHERE mark = 'unclear') FROM listings",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(price: u64, status: Status) -> Listing {
        Listing { site: "Bunjang", id: "1".into(), url: "u".into(), title: "t".into(), title_en: "".into(), price, currency: "KRW", status, photo: "".into(), listed_at: None }
    }

    fn facts(mark: Mark, top: bool) -> Facts {
        Facts { group: "TWICE", members: vec!["Jihyo"], top, mark, evidence: vec![], description: "".into(), description_en: "".into() }
    }

    fn drops(s: &Store) -> Vec<(Option<u64>, u64)> {
        s.waiting(true).unwrap().iter().map(|a| (a.was, a.price)).collect()
    }

    #[test]
    fn alerts_on_real_drops_only() {
        let mut s = Store::open(":memory:").unwrap();
        assert!(!s.update(&listing(1000, Status::OnSale), 1).unwrap());
        s.add(&listing(1000, Status::OnSale), &facts(Mark::Hand, true), 1, false).unwrap();
        for price in [990, 975] {
            s.update(&listing(price, Status::OnSale), 2).unwrap();
        }
        assert!(drops(&s).is_empty());
        // Small steps add up, and the comparison is with the last price told.
        s.update(&listing(960, Status::OnSale), 3).unwrap();
        s.update(&listing(950, Status::OnSale), 4).unwrap();
        assert_eq!(drops(&s), [(Some(1000), 960)]);
        // Selling for less is not a chance to buy.
        s.update(&listing(500, Status::Sold), 5).unwrap();
        assert_eq!(drops(&s).len(), 1);
        let waiting = s.waiting(true).unwrap();
        s.mark_sent(&waiting, 6).unwrap();
        assert!(drops(&s).is_empty());
    }

    #[test]
    fn translation_gives_up_after_three_tries() {
        let mut s = Store::open(":memory:").unwrap();
        s.add(&listing(1000, Status::OnSale), &facts(Mark::Hand, true), 1, false).unwrap();
        for _ in 0..3 {
            let (id, ..) = s.untranslated().unwrap().unwrap();
            s.set_english(id, "", "").unwrap();
        }
        assert!(s.untranslated().unwrap().is_none());
    }

    #[test]
    fn printed_drops_are_quiet_and_other_members_wait_for_the_digest() {
        let mut s = Store::open(":memory:").unwrap();
        s.add(&listing(1000, Status::OnSale), &facts(Mark::Printed, true), 1, false).unwrap();
        s.update(&listing(500, Status::OnSale), 2).unwrap();
        assert!(drops(&s).is_empty());

        let mut s = Store::open(":memory:").unwrap();
        s.add(&listing(1000, Status::OnSale), &facts(Mark::Hand, false), 1, true).unwrap();
        assert!(drops(&s).is_empty());
        assert_eq!(s.waiting(false).unwrap().len(), 1);
    }
}
