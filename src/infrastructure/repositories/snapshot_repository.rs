//! PostgreSQL & In-Memory Snapshot Repository Implementations (Issue #193).

use std::collections::VecDeque;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use native_tls::TlsConnector;
use postgres_native_tls::MakeTlsConnector;
use tokio::sync::{Mutex, RwLock};
use tokio_postgres::{Client, Config, NoTls};

use crate::domain::ports::snapshot_repository::{OperationsSnapshot, SnapshotRepository};
use crate::domain::services::section9_service::BriefingResponse;

const MAX_IN_MEMORY_SNAPSHOTS: usize = 500;

/// In-memory fallback repository used when PostgreSQL is not configured or unavailable.
pub struct InMemorySnapshotRepository {
    snapshots: RwLock<VecDeque<OperationsSnapshot>>,
}

impl InMemorySnapshotRepository {
    pub fn new() -> Self {
        Self {
            snapshots: RwLock::new(VecDeque::new()),
        }
    }
}

impl Default for InMemorySnapshotRepository {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl SnapshotRepository for InMemorySnapshotRepository {
    async fn save_snapshot(&self, snapshot: &OperationsSnapshot) -> Result<(), String> {
        let mut guard = self.snapshots.write().await;
        guard.push_front(snapshot.clone());
        while guard.len() > MAX_IN_MEMORY_SNAPSHOTS {
            guard.pop_back();
        }
        Ok(())
    }

    async fn list_snapshots(
        &self,
        limit: usize,
        workflow_id: Option<&str>,
        snapshot_type: Option<&str>,
    ) -> Result<Vec<OperationsSnapshot>, String> {
        let guard = self.snapshots.read().await;
        let capped = limit.clamp(1, MAX_IN_MEMORY_SNAPSHOTS);
        let items = guard
            .iter()
            .filter(|s| workflow_id.is_none_or(|wf| s.workflow_id.as_deref() == Some(wf)))
            .filter(|s| snapshot_type.is_none_or(|st| s.snapshot_type == st))
            .take(capped)
            .cloned()
            .collect();
        Ok(items)
    }

    async fn get_snapshot(&self, id: &str) -> Result<Option<OperationsSnapshot>, String> {
        let guard = self.snapshots.read().await;
        Ok(guard.iter().find(|s| s.id == id).cloned())
    }

    fn backend_name(&self) -> &'static str {
        "in-memory"
    }
}

/// PostgreSQL-backed Operations snapshot repository using `tokio-postgres`.
pub struct PostgresSnapshotRepository {
    client: Mutex<Client>,
}

impl PostgresSnapshotRepository {
    /// Resolve PostgreSQL connection URL from environment variables.
    pub fn resolve_database_url() -> Option<String> {
        for key in ["KUSANAGI_DATABASE_URL", "DATABASE_URL"] {
            if let Ok(val) = std::env::var(key) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }

        let host = std::env::var("POSTGRES_HOST").ok()?;
        let host = host.trim();
        if host.is_empty() {
            return None;
        }
        let password = std::env::var("POSTGRES_PASSWORD").ok()?;
        let user = std::env::var("POSTGRES_USER").unwrap_or_else(|_| "kusanagi".to_string());
        let port = std::env::var("POSTGRES_PORT").unwrap_or_else(|_| "5432".to_string());
        let db = std::env::var("POSTGRES_DB").unwrap_or_else(|_| "kusanagi".to_string());

        Some(format!(
            "postgres://{}:{}@{}:{}/{}",
            user, password, host, port, db
        ))
    }

