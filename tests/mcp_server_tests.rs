//! Integration & unit tests for Issue #192:
//! - Standard Streamable HTTP JSON-RPC 2.0 MCP Server (`POST /mcp`)
//! - `McpService` outgoing JSON-RPC 2.0 `tools/call` client

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
    routing::post,
    Extension, Json, Router,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::OnceCell;
use tower::ServiceExt;

use kusanagi::domain::services::audit_service::{AuditOutcome, AuditService};
use kusanagi::domain::services::mcp_service::McpService;
use kusanagi::interfaces::http::handlers::core::mcp_server::{list_mcp_tools, mcp_handler};
use kusanagi::interfaces::http::middleware::auth::{AuthConfig, Role, TokenEntry};
use kusanagi::state::AppState;
use kusanagi::AdvancedCache;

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

fn test_auth_config() -> Arc<AuthConfig> {
    Arc::new(AuthConfig {
        tokens: vec![
            TokenEntry {
                token: "operator-token".to_string(),
                role: Role::Operator,
                actor: "pylos-operator".to_string(),
            },
            TokenEntry {
                token: "viewer-token".to_string(),
                role: Role::Viewer,
                actor: "readonly-viewer".to_string(),
            },
        ],
        approval_tokens: vec!["hitl-approved-123".to_string()],
    })
}

async fn build_mcp_router(auth: Arc<AuthConfig>, audit: Arc<AuditService>) -> Router {
    let state = shared_app_state().await;
    Router::new()
        .route("/mcp", post(mcp_handler))
        .layer(Extension(auth))
        .layer(Extension(audit))
        .with_state(state)
}

async fn post_mcp(
    app: &Router,
    body: Value,
    extra_headers: Vec<(&str, &str)>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header(header::CONTENT_TYPE, "application/json");
    for (k, v) in extra_headers {
        builder = builder.header(k, v);
    }
    let req = builder
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap();

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let json_val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json_val)
}

#[tokio::test]
async fn mcp_initialize_and_notifications_and_ping() {
    let app = build_mcp_router(test_auth_config(), Arc::new(AuditService::with_path(None))).await;

    // 1. initialize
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
        vec![],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["jsonrpc"], "2.0");
    assert_eq!(resp["id"], 1);
    assert_eq!(resp["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(resp["result"]["serverInfo"]["name"], "kusanagi");
    assert!(resp["result"]["capabilities"]["tools"].is_object());

    // 2. notifications/initialized -> 202 Accepted
    let (status, _) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // 3. ping -> {}
    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": "ping-1",
            "method": "ping"
        }),
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["id"], "ping-1");
    assert_eq!(resp["result"], json!({}));
}

#[tokio::test]
async fn mcp_tools_list_exposes_all_9_tools_with_annotations() {
    let app = build_mcp_router(test_auth_config(), Arc::new(AuditService::with_path(None))).await;

    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list"
        }),
        vec![],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let tools = resp["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 9);

    let read_only_expected = [
        "kusanagi_briefing",
        "k8s_cluster_status",
        "argocd_status",
        "trivy_vulnerabilities",
        "gpu_status",
        "gpu_recommendation",
    ];
    let destructive_expected = ["argocd_sync", "gpu_scale", "pod_delete_errors"];

    for name in read_only_expected {
        let tool = tools
            .iter()
            .find(|t| t["name"] == name)
            .unwrap_or_else(|| panic!("Missing read-only tool: {}", name));
        assert_eq!(tool["annotations"]["readOnlyHint"], json!(true));
        assert_eq!(tool["annotations"]["destructiveHint"], json!(false));
    }

    for name in destructive_expected {
        let tool = tools
            .iter()
            .find(|t| t["name"] == name)
            .unwrap_or_else(|| panic!("Missing destructive tool: {}", name));
        assert_eq!(tool["annotations"]["readOnlyHint"], json!(false));
        assert_eq!(tool["annotations"]["destructiveHint"], json!(true));
    }

    // Also verify list_mcp_tools() directly
    assert_eq!(list_mcp_tools().len(), 9);
}

