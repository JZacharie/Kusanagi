//! MCP Service - Domain Service for Model Context Protocol integrations
//!
//! Handles interactions with various MCP servers and provides unified access
//! to infrastructure data (Kubernetes, Cilium, Steampipe, Trivy).

use crate::domain::entities::mcp::{
    CiliumPolicySummary, JsonRpcRequest, JsonRpcResponse, K8sResourceSummary, McpConfig,
    OpenObserveQueryResult, PolicyReportOverview, PolicySummary, PolicyViolation, SteampipeResult,
    TrivyVulnerabilitySummary,
};
use std::sync::atomic::{AtomicU64, Ordering};
use tracing::{info, warn};

static JSON_RPC_ID: AtomicU64 = AtomicU64::new(1);

/// Service for handling MCP integrations
pub struct McpService {
    config: McpConfig,
    http_client: reqwest::Client,
    kube_client: Option<kube::Client>,
    cache: std::sync::Arc<crate::AdvancedCache<String>>,
}

impl McpService {
    /// Create a new MCP service
    pub fn new(
        kube_client: Option<kube::Client>,
        cache: std::sync::Arc<crate::AdvancedCache<String>>,
    ) -> Self {
        let config = McpConfig::default();
        let http_client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(config.timeout_secs))
            .build()
            .unwrap_or_default();

