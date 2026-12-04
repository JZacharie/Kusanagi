use crate::interfaces::http::response::api_success;
use crate::state::AppState;
use axum::{extract::State, response::IntoResponse};
use serde_json::{json, Value};

fn with_optional_bearer(
    req: reqwest::RequestBuilder,
    api_key: Option<&str>,
) -> reqwest::RequestBuilder {
    match api_key {
        Some(key) if !key.trim().is_empty() => req.bearer_auth(key.trim()),
        _ => req,
    }
}

/// Fetch Pylos health, models, and 24h log stats using the configured Bearer key
pub async fn fetch_pylos_metrics(
    client: &reqwest::Client,
    pylos_url: &str,
    api_key: Option<&str>,
) -> Value {
    let base = pylos_url.trim_end_matches('/');
    let timeout = std::time::Duration::from_secs(5);

    let health_req = with_optional_bearer(
        client.get(format!("{}/health", base)).timeout(timeout),
        api_key,
    )
    .send();

    let models_req = with_optional_bearer(
        client.get(format!("{}/v1/models", base)).timeout(timeout),
        api_key,
    )
    .send();

    let stats_req = with_optional_bearer(
        client
            .get(format!("{}/api/logs/stats?period=24h", base))
            .timeout(timeout),
        api_key,
    )
    .send();

    let (health_res, models_res, stats_res) = tokio::join!(health_req, models_req, stats_req);

    let mut response_data = serde_json::Map::new();
    response_data.insert("pylos_url".to_string(), json!(base));
    response_data.insert(
        "auth_configured".to_string(),
        json!(api_key.map(|k| !k.trim().is_empty()).unwrap_or(false)),
    );

    match health_res {
        Ok(resp) if resp.status().is_success() => {
            response_data.insert("healthy".to_string(), json!(true));
            if let Ok(data) = resp.json::<Value>().await {
                response_data.insert("health_status".to_string(), data);
            }
        }
        _ => {
            response_data.insert("healthy".to_string(), json!(false));
        }
    }

    match models_res {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(data) = resp.json::<Value>().await {
                response_data.insert("models".to_string(), data.clone());
                if let Some(models_list) = data.as_array() {
                    response_data.insert("model_count".to_string(), json!(models_list.len()));
                } else if let Some(models_list) = data.get("data").and_then(|d| d.as_array()) {
                    response_data.insert("model_count".to_string(), json!(models_list.len()));
                }
            }
        }
        Ok(resp) => {
            response_data.insert(
                "models_error".to_string(),
                json!(format!("HTTP {}", resp.status().as_u16())),
            );
        }
        Err(e) => {
            response_data.insert("models_error".to_string(), json!(e.to_string()));
        }
    }

    match stats_res {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(data) = resp.json::<Value>().await {
                response_data.insert("stats".to_string(), data);
            }
        }
        Ok(resp) => {
            response_data.insert(
                "stats_error".to_string(),
                json!(format!("HTTP {}", resp.status().as_u16())),
            );
        }
        Err(e) => {
            response_data.insert("stats_error".to_string(), json!(e.to_string()));
        }
    }

    json!(response_data)
}

/// Pylos Metrics proxy handler
pub async fn pylos_metrics_handler(State(state): State<AppState>) -> impl IntoResponse {
    let pylos_url =
        std::env::var("PYLOS_URL").unwrap_or_else(|_| "http://localhost:3000".to_string());
    let api_key = std::env::var("PYLOS_API_KEY")
        .or_else(|_| std::env::var("PYLOS_VIRTUAL_KEY"))
        .or_else(|_| std::env::var("LLM_API_KEY"))
        .ok();

    let payload = fetch_pylos_metrics(&state.http_client, &pylos_url, api_key.as_deref()).await;
    api_success(payload)
}
