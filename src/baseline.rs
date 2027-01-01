//! What a member's hand-signed polaroids usually sell for, and how an asking price compares.

/// Fewer sales than this say too little to judge a price by.
pub const ENOUGH: usize = 5;
/// Sales older than this no longer count.
pub const PERIOD: i64 = 365 * 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq)]
pub struct Baseline {
    /// How many sold.
    pub sales: usize,
    /// A quarter of them sold for less than `low`, half for less than `middle`, three quarters for less than `high`.
    pub low: u64,
    pub middle: u64,
    pub high: u64,
    /// How many were taken down without being marked sold, and the middle of their last asking prices.
    /// The seller may have sold elsewhere or given up, so these never count towards the usual price.
    pub taken_down: usize,
    pub taken_down_middle: u64,
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    TooFewSales,
    Suspicious,
    Good,
    Typical,
    High,
}

impl Baseline {
    pub fn new(mut sold: Vec<u64>, mut taken_down: Vec<u64>) -> Self {
        sold.sort_unstable();
        taken_down.sort_unstable();
        Self {
            sales: sold.len(),
            low: point(&sold, 1),
            middle: point(&sold, 2),
            high: point(&sold, 3),
            taken_down: taken_down.len(),
            taken_down_middle: point(&taken_down, 2),
        }
    }

    pub fn verdict(&self, price: u64) -> Verdict {
        if self.sales < ENOUGH {
            Verdict::TooFewSales
        } else if price * 10 < self.middle * 4 {
            Verdict::Suspicious
        } else if price <= self.low {
            Verdict::Good
        } else if price <= self.high {
            Verdict::Typical
        } else {
            Verdict::High
        }
    }
}

/// The price `quarters` quarters of the way up a sorted list, between two neighbours if need be.
fn point(sorted: &[u64], quarters: usize) -> u64 {
    let Some(last) = sorted.len().checked_sub(1) else { return 0 };
    let (at, part) = (last * quarters / 4, (last * quarters % 4) as u64);
    let (below, above) = (sorted[at], sorted[(at + 1).min(last)]);
    below + (above - below) * part / 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judges_a_price_against_past_sales() {
        // One joke price must not move the result.
        let b = Baseline::new(vec![50, 30, 20, 40, 100_000], vec![70]);
        assert_eq!((b.low, b.middle, b.high, b.taken_down_middle), (30, 40, 50, 70));
        let verdicts = [15, 16, 30, 31, 50, 51].map(|p| b.verdict(p));
        use Verdict::*;
        assert_eq!(verdicts, [Suspicious, Good, Good, Typical, Typical, High]);
        assert_eq!(Baseline::new(vec![1, 2, 3, 4], vec![]).verdict(1), TooFewSales);
        assert_eq!(Baseline::new(vec![10, 20], vec![]).middle, 15);
        assert_eq!(Baseline::new(vec![], vec![]).middle, 0);
    }
}
