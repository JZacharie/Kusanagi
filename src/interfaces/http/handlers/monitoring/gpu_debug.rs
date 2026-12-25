//! GPU metrics collectors (Prometheus DCGM/nvidia_gpu_exporter + GPU-HOT fallback) and debug handler.

use super::enphase::fetch_enphase_from_ha;
use crate::infrastructure::prometheus;
use crate::interfaces::http::response::api_success;
use crate::state::AppState;
use axum::extract::State;
use axum::response::IntoResponse;
use serde_json::json;
use std::time::Duration;

const PROM_TIMEOUT: Duration = Duration::from_secs(5);

/// GPU and Energy metrics bundle for the dashboard.
#[derive(Debug, Default)]
pub(super) struct GpuMetrics {
    pub utilization: f64,
    pub temperature: f64,
    pub power_draw: f64,
    pub memory_used: f64,
    pub memory_total: f64,
    pub memory_utilization: f64,
    pub fan_speed: f64,
    pub clock_graphics: f64,
    pub clock_memory: f64,
    pub solar_production: f64,
    pub house_consumption: f64,
}

/// Debug endpoint for GPU metrics
pub async fn gpu_debug_handler(State(state): State<AppState>) -> impl IntoResponse {
    let prometheus_url = prometheus::prometheus_url();
    let gpu_hot_url = std::env::var("GPU_HOT_URL")
        .unwrap_or_else(|_| "https://gpu-hot.p.zacharie.org".to_string());

    let url = prometheus::query_url(&prometheus_url);
    let mut prometheus_results = serde_json::Map::new();

    let queries = [
        ("dcgm_gpu_util", r#"avg(DCGM_FI_DEV_GPU_UTIL)"#),
        (
            "nvidia_gpu_util",
            r#"nvidia_gpu_utilization_gpu_utilization"#,
        ),
        (
            "nvidia_gpu_temp",
            r#"nvidia_gpu_temperature_gpu_temperature"#,
        ),
        (
            "nvidia_gpu_power",
            r#"nvidia_gpu_power_usage_gpu_power_usage"#,
        ),
    ];

    for (name, query) in &queries {
        let result =
            prometheus::query_scalar_url(&state.http_client, &url, query, PROM_TIMEOUT).await;
        prometheus_results.insert(
            name.to_string(),
            json!(result
                .map(|v| format!("{:.2}", v))
                .unwrap_or_else(|| "N/A".to_string())),
        );
    }

    let api_url = format!("{}/api/gpu-data", gpu_hot_url);
    let hot_raw_response = state
        .http_client
        .get(&api_url)
        .timeout(PROM_TIMEOUT)
        .send()
        .await;

    let hot_metrics = fetch_gpu_from_hot_service(&state.http_client).await;

    let raw_json = match hot_raw_response {
        Ok(r) if r.status().is_success() => r.json::<serde_json::Value>().await.unwrap_or_default(),
        _ => json!(null),
    };

    api_success(json!({
        "prometheus_url": prometheus_url,
        "gpu_hot_url": gpu_hot_url,
        "gpu_hot_api": api_url,
        "prometheus_queries": prometheus_results,
        "gpu_hot_metrics": {
            "utilization": hot_metrics.utilization,
            "temperature": hot_metrics.temperature,
            "power": hot_metrics.power_draw,
            "memory_used": hot_metrics.memory_used,
            "memory_total": hot_metrics.memory_total,
            "memory_utilization": hot_metrics.memory_utilization,
            "fan_speed": hot_metrics.fan_speed,
            "clock_graphics": hot_metrics.clock_graphics,
            "clock_memory": hot_metrics.clock_memory,
        },
        "gpu_hot_raw_response": raw_json,
        "status": if hot_metrics.utilization > 0.0 || hot_metrics.temperature > 0.0 || hot_metrics.power_draw > 0.0 {
            "gpu_hot_working"
        } else if prometheus_results.values().any(|v| v != "N/A") {
            "prometheus_working"
        } else {
            "no_gpu_metrics"
        }
    }))
}

/// Fetch GPU and Energy metrics from Prometheus, GPU-HOT, and Home Assistant.
pub(super) async fn fetch_gpu_and_energy_metrics(client: &reqwest::Client) -> GpuMetrics {
    let url = prometheus::query_url(&prometheus::prometheus_url());
    let mut metrics = GpuMetrics::default();

    // 1. Try DCGM exporter
    let (dcgm_util, dcgm_temp, dcgm_power) = tokio::join!(
        prometheus::query_scalar_url(client, &url, r#"avg(DCGM_FI_DEV_GPU_UTIL)"#, PROM_TIMEOUT),
        prometheus::query_scalar_url(client, &url, r#"avg(DCGM_FI_DEV_GPU_TEMP)"#, PROM_TIMEOUT),
        prometheus::query_scalar_url(
            client,
            &url,
            r#"avg(DCGM_FI_DEV_POWER_USAGE)"#,
            PROM_TIMEOUT
        ),
    );
    if let Some(val) = dcgm_util {
        metrics.utilization = val;
    }
    if let Some(val) = dcgm_temp {
        metrics.temperature = val;
    }
    if let Some(val) = dcgm_power {
        metrics.power_draw = val;
    }

    // 2. Fallback to nvidia_gpu_exporter
    if metrics.utilization == 0.0 {
        if let Some(val) = prometheus::query_scalar_url(
            client,
            &url,
            r#"nvidia_gpu_utilization_gpu_utilization"#,
            PROM_TIMEOUT,
        )
        .await
        {
            metrics.utilization = val;
        }
    }
    if metrics.temperature == 0.0 {
        if let Some(val) = prometheus::query_scalar_url(
            client,
            &url,
            r#"nvidia_gpu_temperature_gpu_temperature"#,
            PROM_TIMEOUT,
        )
        .await
        {
            metrics.temperature = val;
        }
    }
    if metrics.power_draw == 0.0 {
        if let Some(val) = prometheus::query_scalar_url(
            client,
            &url,
            r#"nvidia_gpu_power_usage_gpu_power_usage"#,
            PROM_TIMEOUT,
        )
        .await
        {
            metrics.power_draw = val;
        }
    }

    // 3. Fallback to node_exporter NVIDIA textfile collector
    if metrics.utilization == 0.0 {
        if let Some(val) = prometheus::query_scalar_url(
            client,
            &url,
            r#"nvidia_gpu_utilization_percentage"#,
            PROM_TIMEOUT,
        )
        .await
        {
            metrics.utilization = val;
        }
    }
    if metrics.temperature == 0.0 {
        if let Some(val) = prometheus::query_scalar_url(
            client,
            &url,
            r#"nvidia_gpu_temperature_celsius"#,
            PROM_TIMEOUT,
        )
        .await
        {
            metrics.temperature = val;
        }
    }
    if metrics.power_draw == 0.0 {
        if let Some(val) = prometheus::query_scalar_url(
            client,
            &url,
            r#"nvidia_gpu_power_draw_watts"#,
            PROM_TIMEOUT,
        )
        .await
        {
            metrics.power_draw = val;
        }
    }

    // 4. Generic GPU metric fallback
    if metrics.utilization == 0.0 {
        if let Some(val) =
            prometheus::query_scalar_url(client, &url, r#"gpu_utilization_percent"#, PROM_TIMEOUT)
                .await
        {
            metrics.utilization = val;
        }
    }

    // 5. External GPU-HOT service fallback
    if metrics.utilization == 0.0 && metrics.temperature == 0.0 && metrics.power_draw == 0.0 {
        tracing::info!("No GPU metrics from Prometheus, trying gpu-hot service");
        let hot_metrics = fetch_gpu_from_hot_service(client).await;
        metrics.utilization = hot_metrics.utilization;
        metrics.temperature = hot_metrics.temperature;
        metrics.power_draw = hot_metrics.power_draw;
        metrics.memory_used = hot_metrics.memory_used;
        metrics.memory_total = hot_metrics.memory_total;
        metrics.memory_utilization = hot_metrics.memory_utilization;
        metrics.fan_speed = hot_metrics.fan_speed;
        metrics.clock_graphics = hot_metrics.clock_graphics;
        metrics.clock_memory = hot_metrics.clock_memory;
    }

    let (solar_prod, house_cons) = fetch_enphase_from_ha(client).await;
    metrics.solar_production = solar_prod;
    metrics.house_consumption = house_cons;

    metrics
}

/// Fetch GPU metrics from gpu-hot external service.
pub(super) async fn fetch_gpu_from_hot_service(client: &reqwest::Client) -> GpuMetrics {
    let gpu_hot_url = std::env::var("GPU_HOT_URL")
        .unwrap_or_else(|_| "https://gpu-hot.p.zacharie.org".to_string());

    let api_url = format!("{}/api/gpu-data", gpu_hot_url);
    tracing::info!("Fetching GPU metrics from {}", api_url);

    let response = match client.get(&api_url).timeout(PROM_TIMEOUT).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            tracing::warn!("GPU-HOT API returned status: {}", r.status());
            return GpuMetrics::default();
        }
        Err(e) => {
            tracing::warn!("Failed to connect to GPU-HOT API: {}", e);
            return GpuMetrics::default();
        }
    };

    let data: serde_json::Value = match response.json().await {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!("Failed to parse GPU-HOT JSON: {}", e);
            return GpuMetrics::default();
        }
    };

    let gpu_data = data["gpus"]
        .as_object()
        .and_then(|gpus| gpus.values().next())
        .cloned()
        .unwrap_or_default();

    tracing::debug!("GPU data extracted: {:?}", gpu_data);

    let metrics = GpuMetrics {
        utilization: gpu_data["utilization"].as_f64().unwrap_or(0.0),
        temperature: gpu_data["temperature"].as_f64().unwrap_or(0.0),
        power_draw: gpu_data["power_draw"].as_f64().unwrap_or(0.0),
        memory_used: gpu_data["memory_used"].as_f64().unwrap_or(0.0),
        memory_total: gpu_data["memory_total"].as_f64().unwrap_or(0.0),
        memory_utilization: gpu_data["memory_utilization"].as_f64().unwrap_or(0.0),
        fan_speed: gpu_data["fan_speed"].as_f64().unwrap_or(0.0),
        clock_graphics: gpu_data["clock_graphics"].as_f64().unwrap_or(0.0),
        clock_memory: gpu_data["clock_memory"].as_f64().unwrap_or(0.0),
        ..Default::default()
    };

    if metrics.utilization > 0.0 || metrics.temperature > 0.0 || metrics.power_draw > 0.0 {
        tracing::info!(
            "GPU-HOT API: util={:.1}%, temp={:.1}°C, power={:.1}W, mem={:.0}/{:.0}MB, fan={:.0}%",
            metrics.utilization,
            metrics.temperature,
            metrics.power_draw,
            metrics.memory_used,
            metrics.memory_total,
            metrics.fan_speed
        );
    } else {
        tracing::warn!("No GPU metrics found in GPU-HOT API response");
    }

    metrics
}
