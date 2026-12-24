//! Tests for Kubernetes service functionality
//!
//! Note: The following functions include 20-second timeouts to prevent hangs:
//! - get_services
//! - get_ingress
//! - get_storage (PVC list call)
//!
//! These timeouts are defensive improvements that require integration testing
//! with a real or mocked Kubernetes cluster to fully verify timeout behavior.
//! The tests below focus on the utility functions that can be unit tested.

#[cfg(test)]
mod tests {
    use kusanagi::domain::services::kubernetes_service;

    #[tokio::test]
    async fn test_parse_k8s_quantity() {
        let result = kubernetes_service::parse_k8s_quantity("1000m");
        assert_eq!(result, 1); // 1000 * 0.001 = 1

        let result = kubernetes_service::parse_k8s_quantity("500");
        assert_eq!(result, 500);

        let result = kubernetes_service::parse_k8s_quantity("2");
        assert_eq!(result, 2);

        let result = kubernetes_service::parse_k8s_quantity("1024Ki");
        assert_eq!(result, 1024 * 1024);

        let result = kubernetes_service::parse_k8s_quantity("1Mi");
        assert_eq!(result, 1024 * 1024);

        let result = kubernetes_service::parse_k8s_quantity("1.5Gi");
        assert_eq!(result, 1610612736);
    }

    #[tokio::test]
    async fn test_format_bytes() {
        let result = kubernetes_service::format_bytes(1024);
        assert_eq!(result, "1.00 KiB");

        let result = kubernetes_service::format_bytes(1048576);
        assert_eq!(result, "1.00 MiB");

        let result = kubernetes_service::format_bytes(1073741824);
        assert_eq!(result, "1.00 GiB");

        let result = kubernetes_service::format_bytes(0);
        assert_eq!(result, "0 B");
    }

    #[tokio::test]
    async fn test_t_p4_01_topology_sync_to_mnemosyne_is_idempotent_and_propagates_sandbox_service()
    {
        use axum::{routing::post, Json, Router};
        use chrono::Utc;
        use kusanagi::application::use_cases::sync_topology_use_case::{
            SyncTopologyToMnemosyneUseCase, TopologySyncConfig,
        };
        use kusanagi::domain::services::topology_graph_service::{
            TopologyEdge, TopologyNode, TopologySnapshot,
        };
        use serde_json::{json, Value};
        use std::sync::{Arc, Mutex};
        use tokio::net::TcpListener;

        let received: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let received_clone = received.clone();

        let mock_mnemosyne = Router::new().route(
            "/api/graph/sync",
            post(move |Json(body): Json<Value>| {
                let store = received_clone.clone();
                async move {
                    let count = body["nodes"].as_array().map(|a| a.len()).unwrap_or(0);
                    store.lock().unwrap().push(body);
                    Json(json!({ "status": "ok", "synced_nodes": count }))
                }
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, mock_mnemosyne).await.unwrap();
        });

        let uc = SyncTopologyToMnemosyneUseCase::new(
            TopologySyncConfig {
                mnemosyne_base_url: format!("http://{}", addr),
                mnemosyne_api_key: None,
                tenant_id: "section9".to_string(),
                user_id: "kusanagi-sre".to_string(),
                interval_secs: 120,
            },
            reqwest::Client::new(),
        );

        let snapshot = TopologySnapshot {
            captured_at: Utc::now(),
            nodes: vec![
                TopologyNode {
                    kind: "Service".to_string(),
                    name: "sandbox-canary".to_string(),
                    namespace: "sandbox".to_string(),
                    sensitivity_level: "low".to_string(),
                    owner_team: Some("section9".to_string()),
                },
                TopologyNode {
                    kind: "Node".to_string(),
                    name: "vm165-8399cae9".to_string(),
                    namespace: "cluster".to_string(),
                    sensitivity_level: "high".to_string(),
                    owner_team: Some("infra".to_string()),
                },
            ],
            edges: vec![TopologyEdge {
                from_name: "sandbox-canary".to_string(),
                from_namespace: "sandbox".to_string(),
                to_name: "vm165-8399cae9".to_string(),
                to_namespace: "cluster".to_string(),
                relation: "SCHEDULED_ON".to_string(),
            }],
        };

        // First sync must deliver the sandbox service to Mnemosyne POST /api/graph/sync
        let first = uc.sync_snapshot(&snapshot, false).await;
        assert_eq!(first.status, "synced");
        assert!(!first.skipped_unchanged);
        assert_eq!(first.nodes_sent, 2);
        assert_eq!(uc.interval().as_secs(), 120);

        // Second identical sync must be idempotently skipped (same source_hash)
        let second = uc.sync_snapshot(&snapshot, false).await;
        assert_eq!(second.status, "unchanged");
        assert!(second.skipped_unchanged);
        assert_eq!(second.source_hash, first.source_hash);

        let calls = received.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["nodes"][0]["name"], json!("sandbox-canary"));
        assert_eq!(calls[0]["nodes"][0]["namespace"], json!("sandbox"));
    }

    #[tokio::test]
    #[ignore = "requires live k8s cluster with ingress read RBAC"]
    async fn test_get_ingress_real() {
        kusanagi::init::setup_rustls();
        if let Ok(client) = kube::Client::try_default().await {
            let cache = kusanagi::AdvancedCache::new(std::time::Duration::from_secs(60));
            let kube_client = Some(std::sync::Arc::new(client));
            match kubernetes_service::get_ingress(&kube_client, &cache).await {
                Ok(val) => {
                    println!("SUCCESS: {}", val);
                }
                Err(err) => {
                    println!("ERROR: {}", err);
                    panic!("Failed to get ingress: {}", err);
                }
            }
        }
    }
}
