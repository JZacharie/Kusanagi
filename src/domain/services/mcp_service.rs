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

/// Service for handling MCP integrations via standard JSON-RPC 2.0
pub struct McpService {
    config: McpConfig,
    http_client: reqwest::Client,
    kube_client: Option<kube::Client>,
    cache: std::sync::Arc<crate::AdvancedCache<String>>,
    next_id: AtomicU64,
}

impl McpService {
    /// Create a new MCP service
    pub fn new(
        kube_client: Option<kube::Client>,
        cache: std::sync::Arc<crate::AdvancedCache<String>>,
    ) -> Self {
        Self::with_config(McpConfig::default(), kube_client, cache)
    }

    /// Create a new MCP service with explicit configuration (useful for testing)
    pub fn with_config(
        config: McpConfig,
        kube_client: Option<kube::Client>,
        cache: std::sync::Arc<crate::AdvancedCache<String>>,
    ) -> Self {
        let http_client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(config.timeout_secs))
            .build()
            .unwrap_or_default();

        Self {
            config,
            http_client,
            kube_client,
            cache,
            next_id: AtomicU64::new(1),
        }
    }

    /// Call an MCP tool using standard Streamable HTTP JSON-RPC 2.0 (`tools/call`).
    pub async fn call_tool(
        &self,
        url: &str,
        tool_name: &str,
        arguments: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let req_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let request = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(req_id)),
            method: "tools/call".to_string(),
            params: Some(serde_json::json!({
                "name": tool_name,
                "arguments": arguments,
            })),
        };

        let response = self
            .http_client
            .post(url)
            .header(
                reqwest::header::ACCEPT,
                "application/json, text/event-stream",
            )
            .json(&request)
            .send()
            .await
            .map_err(|e| format!("MCP request failed: {}", e))?;

        let status = response.status();
        if !status.is_success() {
            return Err(format!("MCP server returned status: {}", status));
        }

        let is_sse = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|ct| ct.to_ascii_lowercase().contains("text/event-stream"))
            .unwrap_or(false);

        let body = response
            .text()
            .await
            .map_err(|e| format!("Failed to read MCP response body: {}", e))?;

        let rpc_response: JsonRpcResponse = if is_sse {
            parse_sse_jsonrpc_response(&body)?
        } else {
            serde_json::from_str(&body)
                .map_err(|e| format!("Failed to parse MCP JSON-RPC response: {}", e))?
        };

        if let Some(err) = rpc_response.error {
            return Err(format!("MCP error ({}): {}", err.code, err.message));
        }

        let result = rpc_response
            .result
            .ok_or_else(|| "No result in MCP JSON-RPC response".to_string())?;

        extract_mcp_tool_payload(result)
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

/// Parse the first JSON-RPC response from an SSE (`text/event-stream`) payload.
fn parse_sse_jsonrpc_response(body: &str) -> Result<JsonRpcResponse, String> {
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(data) = trimmed.strip_prefix("data:") {
            let data = data.trim();
            if data.is_empty() || data == "[DONE]" {
                continue;
            }
            if let Ok(resp) = serde_json::from_str::<JsonRpcResponse>(data) {
                return Ok(resp);
            }
        }
    }
    Err("No valid JSON-RPC response found in SSE stream".to_string())
}

/// Extract structured JSON payload from an MCP `tools/call` result.
fn extract_mcp_tool_payload(result: serde_json::Value) -> Result<serde_json::Value, String> {
    if result.get("isError").and_then(|v| v.as_bool()) == Some(true) {
        let err_msg = result
            .get("content")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("text"))
            .and_then(|t| t.as_str())
            .unwrap_or("MCP tool returned an error");
        return Err(err_msg.to_string());
    }

    if let Some(structured) = result.get("structuredContent") {
        if !structured.is_null() {
            return Ok(structured.clone());
        }
    }

    if let Some(text) = result
        .get("content")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("text"))
        .and_then(|t| t.as_str())
    {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(text) {
            return Ok(parsed);
        }
        return Ok(serde_json::Value::String(text.to_string()));
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::post, Json, Router};
    use serde_json::json;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn call_tool_sends_jsonrpc_2_0_and_parses_mcp_content() {
        let app = Router::new().route(
            "/mcp",
            post(|Json(req): Json<serde_json::Value>| async move {
                assert_eq!(req["jsonrpc"], "2.0");
                assert_eq!(req["method"], "tools/call");
                assert!(req["id"].is_number());
                assert_eq!(req["params"]["name"], "list_resources");
                assert_eq!(req["params"]["arguments"]["namespace"], "default");

                Json(json!({
                    "jsonrpc": "2.0",
                    "id": req["id"],
                    "result": {
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string(&json!({
                                "deployments": 3,
                                "statefulsets": 1,
                                "daemonsets": 2,
                                "services": 4,
                                "configmaps": 5,
                                "secrets": 6
                            })).unwrap()
                        }],
                        "isError": false
                    }
                }))
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let config = McpConfig {
            kubernetes_url: format!("http://{}/mcp", addr),
            ..McpConfig::default()
        };
        let cache = std::sync::Arc::new(crate::AdvancedCache::new(std::time::Duration::from_secs(
            60,
        )));
        let svc = McpService::with_config(config, None, cache);

        let summary = svc.get_k8s_resources(Some("default")).await.unwrap();
        assert_eq!(summary.deployments, 3);
        assert_eq!(summary.statefulsets, 1);
        assert_eq!(summary.services, 4);
    }

    #[tokio::test]
    async fn call_tool_returns_err_on_jsonrpc_error_and_is_error() {
        let app = Router::new().route(
            "/mcp",
            post(|Json(req): Json<serde_json::Value>| async move {
                if req["params"]["name"] == "err_rpc" {
                    Json(json!({
                        "jsonrpc": "2.0",
                        "id": req["id"],
                        "error": { "code": -32601, "message": "Method not found" }
                    }))
                } else {
                    Json(json!({
                        "jsonrpc": "2.0",
                        "id": req["id"],
                        "result": {
                            "content": [{ "type": "text", "text": "Tool execution failed" }],
                            "isError": true
                        }
                    }))
                }
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let cache = std::sync::Arc::new(crate::AdvancedCache::new(std::time::Duration::from_secs(
            60,
        )));
        let svc = McpService::with_config(McpConfig::default(), None, cache);
        let url = format!("http://{}/mcp", addr);

        let err1 = svc.call_tool(&url, "err_rpc", json!({})).await.unwrap_err();
        assert!(err1.contains("-32601"));

        let err2 = svc
            .call_tool(&url, "err_tool", json!({}))
            .await
            .unwrap_err();
        assert!(err2.contains("Tool execution failed"));
    }
}
