//! Bunjang, read from the public pages of its Global site.
//!
//! The Korean site's data feed (api.bunjang.co.kr) asks general crawlers to stay away in its
//! robots.txt, so it is not used. The Global pages permit reading and carry both the original
//! Korean and an English translation, the price in won, the status and the listing date.
use crate::web::{number, pause, read_text};
use crate::{Listing, State, Status};
use serde_json::Value;
use std::collections::HashSet;

const SEARCH_URL: &str = "https://globalbunjang.com/search";
const PRODUCT_URL: &str = "https://globalbunjang.com/product/";
const CHUNK: &str = "self.__next_f.push([1,";

pub fn search(agent: &ureq::Agent, keyword: &str) -> Result<Vec<Listing>, String> {
    pause();
    let response = agent
        .get(SEARCH_URL)
        .query("q", keyword)
        .query("sort", "latest")
        .query("soldout", "include")
        .call();
    parse(&read_text(response)?)
}

/// The seller's description, original and English.
pub fn description(agent: &ureq::Agent, id: &str) -> Result<(String, String), String> {
    pause();
    parse_description(&read_text(agent.get(format!("{PRODUCT_URL}{id}")).call())?)
}

/// How a listing stands now.
pub fn state(agent: &ureq::Agent, id: &str) -> Result<State, String> {
    pause();
    parse_state(&read_text(agent.get(format!("{PRODUCT_URL}{id}")).call())?)
}

fn status(code: Option<&str>) -> Status {
    match code {
        Some("SELLING") => Status::OnSale,
        Some("RESERVED") => Status::Reserved,
        Some("SOLD_OUT" | "SOLD") => Status::Sold,
        _ => Status::Unknown,
    }
}

/// The page delivers its data as a series of JSON strings that join into one text.
fn page_data(html: &str) -> String {
    html.split(CHUNK)
        .skip(1)
        .filter_map(|part| serde_json::Deserializer::from_str(part).into_iter::<String>().next()?.ok())
        .collect()
}

/// Reads the JSON value that starts at the front of `text`.
fn leading<T: serde::de::DeserializeOwned>(text: &str) -> Option<T> {
    serde_json::Deserializer::from_str(text).into_iter::<T>().next()?.ok()
}

const ENGLISH: &str = "\"descriptionGlobal\":";

fn parse_state(html: &str) -> Result<State, String> {
    let data = page_data(html);
    // The English description opens the main item's details. Similar items elsewhere on the page have none.
    let details = &data[data.find(ENGLISH).ok_or("page has no description section")?..];
    let field = |name: &str| {
        let name = format!("\"{name}\":");
        leading::<Value>(&details[details.find(&name)? + name.len()..])
    };
    Ok(State {
        price: field("price").as_ref().and_then(number).ok_or("page has no price")?,
        status: status(field("saleStatus").ok_or("page has no sale status")?.as_str()),
        changed_at: None,
    })
}

fn parse_description(html: &str) -> Result<(String, String), String> {
    const ORIGINAL: &str = "\"description\":";
    let data = page_data(html);
    let at = data.find(ENGLISH).ok_or("page has no description section")?;
    let english = leading::<Option<String>>(&data[at + ENGLISH.len()..]).flatten().unwrap_or_default();
    let original = data[..at]
        .rfind(ORIGINAL)
        .and_then(|o| leading::<Option<String>>(&data[o + ORIGINAL.len()..]).flatten())
        .unwrap_or_default();
    Ok((original, english))
}

pub fn parse(html: &str) -> Result<Vec<Listing>, String> {
    let data = page_data(html);
    // Distinguishes a search with no matches from a page whose layout has changed.
    if !data.contains("\"totalElements\":") {
        return Err("page has no search results section".into());
    }
    let mut seen = HashSet::new();
    Ok(data
        .match_indices("{\"pid\":")
        .filter_map(|(at, _)| leading::<Value>(&data[at..]))
        .filter_map(|i| {
            let id = number(&i["pid"])?.to_string();
            Some(Listing {
                site: "Bunjang",
                url: format!("{PRODUCT_URL}{id}"),
                title: i["name"].as_str()?.to_string(),
                title_en: i["nameGlobal"].as_str().unwrap_or_default().to_string(),
                price: number(&i["price"])?,
                currency: "KRW",
                photo: i["productImage"].as_str().unwrap_or_default().replace("{res}", "840"),
                status: status(i["status"].as_str()),
                // Given in UTC without saying so; photo timestamps confirm it.
                listed_at: i["createdAt"].as_str().and_then(|t| Some(format!("{t}Z").parse::<jiff::Timestamp>().ok()?.as_second())),
                changed_at: None,
                id,
            })
        })
        .filter(|l| seen.insert(l.id.clone()))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(chunks: &[&str]) -> String {
        chunks.iter().map(|c| format!("<script>{CHUNK}{}])</script>", serde_json::to_string(c).unwrap())).collect()
    }

    #[test]
    fn reads_a_listing_split_across_chunks() {
        let l = parse(&page(&[
            r#"{"totalElements":1,"data":[{"pid":7,"name":"지효","nameGlobal":"Jihyo","pri"#,
            r#"ce":70000,"status":"SOLD_OUT","productImage":"x_w{res}.jpg","createdAt":"2026-11-14T17:22:05"}]}"#,
        ]))
        .unwrap();
        assert_eq!((l.len(), l[0].price, l[0].status), (1, 70000, Status::Sold));
        assert_eq!((l[0].photo.as_str(), l[0].title_en.as_str()), ("x_w840.jpg", "Jihyo"));
        assert_eq!(l[0].listed_at, Some(1794676925));
    }

    #[test]
    fn reads_both_descriptions() {
        let html = page(&[r#"{"description":"Other"},{"description":"친필\n싸인","x":1,"descriptionGlobal":"Hand signed"}"#]);
        assert_eq!(parse_description(&html).unwrap(), ("친필\n싸인".into(), "Hand signed".into()));
    }

    #[test]
    fn reads_how_a_listing_stands() {
        let html = page(&[r#"{"price":1,"saleStatus":"SELLING"},{"descriptionGlobal":"says \"price\":5","price":800000,"saleStatus":"SOLD_OUT"}"#]);
        assert_eq!(parse_state(&html).unwrap(), State { price: 800000, status: Status::Sold, changed_at: None });
        assert!(parse_state("<html></html>").is_err());
    }

    #[test]
    fn a_changed_page_is_an_error() {
        assert!(parse("<html></html>").is_err());
        assert!(parse_description("<html></html>").is_err());
    }
}
