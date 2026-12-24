//! Live Cluster Topology Sync to Mnemosyne Knowledge Graph (Kusanagi#247 / T-P4-01)
//!
//! Computes a deterministic `source_hash` over a `TopologySnapshot` (Namespaces, Deployments,
//! Services, NetworkPolicies, GPU Nodes) so consecutive identical snapshots are skipped
//! idempotently, and pushes changed snapshots to Mnemosyne's `POST /api/graph/sync` endpoint.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tracing::{info, warn};

use crate::domain::services::topology_graph_service::{
    TopologyEdge, TopologyNode, TopologySnapshot,
};
use crate::infrastructure::telemetry::inject_trace_context;

pub const DEFAULT_TOPOLOGY_SYNC_INTERVAL_SECS: u64 = 120;
pub const DEFAULT_MNEMOSYNE_GRAPH_SYNC_PATH: &str = "/api/graph/sync";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopologySyncConfig {
    pub mnemosyne_base_url: String,
    pub mnemosyne_api_key: Option<String>,
    pub tenant_id: String,
    pub user_id: String,
    pub interval_secs: u64,
}

impl Default for TopologySyncConfig {
    fn default() -> Self {
        Self {
            mnemosyne_base_url: std::env::var("MNEMOSYNE_URL").unwrap_or_else(|_| {
                crate::domain::services::section9_service::DEFAULT_MNEMOSYNE_URL.to_string()
            }),
            mnemosyne_api_key: std::env::var("MNEMOSYNE_API_KEY")
                .ok()
                .filter(|s| !s.trim().is_empty()),
            tenant_id: std::env::var("SECTION9_TENANT_ID")
                .unwrap_or_else(|_| "section9".to_string()),
            user_id: std::env::var("SECTION9_AGENT_ID")
                .unwrap_or_else(|_| "kusanagi-sre".to_string()),
            interval_secs: std::env::var("TOPOLOGY_SYNC_INTERVAL_SECS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|&v| v > 0)
                .unwrap_or(DEFAULT_TOPOLOGY_SYNC_INTERVAL_SECS),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MnemosyneSyncResult {
    pub status: String,
    pub source_hash: String,
    pub skipped_unchanged: bool,
    pub nodes_sent: usize,
    pub edges_sent: usize,
    pub endpoint: String,
    pub synced_at: DateTime<Utc>,
}

/// Computes a deterministic hex `source_hash` over the topology snapshot independent of
/// `captured_at` timestamp and input ordering.
pub fn compute_topology_source_hash(snapshot: &TopologySnapshot) -> String {
    let mut node_keys: Vec<String> = snapshot
        .nodes
        .iter()
        .map(|n: &TopologyNode| {
            format!(
                "{}|{}|{}|{}|{}",
                n.kind,
                n.namespace,
                n.name,
                n.sensitivity_level,
                n.owner_team.as_deref().unwrap_or("")
            )
        })
        .collect();
    node_keys.sort();

    let mut edge_keys: Vec<String> = snapshot
        .edges
        .iter()
        .map(|e: &TopologyEdge| {
            format!(
                "{}/{}-[{}]->{}/{}",
                e.from_namespace, e.from_name, e.relation, e.to_namespace, e.to_name
            )
        })
        .collect();
    edge_keys.sort();

    let mut hasher = DefaultHasher::new();
    "s9-topology-v1".hash(&mut hasher);
    node_keys.hash(&mut hasher);
    edge_keys.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Converts a `TopologySnapshot` and its `source_hash` into the JSON body expected by
/// Mnemosyne `POST /api/graph/sync` (`{ "nodes": [...] }`).
pub fn build_mnemosyne_graph_sync_payload(snapshot: &TopologySnapshot, source_hash: &str) -> Value {
    let nodes: Vec<Value> = snapshot
        .nodes
        .iter()
        .map(|node| {
            let outgoing: Vec<Value> = snapshot
                .edges
                .iter()
                .filter(|e| e.from_name == node.name && e.from_namespace == node.namespace)
                .map(|e| {
                    json!({
                        "target_name": e.to_name,
                        "target_namespace": e.to_namespace,
                        "relation": e.relation,
                    })
                })
                .collect();

            json!({
                "id": format!("{}:{}:{}", node.kind.to_ascii_lowercase(), node.namespace, node.name),
                "kind": node.kind,
                "name": node.name,
                "namespace": node.namespace,
                "sensitivity_level": node.sensitivity_level,
                "owner_team": node.owner_team.clone().unwrap_or_else(|| "platform".to_string()),
                "source_hash": source_hash,
                "captured_at": snapshot.captured_at.to_rfc3339(),
                "relations": outgoing,
            })
        })
        .collect();

    json!({
        "source_hash": source_hash,
        "nodes": nodes,
    })
}

/// Use case responsible for diffing Kubernetes topology snapshots and syncing changes to
/// Mnemosyne (`POST /api/graph/sync`).
#[derive(Clone)]
pub struct SyncTopologyToMnemosyneUseCase {
    config: TopologySyncConfig,
    http_client: reqwest::Client,
    last_synced_hash: Arc<RwLock<Option<String>>>,
}

impl SyncTopologyToMnemosyneUseCase {
    pub fn new(config: TopologySyncConfig, http_client: reqwest::Client) -> Self {
        Self {
            config,
            http_client,
            last_synced_hash: Arc::new(RwLock::new(None)),
        }
    }

    pub fn interval(&self) -> Duration {
        Duration::from_secs(self.config.interval_secs.max(1))
    }

    pub fn endpoint(&self) -> String {
        format!(
            "{}{}",
            self.config.mnemosyne_base_url.trim_end_matches('/'),
            DEFAULT_MNEMOSYNE_GRAPH_SYNC_PATH
        )
    }

    /// Returns the last successfully synced `source_hash`, if any.
    pub async fn last_synced_hash(&self) -> Option<String> {
        self.last_synced_hash.read().await.clone()
    }

    /// Evaluates diff against the previous `source_hash` and pushes to Mnemosyne only when
    /// changed (unless `force` is `true`).
    pub async fn sync_snapshot(
        &self,
        snapshot: &TopologySnapshot,
        force: bool,
    ) -> MnemosyneSyncResult {
        let source_hash = compute_topology_source_hash(snapshot);
        let endpoint = self.endpoint();

        if !force {
            let guard = self.last_synced_hash.read().await;
            if guard.as_deref() == Some(source_hash.as_str()) {
                return MnemosyneSyncResult {
                    status: "unchanged".to_string(),
                    source_hash,
                    skipped_unchanged: true,
                    nodes_sent: 0,
                    edges_sent: 0,
                    endpoint,
                    synced_at: Utc::now(),
                };
            }
        }

        let payload = build_mnemosyne_graph_sync_payload(snapshot, &source_hash);
        let mut req = self
            .http_client
            .post(&endpoint)
            .header("X-Tenant-Id", &self.config.tenant_id)
            .header("X-User-Id", &self.config.user_id)
            .json(&payload);

        if let Some(ref key) = self.config.mnemosyne_api_key {
            req = req.bearer_auth(key);
        }
        req = inject_trace_context(req);

        match req.send().await {
            Ok(resp) if resp.status().is_success() => {
                let mut guard = self.last_synced_hash.write().await;
                *guard = Some(source_hash.clone());
                info!(
                    nodes = snapshot.nodes.len(),
                    edges = snapshot.edges.len(),
                    source_hash = %source_hash,
                    "Synced cluster topology snapshot to Mnemosyne Knowledge Graph"
                );
                MnemosyneSyncResult {
                    status: "synced".to_string(),
                    source_hash,
                    skipped_unchanged: false,
                    nodes_sent: snapshot.nodes.len(),
                    edges_sent: snapshot.edges.len(),
                    endpoint,
                    synced_at: Utc::now(),
                }
            }
            Ok(resp) => {
                warn!(
                    status = %resp.status(),
                    endpoint = %endpoint,
                    "Mnemosyne topology graph sync returned non-success"
                );
                MnemosyneSyncResult {
                    status: format!("error_http_{}", resp.status().as_u16()),
                    source_hash,
                    skipped_unchanged: false,
                    nodes_sent: snapshot.nodes.len(),
                    edges_sent: snapshot.edges.len(),
                    endpoint,
                    synced_at: Utc::now(),
                }
            }
            Err(err) => {
                warn!(
                    error = %err,
                    endpoint = %endpoint,
                    "Failed to reach Mnemosyne topology graph sync endpoint"
                );
                MnemosyneSyncResult {
                    status: "degraded".to_string(),
                    source_hash,
                    skipped_unchanged: false,
                    nodes_sent: snapshot.nodes.len(),
                    edges_sent: snapshot.edges.len(),
                    endpoint,
                    synced_at: Utc::now(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot() -> TopologySnapshot {
        TopologySnapshot {
            captured_at: Utc::now(),
            nodes: vec![
                TopologyNode {
                    kind: "Service".to_string(),
                    name: "sandbox-echo".to_string(),
                    namespace: "s9-exec-standard".to_string(),
                    sensitivity_level: "medium".to_string(),
                    owner_team: Some("section9".to_string()),
                },
                TopologyNode {
                    kind: "NetworkPolicy".to_string(),
                    name: "default-deny-egress".to_string(),
                    namespace: "s9-exec-standard".to_string(),
                    sensitivity_level: "medium".to_string(),
                    owner_team: Some("security".to_string()),
                },
            ],
            edges: vec![TopologyEdge {
                from_name: "sandbox-echo".to_string(),
                from_namespace: "s9-exec-standard".to_string(),
                to_name: "default-deny-egress".to_string(),
                to_namespace: "s9-exec-standard".to_string(),
                relation: "PROTECTED_BY".to_string(),
            }],
        }
    }

    #[test]
    fn test_source_hash_is_order_and_timestamp_invariant() {
        let s1 = sample_snapshot();
        let mut s2 = sample_snapshot();
        s2.nodes.reverse();
        s2.captured_at = s1.captured_at + chrono::Duration::seconds(90);

        assert_eq!(
            compute_topology_source_hash(&s1),
            compute_topology_source_hash(&s2)
        );
    }

    #[test]
    fn test_payload_matches_mnemosyne_graph_sync_contract() {
        let s = sample_snapshot();
        let hash = compute_topology_source_hash(&s);
        let payload = build_mnemosyne_graph_sync_payload(&s, &hash);

        assert_eq!(payload["source_hash"], json!(hash));
        let nodes = payload["nodes"].as_array().expect("nodes array");
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0]["name"], json!("sandbox-echo"));
        assert_eq!(nodes[0]["relations"][0]["relation"], json!("PROTECTED_BY"));
    }
}
