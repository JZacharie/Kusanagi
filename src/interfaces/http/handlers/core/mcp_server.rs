//! Standard Streamable HTTP MCP Server (`POST /mcp`)
//!
//! Implements Model Context Protocol JSON-RPC 2.0 (`initialize`, `tools/list`, `tools/call`,
//! `ping`, `notifications/initialized`) exposing Kusanagi's cluster diagnostics and
//! HITL-gated remediation actions to Section 9 agents and Pylos `McpToolRegistry`.

use axum::{
    body::Bytes,
    extract::{Extension, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tracing::{debug, warn};

use crate::domain::entities::mcp::{
    JsonRpcRequest, JsonRpcResponse, McpCallToolResult, McpToolAnnotations, McpToolDefinition,
};
use crate::domain::services::argocd_service::{get_argocd_status, refresh_app, sync_app};
use crate::domain::services::audit_service::AuditService;
use crate::domain::services::mcp_service::McpService;
use crate::domain::services::section9_service::{get_agent_briefing, get_gpu_recommendation};
use crate::interfaces::http::handlers::k8s::gpu_handlers::{
    fetch_gpu_status, scale_workload, ScaleWorkloadRequest,
};
use crate::interfaces::http::middleware::auth::{
    authorize_mutating_call, record_mutating_outcome, AuthConfig, Role,
};
use crate::state::AppState;

const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

fn read_only_annotations(title: &str) -> McpToolAnnotations {
    McpToolAnnotations {
        title: Some(title.to_string()),
        read_only_hint: Some(true),
        destructive_hint: Some(false),
        idempotent_hint: Some(true),
        open_world_hint: Some(false),
    }
}

fn destructive_annotations(title: &str) -> McpToolAnnotations {
    McpToolAnnotations {
        title: Some(title.to_string()),
        read_only_hint: Some(false),
        destructive_hint: Some(true),
        idempotent_hint: Some(false),
        open_world_hint: Some(false),
    }
}

/// Build the full list of Kusanagi MCP tool definitions with annotations
pub fn list_mcp_tools() -> Vec<McpToolDefinition> {
    let hitl_properties = json!({
        "dry_run": {
            "type": "boolean",
            "description": "If true, validate auth/RBAC and record a dry-run audit entry without executing the mutation"
        },
        "approval_token": {
            "type": "string",
            "description": "HITL approval token issued by Pylos/Amaraki"
        },
        "approval_id": {
            "type": "string",
            "description": "Optional HITL approval correlation ID for audit logging"
        }
    });

    let mut argocd_sync_props = hitl_properties.as_object().unwrap().clone();
    argocd_sync_props.insert(
        "app_name".to_string(),
        json!({ "type": "string", "description": "ArgoCD application name" }),
    );
    argocd_sync_props.insert(
        "refresh".to_string(),
        json!({ "type": "boolean", "description": "If true, refresh application instead of full sync" }),
    );

    let mut gpu_scale_props = hitl_properties.as_object().unwrap().clone();
    gpu_scale_props.insert(
        "namespace".to_string(),
        json!({ "type": "string", "description": "Kubernetes namespace" }),
    );
    gpu_scale_props.insert(
        "deployment".to_string(),
        json!({ "type": "string", "description": "Deployment name to scale" }),
    );
    gpu_scale_props.insert(
        "replicas".to_string(),
        json!({ "type": "integer", "description": "Target replica count" }),
    );

    vec![
        McpToolDefinition {
            name: "kusanagi_briefing".to_string(),
            description: "Get unified cluster & Section 9 operational briefing".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: read_only_annotations("Kusanagi Briefing"),
        },
        McpToolDefinition {
            name: "k8s_cluster_status".to_string(),
            description: "Get Kubernetes cluster overview (nodes, pods, health)".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: read_only_annotations("Kubernetes Cluster Status"),
        },
        McpToolDefinition {
            name: "argocd_status".to_string(),
            description: "Get ArgoCD applications sync and health status".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "refresh": {
                        "type": "boolean",
                        "description": "Force cache refresh"
                    }
                },
                "additionalProperties": false
            }),
            annotations: read_only_annotations("ArgoCD Status"),
        },
        McpToolDefinition {
            name: "trivy_vulnerabilities".to_string(),
            description: "Get Trivy vulnerability summary across cluster images".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: read_only_annotations("Trivy Vulnerabilities"),
        },
        McpToolDefinition {
            name: "gpu_status".to_string(),
            description: "Get GPU nodes telemetry, running pods, and managed workloads".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "refresh": {
                        "type": "boolean",
                        "description": "Force cache refresh"
                    }
                },
                "additionalProperties": false
            }),
            annotations: read_only_annotations("GPU Status"),
        },
        McpToolDefinition {
            name: "gpu_recommendation".to_string(),
            description: "Get GPU utilization and model loading/unloading recommendation"
                .to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: read_only_annotations("GPU Recommendation"),
        },
        McpToolDefinition {
            name: "argocd_sync".to_string(),
            description: "Trigger ArgoCD application sync or refresh (HITL-gated)".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": Value::Object(argocd_sync_props),
                "required": ["app_name"],
                "additionalProperties": false
            }),
            annotations: destructive_annotations("ArgoCD Sync"),
        },
        McpToolDefinition {
            name: "gpu_scale".to_string(),
            description: "Scale a Kubernetes GPU workload deployment (HITL-gated)".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": Value::Object(gpu_scale_props),
                "required": ["namespace", "deployment", "replicas"],
                "additionalProperties": false
            }),
            annotations: destructive_annotations("Scale GPU Workload"),
        },
        McpToolDefinition {
            name: "pod_delete_errors".to_string(),
            description: "Delete pods currently in error state (HITL-gated)".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": hitl_properties,
                "additionalProperties": false
            }),
            annotations: destructive_annotations("Delete Error Pods"),
        },
    ]
}

