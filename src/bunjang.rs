//! Bunjang search, read from the public search pages of its Global site.
//!
//! The Korean site's data feed (api.bunjang.co.kr) asks general crawlers to stay away in its
//! robots.txt, so it is not used. The Global pages permit reading and carry the original
//! Korean title, price in won, status and listing date.
use crate::{Listing, Status};
use serde_json::Value;
use std::collections::HashSet;

const SEARCH_URL: &str = "https://globalbunjang.com/search";
const CHUNK: &str = "self.__next_f.push([1,";

pub fn search(agent: &ureq::Agent, keyword: &str) -> Result<Vec<Listing>, String> {
    let response = agent
        .get(SEARCH_URL)
        .query("q", keyword)
        .query("sort", "latest")
        .query("soldout", "include")
        .call();
    parse(&crate::read_text(response)?)
}

/// The page delivers its data as a series of JSON strings that join into one text.
fn page_data(html: &str) -> String {
    html.split(CHUNK)
        .skip(1)
        .filter_map(|part| serde_json::Deserializer::from_str(part).into_iter::<String>().next()?.ok())
        .collect()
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
        .filter_map(|(at, _)| serde_json::Deserializer::from_str(&data[at..]).into_iter::<Value>().next()?.ok())
        .filter_map(|i| {
            let id = crate::number(&i["pid"])?.to_string();
            Some(Listing {
                url: format!("https://globalbunjang.com/product/{id}"),
                title: i["name"].as_str()?.to_string(),
                price: crate::number(&i["price"])?,
                currency: "KRW",
                photo: i["productImage"].as_str().map(|u| u.replace("{res}", "840")),
                status: match i["status"].as_str() {
                    Some("SELLING") => Status::OnSale,
                    Some("RESERVED") => Status::Reserved,
                    Some("SOLD_OUT" | "SOLD") => Status::Sold,
                    _ => Status::Unknown,
                },
                id,
            })
        })
        .filter(|l| seen.insert(l.id.clone()))
        .collect())
}
