//! Step 1: check that Mercari Japan and Bunjang listings can be read from this machine.
mod bunjang;
mod mercari;

use serde_json::Value;
use std::{process::ExitCode, thread::sleep, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    OnSale,
    Reserved,
    Sold,
    Unknown,
}

#[derive(Debug)]
pub struct Listing {
    pub id: String,
    pub title: String,
    pub price: u64,
    pub currency: &'static str,
    pub status: Status,
    pub photo: Option<String>,
    pub url: String,
}

/// Both sites send some numbers as text.
pub fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.trim().parse().ok())
}

pub fn read_text(response: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<String, String> {
    let mut response = response.map_err(|e| format!("request failed: {e}"))?;
    let code = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(|e| format!("could not read reply: {e}"))?;
    let start: String = text.chars().take(200).collect();
    if code != 200 {
        return Err(format!("HTTP {code}: {start}"));
    }
    Ok(text)
}

pub fn read_json(response: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, String> {
    serde_json::from_str(&read_text(response)?).map_err(|e| format!("reply was not JSON: {e}"))
}

/// Judges by title alone whether a listing is a hand-signed Jihyo polaroid.
fn looks_signed(title: &str) -> bool {
    let mut t = title.to_lowercase();
    // "Fansign event" and "printed autograph" mention signing without the item being signed.
    for misleading in ["サイン会", "プリントサイン", "印刷サイン", "사인회", "싸인회"] {
        t = t.replace(misleading, "");
    }
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    has(&["ジヒョ", "지효", "jihyo"])
        && !has(&["ジヒョン", "지효진"])
        && has(&["サイン", "싸인", "사인", "친필", "싸폴", "signed", "autograph"])
        && has(&["ポラ", "チェキ", "폴라", "싸폴", "polaroid"])
}

fn report(label: &str, result: Result<Vec<Listing>, String>) -> bool {
    println!("\n== {label}");
    match result {
        Err(e) => {
            println!("   FAILED: {e}");
            false
        }
        Ok(found) => {
            let count = |s| found.iter().filter(|l| l.status == s).count();
            println!(
                "   {} listings: {} on sale, {} reserved, {} sold, {} unknown; {} with a photo",
                found.len(),
                count(Status::OnSale),
                count(Status::Reserved),
                count(Status::Sold),
                count(Status::Unknown),
                found.iter().filter(|l| l.photo.is_some()).count()
            );
            let signed: Vec<_> = found.iter().filter(|l| looks_signed(&l.title)).collect();
            println!("   {} look like signed Jihyo polaroids", signed.len());
            for l in signed.iter().take(8) {
                println!("   [{:?}] {} {}  {}\n      {}", l.status, l.price, l.currency, l.title, l.url);
                if let Some(photo) = &l.photo {
                    println!("      photo: {photo}");
                }
            }
            !found.is_empty()
        }
    }
}

fn main() -> ExitCode {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(concat!("pocketwatch/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let pause = || sleep(Duration::from_secs(3));
    let mercari = mercari::Client::new();
    let (mut mercari_ok, mut bunjang_ok) = (false, false);

    for keyword in ["ジヒョ サイン ポラ", "ジヒョ サイン チェキ"] {
        for sold in [false, true] {
            let state = if sold { "sold" } else { "on sale" };
            mercari_ok |= report(&format!("Mercari Japan, {state}: {keyword}"), mercari.search(&agent, keyword, sold));
            pause();
        }
    }
    for keyword in ["지효 폴라로이드", "지효 싸인 폴라", "지효 사인 폴라", "지효 싸폴"] {
        bunjang_ok |= report(&format!("Bunjang: {keyword}"), bunjang::search(&agent, keyword));
        pause();
    }

    let word = |ok| if ok { "PASS" } else { "FAIL" };
    println!("\nMercari Japan: {}\nBunjang: {}", word(mercari_ok), word(bunjang_ok));
    if mercari_ok && bunjang_ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_mercari_listing() {
        let v = json!({"items": [{"id": "m1", "name": "a", "price": "5000", "status": "ITEM_STATUS_TRADING", "thumbnails": ["p"]}]});
        let l = mercari::parse(&v).unwrap();
        assert_eq!((l[0].price, l[0].status), (5000, Status::Reserved));
    }

    #[test]
    fn reads_bunjang_listing_split_across_chunks() {
        let html = r#"<script>self.__next_f.push([1,"{\"totalElements\":1,\"data\":[{\"pid\":7,\"name\":\"지효\",\"pri"])</script><script>self.__next_f.push([1,"ce\":70000,\"status\":\"SOLD_OUT\",\"productImage\":\"x_w{res}.jpg\"}]}"])</script>"#;
        let l = bunjang::parse(html).unwrap();
        assert_eq!((l.len(), l[0].price, l[0].status), (1, 70000, Status::Sold));
        assert_eq!(l[0].photo.as_deref(), Some("x_w840.jpg"));
    }

    #[test]
    fn tells_signed_from_printed_or_event_items() {
        assert!(looks_signed("TWICE ジヒョ 直筆サイン入り ソロポラ"));
        assert!(looks_signed("트와이스 지효 친필 사인 폴라로이드 양도"));
        assert!(!looks_signed("TWICE yizhiyu 上海サイン会当選者限定ポラ風トレカ ジヒョ"));
        assert!(!looks_signed("プリントサイン入りポラ６点(TWICE/ジヒョ)"));
        assert!(!looks_signed("パク・ジヒョン俳優 サイン入りチェキ"));
    }

    #[test]
    fn unexpected_reply_is_an_error() {
        assert!(mercari::parse(&json!({})).is_err());
        assert!(bunjang::parse("<html></html>").is_err());
    }
}
