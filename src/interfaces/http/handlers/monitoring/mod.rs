//! Monitoring handlers barrel module.

pub mod cilium;
pub mod dashboard_metrics;
pub mod deepseek;
pub mod enphase;
pub mod gemini;
pub mod github;
pub mod gpu_debug;
pub mod litellm;
pub mod mqtt;
pub mod pylos;
pub mod tailscale_handlers;

use axum::response::IntoResponse;
use serde_json::json;

pub use cilium::*;
pub use dashboard_metrics::*;
pub use deepseek::*;
pub use enphase::*;
pub use gemini::*;
pub use github::*;
pub use gpu_debug::*;
pub use litellm::*;
pub use mqtt::*;
pub use pylos::*;
pub use tailscale_handlers::*;

use crate::interfaces::http::response::api_success;

/// Alerts endpoint
pub async fn alerts() -> impl IntoResponse {
    api_success(serde_json::json!({
        "alerts": [],
        "total": 0
    }))
}

/// Debug endpoint for Trivy vulnerabilities
pub async fn trivy_debug_handler(
    axum::extract::State(state): axum::extract::State<crate::state::AppState>,
) -> impl IntoResponse {
    use crate::domain::services::trivy_service;

    let trivy_url = std::env::var("TRIVY_SERVER_URL")
        .unwrap_or_else(|_| "http://trivy-json-server.trivy-system.svc:8080".to_string());

    let vuln_result = trivy_service::get_vulnerabilities(&state.k8s_cache).await;
    let vuln_status = vuln_result.is_ok();
    let vuln_data = vuln_result.unwrap_or_else(|e| json!({"error": e}));

    let reports_result = trivy_service::list_reports().await;
    let reports_data = reports_result.unwrap_or_else(|e| json!({"error": e}));

    api_success(json!({
        "trivy_server_url": trivy_url,
        "vulnerabilities": vuln_data,
        "available_reports": reports_data,
        "status": if vuln_status { "ok" } else { "error" }
    }))
}
