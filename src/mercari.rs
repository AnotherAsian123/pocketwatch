//! Mercari Japan search, using the same request its website makes.
use crate::web::{number, read_json};
use crate::{Listing, State, Status};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use p256::ecdsa::{signature::Signer, Signature, SigningKey};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const ITEM_URL: &str = "https://api.mercari.jp/items/get";
const SHOP_URL: &str = "https://jp.mercari.com/shops/product/";
const SEARCH_URL: &str = "https://api.mercari.jp/v2/entities:search";

pub struct Client {
    key: SigningKey,
    session: String,
}

impl Client {
    pub fn new() -> Self {
        Self {
            key: SigningKey::random(&mut rand_core::OsRng),
            session: Uuid::new_v4().simple().to_string(),
        }
    }

    /// The site expects each request to carry a token signed by a key the client generates.
    fn token(&self, method: &str, url: &str) -> String {
        let point = self.key.verifying_key().to_encoded_point(false);
        let header = json!({
            "typ": "dpop+jwt", "alg": "ES256",
            "jwk": {
                "crv": "P-256", "kty": "EC",
                "x": B64.encode(point.x().expect("uncompressed point")),
                "y": B64.encode(point.y().expect("uncompressed point")),
            }
        });
        let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock before 1970").as_secs();
        let payload = json!({"iat": now, "jti": Uuid::new_v4().to_string(), "htu": url, "htm": method});
        let signed = format!("{}.{}", B64.encode(header.to_string()), B64.encode(payload.to_string()));
        let signature: Signature = self.key.sign(signed.as_bytes());
        format!("{signed}.{}", B64.encode(signature.to_bytes()))
    }

    /// Newest first, 120 to a page, reading at most `max_pages`.
    pub fn search(&self, agent: &ureq::Agent, keyword: &str, sold: bool, max_pages: u32) -> Result<Vec<Listing>, String> {
        let status = if sold { json!(["STATUS_SOLD_OUT", "STATUS_TRADING"]) } else { json!(["STATUS_ON_SALE"]) };
        let (mut page, mut found) = (String::new(), vec![]);
        for _ in 0..max_pages {
            let body = json!({
                "userId": "",
                "pageSize": 120,
                "pageToken": page,
                "searchSessionId": self.session,
                "indexRouting": "INDEX_ROUTING_UNSPECIFIED",
                "searchCondition": {
                    "keyword": keyword, "excludeKeyword": "",
                    "sort": "SORT_CREATED_TIME", "order": "ORDER_DESC", "status": status,
                },
                "withAuction": true,
                "defaultDatasets": ["DATASET_TYPE_MERCARI", "DATASET_TYPE_BEYOND"],
            });
            crate::web::pause();
            let response = agent
                .post(SEARCH_URL)
                .header("DPoP", self.token("POST", SEARCH_URL))
                .header("X-Platform", "web")
                .send_json(&body);
            let reply = read_json(response)?;
            found.extend(parse(&reply)?);
            page = reply["meta"]["nextPageToken"].as_str().unwrap_or_default().to_string();
            if page.is_empty() {
                break;
            }
        }
        Ok(found)
    }

    /// The seller's description. Business listings ("Mercari Shops") have none available here.
    pub fn description(&self, agent: &ureq::Agent, id: &str) -> Result<String, String> {
        if !is_personal(id) {
            return Ok(String::new());
        }
        let reply = self.item(agent, id)?;
        Ok(reply["data"]["description"].as_str().ok_or("item has no description")?.to_string())
    }

    /// How a listing stands now. A business listing's page shows only whether it still exists,
    /// so that gives nothing more; its sale is seen by searching sold listings.
    pub fn state(&self, agent: &ureq::Agent, id: &str) -> Result<Option<State>, String> {
        if is_personal(id) {
            return parse_state(&self.item(agent, id)?).map(Some);
        }
        crate::web::pause();
        crate::web::read_text(agent.get(format!("{SHOP_URL}{id}")).call()).map(|_| None)
    }

    fn item(&self, agent: &ureq::Agent, id: &str) -> Result<Value, String> {
        crate::web::pause();
        let response = agent
            .get(ITEM_URL)
            .query("id", id)
            .header("DPoP", self.token("GET", ITEM_URL))
            .header("X-Platform", "web")
            .call();
        read_json(response)
    }
}

fn parse_state(reply: &Value) -> Result<State, String> {
    let item = &reply["data"];
    Ok(State {
        price: number(&item["price"]).ok_or("item has no price")?,
        status: match item["status"].as_str().ok_or("item has no status")? {
            "on_sale" => Status::OnSale,
            "trading" | "sold_out" => Status::Sold,
            // Paused or withdrawn by the seller, so nobody can buy it.
            "stop" | "cancel" => Status::Delisted,
            _ => Status::Unknown,
        },
        changed_at: number(&item["updated"]).map(|n| n as i64),
    })
}

/// Personal listings are "m" and digits; business ones are a longer mixed code.
fn is_personal(id: &str) -> bool {
    id.strip_prefix('m').is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
}

pub fn parse(v: &Value) -> Result<Vec<Listing>, String> {
    let items = v["items"].as_array().ok_or("reply has no `items` list")?;
    Ok(items
        .iter()
        .filter_map(|i| {
            let id = i["id"].as_str()?.to_string();
            Some(Listing {
                site: "Mercari Japan",
                url: if is_personal(&id) {
                    format!("https://jp.mercari.com/item/{id}")
                } else {
                    format!("{SHOP_URL}{id}")
                },
                title: i["name"].as_str()?.to_string(),
                title_en: String::new(),
                price: number(&i["price"])?,
                currency: "JPY",
                photo: i["thumbnails"][0].as_str().unwrap_or_default().to_string(),
                status: match i["status"].as_str() {
                    Some("ITEM_STATUS_ON_SALE") => Status::OnSale,
                    // "Trading" is bought and paid for, and waiting to arrive.
                    Some("ITEM_STATUS_TRADING" | "ITEM_STATUS_SOLD_OUT") => Status::Sold,
                    _ => Status::Unknown,
                },
                listed_at: number(&i["created"]).map(|n| n as i64),
                changed_at: number(&i["updated"]).map(|n| n as i64),
                id,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_how_an_item_stands() {
        let state = |status: &str| parse_state(&json!({"data": {"price": 5000, "status": status, "updated": 9}})).unwrap();
        assert_eq!(state("trading"), State { price: 5000, status: Status::Sold, changed_at: Some(9) });
        assert_eq!((state("on_sale").status, state("stop").status), (Status::OnSale, Status::Delisted));
        assert!(parse_state(&json!({"data": {}})).is_err());
    }
}
