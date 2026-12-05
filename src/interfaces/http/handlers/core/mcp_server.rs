//! MCP Streamable HTTP JSON-RPC 2.0 Server (`POST /mcp`)
//!
//! Exposes Kusanagi diagnostics (read-only) and cluster actions (destructive, HITL-gated)
//! as standard MCP tools consumable by Pylos `McpToolRegistry` and Section 9 agents.

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use serde_json::{json, Value};
use tracing::{info, warn};

use crate::domain::entities::mcp::{
    JsonRpcRequest, JsonRpcResponse, McpContentItem, McpToolAnnotations, McpToolCallResult,
    McpToolDefinition,
};
use crate::domain::services::audit_service::{AuditEntry, AuditOutcome};
use crate::domain::services::{argocd_service, section9_service};
use crate::interfaces::http::handlers::k8s::gpu_handlers::{
    collect_gpu_status, scale_gpu_deployment,
};
use crate::interfaces::http::middleware::auth::{extract_bearer, Role};
use crate::state::AppState;

const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

const DESTRUCTIVE_TOOLS: &[&str] = &["argocd_sync", "gpu_scale", "pod_delete_errors"];

/// Build the static catalog of Kusanagi MCP tools with annotations.
pub fn list_mcp_tools() -> Vec<McpToolDefinition> {
    let readonly = Some(McpToolAnnotations {
        read_only_hint: Some(true),
        destructive_hint: Some(false),
        idempotent_hint: Some(true),
        open_world_hint: Some(false),
    });

    let destructive = Some(McpToolAnnotations {
        read_only_hint: Some(false),
        destructive_hint: Some(true),
        idempotent_hint: Some(false),
        open_world_hint: Some(true),
    });

    vec![
        McpToolDefinition {
            name: "kusanagi_briefing".to_string(),
            description: "Get unified Section 9 cluster briefing (ArgoCD, Trivy, GPU, alerts, pods, MQTT, Home Assistant)".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: readonly.clone(),
        },
        McpToolDefinition {
            name: "k8s_cluster_status".to_string(),
            description: "Get Kubernetes cluster overview (nodes, pods, deployments, health)".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "force_refresh": { "type": "boolean", "description": "Bypass cache and refresh from Kubernetes API" }
                },
                "additionalProperties": false
            }),
            annotations: readonly.clone(),
        },
        McpToolDefinition {
            name: "argocd_status".to_string(),
            description: "Get ArgoCD applications sync and health status".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "refresh": { "type": "boolean", "description": "Force refresh from ArgoCD API" }
                },
                "additionalProperties": false
            }),
            annotations: readonly.clone(),
        },
        McpToolDefinition {
            name: "trivy_vulnerabilities".to_string(),
            description: "Get Trivy security vulnerability summary across cluster images".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: readonly.clone(),
        },
        McpToolDefinition {
            name: "gpu_status".to_string(),
            description: "Get GPU nodes telemetry (DCGM utilization, temperature, VRAM, power), GPU pods, and managed workloads".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "refresh": { "type": "boolean", "description": "Bypass 10s cache and query Prometheus/K8s" }
                },
                "additionalProperties": false
            }),
            annotations: readonly.clone(),
        },
        McpToolDefinition {
            name: "gpu_recommendation".to_string(),
            description: "Evaluate GPU state and recommend model load, unload, or thermal throttle action".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: readonly,
        },
        McpToolDefinition {
            name: "argocd_sync".to_string(),
            description: "Trigger an ArgoCD application sync or hard refresh (requires Operator Bearer token + HITL approval_token or dry_run: true)".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "app_name": { "type": "string", "description": "ArgoCD application name" },
                    "refresh": { "type": "boolean", "description": "Refresh instead of full sync" },
                    "dry_run": { "type": "boolean", "description": "Validate and audit without executing" },
                    "approval_token": { "type": "string", "description": "HITL approval token" }
                },
                "required": ["app_name"],
                "additionalProperties": false
            }),
            annotations: destructive.clone(),
        },
        McpToolDefinition {
            name: "gpu_scale".to_string(),
            description: "Scale a Kubernetes GPU deployment replicas (requires Operator Bearer token + HITL approval_token or dry_run: true)".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "namespace": { "type": "string", "description": "Target Kubernetes namespace" },
                    "deployment": { "type": "string", "description": "Target deployment name" },
                    "replicas": { "type": "integer", "minimum": 0, "description": "Desired replica count" },
                    "dry_run": { "type": "boolean", "description": "Validate and audit without executing" },
                    "approval_token": { "type": "string", "description": "HITL approval token" }
                },
                "required": ["namespace", "deployment", "replicas"],
                "additionalProperties": false
            }),
            annotations: destructive.clone(),
        },
        McpToolDefinition {
            name: "pod_delete_errors".to_string(),
            description: "Delete pods in Error/Failed/Evicted state across the cluster (requires Operator Bearer token + HITL approval_token or dry_run: true)".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "dry_run": { "type": "boolean", "description": "Validate and audit without executing" },
                    "approval_token": { "type": "string", "description": "HITL approval token" }
                },
                "additionalProperties": false
            }),
            annotations: destructive,
        },
    ]
}

