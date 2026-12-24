//! Section 9 HTTP Handlers
//!
//! - `GET /api/agent/briefing` (Issue #182)
//! - `GET /api/section9/status` (Issue #185)
//! - `GET /api/k8s/gpu/recommendation` & `POST /api/k8s/gpu/recommendation/trigger` (Issue #184, #193)
//! - `GET / POST /api/section9/snapshots` & `GET /api/section9/snapshots/compare` (Issue #193)

use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde::Deserialize;
use serde_json::json;

use crate::domain::services::section9_service::{
    capture_operations_snapshot, compare_operations_snapshots, get_agent_briefing,
    get_gpu_recommendation_with_options, get_section9_status, list_operations_snapshots,
    DEFAULT_AMARAKI_URL, DEFAULT_MNEMOSYNE_URL,
};
use crate::interfaces::http::middleware::telemetry::{
    AIDLC_BOLT_ID_HEADER, AIDLC_WORKFLOW_ID_HEADER,
};
use crate::state::AppState;

/// Query parameters for `GET /api/k8s/gpu/recommendation`.
#[derive(Debug, Deserialize, Default)]
pub struct GpuRecommendationQuery {
    pub trigger: Option<bool>,
}

/// Request body for `POST /api/section9/snapshots`.
#[derive(Debug, Deserialize, Default)]
pub struct CreateSnapshotRequest {
    pub snapshot_type: Option<String>,
    pub workflow_id: Option<String>,
    pub bolt_id: Option<String>,
}

/// Query parameters for `GET /api/section9/snapshots`.
#[derive(Debug, Deserialize, Default)]
pub struct ListSnapshotsQuery {
    pub limit: Option<usize>,
    pub workflow_id: Option<String>,
    pub snapshot_type: Option<String>,
}

/// Query parameters for `GET /api/section9/snapshots/compare`.
#[derive(Debug, Deserialize, Default)]
pub struct CompareSnapshotsQuery {
    pub pre: Option<String>,
    pub post: Option<String>,
}

fn header_opt(headers: &HeaderMap, primary: &str, fallback: &str) -> Option<String> {
    headers
        .get(primary)
        .or_else(|| headers.get(fallback))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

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

/// GPU model evolution recommendation endpoint (`GET /api/k8s/gpu/recommendation`, Issue #184, #193)
#[utoipa::path(
    get,
    path = "/api/k8s/gpu/recommendation",
    responses(
        (status = 200, description = "GPU utilization & recommendation for Pylos model loading")
    ),
    tag = "section9"
)]
pub async fn gpu_recommendation_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<GpuRecommendationQuery>,
) -> impl IntoResponse {
    let auto_trigger = std::env::var("GPU_AUTO_TRIGGER_BOLT")
        .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
        .unwrap_or(false);
    let trigger = query.trigger.unwrap_or(auto_trigger);
    let workflow_id = header_opt(&headers, AIDLC_WORKFLOW_ID_HEADER, "aidlc-workflow-id");

    let rec = get_gpu_recommendation_with_options(&state, trigger, workflow_id.as_deref()).await;
    Json(rec)
}

/// Trigger a governed Amaraki Construction/GitOps Bolt from GPU recommendation (`POST /api/k8s/gpu/recommendation/trigger`, Issue #193)
#[utoipa::path(
    post,
    path = "/api/k8s/gpu/recommendation/trigger",
    responses(
        (status = 200, description = "Evaluates GPU recommendation and triggers governed Amaraki Bolt when required")
    ),
    tag = "section9"
)]
pub async fn trigger_gpu_recommendation_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let workflow_id = header_opt(&headers, AIDLC_WORKFLOW_ID_HEADER, "aidlc-workflow-id");
    let rec = get_gpu_recommendation_with_options(&state, true, workflow_id.as_deref()).await;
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

/// List persisted Operations / drift snapshots (`GET /api/section9/snapshots`, Issue #193)
pub async fn list_snapshots_handler(
    State(state): State<AppState>,
    Query(query): Query<ListSnapshotsQuery>,
) -> impl IntoResponse {
    let limit = query.limit.unwrap_or(20).clamp(1, 500);
    match list_operations_snapshots(
        &state,
        limit,
        query.workflow_id.as_deref(),
        query.snapshot_type.as_deref(),
    )
    .await
    {
        Ok(snapshots) => (
            StatusCode::OK,
            Json(json!({
                "backend": state.snapshot_repository.backend_name(),
                "count": snapshots.len(),
                "snapshots": snapshots,
            })),
        ),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        ),
    }
}

/// Capture and persist an Operations / drift snapshot (`POST /api/section9/snapshots`, Issue #193)
pub async fn create_snapshot_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Option<Json<CreateSnapshotRequest>>,
) -> impl IntoResponse {
    let body = payload.map(|Json(b)| b).unwrap_or_default();
    let snapshot_type = body.snapshot_type.unwrap_or_else(|| "manual".to_string());
    let workflow_id = body
        .workflow_id
        .or_else(|| header_opt(&headers, AIDLC_WORKFLOW_ID_HEADER, "aidlc-workflow-id"));
    let bolt_id = body
        .bolt_id
        .or_else(|| header_opt(&headers, AIDLC_BOLT_ID_HEADER, "aidlc-bolt-id"));

    match capture_operations_snapshot(&state, &snapshot_type, workflow_id, bolt_id).await {
        Ok(snapshot) => (
            StatusCode::CREATED,
            Json(json!({
                "backend": state.snapshot_repository.backend_name(),
                "snapshot": snapshot,
            })),
        ),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        ),
    }
}

