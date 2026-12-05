//! MCP (Model Context Protocol) Domain Entities
//!
//! Entities for MCP integrations with various infrastructure tools

use serde::{Deserialize, Serialize};

// ==================== MCP JSON-RPC 2.0 ====================

/// Standard JSON-RPC 2.0 request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<serde_json::Value>,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Value>,
}

/// Standard JSON-RPC 2.0 error object
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

/// Standard JSON-RPC 2.0 response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    /// Create a JSON-RPC 2.0 success response
    pub fn ok(id: serde_json::Value, result: serde_json::Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Create a JSON-RPC 2.0 error response
    pub fn err(
        id: serde_json::Value,
        code: i64,
        message: impl Into<String>,
        data: Option<serde_json::Value>,
    ) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data,
            }),
        }
    }
}

/// MCP Tool behavior annotations
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct McpToolAnnotations {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(rename = "readOnlyHint", skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
    #[serde(rename = "destructiveHint", skip_serializing_if = "Option::is_none")]
    pub destructive_hint: Option<bool>,
    #[serde(rename = "idempotentHint", skip_serializing_if = "Option::is_none")]
    pub idempotent_hint: Option<bool>,
    #[serde(rename = "openWorldHint", skip_serializing_if = "Option::is_none")]
    pub open_world_hint: Option<bool>,
}

/// MCP Tool definition returned by `tools/list`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolDefinition {
    pub name: String,
    pub description: String,
    #[serde(rename = "inputSchema")]
    pub input_schema: serde_json::Value,
    pub annotations: McpToolAnnotations,
}

/// MCP content item returned by `tools/call`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpContent {
    #[serde(rename = "type")]
    pub content_type: String,
    pub text: String,
}

/// MCP `tools/call` result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpCallToolResult {
    pub content: Vec<McpContent>,
    #[serde(rename = "isError", skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
}

impl McpCallToolResult {
    /// Build a successful text/JSON tool result
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: vec![McpContent {
                content_type: "text".to_string(),
                text: text.into(),
            }],
            is_error: Some(false),
        }
    }

    /// Build a successful JSON-serialized tool result
    pub fn json_value(value: &serde_json::Value) -> Self {
        let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
        Self::text(text)
    }

    /// Build an error tool result
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            content: vec![McpContent {
                content_type: "text".to_string(),
                text: message.into(),
            }],
            is_error: Some(true),
        }
    }
}

// ==================== Legacy MCP Request/Response ====================

/// Legacy MCP Request structure (kept for backwards compatibility)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpRequest {
    pub method: String,
    pub params: serde_json::Value,
}

/// Legacy MCP Response structure (kept for backwards compatibility)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpResponse {
    pub success: bool,
    pub data: Option<serde_json::Value>,
    pub error: Option<String>,
}

// ==================== Kubernetes Resources ====================

/// Kubernetes resource summary from MCP
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct K8sResourceSummary {
    pub deployments: i32,
    pub statefulsets: i32,
    pub daemonsets: i32,
    pub services: i32,
    pub configmaps: i32,
    pub secrets: i32,
}

// ==================== Cilium Network Policies ====================

/// Cilium network policy summary
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CiliumPolicySummary {
    pub total_policies: i32,
    pub policies: Vec<CiliumPolicy>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CiliumPolicy {
    pub name: String,
    pub namespace: String,
    pub endpoints_matched: i32,
    pub ingress_rules: i32,
    pub egress_rules: i32,
}

// ==================== Steampipe Query ====================

/// Steampipe query result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SteampipeResult {
    pub query: String,
    pub rows: Vec<serde_json::Value>,
    pub columns: Vec<String>,
    pub row_count: i32,
}

// ==================== Trivy Vulnerabilities ====================

