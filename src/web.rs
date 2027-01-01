//! Shared web request helpers.
use serde_json::Value;
use std::{thread::sleep, time::Duration};

type Response = Result<ureq::http::Response<ureq::Body>, ureq::Error>;

pub fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(concat!("pocketwatch/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// Waits before each marketplace request, to stay light on their servers.
pub fn pause() {
    sleep(Duration::from_secs(2));
}

/// Both sites send some numbers as text.
pub fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.trim().parse().ok())
}

pub fn read_text(response: Response) -> Result<String, String> {
    let mut response = response.map_err(|e| format!("request failed: {e}"))?;
    let code = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(|e| format!("could not read reply: {e}"))?;
    if code != 200 {
        let start: String = text.chars().take(120).collect();
        return Err(format!("HTTP {code}: {start}"));
    }
    Ok(text)
}

/// Whether an error from above means that the listing no longer exists. Mercari refuses a deleted item
/// with a 403 that says so, which must not be mistaken for being turned away.
pub fn is_gone(error: &str) -> bool {
    error.starts_with("HTTP 404") || error.contains("InvisibleItemException")
}

pub fn read_json(response: Response) -> Result<Value, String> {
    serde_json::from_str(&read_text(response)?).map_err(|e| format!("reply was not JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_deleted_item_from_a_refusal() {
        assert!(is_gone("HTTP 404: <html>"));
        assert!(is_gone(r#"HTTP 403: {"result":"error","errors":[{"code":"InvisibleItemException","message":"x"}]"#));
        assert!(!is_gone("HTTP 403: Forbidden"));
    }
}