fn jsonrpc_ok(id: Value, result: Value) -> Response {
    (StatusCode::OK, Json(JsonRpcResponse::success(id, result))).into_response()
}

fn jsonrpc_err(status: StatusCode, id: Value, code: i64, message: impl Into<String>) -> Response {
    (
        status,
        Json(JsonRpcResponse::error(id, code, message, None)),
    )
        .into_response()
}

fn mcp_tool_ok(value: Value) -> Result<Value, String> {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string());
    let res = McpToolCallResult {
        content: vec![McpContentItem {
            content_type: "text".to_string(),
            text,
        }],
        structured_content: Some(value),
        is_error: Some(false),
    };
    serde_json::to_value(res).map_err(|e| e.to_string())
}

fn mcp_tool_error(message: impl Into<String>) -> Value {
    let res = McpToolCallResult {
        content: vec![McpContentItem {
            content_type: "text".to_string(),
            text: message.into(),
        }],
        structured_content: None,
        is_error: Some(true),
    };
    serde_json::to_value(res).unwrap_or_else(|_| json!({ "isError": true }))
}

fn fingerprint_token(tok: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in tok.as_bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("hitl-{:016x}", hash)
}

enum HitlGateDecision {
    Execute {
        actor: String,
        role: String,
        approval_id: String,
    },
    DryRun(Value),
    Denied {
        status: StatusCode,
        code: i64,
        message: String,
    },
}

fn check_destructive_hitl_gate(
    state: &AppState,
    headers: &HeaderMap,
    tool_name: &str,
    arguments: &Value,
) -> HitlGateDecision {
    let action = format!("MCP tools/call {}", tool_name);

    let Some(bearer) = extract_bearer(headers) else {
        state.audit_service.record(AuditEntry {
            audit_id: AuditEntry::next_id(),
            timestamp: Utc::now().to_rfc3339(),
            actor: "anonymous".to_string(),
            role: "none".to_string(),
            action,
            approval_id: "none".to_string(),
            dry_run: false,
            outcome: AuditOutcome::Denied,
            status_code: StatusCode::UNAUTHORIZED.as_u16(),
            detail: Some("Missing or invalid Bearer token".to_string()),
        });
        return HitlGateDecision::Denied {
            status: StatusCode::UNAUTHORIZED,
            code: -32001,
            message: "Authentication required for destructive MCP tool".to_string(),
        };
    };

    let Some(token_entry) = state.auth_config.authenticate(bearer) else {
        state.audit_service.record(AuditEntry {
            audit_id: AuditEntry::next_id(),
            timestamp: Utc::now().to_rfc3339(),
            actor: "unknown".to_string(),
            role: "none".to_string(),
            action,
            approval_id: "none".to_string(),
            dry_run: false,
            outcome: AuditOutcome::Denied,
            status_code: StatusCode::UNAUTHORIZED.as_u16(),
            detail: Some("Invalid Bearer token".to_string()),
        });
        return HitlGateDecision::Denied {
            status: StatusCode::UNAUTHORIZED,
            code: -32001,
            message: "Invalid authentication token".to_string(),
        };
    };

    let actor = headers
        .get("X-Actor")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&token_entry.actor)
        .to_string();
    let role_str = token_entry.role.as_str().to_string();

    if token_entry.role < Role::Operator {
        state.audit_service.record(AuditEntry {
            audit_id: AuditEntry::next_id(),
            timestamp: Utc::now().to_rfc3339(),
            actor,
            role: role_str.clone(),
            action,
            approval_id: "none".to_string(),
            dry_run: false,
            outcome: AuditOutcome::Denied,
            status_code: StatusCode::FORBIDDEN.as_u16(),
            detail: Some(format!(
                "Role {} insufficient (requires operator)",
                role_str
            )),
        });
        return HitlGateDecision::Denied {
            status: StatusCode::FORBIDDEN,
            code: -32003,
            message: "Insufficient permissions (requires Operator+)".to_string(),
        };
    }

    let dry_run = headers
        .get("X-Dry-Run")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
        || arguments
            .get("dry_run")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

    let approval_token = headers
        .get("X-Approval-Token")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            arguments
                .get("approval_token")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });

    let approval_id = headers
        .get("X-Approval-Id")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            arguments
                .get("approval_id")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| {
            if dry_run {
                "dry-run".to_string()
            } else if let Some(ref tok) = approval_token {
                fingerprint_token(tok)
            } else {
                "none".to_string()
            }
        });

    if dry_run {
        let audit_id = AuditEntry::next_id();
        state.audit_service.record(AuditEntry {
            audit_id: audit_id.clone(),
            timestamp: Utc::now().to_rfc3339(),
            actor: actor.clone(),
            role: role_str.clone(),
            action: action.clone(),
            approval_id: approval_id.clone(),
            dry_run: true,
            outcome: AuditOutcome::DryRun,
            status_code: StatusCode::OK.as_u16(),
            detail: None,
        });
        return HitlGateDecision::DryRun(json!({
            "dry_run": true,
            "would_execute": action,
            "actor": actor,
            "role": role_str,
            "approval_id": approval_id,
            "audit_id": audit_id,
        }));
    }

    let approved = approval_token
        .as_deref()
        .map(|tok| state.auth_config.is_valid_approval(tok))
        .unwrap_or(false);

    if !approved {
        state.audit_service.record(AuditEntry {
            audit_id: AuditEntry::next_id(),
            timestamp: Utc::now().to_rfc3339(),
            actor,
            role: role_str,
            action,
            approval_id,
            dry_run: false,
            outcome: AuditOutcome::Denied,
            status_code: StatusCode::FORBIDDEN.as_u16(),
            detail: Some("HITL approval_token missing or invalid".to_string()),
        });
        return HitlGateDecision::Denied {
            status: StatusCode::FORBIDDEN,
            code: -32003,
            message: "HITL approval_token required (or pass dry_run: true)".to_string(),
        };
    }

    HitlGateDecision::Execute {
        actor,
        role: role_str,
        approval_id,
    }
}