        Self {
            config,
            http_client,
            kube_client,
            cache,
        }
    }

    /// Call an MCP tool using standard Streamable HTTP JSON-RPC 2.0 (`tools/call`).
    pub async fn call_tool(
        &self,
        url: &str,
        tool_name: &str,
        arguments: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let id = JSON_RPC_ID.fetch_add(1, Ordering::Relaxed);
        let request = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(id)),
            method: "tools/call".to_string(),
            params: Some(serde_json::json!({
                "name": tool_name,
                "arguments": arguments
            })),
        };

        let response = self
            .http_client
            .post(url)
            .header("Accept", "application/json, text/event-stream")
            .json(&request)
            .send()
            .await
            .map_err(|e| format!("MCP request failed: {}", e))?;

        if !response.status().is_success() {
            return Err(format!("MCP server returned status: {}", response.status()));
        }

        let is_sse = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|ct| ct.to_ascii_lowercase().contains("text/event-stream"))
            .unwrap_or(false);

        let body_text = response
            .text()
            .await
            .map_err(|e| format!("Failed to read MCP response body: {}", e))?;

        let rpc_response = if is_sse {
            parse_sse_json_rpc(&body_text)?
        } else {
            serde_json::from_str::<JsonRpcResponse>(&body_text)
                .map_err(|e| format!("Failed to parse MCP JSON-RPC response: {}", e))?
        };

        if let Some(err) = rpc_response.error {
            return Err(format!("MCP JSON-RPC error {}: {}", err.code, err.message));
        }

        let result = rpc_response
            .result
            .ok_or_else(|| "Empty result in MCP JSON-RPC response".to_string())?;

        extract_mcp_tool_result(result)
    }

    // ==================== Kubernetes MCP ====================

    /// Get Kubernetes resource summary via MCP
    pub async fn get_k8s_resources(
        &self,
        namespace: Option<&str>,
    ) -> Result<K8sResourceSummary, String> {
        info!("Fetching K8s resources via MCP");

        let params = serde_json::json!({
            "namespace": namespace.unwrap_or("all")
        });

        match self
            .call_tool(&self.config.kubernetes_url, "list_resources", params)
            .await
        {
            Ok(data) => serde_json::from_value(data)
                .map_err(|e| format!("Failed to parse K8s resources: {}", e)),
            Err(e) => {
                warn!("MCP Kubernetes unavailable, using fallback: {}", e);
                // Fallback: return placeholder data
                Ok(K8sResourceSummary {
                    deployments: -1,
                    statefulsets: -1,
                    daemonsets: -1,
                    services: -1,
                    configmaps: -1,
                    secrets: -1,
                })
            }
        }
    }

    // ==================== Cilium MCP ====================

    /// Get Cilium network policies via MCP
    pub async fn get_cilium_policies(
        &self,
        namespace: Option<&str>,
    ) -> Result<CiliumPolicySummary, String> {
        info!("Fetching Cilium policies via MCP");

        let params = serde_json::json!({
            "namespace": namespace.unwrap_or("all")
        });

        match self
            .call_tool(&self.config.cilium_url, "list_policies", params)
            .await
        {
            Ok(data) => serde_json::from_value(data)
                .map_err(|e| format!("Failed to parse Cilium policies: {}", e)),
            Err(e) => {
                warn!("MCP Cilium unavailable: {}", e);
                Ok(CiliumPolicySummary {
                    total_policies: 0,
                    policies: vec![],
                })
            }
        }
    }

    // ==================== Steampipe MCP ====================

    /// Execute Steampipe SQL query via MCP
    pub async fn query_steampipe(&self, sql: &str) -> Result<SteampipeResult, String> {
        info!("Executing Steampipe query via MCP: {}", sql);

        // Validate query is read-only (SELECT only)
        let sql_upper = sql.trim().to_uppercase();
        if !sql_upper.starts_with("SELECT") {
            return Err("Only SELECT queries are allowed".to_string());
        }

        let params = serde_json::json!({
            "query": sql
        });

        match self
            .call_tool(&self.config.steampipe_url, "query", params)
            .await
        {
            Ok(data) => serde_json::from_value(data)
                .map_err(|e| format!("Failed to parse Steampipe result: {}", e)),
            Err(e) => {
                warn!("MCP Steampipe unavailable: {}", e);
                Err(format!("Steampipe MCP server unavailable: {}", e))
            }
        }
    }

    // ==================== Trivy MCP ====================

    /// Get Trivy vulnerability reports from S3 via MCP
    pub async fn get_trivy_vulnerabilities(&self) -> Result<TrivyVulnerabilitySummary, String> {
        const CACHE_KEY: &str = "mcp_vulnerabilities";

        if let Some(cached) = self.cache.get(CACHE_KEY).await {
            if let Ok(value) = serde_json::from_str::<TrivyVulnerabilitySummary>(&cached) {
                return Ok(value);
            }
        }

        info!("Fetching Trivy vulnerabilities via MCP");

        let params = serde_json::json!({});

        let result = match self
            .call_tool(&self.config.trivy_url, "get_vulnerabilities", params)
            .await
        {
            Ok(data) => serde_json::from_value(data)
                .map_err(|e| format!("Failed to parse Trivy report: {}", e)),
            Err(e) => {
                warn!("MCP Trivy unavailable: {}", e);
                return Err(format!("MCP Trivy unavailable: {}", e));
            }
        };

        if let Ok(ref data) = result {
            if let Ok(serialized) = serde_json::to_string(data) {
                self.cache
                    .set(
                        CACHE_KEY.to_string(),
                        serialized,
                        Some(std::time::Duration::from_secs(300)),
                    )
                    .await;
            }
        }

        result
    }

    // ==================== OpenObserve MCP ====================

    /// Query logs from OpenObserve via MCP
    pub async fn query_logs(
        &self,
        query: &str,
        limit: Option<i32>,
    ) -> Result<OpenObserveQueryResult, String> {
        info!("Querying OpenObserve logs via MCP: {}", query);

        let params = serde_json::json!({
            "query": query,
            "limit": limit.unwrap_or(100)
        });

        match self
            .call_tool(&self.config.openobserve_url, "query", params)
            .await
        {
            Ok(data) => serde_json::from_value(data)
                .map_err(|e| format!("Failed to parse OpenObserve result: {}", e)),
            Err(e) => {
                warn!("MCP OpenObserve unavailable: {}", e);
                Err(format!("OpenObserve MCP server unavailable: {}", e))
            }
        }
    }

    // ==================== Kyverno Policy Reports ====================

    /// Get Kyverno Policy Reports (Direct K8s access, not URL based MCP)
    pub async fn get_policy_violations(&self) -> Result<PolicyReportOverview, String> {
        // If no kube client, return empty result or error
        let client = match &self.kube_client {
            Some(c) => c,
            None => return Err("Kubernetes client not available for policy checks".to_string()),
        };

        info!("Fetching Kyverno Policy Reports");

        let mut violations = Vec::new();
        let mut total_summary = PolicySummary {
            pass: 0,
            fail: 0,
            warn: 0,
            error: 0,
            skip: 0,
        };

        // Fetch ClusterPolicyReports
        let dynamic_cpr = kube::api::ApiResource {
            group: "wgpolicyk8s.io".to_string(),
            version: "v1alpha2".to_string(),
            api_version: "wgpolicyk8s.io/v1alpha2".to_string(),
            kind: "ClusterPolicyReport".to_string(),
            plural: "clusterpolicyreports".to_string(),
        };

        let cpr_api: kube::Api<kube::api::DynamicObject> =
            kube::Api::all_with(client.clone(), &dynamic_cpr);

        match cpr_api.list(&kube::api::ListParams::default()).await {
            Ok(list) => {
                for item in list.items {
                    self.process_report_results(
                        &item,
                        &mut violations,
                        &mut total_summary,
                        "cluster-wide",
                    );
                }
            }
            Err(e) => warn!("Failed to list ClusterPolicyReports: {}", e),
        }

        // Fetch namespaced PolicyReports
        let dynamic_pr = kube::api::ApiResource {
            group: "wgpolicyk8s.io".to_string(),
            version: "v1alpha2".to_string(),
            api_version: "wgpolicyk8s.io/v1alpha2".to_string(),
            kind: "PolicyReport".to_string(),
            plural: "policyreports".to_string(),
        };

        let pr_api: kube::Api<kube::api::DynamicObject> =
            kube::Api::all_with(client.clone(), &dynamic_pr);

        match pr_api.list(&kube::api::ListParams::default()).await {
            Ok(list) => {
                for item in list.items {
                    let ns = item
                        .metadata
                        .namespace
                        .clone()
                        .unwrap_or_else(|| "unknown".to_string());
                    self.process_report_results(&item, &mut violations, &mut total_summary, &ns);
                }
            }
            Err(e) => warn!("Failed to list PolicyReports: {}", e),
        }

        Ok(PolicyReportOverview {
            total_violations: violations.len() as i32,
            violations,
            summary: total_summary,
        })
    }

    fn process_report_results(
        &self,
        item: &kube::api::DynamicObject,
        violations: &mut Vec<PolicyViolation>,
        total_summary: &mut PolicySummary,
        namespace: &str,
    ) {
        if let Some(obj) = item.data.as_object() {
            if let Some(summary) = obj
                .get("summary")
                .and_then(|s| serde_json::from_value::<PolicySummary>(s.clone()).ok())
            {
                total_summary.pass += summary.pass;
                total_summary.fail += summary.fail;
                total_summary.warn += summary.warn;
                total_summary.error += summary.error;
                total_summary.skip += summary.skip;
            }

            if let Some(results) = obj.get("results").and_then(|r| r.as_array()) {
                for res in results {
                    if res["result"] == "fail" || res["result"] == "warn" {
                        violations.push(PolicyViolation {
                            policy: res["policy"].as_str().unwrap_or("unknown").to_string(),
                            rule: res["rule"].as_str().unwrap_or("-").to_string(),
                            resource: item.metadata.name.clone().unwrap_or_default(),
                            namespace: namespace.to_string(),
                            message: res["message"].as_str().unwrap_or("-").to_string(),
                            severity: res["severity"].as_str().unwrap_or("medium").to_string(),
                            result: res["result"].as_str().unwrap_or("unknown").to_string(),
                            timestamp: res["timestamp"]["seconds"]
                                .as_i64()
                                .map(|s| s.to_string())
                                .unwrap_or_default(),
                        });
                    }
                }
            }
        }
    }

    // ==================== Fence Status ====================

    /// Check status of Fence pods in security namespace
    pub async fn get_fence_status(&self) -> Result<serde_json::Value, String> {
        let client = match &self.kube_client {
            Some(c) => c,
            None => return Err("Kubernetes client not available".to_string()),
        };

        let pods: kube::Api<k8s_openapi::api::core::v1::Pod> =
            kube::Api::namespaced(client.clone(), "security");

        match pods
            .list(&kube::api::ListParams::default().labels("app.kubernetes.io/name=fence"))
            .await
        {
            Ok(list) => {
                let running = list.items.iter().any(|p| {
                    p.status
                        .as_ref()
                        .map(|s| s.phase.as_deref() == Some("Running"))
                        .unwrap_or(false)
                });

                Ok(serde_json::json!({
                    "name": "Fence",
                    "status": if running { "healthy" } else { "unhealthy" },
                    "namespace": "security",
                    "pods": list.items.len()
                }))
            }
            Err(e) => Err(format!("Failed to list Fence pods: {}", e)),
        }
    }

    // ==================== Netbox MCP ====================

    /// Get Netbox inventory summary via MCP
    pub async fn get_netbox_inventory(&self) -> Result<serde_json::Value, String> {
        info!("Fetching Netbox inventory via MCP");

        let params = serde_json::json!({});

        match self
            .call_tool(&self.config.netbox_url, "get_inventory_summary", params)
            .await
        {
            Ok(data) => Ok(data),
            Err(e) => {
                warn!("MCP Netbox unavailable: {}", e);
                // Fallback: return empty data or error
                Ok(serde_json::json!({
                    "devices": 0,
                    "prefixes": 0,
                    "ip_addresses": 0,
                    "status": "offline"
                }))
            }
        }
    }
}

