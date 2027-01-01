//! What a price in yen or won comes to in Australian dollars with the usual ways of paying.
//!
//! No bank or card network offers its purchase rates to programs, so each cost is the European Central
//! Bank's daily market rate plus the fee that the provider publishes.
use crate::web::read_text;

const SOURCE: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";
/// Rates come out on working days only, so a long holiday must not hide them. Older than this misleads.
const TOO_OLD: i64 = 10 * 24 * 60 * 60;

/// How many yen and won one Australian dollar buys at the market rate.
#[derive(Debug, Clone, PartialEq)]
pub struct Rates {
    /// The day the rates are for, such as 2026-12-31.
    pub day: jiff::civil::Date,
    jpy: f64,
    krw: f64,
    /// CommBank's fee in percent. It depends on the card.
    commbank_fee: f64,
}

pub struct Cost {
    pub name: &'static str,
    /// In whole Australian dollars.
    pub dollars: u64,
}

/// Other ways of paying, with their fees in percent for yen and for won. Checked 2027-01-01.
const OTHERS: [(&str, f64, f64); 4] = [
    ("PayPal", 4.0, 4.0),
    ("Wise", 0.63, 0.84),
    ("Revolut", 0.0, 0.0),
    ("ING or Up", 0.0, 0.0),
];

impl Rates {
    pub fn fetch(agent: &ureq::Agent) -> Result<String, String> {
        let text = read_text(agent.get(SOURCE).call())?;
        // Only a reply that can be used replaces the one held.
        Self::read(&text, 0.0).ok_or("the reply held no rates")?;
        Ok(text)
    }

    /// Reads the bank's file, which gives what one euro buys.
    pub fn read(xml: &str, commbank_fee: f64) -> Option<Self> {
        let xml = xml.replace('"', "'");
        let after = |start: &str| xml.split_once(start)?.1.split_once('\'').map(|(value, _)| value.to_string());
        let rate = |currency: &str| {
            let n: f64 = after(&format!("currency='{currency}' rate='"))?.parse().ok()?;
            (n.is_finite() && n > 0.0).then_some(n)
        };
        let aud = rate("AUD")?;
        Some(Self { day: after("time='")?.parse().ok()?, jpy: rate("JPY")? / aud, krw: rate("KRW")? / aud, commbank_fee })
    }

    pub fn is_usable(&self, now: i64) -> bool {
        jiff::tz::TimeZone::UTC.to_timestamp(self.day.at(0, 0, 0, 0)).is_ok_and(|d| now - d.as_second() < TOO_OLD)
    }

    fn market(&self, amount: u64, currency: &str) -> Option<f64> {
        match currency {
            "JPY" => Some(amount as f64 / self.jpy),
            "KRW" => Some(amount as f64 / self.krw),
            _ => None,
        }
    }

    /// The cost on a CommBank card, in whole Australian dollars.
    pub fn commbank(&self, amount: u64, currency: &str) -> Option<u64> {
        self.market(amount, currency).map(|m| with_fee(m, self.commbank_fee))
    }

    /// The cost with each way of paying, CommBank first.
    pub fn costs(&self, amount: u64, currency: &str) -> Vec<Cost> {
        let Some(market) = self.market(amount, currency) else { return vec![] };
        let others = OTHERS.iter().map(|&(name, yen, won)| Cost { name, dollars: with_fee(market, if currency == "KRW" { won } else { yen }) });
        std::iter::once(Cost { name: "CommBank", dollars: with_fee(market, self.commbank_fee) }).chain(others).collect()
    }

    /// Says where the amounts come from, for the foot of an email.
    pub fn explain(&self) -> String {
        format!(
            "A$ amounts are estimates in Australian dollars, before postage and service charges: the European Central Bank's \
             market rate for {} plus each provider's fee. Fees used: CommBank {}%, PayPal 4%, Wise 0.63% for yen and 0.84% for won, \
             Revolut none (1% at weekends or beyond A$2,000 a month), ING or Up none (ING has monthly conditions). \
             If the shop converts the price itself, its own rate applies instead.",
            self.day.strftime("%-d %B %Y"),
            self.commbank_fee
        )
    }
}

fn with_fee(market: f64, percent: f64) -> u64 {
    (market * (1.0 + percent / 100.0)).round() as u64
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// One dollar buys 100 yen or 900 won.
    pub const XML: &str = "<Cube><Cube time='2026-12-31'><Cube currency='USD' rate='1.1'/><Cube currency='JPY' rate='200'/>\
        <Cube currency='AUD' rate='2.0'/><Cube currency='KRW' rate='1800.0'/></Cube></Cube>";

    #[test]
    fn works_out_australian_dollars() {
        let r = Rates::read(XML, 3.5).unwrap();
        assert_eq!((r.commbank(100_000, "JPY"), r.commbank(900_000, "KRW"), r.commbank(1, "USD")), (Some(1035), Some(1035), None));
        let costs: Vec<_> = r.costs(900_000, "KRW").iter().map(|c| (c.name, c.dollars)).collect();
        assert_eq!(costs, [("CommBank", 1035), ("PayPal", 1040), ("Wise", 1008), ("Revolut", 1000), ("ING or Up", 1000)]);
        assert_eq!(r.costs(100_000, "JPY")[2].dollars, 1006);
        assert!(r.explain().contains("31 December 2026") && r.explain().contains("CommBank 3.5%"));
    }

    #[test]
    fn refuses_bad_and_old_rates() {
        assert!(Rates::read(&XML.replace("AUD", "XXX"), 3.5).is_none());
        assert!(Rates::read(&XML.replace("'2.0'", "'0'"), 3.5).is_none());
        assert!(Rates::read("<html>", 3.5).is_none());
        assert!(Rates::read(&XML.replace('\'', "\""), 3.5).is_some());
        let r = Rates::read(XML, 3.5).unwrap();
        let day = 1_798_675_200; // 2026-12-31
        assert!(r.is_usable(day + 9 * 86400) && !r.is_usable(day + 11 * 86400));
    }
}
