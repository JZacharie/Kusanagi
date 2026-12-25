//! Enphase solar/energy handlers and Home Assistant collector.

use crate::infrastructure::prometheus;
use crate::interfaces::http::response::{api_error, api_success};
use crate::state::AppState;
use axum::extract::State;
use axum::response::IntoResponse;
use serde_json::json;

/// Endpoint for Enphase historical data (24h)
pub async fn enphase_history_handler(State(state): State<AppState>) -> impl IntoResponse {
    let prometheus_url = prometheus::prometheus_url();

    let entity_id = "envoy_122304017410_current_power_production";
    let query = format!(
        r#"homeassistant_sensor_unit_w{{entity="sensor.{}"}}"#,
        entity_id
    );

    let end = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let start = end - (24 * 3600);

    let url = prometheus::query_range_url(&prometheus_url);

    let result = state
        .http_client
        .get(&url)
        .query(&[
            ("query", query.as_str()),
            ("start", &start.to_string()),
            ("end", &end.to_string()),
            ("step", "300"),
        ])
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await;

    match result {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(data) = resp.json::<serde_json::Value>().await {
                api_success(json!({
                    "source": "prometheus",
                    "entity": entity_id,
                    "range": "24h",
                    "data": data
                }))
            } else {
                api_error(
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to parse Prometheus response",
                )
            }
        }
        Ok(resp) => api_error(
            axum::http::StatusCode::BAD_GATEWAY,
            format!("Prometheus returned status: {}", resp.status()),
        ),
        Err(e) => api_error(
            axum::http::StatusCode::BAD_GATEWAY,
            format!("Failed to fetch from Prometheus: {}", e),
        ),
    }
}

/// Debug endpoint for Enphase data
pub async fn enphase_debug_handler(State(state): State<AppState>) -> impl IntoResponse {
    let ha_url = std::env::var("HOME_ASSISTANT_URL")
        .unwrap_or_else(|_| "http://homeassistant.local:8123".to_string());
    let ha_token = std::env::var("HOME_ASSISTANT_TOKEN").unwrap_or_default();

    if ha_token.is_empty() {
        return api_error(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "HOME_ASSISTANT_TOKEN not configured",
        );
    }

    let entity_id = "sensor.envoy_122304017410_current_power_production";
    let entity_url = format!("{}/api/states/{}", ha_url, entity_id);

    let result = state
        .http_client
        .get(&entity_url)
        .header("Authorization", format!("Bearer {}", ha_token))
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await;

    match result {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(data) = resp.json::<serde_json::Value>().await {
                api_success(json!({
                    "home_assistant_url": ha_url,
                    "entity_id": entity_id,
                    "entity_data": data,
                    "note": "If state is very large (>1M), it's likely cumulative energy (Wh), not power (W)"
                }))
            } else {
                api_error(
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to parse entity data",
                )
            }
        }
        Ok(resp) => api_error(
            axum::http::StatusCode::BAD_GATEWAY,
            format!("Home Assistant returned status: {}", resp.status()),
        ),
        Err(e) => api_error(
            axum::http::StatusCode::BAD_GATEWAY,
            format!("Failed to connect to Home Assistant: {}", e),
        ),
    }
}