fn parse_sse_json_rpc(body: &str) -> Result<JsonRpcResponse, String> {
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(payload) = trimmed.strip_prefix("data:") {
            let payload = payload.trim();
            if payload.is_empty() || payload == "[DONE]" {
                continue;
            }
            if let Ok(resp) = serde_json::from_str::<JsonRpcResponse>(payload) {
                return Ok(resp);
            }
        }
    }
    Err("No valid JSON-RPC response found in SSE stream".to_string())
}

fn extract_mcp_tool_result(result: serde_json::Value) -> Result<serde_json::Value, String> {
    let is_error = result
        .get("isError")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if let Some(structured) = result.get("structuredContent") {
        if !is_error {
            return Ok(structured.clone());
        }
    }

    if let Some(content) = result.get("content").and_then(|c| c.as_array()) {
        let text = content
            .iter()
            .filter_map(|item| item.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n");

        if is_error {
            return Err(if text.is_empty() {
                "MCP tool returned isError=true".to_string()
            } else {
                text
            });
        }

        if !text.is_empty() {
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&text) {
                return Ok(parsed);
            }
            return Ok(serde_json::Value::String(text));
        }
    }

    if is_error {
        return Err("MCP tool returned isError=true".to_string());
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_mcp_tool_result_parses_json_text() {
        let result = serde_json::json!({
            "content": [{"type": "text", "text": "{\"devices\": 12}"}],
            "isError": false
        });
        let extracted = extract_mcp_tool_result(result).unwrap();
        assert_eq!(extracted["devices"], 12);
    }

    #[test]
    fn test_extract_mcp_tool_result_returns_err_on_is_error() {
        let result = serde_json::json!({
            "content": [{"type": "text", "text": "cluster unreachable"}],
            "isError": true
        });
        let err = extract_mcp_tool_result(result).unwrap_err();
        assert_eq!(err, "cluster unreachable");
    }

    #[test]
    fn test_parse_sse_json_rpc() {
        let sse = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"{}\"}]}}\n\n";
        let resp = parse_sse_json_rpc(sse).unwrap();
        assert_eq!(resp.jsonrpc, "2.0");
        assert!(resp.result.is_some());
    }
}
