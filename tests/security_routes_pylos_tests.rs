//! Integration & unit tests for Issue #191:
//! - Auth/RBAC, HITL gate (dry_run & approval_token), and immutable Audit log on destructive routes
//! - Pylos metrics auth header integration
//! - LlmService routing via Pylos gateway with Virtual Key

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
    middleware,
    routing::{delete, get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use tokio::net::TcpListener;
use tower::ServiceExt;

use kusanagi::domain::entities::llm::{LlmConfig, LlmProvider};
use kusanagi::domain::services::audit_service::{AuditOutcome, AuditService};
use kusanagi::domain::services::llm_service::LlmService;
use kusanagi::interfaces::http::handlers::monitoring::pylos::fetch_pylos_metrics;
use kusanagi::interfaces::http::middleware::auth::{
    mutating_guard, require_audit_read_auth, AuthConfig, Role, TokenEntry,
};

fn test_auth_config() -> Arc<AuthConfig> {
    Arc::new(AuthConfig {
        tokens: vec![
            TokenEntry {
                token: "admin-secret-token".to_string(),
                role: Role::Admin,
                actor: "joseph-admin".to_string(),
            },
            TokenEntry {
                token: "operator-secret-token".to_string(),
                role: Role::Operator,
                actor: "ci-operator".to_string(),
            },
            TokenEntry {
                token: "viewer-secret-token".to_string(),
                role: Role::Viewer,
                actor: "readonly-viewer".to_string(),
            },
        ],
        approval_tokens: vec!["test-ok".to_string()],
    })
}

fn build_protected_test_router(
    auth: Arc<AuthConfig>,
    audit: Arc<AuditService>,
    executed_count: Arc<AtomicUsize>,
) -> Router {
    let exec_op = executed_count.clone();
    let exec_admin = executed_count;

    let operator_routes = Router::new()
        .route(
            "/api/k8s/gpu/scale",
            post(move || {
                let c = exec_op.clone();
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Json(json!({ "success": true, "scaled": true }))
                }
            }),
        )
        .route(
            "/api/argocd/sync",
            post(|| async { Json(json!({ "success": true })) }),
        )
        .route(
            "/api/pods/force-delete",
            post(|| async { Json(json!({ "success": true })) }),
        )
        .route(
            "/api/pods/delete-error-pods",
            post(|| async { Json(json!({ "success": true })) }),
        )
        .layer(middleware::from_fn({
            let auth = auth.clone();
            let audit = audit.clone();
            move |req, next| mutating_guard(auth.clone(), audit.clone(), Role::Operator, req, next)
        }));

    let admin_routes = Router::new()
        .route(
            "/api/github/promote",
            post(move || {
                let c = exec_admin.clone();
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Json(json!({ "success": true, "promoted": true }))
                }
            }),
        )
        .route(
            "/api/proxmox/volume/{server}/{node}/{storage}/{volume}",
            delete(|| async { Json(json!({ "success": true })) }),
        )
        .route(
            "/api/proxmox/deploy-compose",
            post(|| async { Json(json!({ "success": true })) }),
        )
        .layer(middleware::from_fn({
            let auth = auth.clone();
            let audit = audit.clone();
            move |req, next| mutating_guard(auth.clone(), audit.clone(), Role::Admin, req, next)
        }));

    let audit_routes = Router::new()
        .route(
            "/api/audit/logs",
            get({
                let audit = audit.clone();
                move || {
                    let entries = audit.recent(50);
                    async move { Json(json!({ "success": true, "data": { "entries": entries } })) }
                }
            }),
        )
        .layer(middleware::from_fn(move |req, next| {
            require_audit_read_auth(auth.clone(), req, next)
        }));

    Router::new()
        .merge(operator_routes)
        .merge(admin_routes)
        .merge(audit_routes)
}

#[tokio::test]
async fn test_destructive_routes_reject_unauthenticated_calls() {
    let auth = test_auth_config();
    let audit = Arc::new(AuditService::with_path(None));
    let exec_count = Arc::new(AtomicUsize::new(0));
    let app = build_protected_test_router(auth, audit.clone(), exec_count.clone());

    let endpoints = [
        ("POST", "/api/k8s/gpu/scale"),
        ("POST", "/api/argocd/sync"),
        ("POST", "/api/pods/force-delete"),
        ("POST", "/api/pods/delete-error-pods"),
        ("POST", "/api/github/promote"),
        ("DELETE", "/api/proxmox/volume/pve1/node1/local-lvm/vm-100"),
        ("POST", "/api/proxmox/deploy-compose"),
    ];

    for (method, path) in endpoints {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::UNAUTHORIZED,
            "Expected 401 for unauthenticated {} {}",
            method,
            path
        );
    }

    assert_eq!(exec_count.load(Ordering::SeqCst), 0);
    let entries = audit.recent(20);
    assert_eq!(entries.len(), 7);
    assert!(entries
        .iter()
        .all(|e| e.outcome == AuditOutcome::Denied && e.status_code == 401));
}