    /// Connect to PostgreSQL and ensure the `kusanagi_operations_snapshots` table exists.
    pub async fn connect(database_url: &str) -> Result<Self, String> {
        let config: Config = database_url
            .parse()
            .map_err(|e| format!("Invalid PostgreSQL URL: {}", e))?;

        let ssl_mode = std::env::var("POSTGRES_SSLMODE")
            .unwrap_or_else(|_| "prefer".to_string())
            .to_lowercase();

        let client = if ssl_mode == "disable" {
            Self::connect_no_tls(&config).await?
        } else {
            match Self::connect_tls(&config).await {
                Ok(c) => c,
                Err(tls_err) if ssl_mode != "require" => {
                    tracing::warn!(
                        "PostgreSQL TLS connection failed ({}), retrying without TLS",
                        tls_err
                    );
                    Self::connect_no_tls(&config).await?
                }
                Err(tls_err) => return Err(tls_err),
            }
        };

        let repo = Self {
            client: Mutex::new(client),
        };
        repo.ensure_schema().await?;
        Ok(repo)
    }

    async fn connect_tls(config: &Config) -> Result<Client, String> {
        let connector = TlsConnector::builder()
            .danger_accept_invalid_certs(true)
            .build()
            .map_err(|e| format!("TLS build error: {}", e))?;
        let make_tls = MakeTlsConnector::new(connector);
        let (client, connection) = config
            .connect(make_tls)
            .await
            .map_err(|e| format!("PostgreSQL TLS connect error: {}", e))?;

        tokio::spawn(async move {
            if let Err(e) = connection.await {
                tracing::error!("PostgreSQL snapshot connection error: {}", e);
            }
        });

        Ok(client)
    }

    async fn connect_no_tls(config: &Config) -> Result<Client, String> {
        let (client, connection) = config
            .connect(NoTls)
            .await
            .map_err(|e| format!("PostgreSQL connect error: {}", e))?;

        tokio::spawn(async move {
            if let Err(e) = connection.await {
                tracing::error!("PostgreSQL snapshot connection error: {}", e);
            }
        });

        Ok(client)
    }

    async fn ensure_schema(&self) -> Result<(), String> {
        let client = self.client.lock().await;
        client
            .batch_execute(
                "
                CREATE TABLE IF NOT EXISTS kusanagi_operations_snapshots (
                    id TEXT PRIMARY KEY,
                    created_at TIMESTAMPTZ NOT NULL,
                    snapshot_type TEXT NOT NULL,
                    workflow_id TEXT,
                    bolt_id TEXT,
                    argocd_synced BIGINT NOT NULL,
                    argocd_degraded BIGINT NOT NULL,
                    argocd_progressing BIGINT NOT NULL,
                    trivy_critical BIGINT NOT NULL,
                    trivy_high BIGINT NOT NULL,
                    trivy_images_scanned BIGINT NOT NULL,
                    gpu_total_vram_gb DOUBLE PRECISION NOT NULL,
                    gpu_used_vram_gb DOUBLE PRECISION NOT NULL,
                    pods_running BIGINT NOT NULL,
                    pods_failed BIGINT NOT NULL,
                    pods_pending BIGINT NOT NULL,
                    alerts_count BIGINT NOT NULL,
                    payload JSONB NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_kusanagi_snapshots_created_at
                    ON kusanagi_operations_snapshots (created_at DESC);
                CREATE INDEX IF NOT EXISTS idx_kusanagi_snapshots_workflow_id
                    ON kusanagi_operations_snapshots (workflow_id);
                ",
            )
            .await
            .map_err(|e| format!("Failed to initialize snapshot schema: {}", e))
    }
}

#[async_trait]
impl SnapshotRepository for PostgresSnapshotRepository {
    async fn save_snapshot(&self, snapshot: &OperationsSnapshot) -> Result<(), String> {
        let created_at: DateTime<Utc> = snapshot
            .created_at
            .parse::<DateTime<Utc>>()
            .unwrap_or_else(|_| Utc::now());
        let payload_json = serde_json::to_string(&snapshot.briefing)
            .map_err(|e| format!("Failed to serialize briefing payload: {}", e))?;

        let client = self.client.lock().await;
        client
            .execute(
                "
                INSERT INTO kusanagi_operations_snapshots (
                    id, created_at, snapshot_type, workflow_id, bolt_id,
                    argocd_synced, argocd_degraded, argocd_progressing,
                    trivy_critical, trivy_high, trivy_images_scanned,
                    gpu_total_vram_gb, gpu_used_vram_gb,
                    pods_running, pods_failed, pods_pending,
                    alerts_count, payload
                ) VALUES (
                    $1, $2, $3, $4, $5,
                    $6, $7, $8,
                    $9, $10, $11,
                    $12, $13,
                    $14, $15, $16,
                    $17, $18::TEXT::JSONB
                )
                ON CONFLICT (id) DO NOTHING
                ",
                &[
                    &snapshot.id,
                    &created_at,
                    &snapshot.snapshot_type,
                    &snapshot.workflow_id,
                    &snapshot.bolt_id,
                    &(snapshot.briefing.argocd.apps_synced as i64),
                    &(snapshot.briefing.argocd.apps_degraded as i64),
                    &(snapshot.briefing.argocd.apps_progressing as i64),
                    &(snapshot.briefing.trivy.critical_vulns as i64),
                    &(snapshot.briefing.trivy.high_vulns as i64),
                    &(snapshot.briefing.trivy.images_scanned as i64),
                    &snapshot.briefing.gpu.total_vram_gb,
                    &snapshot.briefing.gpu.used_vram_gb,
                    &(snapshot.briefing.pods.running as i64),
                    &(snapshot.briefing.pods.failed as i64),
                    &(snapshot.briefing.pods.pending as i64),
                    &(snapshot.briefing.alerts.len() as i64),
                    &payload_json,
                ],
            )
            .await
            .map_err(|e| format!("Failed to persist snapshot: {}", e))?;

        Ok(())
    }

