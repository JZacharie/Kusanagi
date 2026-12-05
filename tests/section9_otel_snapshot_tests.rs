//! Integration tests for Issue #193:
//! - W3C `traceparent` + `aidlc.workflow_id` / `aidlc.bolt_id` middleware propagation
//! - Operations / drift snapshot persistence (`POST /api/section9/snapshots`, `GET /api/section9/snapshots`, `GET /api/section9/snapshots/compare`)

use axum::{
    body::Body,
    http::{Request, StatusCode},
    middleware,
    routing::get,
    Router,
};
use serde_json::{json, Value};
use tokio::sync::OnceCell;
use tower::ServiceExt;

use kusanagi::interfaces::http::handlers::core::section9::{
    compare_snapshots_handler, create_snapshot_handler, gpu_recommendation_handler,
    list_snapshots_handler,
};
use kusanagi::interfaces::http::middleware::telemetry::trace_context_middleware;
use kusanagi::state::AppState;

static TEST_STATE: OnceCell<AppState> = OnceCell::const_new();

async fn shared_app_state() -> AppState {
    TEST_STATE
        .get_or_init(|| async {
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            AppState::new().await.expect("AppState::new failed")
        })
        .await
        .clone()
}

fn build_test_router(state: AppState) -> Router {
    Router::new()
        .route(
            "/api/section9/snapshots",
            get(list_snapshots_handler).post(create_snapshot_handler),
        )
        .route(
            "/api/section9/snapshots/compare",
            get(compare_snapshots_handler),
        )
        .route(
            "/api/k8s/gpu/recommendation",
            get(gpu_recommendation_handler),
        )
        .layer(middleware::from_fn(trace_context_middleware))
        .with_state(state)
}

#[tokio::test]
async fn traceparent_and_aidlc_headers_propagate_through_middleware() {
    let state = shared_app_state().await;
    let app = build_test_router(state);

    let incoming_tp = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
    let req = Request::builder()
        .method("GET")
        .uri("/api/k8s/gpu/recommendation")
        .header("traceparent", incoming_tp)
        .header("x-aidlc-workflow-id", "wf-193-test")
        .header("x-aidlc-bolt-id", "bolt-42")
        .body(Body::empty())
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let resp_tp = resp
        .headers()
        .get("traceparent")
        .and_then(|v| v.to_str().ok())
        .expect("traceparent should be present in response headers");
    assert!(
        resp_tp.starts_with("00-4bf92f3577b34da6a3ce929d0e0e4736-"),
        "expected traceparent to preserve incoming trace-id, got: {}",
        resp_tp
    );
}

#[tokio::test]
async fn snapshots_can_be_created_listed_and_compared() {
    let state = shared_app_state().await;
    let app = build_test_router(state);

    // 1. Create pre_deploy snapshot
    let create_pre = Request::builder()
        .method("POST")
        .uri("/api/section9/snapshots")
        .header("content-type", "application/json")
        .header("x-aidlc-workflow-id", "wf-193-gate")
        .header("x-aidlc-bolt-id", "bolt-pre")
        .body(Body::from(
            json!({ "snapshot_type": "pre_deploy" }).to_string(),
        ))
        .unwrap();

    let pre_resp = app.clone().oneshot(create_pre).await.unwrap();
    assert_eq!(pre_resp.status(), StatusCode::CREATED);
    let pre_bytes = axum::body::to_bytes(pre_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let pre_json: Value = serde_json::from_slice(&pre_bytes).unwrap();
    let pre_id = pre_json["snapshot"]["id"].as_str().unwrap().to_string();
    assert_eq!(pre_json["snapshot"]["workflow_id"], "wf-193-gate");
    assert_eq!(pre_json["snapshot"]["snapshot_type"], "pre_deploy");

    // 2. Create post_deploy snapshot
    let create_post = Request::builder()
        .method("POST")
        .uri("/api/section9/snapshots")
        .header("content-type", "application/json")
        .header("x-aidlc-workflow-id", "wf-193-gate")
        .header("x-aidlc-bolt-id", "bolt-post")
        .body(Body::from(
            json!({ "snapshot_type": "post_deploy" }).to_string(),
        ))
        .unwrap();

    let post_resp = app.clone().oneshot(create_post).await.unwrap();
    assert_eq!(post_resp.status(), StatusCode::CREATED);
    let post_bytes = axum::body::to_bytes(post_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let post_json: Value = serde_json::from_slice(&post_bytes).unwrap();
    let post_id = post_json["snapshot"]["id"].as_str().unwrap().to_string();

    // 3. List snapshots filtered by workflow_id
    let list_req = Request::builder()
        .method("GET")
        .uri("/api/section9/snapshots?workflow_id=wf-193-gate&limit=10")
        .body(Body::empty())
        .unwrap();
    let list_resp = app.clone().oneshot(list_req).await.unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_bytes = axum::body::to_bytes(list_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let list_json: Value = serde_json::from_slice(&list_bytes).unwrap();
    assert!(list_json["count"].as_u64().unwrap() >= 2);

    // 4. Compare pre & post snapshots
    let cmp_req = Request::builder()
        .method("GET")
        .uri(format!(
            "/api/section9/snapshots/compare?pre={}&post={}",
            pre_id, post_id
        ))
        .body(Body::empty())
        .unwrap();
    let cmp_resp = app.oneshot(cmp_req).await.unwrap();
    assert_eq!(cmp_resp.status(), StatusCode::OK);
    let cmp_bytes = axum::body::to_bytes(cmp_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let cmp_json: Value = serde_json::from_slice(&cmp_bytes).unwrap();
    assert_eq!(cmp_json["pre_snapshot_id"], pre_id);
    assert_eq!(cmp_json["post_snapshot_id"], post_id);
    assert!(cmp_json["gate_passed"].is_boolean());
}