/// Compare two Operations / drift snapshots (`GET /api/section9/snapshots/compare`, Issue #193)
pub async fn compare_snapshots_handler(
    State(state): State<AppState>,
    Query(query): Query<CompareSnapshotsQuery>,
) -> impl IntoResponse {
    match compare_operations_snapshots(&state, query.pre.as_deref(), query.post.as_deref()).await {
        Ok(diff) => (StatusCode::OK, Json(json!(diff))),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

/// Sync a Kubernetes topology snapshot into Memgraph (`POST /api/section9/topology/sync`, #242)
pub async fn sync_topology_graph_handler(
    Json(snapshot): Json<crate::domain::services::topology_graph_service::TopologySnapshot>,
) -> impl IntoResponse {
    let report =
        crate::domain::services::topology_graph_service::sync_snapshot_to_memgraph(&snapshot, None)
            .await;
    let status = if report.status == "synced" {
        StatusCode::OK
    } else {
        StatusCode::BAD_GATEWAY
    };
    (status, Json(json!(report)))
}

#[derive(Debug, Deserialize)]
pub struct EvaluateSreDriftRequest {
    pub metrics: crate::domain::services::agentic_sre_service::ResourceDriftMetrics,
    #[serde(default)]
    pub auto_actions_last_hour: u32,
    #[serde(default = "default_max_auto_actions")]
    pub max_auto_actions_per_hour: u32,
    #[serde(default = "default_drift_threshold_pct")]
    pub drift_threshold_pct: f64,
    #[serde(default)]
    pub emit_feedback: bool,
}

fn default_max_auto_actions() -> u32 {
    3
}

fn default_drift_threshold_pct() -> f64 {
    20.0
}

/// Evaluate Agentic SRE Run H24 remediation & FinOps drift (`POST /api/section9/sre/evaluate`, #243)
pub async fn evaluate_agentic_sre_handler(
    Json(req): Json<EvaluateSreDriftRequest>,
) -> impl IntoResponse {
    let decision = crate::domain::services::agentic_sre_service::decide_bounded_remediation(
        &req.metrics,
        req.auto_actions_last_hour,
        req.max_auto_actions_per_hour,
    );
    let drift_event = crate::domain::services::agentic_sre_service::detect_finops_resource_drift(
        &req.metrics,
        req.drift_threshold_pct,
    );

    if req.emit_feedback {
        if let Some(ref ev) = drift_event {
            let amaraki_url = std::env::var("AMARAKI_URL").unwrap_or_else(|_| {
                crate::domain::services::section9_service::DEFAULT_AMARAKI_URL.to_string()
            });
            let api_key = std::env::var("AMARAKI_API_KEY")
                .ok()
                .filter(|s| !s.trim().is_empty());
            crate::domain::services::agentic_sre_service::emit_factory_feedback(
                &amaraki_url,
                api_key.as_deref(),
                ev,
            )
            .await;
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "decision": decision,
            "finops_drift": drift_event,
        })),
    )
}

#[derive(Debug, Deserialize)]
pub struct SyncMnemosyneTopologyRequest {
    pub snapshot: crate::domain::services::topology_graph_service::TopologySnapshot,
    #[serde(default)]
    pub force: bool,
}

/// Sync a Kubernetes topology snapshot to Mnemosyne Knowledge Graph (`POST /api/section9/topology/sync-mnemosyne`, #247 / T-P4-01)
pub async fn sync_topology_mnemosyne_handler(
    State(state): State<AppState>,
    Json(req): Json<SyncMnemosyneTopologyRequest>,
) -> impl IntoResponse {
    let uc = crate::application::use_cases::SyncTopologyToMnemosyneUseCase::new(
        crate::application::use_cases::sync_topology_use_case::TopologySyncConfig::default(),
        (*state.http_client).clone(),
    );
    let report = uc.sync_snapshot(&req.snapshot, req.force).await;
    let status = if report.status == "synced" || report.status == "unchanged" {
        StatusCode::OK
    } else {
        StatusCode::BAD_GATEWAY
    };
    (status, Json(json!(report)))
}

#[derive(Debug, Deserialize)]
pub struct GeneratePostMortemRequest {
    pub incident: crate::application::use_cases::bounded_remediation_use_case::IncidentClosureInput,
    #[serde(default)]
    pub publish_to_mnemosyne: bool,
}

/// Generate an OTLP-correlated SRE Post-Mortem draft (`POST /api/section9/sre/post-mortem`, #247 / T-P4-04)
pub async fn generate_post_mortem_handler(
    State(state): State<AppState>,
    Json(req): Json<GeneratePostMortemRequest>,
) -> impl IntoResponse {
    let draft =
        crate::application::use_cases::bounded_remediation_use_case::generate_post_mortem_draft(
            &req.incident,
        );

    let published = if req.publish_to_mnemosyne {
        let mnemosyne_url =
            std::env::var("MNEMOSYNE_URL").unwrap_or_else(|_| DEFAULT_MNEMOSYNE_URL.to_string());
        let api_key = std::env::var("MNEMOSYNE_API_KEY")
            .ok()
            .filter(|s| !s.trim().is_empty());
        crate::application::use_cases::BoundedRemediationUseCase::publish_post_mortem_to_mnemosyne(
            &state.http_client,
            &mnemosyne_url,
            api_key.as_deref(),
            &draft,
        )
        .await
    } else {
        false
    };

    (
        StatusCode::OK,
        Json(json!({
            "published_to_mnemosyne": published,
            "post_mortem": draft,
        })),
    )
}