fn is_mutating_tool(name: &str) -> bool {
    matches!(name, "argocd_sync" | "gpu_scale" | "pod_delete_errors")
}

/// Streamable HTTP JSON-RPC 2.0 MCP Server endpoint (`POST /mcp`)
pub async fn mcp_handler(
    State(state): State<AppState>,
    Extension(auth): Extension<Arc<AuthConfig>>,
    Extension(audit): Extension<Arc<AuditService>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let req: JsonRpcRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(JsonRpcResponse::err(
                    Value::Null,
                    -32700,
                    format!("Parse error: {}", e),
                    None,
                )),
            )
                .into_response();
        }
    };

    if req.jsonrpc != "2.0" {
        return (
            StatusCode::BAD_REQUEST,
            Json(JsonRpcResponse::err(
                req.id.unwrap_or(Value::Null),
                -32600,
                "Invalid Request: jsonrpc must be \"2.0\"",
                None,
            )),
        )
            .into_response();
    }

    // Notifications (no `id` or `notifications/*`) require 202 Accepted with empty body
    if req.id.is_none() || req.method.starts_with("notifications/") {
        debug!("MCP notification received: {}", req.method);
        return StatusCode::ACCEPTED.into_response();
    }

    let id = req.id.unwrap_or(Value::Null);
    let params = req.params.unwrap_or_else(|| json!({}));

    let response = match req.method.as_str() {
        "initialize" => {
            let client_version = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or(MCP_PROTOCOL_VERSION);
            let negotiated_version = match client_version {
                "2024-11-05" | "2025-03-26" => client_version,
                _ => MCP_PROTOCOL_VERSION,
            };
            JsonRpcResponse::ok(
                id,
                json!({
                    "protocolVersion": negotiated_version,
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
        "ping" => JsonRpcResponse::ok(id, json!({})),
        "tools/list" => JsonRpcResponse::ok(id, json!({ "tools": list_mcp_tools() })),
        "tools/call" => {
            let Some(tool_name) = params.get("name").and_then(|v| v.as_str()) else {
                return Json(JsonRpcResponse::err(
                    id,
                    -32602,
                    "Invalid params: missing tool 'name'",
                    None,
                ))
                .into_response();
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            match execute_tool(&state, &auth, &audit, &headers, tool_name, arguments).await {
                Ok(call_result) => JsonRpcResponse::ok(
                    id,
                    serde_json::to_value(call_result).unwrap_or(Value::Null),
                ),
                Err((code, msg)) => JsonRpcResponse::err(id, code, msg, None),
            }
        }
        other => {
            warn!("Unknown MCP method: {}", other);
            JsonRpcResponse::err(id, -32601, format!("Method not found: {}", other), None)
        }
    };

    Json(response).into_response()
}

async fn execute_tool(
    state: &AppState,
    auth: &AuthConfig,
    audit: &AuditService,
    headers: &HeaderMap,
    tool_name: &str,
    arguments: Value,
) -> Result<McpCallToolResult, (i64, String)> {
    // Enforce RBAC + HITL + Audit for mutating/destructive tools
    let auth_ctx = if is_mutating_tool(tool_name) {
        let action = format!("MCP tools/call {}", tool_name);
        match authorize_mutating_call(
            auth,
            audit,
            Role::Operator,
            headers,
            &action,
            Some(&arguments),
        ) {
            Ok(ctx) => {
                if let Some(ref dry_run_payload) = ctx.dry_run_response {
                    return Ok(McpCallToolResult::json_value(dry_run_payload));
                }
                Some(ctx)
            }
            Err((status, msg)) => {
                return Ok(McpCallToolResult::error(format!(
                    "{} (HTTP {})",
                    msg,
                    status.as_u16()
                )));
            }
        }
    } else {
        None
    };

    let tool_outcome: Result<Value, String> = match tool_name {
        "kusanagi_briefing" => {
            let briefing = get_agent_briefing(state).await;
            serde_json::to_value(briefing).map_err(|e| e.to_string())
        }
        "k8s_cluster_status" => state
            .kubernetes_repository
            .get_cluster_overview(false)
            .await
            .map(|data| json!(data))
            .map_err(|e| e.to_string()),
        "argocd_status" => {
            let refresh = arguments
                .get("refresh")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            get_argocd_status(&state.http_client, &state.argocd_cache, refresh)
                .await
                .map(|status| json!(status))
        }
        "trivy_vulnerabilities" => {
            let service = McpService::new(
                state.kube_client.as_ref().map(|c| c.as_ref().clone()),
                state.k8s_cache.clone(),
            );
            match service.get_trivy_vulnerabilities().await {
                Ok(summary) => {
                    let total = summary.critical + summary.high + summary.medium + summary.low;
                    Ok(json!({
                        "critical": summary.critical,
                        "high": summary.high,
                        "medium": summary.medium,
                        "low": summary.low,
                        "total": total,
                        "images": summary.images
                    }))
                }
                Err(_) => match state.security_use_case.get_summary().await {
                    Ok(summary) => Ok(json!({
                        "critical": summary.critical_count,
                        "high": summary.high_count,
                        "medium": summary.medium_count,
                        "low": summary.low_count,
                        "total": summary.total_vulnerabilities,
                        "images": []
                    })),
                    Err(e) => Err(e.to_string()),
                },
            }
        }
        "gpu_status" => {
            let refresh = arguments
                .get("refresh")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            fetch_gpu_status(state, refresh).await
        }
        "gpu_recommendation" => {
            let rec = get_gpu_recommendation(state).await;
            serde_json::to_value(rec).map_err(|e| e.to_string())
        }
        "argocd_sync" => {
            let Some(app_name) = arguments.get("app_name").and_then(|v| v.as_str()) else {
                if let Some(ref ctx) = auth_ctx {
                    record_mutating_outcome(audit, ctx, "MCP tools/call argocd_sync", false, 400);
                }
                return Err((-32602, "Invalid params: 'app_name' is required".to_string()));
            };
            let refresh = arguments
                .get("refresh")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let res = if refresh {
                refresh_app(app_name, Some(&state.argocd_cache)).await
            } else {
                sync_app(app_name, Some(&state.argocd_cache)).await
            };
            res.map(|msg| json!({ "success": true, "message": msg }))
        }
        "gpu_scale" => {
            let namespace = arguments
                .get("namespace")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let deployment = arguments
                .get("deployment")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let replicas = arguments
                .get("replicas")
                .and_then(|v| v.as_i64())
                .and_then(|r| i32::try_from(r).ok());

            match (namespace, deployment, replicas) {
                (Some(namespace), Some(deployment), Some(replicas)) => {
                    scale_workload(
                        state,
                        ScaleWorkloadRequest {
                            namespace,
                            deployment,
                            replicas,
                        },
                    )
                    .await
                }
                _ => {
                    if let Some(ref ctx) = auth_ctx {
                        record_mutating_outcome(audit, ctx, "MCP tools/call gpu_scale", false, 400);
                    }
                    return Err((
                        -32602,
                        "Invalid params: 'namespace', 'deployment', and 'replicas' are required"
                            .to_string(),
                    ));
                }
            }
        }
        "pod_delete_errors" => state
            .kubernetes_repository
            .delete_error_pods()
            .await
            .map(|res| json!(res))
            .map_err(|e| e.to_string()),
        unknown => {
            return Err((-32602, format!("Unknown tool: {}", unknown)));
        }
    };

    if let Some(ref ctx) = auth_ctx {
        let action = format!("MCP tools/call {}", tool_name);
        let ok = tool_outcome.is_ok();
        record_mutating_outcome(audit, ctx, &action, ok, if ok { 200 } else { 500 });
    }

    match tool_outcome {
        Ok(val) => Ok(McpCallToolResult::json_value(&val)),
        Err(err) => Ok(McpCallToolResult::error(err)),
    }
}
