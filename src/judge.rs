//! Decides from the seller's own words whether a polaroid is signed by hand or printed.
//! Works on the original Japanese or Korean, so a poor translation cannot change the result.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    Hand,
    Printed,
    Unclear,
}

impl Mark {
    pub fn code(self) -> &'static str {
        match self {
            Mark::Hand => "hand",
            Mark::Printed => "printed",
            Mark::Unclear => "unclear",
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code {
            "hand" => Mark::Hand,
            "printed" => Mark::Printed,
            _ => Mark::Unclear,
        }
    }
}

const PRINTED: &[&str] = &[
    "プリントサイン", "サインプリント", "サインはプリント", "サインは印刷", "印刷", "複製", "デジタルサイン", "レプリカ",
    "チェキ風", "ポラ風", "ポラロイド風", "인쇄", "프린팅", "프린트", "복제", "레플리카", "비공굿", "printed", "replica",
];
/// These describe the item only when they are in the title; in a description they may be packaging or tags.
const PRINTED_TITLE: &[&str] = &["シール", "ステッカー", "サインカード", "스티커"];
const HAND: &[&str] = &["直筆", "친필", "hand signed", "hand-signed", "handwritten"];
/// Winning one in a draw suggests a real signature, but a printed word outweighs it.
const LIKELY_HAND: &[&str] = &["当選", "自引き", "抽選", "당첨", "추첨"];
/// Following words that turn "printed" into "not printed", and "hand-signed" into its opposite.
const NOT: &[&str] = &["ではな", "ではあり", "じゃな", "じゃあり", "아님", "아닌", "아닙", "아니"];
/// Following words that mean copying is being prevented, as in "blurred to prevent copies".
const PREVENT: &[&str] = &["防止", "방지"];
/// Signing events, which say nothing about the item itself.
const EVENTS: &[&str] = &["サイン会", "사인회", "싸인회", "팬사인", "팬싸"];

fn clean(text: &str) -> String {
    EVENTS.iter().fold(text.to_lowercase(), |t, e| t.replace(e, " "))
}

/// Whether a title offers a signed polaroid of any kind, genuine or not.
pub fn is_signed_polaroid(title: &str) -> bool {
    let t = clean(title);
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    has(&["サイン", "싸인", "사인", "친필", "싸폴", "signed", "autograph"]) && has(&["ポラ", "チェキ", "폴라", "싸폴", "polaroid"])
}

fn followed_by(text: &str, end: usize, words: &[&str]) -> bool {
    let next: String = text[end..].chars().take(8).collect();
    words.iter().any(|w| next.contains(w))
}

/// The words found, leaving out any that the seller negates.
fn found(text: &str, words: &[&'static str]) -> Vec<&'static str> {
    let counts = |end| !followed_by(text, end, NOT) && !followed_by(text, end, PREVENT);
    words.iter().filter(|w| text.match_indices(**w).any(|(at, _)| counts(at + w.len()))).copied().collect()
}

/// The mark, and the seller's words that decided it.
pub fn judge(title: &str, description: &str) -> (Mark, Vec<&'static str>) {
    let title = clean(title);
    let all = format!("{title}\n{}", clean(description));
    // "Not hand-signed", often said only in the description, settles it.
    if HAND.iter().any(|w| all.match_indices(w).any(|(at, _)| followed_by(&all, at + w.len(), NOT))) {
        return (Mark::Printed, vec!["seller says not hand-signed"]);
    }
    let mut printed = found(&all, PRINTED);
    printed.extend(found(&title, PRINTED_TITLE));
    let hand = found(&all, HAND);
    match (printed.is_empty(), hand.is_empty()) {
        (false, true) => (Mark::Printed, printed),
        (true, false) => (Mark::Hand, hand),
        (false, false) => (Mark::Unclear, [hand, printed].concat()),
        (true, true) => {
            let likely = found(&all, LIKELY_HAND);
            if likely.is_empty() { (Mark::Unclear, vec![]) } else { (Mark::Hand, likely) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_filter() {
        assert!(is_signed_polaroid("TWICE ジヒョ 直筆サイン入り ソロポラ"));
        assert!(is_signed_polaroid("트와이스 지효 친필 사인 폴라로이드 양도"));
        assert!(!is_signed_polaroid("TWICE yizhiyu 上海サイン会当選者限定ポラ風トレカ ジヒョ"));
        assert!(!is_signed_polaroid("트와이스 지효 팬싸 폴라"));
    }

    #[test]
    fn hand_signed() {
        assert_eq!(judge("TWICE ジヒョ 直筆サイン入り チェキ", "").0, Mark::Hand);
        assert_eq!(judge("트와이스 지효 친필 사인 폴라로이드", "").0, Mark::Hand);
        assert_eq!(judge("TWICE ジヒョ サイン入りチェキ", "タワレコで当選したものです").0, Mark::Hand);
        assert_eq!(judge("TWICE ジヒョ 直筆サイン入りチェキ", "印刷ではありません").0, Mark::Hand);
    }

    #[test]
    fn printed() {
        assert_eq!(judge("プリントサイン入りポラ", "").0, Mark::Printed);
        assert_eq!(judge("장원영 인쇄싸폴 양도", "").0, Mark::Printed);
        assert_eq!(judge("TWICE　ジヒョ　サイン入りポラロイド写真シール", "").0, Mark::Printed);
        // Sold for ¥35,000: only the description gives it away.
        assert_eq!(judge("【当選品】TWICE ジヒョ サイン入りチェキ", "当選品のチェキ風フォトカードです").0, Mark::Printed);
    }

    #[test]
    fn what_the_seller_rules_out() {
        assert_eq!(judge("TWICE ツウィ ポラロイド サイン入り", "直筆ではありません").0, Mark::Printed);
        assert_eq!(judge("TWICE ダヒョン 直筆サイン入りチェキ", "複製防止のため一部モザイク").0, Mark::Hand);
        assert_eq!(judge("루다 싸인폴라로이드", "키트에 추첨으로 들어있던").0, Mark::Hand);
    }

    #[test]
    fn unclear() {
        assert_eq!(judge("트와이스 지효 싸인 폴라 싸폴", "").0, Mark::Unclear);
        assert_eq!(judge("直筆サイン チェキ", "チェキ風カードです").0, Mark::Unclear);
    }
}
