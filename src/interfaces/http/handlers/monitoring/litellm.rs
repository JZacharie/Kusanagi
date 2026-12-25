//! LiteLLM metrics proxy handler.

use crate::interfaces::http::response::{api_error, api_success};
use crate::state::AppState;
use axum::extract::State;
use axum::response::IntoResponse;
use serde_json::json;

/// LiteLLM Metrics proxy handler
pub async fn litellm_metrics_handler(State(state): State<AppState>) -> impl IntoResponse {
    let litellm_url = std::env::var("LLM_BASE_URL")
        .or_else(|_| std::env::var("LITELLM_URL"))
        .unwrap_or_else(|_| "http://litellm.litellm.svc.cluster.local:4000".to_string());
    let litellm_key = std::env::var("LLM_API_KEY")
        .or_else(|_| std::env::var("LITELLM_API_KEY"))
        .unwrap_or_default();

    if litellm_key.is_empty() {
        return api_error(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "LLM_API_KEY or LITELLM_API_KEY not configured",
        );
    }

    let timeout = std::time::Duration::from_secs(5);
    let auth = format!("Bearer {}", litellm_key);

    let health_req = state
        .http_client
        .get(format!("{}/health/readiness", litellm_url))
        .header("Authorization", &auth)
        .timeout(timeout)
        .send();

    let models_req = state
        .http_client
        .get(format!("{}/model/info", litellm_url))
        .header("Authorization", &auth)
        .timeout(timeout)
        .send();

    let spend_req = state
        .http_client
        .get(format!("{}/spend/logs", litellm_url))
        .header("Authorization", &auth)
        .timeout(timeout)
        .send();

    let (health_res, models_res, spend_res) = tokio::join!(health_req, models_req, spend_req);

    let mut response_data = serde_json::Map::new();
    response_data.insert("litellm_url".to_string(), json!(litellm_url));

    match health_res {
        Ok(resp) if resp.status().is_success() => {
            response_data.insert("healthy".to_string(), json!(true));
        }
        _ => {
            response_data.insert("healthy".to_string(), json!(false));
        }
    }

    if let Ok(resp) = models_res {
        if resp.status().is_success() {
            if let Ok(data) = resp.json::<serde_json::Value>().await {
                response_data.insert("models".to_string(), data.clone());
                if let Some(models_list) = data.as_array() {
                    response_data.insert("model_count".to_string(), json!(models_list.len()));
                } else if let Some(data_obj) = data.get("data") {
                    if let Some(models_list) = data_obj.as_array() {
                        response_data.insert("model_count".to_string(), json!(models_list.len()));
                    }
                }
            }
        }
    }

    if let Ok(resp) = spend_res {
        if resp.status().is_success() {
            if let Ok(data) = resp.json::<serde_json::Value>().await {
                response_data.insert("spend_data".to_string(), data.clone());

                if let Some(logs) = data.as_array() {
                    let total_spend: f64 =
                        logs.iter().filter_map(|log| log["spend"].as_f64()).sum();
                    response_data.insert("total_spend".to_string(), json!(total_spend));
                    response_data.insert("request_count".to_string(), json!(logs.len()));
                }
            }
        }
    }

    api_success(json!(response_data))
}