/// Streamable HTTP JSON-RPC 2.0 MCP endpoint (`POST /mcp`)
pub async fn mcp_jsonrpc_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let req: JsonRpcRequest = match serde_json::from_value(payload) {
        Ok(r) => r,
        Err(e) => {
            return jsonrpc_err(
                StatusCode::BAD_REQUEST,
                Value::Null,
                -32600,
                format!("Invalid JSON-RPC 2.0 request: {}", e),
            );
        }
    };

    if req.jsonrpc != "2.0" {
        return jsonrpc_err(
            StatusCode::BAD_REQUEST,
            req.id.unwrap_or(Value::Null),
            -32600,
            "Invalid JSON-RPC version: expected \"2.0\"",
        );
    }

    // Notifications (no `id`) receive 202 Accepted per MCP Streamable HTTP spec
    let Some(id) = req.id else {
        info!(method = %req.method, "mcp_notification_received");
        return StatusCode::ACCEPTED.into_response();
    };

    match req.method.as_str() {
        "initialize" => {
            info!("mcp_initialize");
            jsonrpc_ok(
                id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {
                            "listChanged": false
                        }
                    },
                    "serverInfo": {
                        "name": "kusanagi",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )
        }
        "ping" => jsonrpc_ok(id, json!({})),
        "tools/list" => {
            let tools = list_mcp_tools();
            info!(tool_count = tools.len(), "mcp_tools_list");
            jsonrpc_ok(id, json!({ "tools": tools }))
        }
        "tools/call" => {
            let params = req.params.unwrap_or_else(|| json!({}));
            let Some(tool_name) = params.get("name").and_then(|v| v.as_str()) else {
                return jsonrpc_err(
                    StatusCode::BAD_REQUEST,
                    id,
                    -32602,
                    "Missing required parameter: name",
                );
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            let known = list_mcp_tools().iter().any(|t| t.name == tool_name);
            if !known {
                return jsonrpc_err(
                    StatusCode::OK,
                    id,
                    -32602,
                    format!("Unknown MCP tool: {}", tool_name),
                );
            }

            let is_destructive = DESTRUCTIVE_TOOLS.contains(&tool_name);
            let audit_ctx = if is_destructive {
                match check_destructive_hitl_gate(&state, &headers, tool_name, &arguments) {
                    HitlGateDecision::DryRun(dry_res) => {
                        return match mcp_tool_ok(dry_res) {
                            Ok(res) => jsonrpc_ok(id, res),
                            Err(e) => jsonrpc_err(StatusCode::INTERNAL_SERVER_ERROR, id, -32603, e),
                        };
                    }
                    HitlGateDecision::Denied {
                        status,
                        code,
                        message,
                    } => {
                        warn!(tool = %tool_name, status = %status, "mcp_tool_denied");
                        return jsonrpc_err(status, id, code, message);
                    }
                    HitlGateDecision::Execute {
                        actor,
                        role,
                        approval_id,
                    } => Some((actor, role, approval_id)),
                }
            } else {
                None
            };

            info!(tool = %tool_name, destructive = is_destructive, "mcp_tools_call");

            let exec_result: Result<Value, String> = match tool_name {
                "kusanagi_briefing" => {
                    let briefing = section9_service::get_agent_briefing(&state).await;
                    serde_json::to_value(briefing).map_err(|e| e.to_string())
                }
                "k8s_cluster_status" => {
                    let force_refresh = arguments
                        .get("force_refresh")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    state
                        .kubernetes_repository
                        .get_cluster_overview(force_refresh)
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string()))
                }
                "argocd_status" => {
                    let refresh = arguments
                        .get("refresh")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    argocd_service::get_argocd_status(
                        &state.http_client,
                        &state.argocd_cache,
                        refresh,
                    )
                    .await
                    .and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string()))
                }
                "trivy_vulnerabilities" => state
                    .security_use_case
                    .get_summary()
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string())),
                "gpu_status" => {
                    let refresh = arguments
                        .get("refresh")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    collect_gpu_status(&state, refresh).await
                }
                "gpu_recommendation" => {
                    let rec = section9_service::get_gpu_recommendation(&state).await;
                    serde_json::to_value(rec).map_err(|e| e.to_string())
                }
                "argocd_sync" => {
                    let Some(app_name) = arguments.get("app_name").and_then(|v| v.as_str()) else {
                        return jsonrpc_err(
                            StatusCode::BAD_REQUEST,
                            id,
                            -32602,
                            "Missing required argument: app_name",
                        );
                    };
                    let refresh = arguments
                        .get("refresh")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let res = if refresh {
                        argocd_service::refresh_app(app_name, Some(&state.argocd_cache)).await
                    } else {
                        argocd_service::sync_app(app_name, Some(&state.argocd_cache)).await
                    };
                    res.map(|msg| json!({ "success": true, "message": msg }))
                }
                "gpu_scale" => {
                    let Some(namespace) = arguments.get("namespace").and_then(|v| v.as_str())
                    else {
                        return jsonrpc_err(
                            StatusCode::BAD_REQUEST,
                            id,
                            -32602,
                            "Missing required argument: namespace",
                        );
                    };
                    let Some(deployment) = arguments.get("deployment").and_then(|v| v.as_str())
                    else {
                        return jsonrpc_err(
                            StatusCode::BAD_REQUEST,
                            id,
                            -32602,
                            "Missing required argument: deployment",
                        );
                    };
                    let Some(replicas) = arguments.get("replicas").and_then(|v| v.as_i64()) else {
                        return jsonrpc_err(
                            StatusCode::BAD_REQUEST,
                            id,
                            -32602,
                            "Missing required argument: replicas",
                        );
                    };
                    scale_gpu_deployment(&state, namespace, deployment, replicas as i32).await
                }
                "pod_delete_errors" => state
                    .kubernetes_repository
                    .delete_error_pods()
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string())),
                _ => Err(format!("Unknown MCP tool: {}", tool_name)),
            };

            if let Some((actor, role, approval_id)) = audit_ctx {
                let (outcome, status_code, detail) = match &exec_result {
                    Ok(_) => (AuditOutcome::Allowed, StatusCode::OK.as_u16(), None),
                    Err(e) => (
                        AuditOutcome::Error,
                        StatusCode::INTERNAL_SERVER_ERROR.as_u16(),
                        Some(e.clone()),
                    ),
                };
                state.audit_service.record(AuditEntry {
                    audit_id: AuditEntry::next_id(),
                    timestamp: Utc::now().to_rfc3339(),
                    actor,
                    role,
                    action: format!("MCP tools/call {}", tool_name),
                    approval_id,
                    dry_run: false,
                    outcome,
                    status_code,
                    detail,
                });
            }

            match exec_result {
                Ok(val) => match mcp_tool_ok(val) {
                    Ok(res) => jsonrpc_ok(id, res),
                    Err(e) => jsonrpc_err(StatusCode::INTERNAL_SERVER_ERROR, id, -32603, e),
                },
                Err(e) => jsonrpc_ok(id, mcp_tool_error(e)),
            }
        }
        other => jsonrpc_err(
            StatusCode::OK,
            id,
            -32601,
            format!("Method not found: {}", other),
        ),
    }
}