    async fn list_snapshots(
        &self,
        limit: usize,
        workflow_id: Option<&str>,
        snapshot_type: Option<&str>,
    ) -> Result<Vec<OperationsSnapshot>, String> {
        let capped = limit.clamp(1, 500) as i64;
        let client = self.client.lock().await;
        let rows = client
            .query(
                "
                SELECT id, created_at, snapshot_type, workflow_id, bolt_id, payload::TEXT
                FROM kusanagi_operations_snapshots
                WHERE ($1::TEXT IS NULL OR workflow_id = $1)
                  AND ($2::TEXT IS NULL OR snapshot_type = $2)
                ORDER BY created_at DESC
                LIMIT $3
                ",
                &[&workflow_id, &snapshot_type, &capped],
            )
            .await
            .map_err(|e| format!("Failed to list snapshots: {}", e))?;

        let mut snapshots = Vec::with_capacity(rows.len());
        for row in rows {
            let id: String = row.get(0);
            let created_at: DateTime<Utc> = row.get(1);
            let snapshot_type: String = row.get(2);
            let workflow_id: Option<String> = row.get(3);
            let bolt_id: Option<String> = row.get(4);
            let payload_str: String = row.get(5);
            let briefing: BriefingResponse = serde_json::from_str(&payload_str)
                .map_err(|e| format!("Failed to decode briefing payload for {}: {}", id, e))?;

            snapshots.push(OperationsSnapshot {
                id,
                created_at: created_at.to_rfc3339(),
                snapshot_type,
                workflow_id,
                bolt_id,
                briefing,
            });
        }

        Ok(snapshots)
    }