#[tokio::test]
async fn test_rbac_rejects_viewer_and_non_admin_promote() {
    let auth = test_auth_config();
    let audit = Arc::new(AuditService::with_path(None));
    let exec_count = Arc::new(AtomicUsize::new(0));
    let app = build_protected_test_router(auth, audit.clone(), exec_count.clone());

    // Viewer cannot mutate
    let req = Request::builder()
        .method("POST")
        .uri("/api/k8s/gpu/scale")
        .header(header::AUTHORIZATION, "Bearer viewer-secret-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"approval_token":"test-ok"}"#))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // Operator cannot call Admin-only /api/github/promote
    let req = Request::builder()
        .method("POST")
        .uri("/api/github/promote")
        .header(header::AUTHORIZATION, "Bearer operator-secret-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"approval_token":"test-ok"}"#))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    assert_eq!(exec_count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn test_hitl_dry_run_and_approval_token_flow_with_audit() {
    let auth = test_auth_config();
    let audit = Arc::new(AuditService::with_path(None));
    let exec_count = Arc::new(AtomicUsize::new(0));
    let app = build_protected_test_router(auth, audit.clone(), exec_count.clone());

    // 1. Missing approval_token without dry_run -> 403
    let req = Request::builder()
        .method("POST")
        .uri("/api/k8s/gpu/scale")
        .header(header::AUTHORIZATION, "Bearer operator-secret-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"namespace":"ai","deployment":"vllm","replicas":1}"#,
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    assert_eq!(exec_count.load(Ordering::SeqCst), 0);

    // 2. dry_run: true -> 200 without executing handler
    let req = Request::builder()
        .method("POST")
        .uri("/api/k8s/gpu/scale")
        .header(header::AUTHORIZATION, "Bearer operator-secret-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"dry_run":true,"namespace":"ai","deployment":"vllm","replicas":1}"#,
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body_bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body_json: Value = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(body_json["data"]["dry_run"], json!(true));
    assert_eq!(exec_count.load(Ordering::SeqCst), 0);

    // 3. Valid approval_token + X-Approval-Id -> 200 and executes handler + audits actor/action/approval_id
    let req = Request::builder()
        .method("POST")
        .uri("/api/k8s/gpu/scale")
        .header(header::AUTHORIZATION, "Bearer operator-secret-token")
        .header("X-Approval-Id", "apr-2026-191")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"approval_token":"test-ok","namespace":"ai","deployment":"vllm","replicas":1}"#))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(exec_count.load(Ordering::SeqCst), 1);

    let entries = audit.recent(10);
    assert_eq!(entries[0].actor, "ci-operator");
    assert_eq!(entries[0].action, "POST /api/k8s/gpu/scale");
    assert_eq!(entries[0].approval_id, "apr-2026-191");
    assert_eq!(entries[0].outcome, AuditOutcome::Allowed);
    // Ensure raw approval_token is never leaked into audit entry
    let serialized = serde_json::to_string(&entries[0]).unwrap();
    assert!(!serialized.contains("test-ok"));
}

#[tokio::test]
async fn test_pylos_metrics_sends_bearer_auth_and_returns_real_data() {
    const EXPECTED_KEY: &str = "pylos-vk-test-123";
    let app = Router::new()
        .route("/health", get(|| async { Json(json!({ "status": "ok" })) }))
        .route(
            "/v1/models",
            get(|headers: axum::http::HeaderMap| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if auth == format!("Bearer {}", EXPECTED_KEY) {
                    (
                        StatusCode::OK,
                        Json(
                            json!({ "data": [{ "id": "qwen2.5-72b" }, { "id": "gpt-oss-120b" }] }),
                        ),
                    )
                } else {
                    (
                        StatusCode::UNAUTHORIZED,
                        Json(json!({ "error": "unauthorized" })),
                    )
                }
            }),
        )
        .route(
            "/api/logs/stats",
            get(|headers: axum::http::HeaderMap| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if auth == format!("Bearer {}", EXPECTED_KEY) {
                    (
                        StatusCode::OK,
                        Json(json!({ "total_requests": 42, "error_rate": 0.0 })),
                    )
                } else {
                    (
                        StatusCode::UNAUTHORIZED,
                        Json(json!({ "error": "unauthorized" })),
                    )
                }
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = reqwest::Client::new();
    let base_url = format!("http://{}", addr);
    let metrics = fetch_pylos_metrics(&client, &base_url, Some(EXPECTED_KEY)).await;

    assert_eq!(metrics["healthy"], json!(true));
    assert_eq!(metrics["auth_configured"], json!(true));
    assert_eq!(metrics["model_count"], json!(2));
    assert_eq!(metrics["stats"]["total_requests"], json!(42));
}

#[tokio::test]
async fn test_llm_service_routes_via_pylos_with_virtual_key() {
    const EXPECTED_VK: &str = "pylos-virtual-key-abc";
    let app = Router::new().route(
        "/v1/chat/completions",
        post(
            |headers: axum::http::HeaderMap, Json(body): Json<Value>| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if auth != format!("Bearer {}", EXPECTED_VK) {
                    return (
                        StatusCode::UNAUTHORIZED,
                        Json(json!({ "error": "bad virtual key" })),
                    );
                }
                let model = body["model"].as_str().unwrap_or("unknown");
                (
                    StatusCode::OK,
                    Json(json!({
                        "choices": [{
                            "message": { "content": format!("routed-via-pylos:{}", model) }
                        }]
                    })),
                )
            },
        ),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let config = LlmConfig {
        provider: LlmProvider::Pylos,
        base_url: format!("http://{}/v1", addr),
        api_key: Some(EXPECTED_VK.to_string()),
        model: "qwen-coder".to_string(),
        timeout_secs: 5,
        max_retries: 1,
        temperature: 0.2,
        max_tokens: 128,
    };
    assert!(config.is_valid());
    let service = LlmService::with_config(config);
    let result = service.complete("hello").await.unwrap();
    assert_eq!(result, "routed-via-pylos:qwen-coder");
    assert_eq!(LlmProvider::default(), LlmProvider::Pylos);
}