/// Trivy vulnerability summary
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrivyVulnerabilitySummary {
    pub total_images: i32,
    pub critical: i32,
    pub high: i32,
    pub medium: i32,
    pub low: i32,
    pub images: Vec<TrivyImageReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrivyImageReport {
    pub image: String,
    pub namespace: String,
    pub critical_count: i32,
    pub high_count: i32,
    pub last_scan: String,
}

// ==================== Kyverno Policy Reports ====================

/// Policy violation from Kyverno
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyViolation {
    pub policy: String,
    pub rule: String,
    pub resource: String,
    pub namespace: String,
    pub message: String,
    pub severity: String,
    pub result: String,
    pub timestamp: String,
}

/// Policy summary counts
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicySummary {
    pub pass: i32,
    pub fail: i32,
    pub warn: i32,
    pub error: i32,
    pub skip: i32,
}

/// Complete policy report overview
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyReportOverview {
    pub total_violations: i32,
    pub violations: Vec<PolicyViolation>,
    pub summary: PolicySummary,
}

// ==================== OpenObserve Logs ====================

/// Single log entry from OpenObserve
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenObserveLog {
    pub timestamp: String,
    pub log: String,
    pub stream: String,
    pub level: Option<String>,
    pub pod: Option<String>,
    pub namespace: Option<String>,
    pub container: Option<String>,
}

/// Result of an OpenObserve query
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenObserveQueryResult {
    pub logs: Vec<OpenObserveLog>,
    pub total: i32,
    pub took_ms: i32,
    pub query: String,
}

// ==================== MCP Configuration ====================

/// MCP server URLs configuration
#[derive(Debug, Clone)]
pub struct McpConfig {
    pub kubernetes_url: String,
    pub cilium_url: String,
    pub steampipe_url: String,
    pub trivy_url: String,
    pub openobserve_url: String,
    pub netbox_url: String,
    pub timeout_secs: u64,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            kubernetes_url: std::env::var("KUSANAGI_INTEGRATIONS_MCP_KUBERNETES_URL")
                .or_else(|_| std::env::var("MCP_KUBERNETES_URL"))
                .unwrap_or_else(|_| "http://localhost:3000/mcp/kubernetes".to_string()),
            cilium_url: std::env::var("KUSANAGI_INTEGRATIONS_MCP_CILIUM_URL")
                .or_else(|_| std::env::var("MCP_CILIUM_URL"))
                .unwrap_or_else(|_| "http://localhost:3000/mcp/cilium".to_string()),
            steampipe_url: std::env::var("KUSANAGI_INTEGRATIONS_MCP_STEAMPIPE_URL")
                .or_else(|_| std::env::var("MCP_STEAMPIPE_URL"))
                .unwrap_or_else(|_| "http://localhost:3000/mcp/steampipe".to_string()),
            trivy_url: std::env::var("KUSANAGI_INTEGRATIONS_MCP_TRIVY_URL")
                .or_else(|_| std::env::var("MCP_TRIVY_URL"))
                .unwrap_or_else(|_| "http://localhost:3000/mcp/trivy".to_string()),
            openobserve_url: std::env::var("KUSANAGI_INTEGRATIONS_MCP_OPENOBSERVE_URL")
                .or_else(|_| std::env::var("MCP_OPENOBSERVE_URL"))
                .unwrap_or_else(|_| "http://localhost:3000/mcp/openobserve".to_string()),
            netbox_url: std::env::var("KUSANAGI_INTEGRATIONS_MCP_NETBOX_URL")
                .or_else(|_| std::env::var("MCP_NETBOX_URL"))
                .unwrap_or_else(|_| {
                    "http://netbox-mcp-server.netbox.svc.cluster.local".to_string()
                }),
            timeout_secs: std::env::var("KUSANAGI_INTEGRATIONS_MCP_TIMEOUT_SECS")
                .or_else(|_| std::env::var("MCP_TIMEOUT_SECS"))
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(5),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mcp_config_env_vars() {
        // 1. Test defaults
        std::env::remove_var("KUSANAGI_INTEGRATIONS_MCP_TRIVY_URL");
        std::env::remove_var("MCP_TRIVY_URL");

        let config = McpConfig::default();
        assert_eq!(config.trivy_url, "http://localhost:3000/mcp/trivy");

        // 2. Test legacy fallback
        std::env::set_var("MCP_TRIVY_URL", "http://legacy:3000");

        let config = McpConfig::default();
        assert_eq!(config.trivy_url, "http://legacy:3000");

        // 3. Test prefixed priority
        std::env::set_var(
            "KUSANAGI_INTEGRATIONS_MCP_TRIVY_URL",
            "http://prefixed:3000",
        );

        let config = McpConfig::default();
        assert_eq!(config.trivy_url, "http://prefixed:3000");

        // Cleanup
        std::env::remove_var("KUSANAGI_INTEGRATIONS_MCP_TRIVY_URL");
        std::env::remove_var("MCP_TRIVY_URL");
    }
}
