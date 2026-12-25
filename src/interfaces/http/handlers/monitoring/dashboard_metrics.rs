//! Aggregated dashboard metrics handler and VPS node_exporter collector.

use super::gpu_debug::fetch_gpu_and_energy_metrics;
use crate::domain::services::mcp_service::McpService;
use crate::domain::services::trivy_service;
use crate::infrastructure::prometheus;
use crate::interfaces::http::handlers::RefreshQuery;
use crate::interfaces::http::response::api_success;
use crate::state::AppState;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use serde_json::json;
use std::time::Duration;

/// Metrics endpoint for the dashboard
pub async fn metrics_handler(
    State(state): State<AppState>,
    Query(query): Query<RefreshQuery>,
) -> impl IntoResponse {
    let force_refresh = query.refresh.unwrap_or(false);
    const CACHE_KEY: &str = "kusanagi_dashboard_metrics";

    if !force_refresh {
        if let Some(cached) = state.general_cache.get(CACHE_KEY).await {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&cached) {
                return api_success(value);
            }
        }
    }

    let (cpu_percent, mem_percent, node_count) = match state
        .kubernetes_repository
        .get_nodes_status(force_refresh)
        .await
    {
        Ok(data) => {
            if let Some(nodes) = data["nodes"].as_array() {
                let mut cpu_sum = 0.0;
                let mut mem_sum = 0.0;
                let count = nodes.len() as f64;

                if count > 0.0 {
                    for node in nodes {
                        cpu_sum += node["cpu_usage_percent"].as_f64().unwrap_or(0.0);
                        mem_sum += node["memory_usage_percent"].as_f64().unwrap_or(0.0);
                    }
                    (cpu_sum / count, mem_sum / count, nodes.len())
                } else {
                    (0.0, 0.0, 0)
                }
            } else {
                (0.0, 0.0, 0)
            }
        }
        Err(_) => (0.0, 0.0, 0),
    };

    let pod_count = match state
        .kubernetes_repository
        .get_cluster_overview(force_refresh)
        .await
    {
        Ok(data) => data["pods"].as_i64().unwrap_or(0),
        Err(_) => 0,
    };

    let alerts_firing = match state.alerts_use_case.get_active_alerts().await {
        Ok(response) => response.total,
        Err(_) => 0,
    };

    let (trivy_critical, trivy_high, trivy_medium, trivy_low) =
        match trivy_service::get_vulnerabilities(&state.k8s_cache).await {
            Ok(data) => {
                let mut c = 0;
                let mut h = 0;
                let mut m = 0;
                let mut l = 0;

                let ignore_namespaces = [
                    "kube-prometheus-stack",
                    "monitoring",
                    "grafana",
                    "openobserve",
                    "prometheus-blackbox-exporter",
                    "cert-manager",
                    "kube-system",
                    "traefik",
                    "linkerd",
                ];

                if let Some(images) = data["images"].as_array() {
                    for img in images {
                        let ns = img["namespace"].as_str().unwrap_or("default");
                        if !ignore_namespaces.contains(&ns) {
                            c += img["critical_count"].as_i64().unwrap_or(0);
                            h += img["high_count"].as_i64().unwrap_or(0);
                            m += img["medium_count"].as_i64().unwrap_or(0);
                            l += img["low_count"].as_i64().unwrap_or(0);
                        }
                    }
                }
                (c as i32, h as i32, m as i32, l as i32)
            }
            Err(_) => (0, 0, 0, 0),
        };

    let (vps_cpu, vps_disk, vps_net) = fetch_vps_metrics(&state.http_client).await;
    let gpu_metrics = fetch_gpu_and_energy_metrics(&state.http_client).await;

    let failed_jobs_data = match state.kubernetes_repository.get_failed_jobs().await {
        Ok(data) => data,
        Err(_) => json!({"total": 0, "failed_jobs": []}),
    };
    let failed_jobs_count = failed_jobs_data["total"].as_i64().unwrap_or(0);
    let failed_jobs_list = failed_jobs_data["failed_jobs"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    let steampipe_data = crate::domain::services::steampipe_service::get_security_score_metrics()
        .await
        .unwrap_or_else(|_| json!({"score": 100.0}));
    let steampipe_score = steampipe_data["score"].as_f64().unwrap_or(100.0);

    let trivy_deduction =
        (trivy_critical as f64 * 10.0) + (trivy_high as f64 * 5.0) + (trivy_medium as f64 * 2.0);
    let trivy_score = (100.0 - trivy_deduction).max(0.0);
    let security_score = (trivy_score * 0.4) + (steampipe_score * 0.6);
    let final_security_score = (security_score - (failed_jobs_count as f64 * 2.0)).max(0.0);

    let cluster_resources = state
        .kubernetes_repository
        .get_cluster_resource_metrics()
        .await
        .unwrap_or(json!({}));

    let mcp_service = McpService::new(
        state.kube_client.as_ref().map(|c| c.as_ref().clone()),
        state.k8s_cache.clone(),
    );
    let netbox_inventory = mcp_service.get_netbox_inventory().await.unwrap_or(json!({
        "devices": 0,
        "ip_addresses": 0,
        "prefixes": 0,
        "status": "error"
    }));

    let response_data = serde_json::json!({
        "cpu_usage_percent": cpu_percent,
        "memory_usage_percent": mem_percent,
        "pod_count": pod_count,
        "node_count": node_count,
        "alerts_firing": alerts_firing,
        "container_count": pod_count,
        "gpu_utilization": gpu_metrics.utilization,
        "gpu_temperature": gpu_metrics.temperature,
        "gpu_power_usage": gpu_metrics.power_draw,
        "gpu_memory_used": gpu_metrics.memory_used,
        "gpu_memory_total": gpu_metrics.memory_total,
        "gpu_memory_utilization": gpu_metrics.memory_utilization,
        "gpu_fan_speed": gpu_metrics.fan_speed,
        "gpu_clock_graphics": gpu_metrics.clock_graphics,
        "gpu_clock_memory": gpu_metrics.clock_memory,
        "energy_solar_production": gpu_metrics.solar_production,
        "energy_house_consumption": gpu_metrics.house_consumption,
        "vps_cpu_usage": vps_cpu,
        "vps_disk_usage": vps_disk,
        "vps_net_receive": vps_net,
        "trivy_critical_count": trivy_critical,
        "trivy_high_count": trivy_high,
        "trivy_medium_count": trivy_medium,
        "trivy_low_count": trivy_low,
        "failed_jobs_count": failed_jobs_count,
        "failed_jobs_list": failed_jobs_list,
        "security_score": final_security_score,
        "security_details": {
            "trivy_score": trivy_score,
            "steampipe_score": steampipe_score,
            "steampipe_stats": steampipe_data
        },
        "cluster_resources": cluster_resources,
        "netbox_inventory": netbox_inventory
    });

    if let Ok(json_str) = serde_json::to_string(&response_data) {
        state
            .general_cache
            .set(
                CACHE_KEY.to_string(),
                json_str,
                Some(Duration::from_secs(30)),
            )
            .await;
    }

    api_success(response_data)
}

/// Fetch VPS metrics from Prometheus (node_exporter on the VPS) in parallel.
async fn fetch_vps_metrics(client: &reqwest::Client) -> (f64, f64, f64) {
    let url = prometheus::query_url(&prometheus::prometheus_url());
    let timeout = Duration::from_secs(5);

    let cpu_query =
        r#"100 - (avg(irate(node_cpu_seconds_total{mode="idle",job="vps"}[5m])) * 100)"#;
    let disk_query = r#"(1 - (node_filesystem_avail_bytes{mountpoint="/"} / node_filesystem_size_bytes{mountpoint="/"})) * 100"#;
    let net_query = r#"rate(node_network_receive_bytes_total{device="eth0"}[5m]) / 125000"#;

    let (cpu_value, disk_value, net_value) = tokio::join!(
        prometheus::query_scalar_url(client, &url, cpu_query, timeout),
        prometheus::query_scalar_url(client, &url, disk_query, timeout),
        prometheus::query_scalar_url(client, &url, net_query, timeout),
    );

    (
        cpu_value.unwrap_or(0.0).max(0.0),
        disk_value.unwrap_or(0.0).clamp(0.0, 100.0),
        net_value.unwrap_or(0.0).max(0.0),
    )
}
