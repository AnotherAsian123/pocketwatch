//! Mercari Japan search, using the same request its website makes.
use crate::{Listing, Status};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use p256::ecdsa::{signature::Signer, Signature, SigningKey};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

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

    pub fn search(&self, agent: &ureq::Agent, keyword: &str, sold: bool) -> Result<Vec<Listing>, String> {
        let status = if sold { json!(["STATUS_SOLD_OUT", "STATUS_TRADING"]) } else { json!(["STATUS_ON_SALE"]) };
        let body = json!({
            "userId": "",
            "pageSize": 120,
            "pageToken": "",
            "searchSessionId": self.session,
            "indexRouting": "INDEX_ROUTING_UNSPECIFIED",
            "searchCondition": {
                "keyword": keyword, "excludeKeyword": "",
                "sort": "SORT_CREATED_TIME", "order": "ORDER_DESC", "status": status,
            },
            "withAuction": true,
            "defaultDatasets": ["DATASET_TYPE_MERCARI", "DATASET_TYPE_BEYOND"],
        });
        let response = agent
            .post(SEARCH_URL)
            .header("DPoP", self.token("POST", SEARCH_URL))
            .header("X-Platform", "web")
            .send_json(&body);
        parse(&crate::read_json(response)?)
    }
}

pub fn parse(v: &Value) -> Result<Vec<Listing>, String> {
    let items = v["items"].as_array().ok_or("reply has no `items` list")?;
    Ok(items
        .iter()
        .filter_map(|i| {
            let id = i["id"].as_str()?.to_string();
            Some(Listing {
                url: format!("https://jp.mercari.com/item/{id}"),
                title: i["name"].as_str()?.to_string(),
                price: crate::number(&i["price"])?,
                currency: "JPY",
                photo: i["thumbnails"][0].as_str().map(str::to_string),
                status: match i["status"].as_str() {
                    Some("ITEM_STATUS_ON_SALE") => Status::OnSale,
                    Some("ITEM_STATUS_TRADING") => Status::Reserved,
                    Some("ITEM_STATUS_SOLD_OUT") => Status::Sold,
                    _ => Status::Unknown,
                },
                id,
            })
        })
        .collect())
}