    async fn get_snapshot(&self, id: &str) -> Result<Option<OperationsSnapshot>, String> {
        let client = self.client.lock().await;
        let row = client
            .query_opt(
                "
                SELECT id, created_at, snapshot_type, workflow_id, bolt_id, payload::TEXT
                FROM kusanagi_operations_snapshots
                WHERE id = $1
                ",
                &[&id],
            )
            .await
            .map_err(|e| format!("Failed to fetch snapshot {}: {}", id, e))?;

        match row {
            Some(row) => {
                let id: String = row.get(0);
                let created_at: DateTime<Utc> = row.get(1);
                let snapshot_type: String = row.get(2);
                let workflow_id: Option<String> = row.get(3);
                let bolt_id: Option<String> = row.get(4);
                let payload_str: String = row.get(5);
                let briefing: BriefingResponse = serde_json::from_str(&payload_str)
                    .map_err(|e| format!("Failed to decode briefing payload for {}: {}", id, e))?;

                Ok(Some(OperationsSnapshot {
                    id,
                    created_at: created_at.to_rfc3339(),
                    snapshot_type,
                    workflow_id,
                    bolt_id,
                    briefing,
                }))
            }
            None => Ok(None),
        }
    }

    fn backend_name(&self) -> &'static str {
        "postgres"
    }
}

/// Create the active `SnapshotRepository` (PostgreSQL if configured and reachable, else in-memory).
pub async fn create_snapshot_repository() -> Arc<dyn SnapshotRepository> {
    if let Some(url) = PostgresSnapshotRepository::resolve_database_url() {
        match PostgresSnapshotRepository::connect(&url).await {
            Ok(repo) => {
                tracing::info!("✅ Operations SnapshotRepository initialized (PostgreSQL)");
                return Arc::new(repo);
            }
            Err(err) => {
                tracing::warn!(
                    "⚠️ PostgreSQL snapshot repository unavailable ({}). Falling back to in-memory store.",
                    err
                );
            }
        }
    } else {
        tracing::info!(
            "ℹ️ PostgreSQL snapshot DB not configured (set KUSANAGI_DATABASE_URL/DATABASE_URL or POSTGRES_HOST+POSTGRES_PASSWORD) — using in-memory snapshot store"
        );
    }

    Arc::new(InMemorySnapshotRepository::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::services::section9_service::{
        ArgoCdBriefing, GpuBriefing, PodsBriefing, TrivyBriefing,
    };

    fn make_snap(id: &str, snapshot_type: &str, workflow_id: Option<&str>) -> OperationsSnapshot {
        OperationsSnapshot {
            id: id.to_string(),
            created_at: "2026-12-05T08:00:00Z".to_string(),
            snapshot_type: snapshot_type.to_string(),
            workflow_id: workflow_id.map(str::to_string),
            bolt_id: None,
            briefing: BriefingResponse {
                timestamp: "2026-12-05T08:00:00Z".to_string(),
                argocd: ArgoCdBriefing::default(),
                trivy: TrivyBriefing::default(),
                gpu: GpuBriefing::default(),
                alerts: vec![],
                pods: PodsBriefing::default(),
                mqtt_section9_events: vec![],
                home_assistant: None,
            },
        }
    }

    #[tokio::test]
    async fn in_memory_repo_saves_lists_and_filters() {
        let repo = InMemorySnapshotRepository::new();
        assert_eq!(repo.backend_name(), "in-memory");

        repo.save_snapshot(&make_snap("s1", "pre_deploy", Some("wf-1")))
            .await
            .unwrap();
        repo.save_snapshot(&make_snap("s2", "post_deploy", Some("wf-1")))
            .await
            .unwrap();
        repo.save_snapshot(&make_snap("s3", "briefing", Some("wf-2")))
            .await
            .unwrap();

        let all = repo.list_snapshots(10, None, None).await.unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].id, "s3");

        let wf1 = repo.list_snapshots(10, Some("wf-1"), None).await.unwrap();
        assert_eq!(wf1.len(), 2);

        let pre = repo
            .list_snapshots(10, Some("wf-1"), Some("pre_deploy"))
            .await
            .unwrap();
        assert_eq!(pre.len(), 1);
        assert_eq!(pre[0].id, "s1");

        let got = repo.get_snapshot("s2").await.unwrap().unwrap();
        assert_eq!(got.snapshot_type, "post_deploy");
    }
}