#[tokio::test]
async fn mcp_tools_call_readonly_and_errors() {
    let app = build_mcp_router(test_auth_config(), Arc::new(AuditService::with_path(None))).await;

    // Read-only tool: gpu_recommendation (works offline with graceful telemetry fallback)
    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "gpu_recommendation",
                "arguments": {}
            }
        }),
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["result"]["isError"], json!(false));
    let content_text = resp["result"]["content"][0]["text"]
        .as_str()
        .expect("text content");
    let parsed: Value = serde_json::from_str(content_text).expect("valid JSON in content text");
    assert!(parsed.get("action").is_some());

    // Unknown tool -> JSON-RPC -32602
    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "nonexistent_tool", "arguments": {} }
        }),
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["error"]["code"], -32602);

    // Unknown method -> JSON-RPC -32601
    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "unknown/method"
        }),
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["error"]["code"], -32601);
}

#[tokio::test]
async fn mcp_mutating_tools_enforce_rbac_hitl_and_audit() {
    let audit = Arc::new(AuditService::with_path(None));
    let app = build_mcp_router(test_auth_config(), audit.clone()).await;

    // 1. Unauthenticated call to destructive tool -> denied
    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "argocd_sync",
                "arguments": { "app_name": "kusanagi" }
            }
        }),
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["result"]["isError"], json!(true));
    assert!(resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Authentication required"));

    // 2. Viewer role -> forbidden
    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "gpu_scale",
                "arguments": {
                    "namespace": "gpu",
                    "deployment": "facefusion",
                    "replicas": 1,
                    "dry_run": true
                }
            }
        }),
        vec![("Authorization", "Bearer viewer-token")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["result"]["isError"], json!(true));
    assert!(resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Insufficient permissions"));

    // 3. Operator without approval_token and without dry_run -> HITL denied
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
        vec![("Authorization", "Bearer operator-token")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["result"]["isError"], json!(true));
    assert!(resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("HITL approval_token required"));

    // 4. Operator with dry_run: true -> allowed dry-run & audited
    let (status, resp) = post_mcp(
        &app,
        json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": {
                "name": "gpu_scale",
                "arguments": {
                    "namespace": "gpu",
                    "deployment": "facefusion",
                    "replicas": 0,
                    "dry_run": true
                }
            }
        }),
        vec![("Authorization", "Bearer operator-token")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resp["result"]["isError"], json!(false));
    let dry_run_body: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(dry_run_body["dry_run"], json!(true));
    assert_eq!(dry_run_body["would_execute"], "MCP tools/call gpu_scale");

    let entries = audit.recent(10);
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[0].outcome, AuditOutcome::DryRun);
    assert_eq!(entries[1].outcome, AuditOutcome::Denied);
}

#[tokio::test]
async fn mcp_service_outgoing_uses_json_rpc_2_0() {
    let mock_server = Router::new().route(
        "/mcp",
        post(|Json(payload): Json<Value>| async move {
            assert_eq!(payload["jsonrpc"], "2.0");
            assert_eq!(payload["method"], "tools/call");
            assert_eq!(payload["params"]["name"], "get_inventory_summary");
            assert!(payload["id"].is_number());

            Json(json!({
                "jsonrpc": "2.0",
                "id": payload["id"],
                "result": {
                    "content": [{
                        "type": "text",
                        "text": "{\"devices\": 7, \"status\": \"online\"}"
                    }],
                    "isError": false
                }
            }))
        }),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, mock_server).await.unwrap();
    });

    let cache = Arc::new(AdvancedCache::new(std::time::Duration::from_secs(60)));
    let service = McpService::new(None, cache);
    let url = format!("http://{}/mcp", addr);

    let result = service
        .call_tool(&url, "get_inventory_summary", json!({}))
        .await
        .expect("call_tool should succeed");

    assert_eq!(result["devices"], 7);
    assert_eq!(result["status"], "online");
}
