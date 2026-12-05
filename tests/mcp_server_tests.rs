//! Integration tests for Issue #192:
//! - Streamable HTTP JSON-RPC 2.0 MCP server (`POST /mcp`)
//! - `initialize`, `notifications/initialized`, `tools/list` (with annotations), `tools/call`
//! - Read-only tools vs destructive tools (HITL gate + RBAC + Audit trail)

use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

use kusanagi::domain::services::audit_service::{AuditOutcome, AuditService};
use kusanagi::interfaces::http::middleware::auth::{AuthConfig, Role, TokenEntry};
use kusanagi::interfaces::http::routes::configure_routes;
use kusanagi::state::AppState;

fn test_auth_config() -> Arc<AuthConfig> {
    Arc::new(AuthConfig {
        tokens: vec![
            TokenEntry {
                token: "operator-secret-token".to_string(),
                role: Role::Operator,
                actor: "pylos-operator".to_string(),
            },
            TokenEntry {
                token: "viewer-secret-token".to_string(),
                role: Role::Viewer,
                actor: "readonly-viewer".to_string(),
            },
        ],
        approval_tokens: vec!["hitl-approved-123".to_string()],
    })
}

async fn post_mcp(
    app: &axum::Router,
    body: Value,
    bearer: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream");

    if let Some(tok) = bearer {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {}", tok));
    }
    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
    }

    let req = builder.body(Body::from(body.to_string())).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let json_body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json_body)
}

#[tokio::test]
async fn mcp_initialize_and_notifications_initialized() {
    let audit = Arc::new(AuditService::with_path(None));
    let state = AppState::for_testing(test_auth_config(), audit);
    let app = configure_routes(state);

    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "pylos", "version": "1.0.0" }
            }
        }),
        None,
        &[],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["jsonrpc"], "2.0");
    assert_eq!(resp["id"], 1);
    assert_eq!(resp["result"]["serverInfo"]["name"], "kusanagi");
    assert!(resp["result"]["capabilities"]["tools"].is_object());

    // Notification (no id) -> 202 Accepted
    let (notif_status, _) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
        None,
        &[],
    )
    .await;
    assert_eq!(notif_status, StatusCode::ACCEPTED);
}

#[tokio::test]
async fn mcp_tools_list_exposes_all_9_annotated_tools() {
    let audit = Arc::new(AuditService::with_path(None));
    let state = AppState::for_testing(test_auth_config(), audit);
    let app = configure_routes(state);

    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }),
        None,
        &[],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let tools = resp["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 9);

    let readonly_expected = [
        "kusanagi_briefing",
        "k8s_cluster_status",
        "argocd_status",
        "trivy_vulnerabilities",
        "gpu_status",
        "gpu_recommendation",
    ];
    for name in readonly_expected {
        let tool = tools.iter().find(|t| t["name"] == name).expect(name);
        assert_eq!(tool["annotations"]["readOnlyHint"], true, "{}", name);
        assert_eq!(tool["annotations"]["destructiveHint"], false, "{}", name);
    }

    let destructive_expected = ["argocd_sync", "gpu_scale", "pod_delete_errors"];
    for name in destructive_expected {
        let tool = tools.iter().find(|t| t["name"] == name).expect(name);
        assert_eq!(tool["annotations"]["destructiveHint"], true, "{}", name);
        assert_eq!(tool["annotations"]["readOnlyHint"], false, "{}", name);
    }
}

#[tokio::test]
async fn mcp_tools_call_readonly_trivy_and_gpu_recommendation() {
    let audit = Arc::new(AuditService::with_path(None));
    let state = AppState::for_testing(test_auth_config(), audit);
    let app = configure_routes(state);

    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "trivy_vulnerabilities",
                "arguments": {}
            }
        }),
        None,
        &[],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["result"]["isError"], false);
    assert_eq!(resp["result"]["structuredContent"]["total_reports"], 1);
    assert_eq!(
        resp["result"]["structuredContent"]["total_vulnerabilities"],
        2
    );
    assert!(resp["result"]["content"][0]["text"].is_string());

    let (status2, resp2) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "gpu_recommendation",
                "arguments": {}
            }
        }),
        None,
        &[],
    )
    .await;
    assert_eq!(status2, StatusCode::OK);
    assert_eq!(resp2["result"]["isError"], false);
    assert!(resp2["result"]["structuredContent"]["action"].is_string());
}

#[tokio::test]
async fn mcp_tools_call_destructive_enforces_rbac_hitl_and_audit() {
    let audit = Arc::new(AuditService::with_path(None));
    let state = AppState::for_testing(test_auth_config(), audit.clone());
    let app = configure_routes(state);

    // 1. Unauthenticated -> 401 + -32001
    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "gpu_scale",
                "arguments": { "namespace": "ai", "deployment": "facefusion", "replicas": 1 }
            }
        }),
        None,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(resp["error"]["code"], -32001);

    // 2. Viewer role -> 403 + -32003
    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "argocd_sync",
                "arguments": { "app_name": "kusanagi", "dry_run": true }
            }
        }),
        Some("viewer-secret-token"),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(resp["error"]["code"], -32003);

    // 3. Operator without approval_token or dry_run -> 403 + -32003
    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "name": "pod_delete_errors",
                "arguments": {}
            }
        }),
        Some("operator-secret-token"),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(resp["error"]["code"], -32003);

    // 4. Operator with dry_run: true -> 200 OK + DryRun audit entry
    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": {
                "name": "gpu_scale",
                "arguments": {
                    "namespace": "ai",
                    "deployment": "facefusion",
                    "replicas": 1,
                    "dry_run": true
                }
            }
        }),
        Some("operator-secret-token"),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["result"]["isError"], false);
    assert_eq!(resp["result"]["structuredContent"]["dry_run"], true);
    assert_eq!(
        resp["result"]["structuredContent"]["would_execute"],
        "MCP tools/call gpu_scale"
    );

    let entries = audit.recent(10);
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[0].outcome, AuditOutcome::DryRun);
    assert_eq!(entries[1].outcome, AuditOutcome::Denied);
}

#[tokio::test]
async fn mcp_unknown_method_and_invalid_jsonrpc_version() {
    let audit = Arc::new(AuditService::with_path(None));
    let state = AppState::for_testing(test_auth_config(), audit);
    let app = configure_routes(state);

    let (status, resp) = post_mcp(
        &app,
        json!({ "jsonrpc": "1.0", "id": 1, "method": "initialize" }),
        None,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(resp["error"]["code"], -32600);

    let (status, resp) = post_mcp(
        &app,
        json!({ "jsonrpc": "2.0", "id": 99, "method": "unknown/method" }),
        None,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["error"]["code"], -32601);
}
