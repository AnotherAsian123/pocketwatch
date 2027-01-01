//! The database: listings, every price seen, and alerts waiting to be sent.
use crate::{
    baseline::{Baseline, PERIOD},
    judge::Mark,
    Listing, State, Status,
};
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
    /// What this member's polaroids have sold for on the same site. None without exactly one member.
    pub baseline: Option<Baseline>,
    /// Whether it sold or was taken down before the email could go out.
    pub over: Option<Status>,
}

/// A listing the owner was emailed about that can no longer be bought.
#[derive(Debug, PartialEq)]
pub struct Gone {
    pub id: i64,
    pub sold: bool,
    pub price: u64,
    pub currency: String,
    pub site: String,
    pub url: String,
    pub title: String,
    pub group: String,
    pub members: String,
    /// Seconds from the first email about it to its end.
    pub after: i64,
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
                 ended_at INTEGER, told_price INTEGER NOT NULL, UNIQUE (site, site_id));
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
        // Added in 0.4. `ended_at` is when a listing sold or was taken down, and stays empty when that is
        // not known. Its forerunner held the time a sale was first seen, which for listings already sold
        // by then says nothing about when they sold.
        if !db.prepare("SELECT 1 FROM pragma_table_info('listings') WHERE name = 'checked'")?.exists([])? {
            let renamed = db.prepare("SELECT 1 FROM pragma_table_info('listings') WHERE name = 'sold_seen'")?.exists([])?;
            db.execute_batch(&format!(
                "BEGIN;
                 {}
                 ALTER TABLE listings ADD COLUMN checked INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE listings ADD COLUMN told_gone INTEGER NOT NULL DEFAULT 0;
                 COMMIT;",
                if renamed {
                    "ALTER TABLE listings RENAME COLUMN sold_seen TO ended_at;
                     UPDATE listings SET ended_at = NULL WHERE ended_at = first_seen;
                     UPDATE listings SET status = 'sold' WHERE status = 'reserved' AND site = 'Mercari Japan';"
                } else {
                    ""
                }
            ))?;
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
                 status, artist, members, top, mark, evidence, listed_at, first_seen, last_seen, ended_at, told_price)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?18, ?19, ?9)",
            params![
                l.site, l.id, l.url, l.title, l.title_en, f.description, f.description_en, l.photo, l.price as i64, l.currency,
                l.status.code(), f.group, f.members.join(", "), f.top, f.mark.code(), f.evidence.join(", "), l.listed_at, now,
                // Already sold when found, so only the site can say when.
                l.changed_at.filter(|_| l.status == Status::Sold),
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
    pub fn update(&mut self, site: &str, site_id: &str, l: State, now: i64) -> Result<bool> {
        let tx = self.db.transaction()?;
        let held = tx
            .query_row(
                "SELECT id, price, status, told_price, top, mark, last_seen, ended_at FROM listings WHERE site = ? AND site_id = ?",
                params![site, site_id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as u64, r.get::<_, String>(2)?, r.get::<_, i64>(3)? as u64, r.get::<_, bool>(4)?, r.get::<_, String>(5)?, r.get::<_, i64>(6)?, r.get::<_, Option<i64>>(7)?)),
            )
            .optional()?;
        let Some((id, price, status, told, top, mark, last_seen, ended_at)) = held else { return Ok(false) };
        if price != l.price || status != l.status.code() {
            tx.execute("INSERT INTO prices VALUES (?, ?, ?, ?)", params![id, now, l.price as i64, l.status.code()])?;
        }
        let dropped = l.status == Status::OnSale && l.price * 100 <= told * (100 - DROP_PERCENT);
        if dropped && Mark::from_code(&mark) != Mark::Printed {
            tx.execute("INSERT INTO alerts (listing, at, was, price, urgent) VALUES (?, ?, ?, ?, ?)", params![id, now, told as i64, l.price as i64, top])?;
        }
        let told = if dropped || l.price > told { l.price } else { told };
        let over = |status: &str| [Status::Sold.code(), Status::Delisted.code()].contains(&status);
        let ended_at = if !over(l.status.code()) {
            None
        } else if over(&status) {
            ended_at.or(l.changed_at)
        } else {
            // It ended between the last look and this one.
            Some(l.changed_at.unwrap_or(now).clamp(last_seen.min(now), now))
        };
        tx.execute(
            "UPDATE listings SET price = ?2, status = ?3, last_seen = ?4, told_price = ?5, ended_at = ?6,
                 told_gone = told_gone AND ?7 WHERE id = ?1",
            params![id, l.price as i64, l.status.code(), now, told as i64, ended_at, over(l.status.code())],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Alerts not yet sent: top-priority members' only, or the rest.
    pub fn waiting(&self, urgent: bool) -> Result<Vec<Alert>> {
        let now = jiff::Timestamp::now().as_second();
        let mut q = self.db.prepare(
            "SELECT a.id, a.was, a.price, l.currency, l.site, l.url, l.title, l.title_en, l.photo, l.artist, l.members, l.mark,
                 l.evidence, l.description, l.description_en, l.id, l.status
             FROM alerts a JOIN listings l ON l.id = a.listing WHERE a.sent IS NULL AND a.urgent = ? ORDER BY a.id",
        )?;
        let read = |r: &Row| {
            let (site, group, members): (String, String, String) = (r.get(4)?, r.get(9)?, r.get(10)?);
            let baseline = if members.is_empty() || members.contains(',') {
                None
            } else {
                Some(self.baseline(&site, &group, &members, r.get(15)?, now)?)
            };
            Ok(Alert {
                id: r.get(0)?,
                was: r.get::<_, Option<i64>>(1)?.map(|n| n as u64),
                price: r.get::<_, i64>(2)? as u64,
                currency: r.get(3)?,
                site,
                url: r.get(5)?,
                title: r.get(6)?,
                title_en: r.get(7)?,
                photo: r.get(8)?,
                group,
                members,
                mark: Mark::from_code(&r.get::<_, String>(11)?),
                evidence: r.get(12)?,
                description: r.get(13)?,
                description_en: r.get(14)?,
                baseline,
                over: [Status::Sold, Status::Delisted].into_iter().find(|s| r.get::<_, String>(16).is_ok_and(|code| code == s.code())),
            })
        };
        let alerts = q.query_map([urgent], read)?.collect();
        alerts
    }

    /// Past prices of one member's hand-signed polaroids on one site, leaving out the listing in question.
    /// Sites stay apart: their currencies and price levels differ.
    fn baseline(&self, site: &str, group: &str, member: &str, except: i64, now: i64) -> Result<Baseline> {
        let prices = |status: Status| -> Result<Vec<u64>> {
            self.db
                .prepare_cached(
                    "SELECT price FROM listings WHERE site = ? AND artist = ? AND members = ? AND mark = 'hand' AND status = ?
                         AND id != ? AND COALESCE(ended_at, listed_at, first_seen) > ?",
                )?
                .query_map(params![site, group, member, status.code(), except, now - PERIOD], |r| Ok(r.get::<_, i64>(0)? as u64))?
                .collect()
        };
        Ok(Baseline::new(prices(Status::Sold)?, prices(Status::Delisted)?))
    }

    /// The listing on a site that has gone unseen the longest, if that is too long, with its last price.
    /// One found or emailed within `new_for` seconds is looked for sooner.
    pub fn missing(&self, site: &str, now: i64, soon: i64, later: i64, new_for: i64) -> Result<Option<(String, u64)>> {
        let found = self
            .db
            .query_row(
                "SELECT id, site_id, price FROM listings l WHERE site = ?1 AND status NOT IN ('sold', 'delisted')
                     AND MAX(last_seen, checked) < ?2 - CASE WHEN first_seen > ?2 - ?5
                         OR EXISTS (SELECT 1 FROM alerts WHERE listing = l.id AND sent > ?2 - ?5) THEN ?3 ELSE ?4 END
                 ORDER BY MAX(last_seen, checked) LIMIT 1",
                params![site, now, soon, later, new_for],
                |r| Ok((r.get::<_, i64>(0)?, (r.get(1)?, r.get::<_, i64>(2)? as u64))),
            )
            .optional()?;
        let Some((id, found)) = found else { return Ok(None) };
        // Noted before the lookup, so that one which cannot be read does not hold up the others.
        self.db.execute("UPDATE listings SET checked = ? WHERE id = ?", [now, id])?;
        Ok(Some(found))
    }

    /// Listings the owner was emailed about that have since sold or been taken down, and not yet told so.
    pub fn gone(&self) -> Result<Vec<Gone>> {
        self.db
            .prepare(
                "SELECT l.id, l.status = 'sold', l.price, l.currency, l.site, l.url, COALESCE(NULLIF(l.title_en, ''), l.title),
                     l.artist, l.members, l.ended_at - MIN(a.sent)
                 FROM listings l JOIN alerts a ON a.listing = l.id AND a.sent IS NOT NULL
                 WHERE l.status IN ('sold', 'delisted') AND l.ended_at IS NOT NULL AND NOT l.told_gone
                 GROUP BY l.id ORDER BY l.top DESC, l.ended_at",
            )?
            .query_map([], |r| {
                Ok(Gone {
                    id: r.get(0)?,
                    sold: r.get(1)?,
                    price: r.get::<_, i64>(2)? as u64,
                    currency: r.get(3)?,
                    site: r.get(4)?,
                    url: r.get(5)?,
                    title: r.get(6)?,
                    group: r.get(7)?,
                    members: r.get(8)?,
                    after: r.get(9)?,
                })
            })?
            .collect()
    }

    pub fn mark_sent(&mut self, alerts: &[Alert], gone: &[Gone], now: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        for a in alerts {
            tx.execute("UPDATE alerts SET sent = ? WHERE id = ?", params![now, a.id])?;
            if a.over.is_some() {
                tx.execute("UPDATE listings SET told_gone = 1 WHERE id = (SELECT listing FROM alerts WHERE id = ?)", [a.id])?;
            }
        }
        for g in gone {
            tx.execute("UPDATE listings SET told_gone = 1 WHERE id = ?", [g.id])?;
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

    /// Listings held: hand-signed, printed, unclear. Then how many of them sold or were taken down.
    pub fn counts(&self) -> Result<(i64, i64, i64, i64, i64)> {
        self.db.query_row(
            "SELECT COUNT(*) FILTER (WHERE mark = 'hand'), COUNT(*) FILTER (WHERE mark = 'printed'),
                 COUNT(*) FILTER (WHERE mark = 'unclear'), COUNT(*) FILTER (WHERE status = 'sold'),
                 COUNT(*) FILTER (WHERE status = 'delisted') FROM listings",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(price: u64, status: Status) -> Listing {
        Listing { site: "Bunjang", id: "1".into(), url: "u".into(), title: "t".into(), title_en: "".into(), price, currency: "KRW", status, photo: "".into(), listed_at: None, changed_at: None }
    }

    fn see(s: &mut Store, l: &Listing, now: i64) -> bool {
        s.update(l.site, &l.id, l.state(), now).unwrap()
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
        assert!(!see(&mut s, &listing(1000, Status::OnSale), 1));
        s.add(&listing(1000, Status::OnSale), &facts(Mark::Hand, true), 1, false).unwrap();
        for price in [990, 975] {
            see(&mut s, &listing(price, Status::OnSale), 2);
        }
        assert!(drops(&s).is_empty());
        // Small steps add up, and the comparison is with the last price told.
        see(&mut s, &listing(960, Status::OnSale), 3);
        see(&mut s, &listing(950, Status::OnSale), 4);
        assert_eq!(drops(&s), [(Some(1000), 960)]);
        // Selling for less is not a chance to buy.
        see(&mut s, &listing(500, Status::Sold), 5);
        assert_eq!(drops(&s).len(), 1);
        let waiting = s.waiting(true).unwrap();
        s.mark_sent(&waiting, &[], 6).unwrap();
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
        see(&mut s, &listing(500, Status::OnSale), 2);
        assert!(drops(&s).is_empty());

        let mut s = Store::open(":memory:").unwrap();
        s.add(&listing(1000, Status::OnSale), &facts(Mark::Hand, false), 1, true).unwrap();
        assert!(drops(&s).is_empty());
        assert_eq!(s.waiting(false).unwrap().len(), 1);
    }

    #[test]
    fn records_when_a_listing_sold_or_went() {
        let mut s = Store::open(":memory:").unwrap();
        let ended = |s: &Store| s.db.query_row("SELECT ended_at FROM listings", [], |r| r.get::<_, Option<i64>>(0)).unwrap();
        s.add(&listing(1000, Status::OnSale), &facts(Mark::Hand, true), 100, true).unwrap();
        let waiting = s.waiting(true).unwrap();
        assert_eq!(waiting[0].over, None);
        s.mark_sent(&waiting, &[], 110).unwrap();
        assert!(s.gone().unwrap().is_empty());
        // A sale time from the site counts only if it lies between the last two looks.
        see(&mut s, &Listing { changed_at: Some(150), ..listing(1000, Status::Sold) }, 200);
        assert_eq!(ended(&s), Some(150));
        // Later changes to a sold listing do not move the sale.
        see(&mut s, &Listing { changed_at: Some(250), ..listing(1000, Status::Sold) }, 300);
        assert_eq!(ended(&s), Some(150));
        let gone = s.gone().unwrap();
        assert_eq!((gone.len(), gone[0].sold, gone[0].after), (1, true, 40));
        s.mark_sent(&[], &gone, 300).unwrap();
        assert!(s.gone().unwrap().is_empty());
        // The buyer backed out, and then the seller took it down.
        see(&mut s, &listing(1000, Status::OnSale), 400);
        assert_eq!(ended(&s), None);
        see(&mut s, &listing(1000, Status::Delisted), 500);
        let gone = s.gone().unwrap();
        assert_eq!((gone.len(), gone[0].sold, gone[0].after), (1, false, 390));
    }

    #[test]
    fn an_alert_says_when_it_is_too_late() {
        let mut s = Store::open(":memory:").unwrap();
        s.add(&listing(1000, Status::OnSale), &facts(Mark::Hand, false), 100, true).unwrap();
        see(&mut s, &listing(1000, Status::Sold), 200);
        let waiting = s.waiting(false).unwrap();
        assert_eq!(waiting[0].over, Some(Status::Sold));
        s.mark_sent(&waiting, &[], 300).unwrap();
        assert!(s.gone().unwrap().is_empty());
    }

    #[test]
    fn looks_for_missing_listings_once_each() {
        let mut s = Store::open(":memory:").unwrap();
        s.add(&listing(1000, Status::OnSale), &facts(Mark::Hand, true), 1000, false).unwrap();
        let missing = |s: &Store, now| s.missing("Bunjang", now, 10, 100, 500).unwrap();
        assert_eq!(missing(&s, 1005), None);
        assert_eq!(missing(&s, 1011), Some(("1".into(), 1000)));
        assert_eq!(missing(&s, 1012), None);
        // No longer new, so it waits longer.
        assert!(see(&mut s, &listing(1000, Status::OnSale), 2000));
        assert_eq!(missing(&s, 2050), None);
        assert!(missing(&s, 2101).is_some());
        see(&mut s, &listing(1000, Status::Sold), 2102);
        assert_eq!(missing(&s, 9000), None);
    }

    #[test]
    fn baseline_uses_like_for_like_sales() {
        let mut s = Store::open(":memory:").unwrap();
        let now = PERIOD * 3;
        let mut n = 0;
        let mut add = |s: &mut Store, l: Listing, f: Facts| {
            n += 1;
            s.add(&Listing { id: n.to_string(), ..l }, &f, now, false).unwrap();
        };
        let hand = || facts(Mark::Hand, true);
        add(&mut s, listing(10, Status::Sold), hand());
        add(&mut s, listing(30, Status::Sold), hand());
        add(&mut s, listing(50, Status::Delisted), hand());
        add(&mut s, listing(99, Status::OnSale), hand());
        add(&mut s, listing(99, Status::Sold), facts(Mark::Printed, true));
        add(&mut s, listing(99, Status::Sold), Facts { members: vec!["Jihyo", "Sana"], ..hand() });
        add(&mut s, Listing { site: "Mercari Japan", ..listing(99, Status::Sold) }, hand());
        add(&mut s, Listing { changed_at: Some(now - PERIOD - 1), ..listing(99, Status::Sold) }, hand());
        let b = |except| s.baseline("Bunjang", "TWICE", "Jihyo", except, now).unwrap();
        assert_eq!((b(0).sales, b(0).middle, b(0).taken_down), (2, 20, 1));
        assert_eq!(b(1).sales, 1);
    }

    #[test]
    fn takes_over_an_older_database() {
        let path = std::env::temp_dir().join(format!("pocketwatch-test-{}.db", std::process::id()));
        let path = path.to_str().unwrap();
        let mut s = Store::open(path).unwrap();
        for (id, site) in [("1", "Mercari Japan"), ("2", "Mercari Japan"), ("3", "Bunjang")] {
            s.add(&Listing { id: id.into(), site, ..listing(1, Status::Reserved) }, &facts(Mark::Hand, true), 5, false).unwrap();
        }
        // Undo what 0.4 added.
        s.db.execute_batch(
            "ALTER TABLE listings RENAME COLUMN ended_at TO sold_seen;
             ALTER TABLE listings DROP COLUMN checked; ALTER TABLE listings DROP COLUMN told_gone;
             UPDATE listings SET sold_seen = CAST(site_id AS INTEGER) * 5;",
        )
        .unwrap();
        drop(s);
        drop(Store::open(path).unwrap());
        let s = Store::open(path).unwrap();
        let rows: Vec<(String, Option<i64>)> =
            s.db.prepare("SELECT status, ended_at FROM listings ORDER BY id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(rows, [("sold".into(), None), ("sold".into(), Some(10)), ("reserved".into(), Some(15))]);
        drop(s);
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{path}{end}"));
        }
    }
}