/// Try to fetch Enphase data from Home Assistant.
pub(super) async fn fetch_enphase_from_ha(client: &reqwest::Client) -> (f64, f64) {
    let ha_url = std::env::var("HOME_ASSISTANT_URL")
        .unwrap_or_else(|_| "http://homeassistant.local:8123".to_string());
    let ha_token = std::env::var("HOME_ASSISTANT_TOKEN").unwrap_or_default();

    if ha_token.is_empty() {
        tracing::warn!("HOME_ASSISTANT_TOKEN not set, skipping Enphase data");
        return (0.0, 0.0);
    }

    tracing::info!("Fetching Enphase data from Home Assistant at {}", ha_url);

    let prod_entity = "sensor.envoy_122304017410_current_power_production";
    let cons_entity = "sensor.envoy_122304017410_current_net_power_consumption";

    async fn fetch_entity_value(
        client: &reqwest::Client,
        ha_url: &str,
        ha_token: &str,
        entity: &str,
    ) -> f64 {
        let url = format!("{}/api/states/{}", ha_url, entity);
        match client
            .get(&url)
            .header("Authorization", format!("Bearer {}", ha_token))
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(state) = resp.json::<serde_json::Value>().await {
                    let entity_id = state["entity_id"].as_str().unwrap_or("");
                    let state_value = state["state"].as_str().unwrap_or("0");
                    let attrs = state["attributes"].as_object().cloned().unwrap_or_default();
                    let unit = attrs
                        .get("unit_of_measurement")
                        .and_then(|u| u.as_str())
                        .unwrap_or("W");

                    tracing::info!(
                        "Found Enphase entity: {} = {} {}",
                        entity_id,
                        state_value,
                        unit
                    );

                    if let Ok(val) = state_value.parse::<f64>() {
                        let watts = match unit {
                            "kW" => val * 1000.0,
                            "MW" => val * 1_000_000.0,
                            "Wh" => val,
                            "kWh" => val * 1000.0,
                            _ => val,
                        };

                        if watts > 1_000_000.0 && unit.contains("Wh") {
                            tracing::warn!(
                                "Large energy value detected ({} {}), this is likely cumulative energy, not power",
                                val,
                                unit
                            );
                            return 0.0;
                        }
                        return watts;
                    }
                }
            }
            Ok(resp) => tracing::warn!("Failed to fetch {}: status {}", entity, resp.status()),
            Err(e) => tracing::warn!("Error fetching {}: {}", entity, e),
        }
        0.0
    }

    let (mut solar_prod, mut house_cons) = tokio::join!(
        fetch_entity_value(client, &ha_url, &ha_token, prod_entity),
        fetch_entity_value(client, &ha_url, &ha_token, cons_entity),
    );

    let response = match client
        .get(format!("{}/api/states", ha_url))
        .header("Authorization", format!("Bearer {}", ha_token))
        .header("Content-Type", "application/json")
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            tracing::warn!("Home Assistant returned status: {}", r.status());
            return (0.0, 0.0);
        }
        Err(e) => {
            tracing::warn!("Failed to connect to Home Assistant: {}", e);
            return (0.0, 0.0);
        }
    };

    let states: Vec<serde_json::Value> = match response.json().await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("Failed to parse Home Assistant response: {}", e);
            return (solar_prod, house_cons);
        }
    };

    let mut found_solar = solar_prod > 0.0;
    let mut found_consumption = house_cons > 0.0;

    for state in states {
        let entity_id = state["entity_id"].as_str().unwrap_or("");
        let state_value = state["state"].as_str().unwrap_or("0");
        let attrs = state["attributes"].as_object().cloned().unwrap_or_default();
        let unit = attrs
            .get("unit_of_measurement")
            .and_then(|u| u.as_str())
            .unwrap_or("W");

        if state_value == "unavailable" || state_value == "unknown" || state_value == "null" {
            continue;
        }

        let raw_value = state_value.parse::<f64>().unwrap_or(0.0);
        let value = match unit {
            "kW" => raw_value * 1000.0,
            "MW" => raw_value * 1_000_000.0,
            _ => raw_value,
        };

        if entity_id.contains("envoy") || entity_id.contains("enphase") {
            tracing::debug!(
                "Found Enphase entity: {} = {} {}",
                entity_id,
                raw_value,
                unit
            );

            if (entity_id.contains("production") || entity_id.contains("power_production"))
                && !found_solar
                && value > 0.0
                && value < 1_000_000.0
            {
                solar_prod = value;
                found_solar = true;
                tracing::info!("Solar production from list: {}W from {}", value, entity_id);
            }

            if (entity_id.contains("consumption") || entity_id.contains("power_consumption"))
                && !found_consumption
                && value > 0.0
                && value < 1_000_000.0
            {
                house_cons = value;
                found_consumption = true;
                tracing::info!("House consumption: {}W from {}", value, entity_id);
            }
        }
    }

    if !found_solar && !found_consumption {
        tracing::warn!("No Enphase data found in Home Assistant states");
    }

    (solar_prod, house_cons)
}
