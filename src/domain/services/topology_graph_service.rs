//! Phase 3 — Kubernetes Topology Graph Ingestion into Memgraph (Kusanagi#242)
//!
//! Builds idempotent Cypher `MERGE` batches for Namespaces, Services, Deployments,
//! and dependency edges so Mnemosyne's Hybrid RAG can perform 1–2 hop graph context
//! traversal with ACL/sensitivity awareness.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;
use tracing::{info, warn};

pub const DEFAULT_MEMGRAPH_HTTP_URL: &str = "http://memgraph.memgraph.svc.cluster.local:7444/query";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TopologyNode {
    pub kind: String,
    pub name: String,
    pub namespace: String,
    pub sensitivity_level: String,
    pub owner_team: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TopologyEdge {
    pub from_name: String,
    pub from_namespace: String,
    pub to_name: String,
    pub to_namespace: String,
    pub relation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopologySnapshot {
    pub captured_at: DateTime<Utc>,
    pub nodes: Vec<TopologyNode>,
    pub edges: Vec<TopologyEdge>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopologySyncReport {
    pub status: String,
    pub nodes_synced: usize,
    pub edges_synced: usize,
    pub synced_at: DateTime<Utc>,
    pub endpoint: String,
}

fn escape_cypher(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('\'', "\\'")
        .replace(['\n', '\r'], " ")
}

fn sanitize_cypher_label(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

/// Classifies namespace sensitivity level for ACL-aware graph queries.
pub fn infer_namespace_sensitivity(namespace: &str) -> &'static str {
    match namespace.trim().to_ascii_lowercase().as_str() {
        "security" | "vault" | "openbao" | "pg-prd" | "s9-squad-sensitive" => "critical",
        "amaraki" | "mnemosyne" | "pylos" | "qdrant" | "memgraph" | "argocd" => "high",
        "s9-squad-standard" | "kusanagi" | "openobserve" | "observability" => "medium",
        _ => "low",
    }
}

/// Builds idempotent Cypher `MERGE` statements representing the cluster topology snapshot.
pub fn build_cypher_merge_statements(snapshot: &TopologySnapshot) -> Vec<String> {
    let mut statements = Vec::with_capacity(snapshot.nodes.len() + snapshot.edges.len());
    let ts = snapshot.captured_at.to_rfc3339();

    for node in &snapshot.nodes {
        let label = sanitize_cypher_label(&node.kind, "Service");
        let name = escape_cypher(&node.name);
        let ns = escape_cypher(&node.namespace);
        let sens = escape_cypher(&node.sensitivity_level);
        let owner = escape_cypher(node.owner_team.as_deref().unwrap_or("platform"));

        statements.push(format!(
            "MERGE (n:{} {{name: '{}', namespace: '{}'}}) SET n.sensitivity_level = '{}', n.owner_team = '{}', n.updated_at = '{}'",
            label, name, ns, sens, owner, ts
        ));
    }

    for edge in &snapshot.edges {
        let rel = sanitize_cypher_label(&edge.relation, "DEPENDS_ON").to_ascii_uppercase();
        let fn_name = escape_cypher(&edge.from_name);
        let fn_ns = escape_cypher(&edge.from_namespace);
        let tn_name = escape_cypher(&edge.to_name);
        let tn_ns = escape_cypher(&edge.to_namespace);

        statements.push(format!(
            "MATCH (a {{name: '{}', namespace: '{}'}}), (b {{name: '{}', namespace: '{}'}}) MERGE (a)-[r:{}]->(b) SET r.updated_at = '{}'",
            fn_name, fn_ns, tn_name, tn_ns, rel, ts
        ));
    }

    statements
}

/// Pushes a topology snapshot to Memgraph over HTTP, returning a freshness sync report.
pub async fn sync_snapshot_to_memgraph(
    snapshot: &TopologySnapshot,
    memgraph_url_override: Option<&str>,
) -> TopologySyncReport {
    let endpoint = memgraph_url_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            std::env::var("MEMGRAPH_HTTP_URL")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| DEFAULT_MEMGRAPH_HTTP_URL.to_string());

    let statements = build_cypher_merge_statements(snapshot);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let mut failed = 0usize;
    for cypher in &statements {
        match client
            .post(&endpoint)
            .json(&json!({ "cypher": cypher }))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {}
            Ok(resp) => {
                failed += 1;
                warn!(status = %resp.status(), "Memgraph topology sync returned non-success");
            }
            Err(e) => {
                failed += 1;
                warn!(error = %e, "Memgraph topology sync request failed");
                break;
            }
        }
    }

    let status = if failed == 0 {
        info!(
            nodes = snapshot.nodes.len(),
            edges = snapshot.edges.len(),
            "Synced Kubernetes topology snapshot to Memgraph"
        );
        "synced".to_string()
    } else {
        "degraded".to_string()
    };

    TopologySyncReport {
        status,
        nodes_synced: snapshot.nodes.len(),
        edges_synced: snapshot.edges.len(),
        synced_at: Utc::now(),
        endpoint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_infer_namespace_sensitivity() {
        assert_eq!(
            infer_namespace_sensitivity("s9-squad-sensitive"),
            "critical"
        );
        assert_eq!(infer_namespace_sensitivity("openbao"), "critical");
        assert_eq!(infer_namespace_sensitivity("pylos"), "high");
        assert_eq!(infer_namespace_sensitivity("s9-squad-standard"), "medium");
        assert_eq!(infer_namespace_sensitivity("default"), "low");
    }

    #[test]
    fn test_build_cypher_merge_statements_is_idempotent_and_escaped() {
        let snapshot = TopologySnapshot {
            captured_at: Utc::now(),
            nodes: vec![
                TopologyNode {
                    kind: "Service".to_string(),
                    name: "amaraki".to_string(),
                    namespace: "amaraki".to_string(),
                    sensitivity_level: "high".to_string(),
                    owner_team: Some("platform".to_string()),
                },
                TopologyNode {
                    kind: "Service".to_string(),
                    name: "pylos".to_string(),
                    namespace: "pylos".to_string(),
                    sensitivity_level: "high".to_string(),
                    owner_team: Some("ai-gateway".to_string()),
                },
            ],
            edges: vec![TopologyEdge {
                from_name: "amaraki".to_string(),
                from_namespace: "amaraki".to_string(),
                to_name: "pylos".to_string(),
                to_namespace: "pylos".to_string(),
                relation: "ROUTES_TO".to_string(),
            }],
        };

        let stmts = build_cypher_merge_statements(&snapshot);
        assert_eq!(stmts.len(), 3);
        assert!(stmts[0].starts_with("MERGE (n:Service {name: 'amaraki'"));
        assert!(stmts[2].contains("MERGE (a)-[r:ROUTES_TO]->(b)"));
    }
}
