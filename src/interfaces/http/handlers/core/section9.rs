//! Section 9 HTTP Handlers
//!
//! - `GET /api/agent/briefing` (Issue #182)
//! - `GET /api/section9/status` (Issue #185)

use axum::{extract::State, response::IntoResponse, Json};

use crate::domain::services::section9_service::{
    get_agent_briefing, get_gpu_recommendation, get_section9_status, DEFAULT_AMARAKI_URL,
    DEFAULT_MNEMOSYNE_URL,
};
use crate::state::AppState;

/// Unified agent briefing endpoint (`GET /api/agent/briefing`)
#[utoipa::path(
    get,
    path = "/api/agent/briefing",
    responses(
        (status = 200, description = "Unified cluster briefing for Section 9 agents")
    ),
    tag = "section9"
)]
pub async fn agent_briefing_handler(State(state): State<AppState>) -> impl IntoResponse {
    let briefing = get_agent_briefing(&state).await;
    Json(briefing)
}

/// GPU model evolution recommendation endpoint (`GET /api/k8s/gpu/recommendation`, Issue #184)
#[utoipa::path(
    get,
    path = "/api/k8s/gpu/recommendation",
    responses(
        (status = 200, description = "GPU utilization & recommendation for Pylos model loading")
    ),
    tag = "section9"
)]
pub async fn gpu_recommendation_handler(State(state): State<AppState>) -> impl IntoResponse {
    let rec = get_gpu_recommendation(&state).await;
    Json(rec)
}

/// Section 9 dashboard proxy endpoint (`GET /api/section9/status`)
#[utoipa::path(
    get,
    path = "/api/section9/status",
    responses(
        (status = 200, description = "Section 9 agents, active jobs, and recent missions")
    ),
    tag = "section9"
)]
pub async fn section9_status_handler(State(state): State<AppState>) -> impl IntoResponse {
    let amaraki_url =
        std::env::var("AMARAKI_URL").unwrap_or_else(|_| DEFAULT_AMARAKI_URL.to_string());
    let amaraki_api_key = std::env::var("AMARAKI_API_KEY").ok();
    let mnemosyne_url =
        std::env::var("MNEMOSYNE_URL").unwrap_or_else(|_| DEFAULT_MNEMOSYNE_URL.to_string());
    let mnemosyne_api_key = std::env::var("MNEMOSYNE_API_KEY").ok();

    let status = get_section9_status(
        &state.http_client,
        &amaraki_url,
        amaraki_api_key.as_deref(),
        &mnemosyne_url,
        mnemosyne_api_key.as_deref(),
    )
    .await;

    Json(status)
}
