//! Shared Prometheus HTTP client helpers.
//!
//! Centralizes `PROMETHEUS_URL` resolution and common instant/scalar/sum
//! PromQL queries previously duplicated across services and HTTP handlers.

use serde_json::Value;
use std::time::Duration;

/// Default in-cluster Prometheus service URL.
pub const DEFAULT_PROMETHEUS_URL: &str =
    "http://kube-prometheus-stack-prometheus.kube-prometheus-stack.svc:9090";

/// Resolve the configured Prometheus base URL from `PROMETHEUS_URL`.
pub fn prometheus_url() -> String {
    std::env::var("PROMETHEUS_URL").unwrap_or_else(|_| DEFAULT_PROMETHEUS_URL.to_string())
}

/// Build the `/api/v1/query` endpoint URL for a base Prometheus URL.
pub fn query_url(base_url: &str) -> String {
    format!("{}/api/v1/query", base_url.trim_end_matches('/'))
}

/// Build the `/api/v1/query_range` endpoint URL for a base Prometheus URL.
pub fn query_range_url(base_url: &str) -> String {
    format!("{}/api/v1/query_range", base_url.trim_end_matches('/'))
}

/// Check Prometheus `/-/healthy` endpoint with a short timeout.
pub async fn is_healthy(client: &reqwest::Client, base_url: &str) -> bool {
    let url = format!("{}/-/healthy", base_url.trim_end_matches('/'));
    client
        .get(url)
        .timeout(Duration::from_secs(2))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Execute an instant PromQL query against a full `/api/v1/query` URL and return the JSON body.
pub async fn query_instant_raw(
    client: &reqwest::Client,
    endpoint_url: &str,
    query: &str,
    timeout: Duration,
) -> Option<Value> {
    let response = client
        .get(endpoint_url)
        .query(&[("query", query)])
        .timeout(timeout)
        .send()
        .await
        .ok()?;

    if !response.status().is_success() {
        return None;
    }

    response.json::<Value>().await.ok()
}

/// Execute an instant PromQL query against a full `/api/v1/query` URL and extract the first scalar value.
pub async fn query_scalar_url(
    client: &reqwest::Client,
    endpoint_url: &str,
    query: &str,
    timeout: Duration,
) -> Option<f64> {
    let body = query_instant_raw(client, endpoint_url, query, timeout).await?;
    parse_first_scalar(&body)
}

/// Execute an instant PromQL query against a base Prometheus URL and extract the first scalar value.
pub async fn query_scalar(
    client: &reqwest::Client,
    base_url: &str,
    query: &str,
    timeout: Duration,
) -> Option<f64> {
    query_scalar_url(client, &query_url(base_url), query, timeout).await
}

/// Execute an instant PromQL query against a base Prometheus URL and sum all returned sample values.
pub async fn query_sum(
    client: &reqwest::Client,
    base_url: &str,
    query: &str,
    timeout: Duration,
) -> Option<f64> {
    let body = query_instant_raw(client, &query_url(base_url), query, timeout).await?;
    Some(parse_sum_scalar(&body))
}

/// Extract the first `[timestamp, "value"]` sample from a Prometheus instant query JSON payload.
pub fn parse_first_scalar(body: &Value) -> Option<f64> {
    body.get("data")?
        .get("result")?
        .as_array()?
        .first()?
        .get("value")?
        .as_array()?
        .get(1)?
        .as_str()?
        .parse::<f64>()
        .ok()
}

/// Sum all `[timestamp, "value"]` samples from a Prometheus instant query JSON payload.
pub fn parse_sum_scalar(body: &Value) -> f64 {
    body.get("data")
        .and_then(|d| d.get("result"))
        .and_then(|r| r.as_array())
        .map(|results| {
            results
                .iter()
                .filter_map(|item| {
                    item.get("value")?
                        .as_array()?
                        .get(1)?
                        .as_str()?
                        .parse::<f64>()
                        .ok()
                })
                .sum()
        })
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_query_urls_trim_trailing_slash() {
        assert_eq!(
            query_url("http://prom:9090/"),
            "http://prom:9090/api/v1/query"
        );
        assert_eq!(
            query_range_url("http://prom:9090"),
            "http://prom:9090/api/v1/query_range"
        );
    }

    #[test]
    fn test_parse_first_scalar() {
        let payload = json!({
            "status": "success",
            "data": {
                "result": [
                    { "metric": {}, "value": [1700000000, "42.5"] },
                    { "metric": {}, "value": [1700000000, "10.0"] }
                ]
            }
        });
        assert_eq!(parse_first_scalar(&payload), Some(42.5));
        assert_eq!(parse_first_scalar(&json!({"data": {"result": []}})), None);
    }

    #[test]
    fn test_parse_sum_scalar() {
        let payload = json!({
            "status": "success",
            "data": {
                "result": [
                    { "metric": {"ns": "a"}, "value": [1700000000, "12.5"] },
                    { "metric": {"ns": "b"}, "value": [1700000000, "7.5"] },
                    { "metric": {"ns": "c"}, "value": [1700000000, "not-a-num"] }
                ]
            }
        });
        assert_eq!(parse_sum_scalar(&payload), 20.0);
        assert_eq!(parse_sum_scalar(&json!({})), 0.0);
    }
}
