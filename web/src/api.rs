use crate::config::{capabilities_header, Capability};
use crate::model::Row;
use gloo_net::http::Request;

pub const CAP_HEADER: &str = "X-Client-Capabilities";

/// Returns (header_name, header_value) for the capability set.
pub fn build_request_headers(caps: &[Capability]) -> (&'static str, String) {
    (CAP_HEADER, capabilities_header(caps))
}

pub async fn fetch_rows(base: &str, caps: &[Capability]) -> Result<Vec<Row>, String> {
    let (name, value) = build_request_headers(caps);
    let url = format!("{}/rows", base.trim_end_matches('/'));
    let resp = Request::get(&url)
        .header(name, &value)
        .send()
        .await
        .map_err(|e| format!("fetch /rows failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("/rows returned {}", resp.status()));
    }
    resp.json::<Vec<Row>>().await.map_err(|e| format!("decode /rows: {e}"))
}

pub async fn fetch_row(base: &str, id: &str, caps: &[Capability]) -> Result<Row, String> {
    let (name, value) = build_request_headers(caps);
    let url = format!("{}/rows/{}", base.trim_end_matches('/'), id);
    let resp = Request::get(&url)
        .header(name, &value)
        .send()
        .await
        .map_err(|e| format!("fetch /rows/{id} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("/rows/{id} returned {}", resp.status()));
    }
    resp.json::<Row>().await.map_err(|e| format!("decode /rows/{id}: {e}"))
}
