//! Operations & Drift Snapshot Repository Port (Issue #193).
//!
//! Persists `BriefingResponse` baselines and pre/post-deployment snapshots
//! for AI-DLC Operations verification gates and drift detection.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::domain::services::section9_service::BriefingResponse;

/// Persisted Operations / drift snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationsSnapshot {
    pub id: String,
    pub created_at: String,
    pub snapshot_type: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub workflow_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub bolt_id: Option<String>,
    pub briefing: BriefingResponse,
}

/// Comparison result between two Operations snapshots (e.g. pre-deploy vs post-deploy).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SnapshotDiff {
    pub pre_snapshot_id: String,
    pub post_snapshot_id: String,
    pub pre_created_at: String,
    pub post_created_at: String,
    pub argocd_synced_delta: i64,
    pub argocd_degraded_delta: i64,
    pub argocd_progressing_delta: i64,
    pub trivy_critical_delta: i64,
    pub trivy_high_delta: i64,
    pub pods_running_delta: i64,
    pub pods_failed_delta: i64,
    pub pods_pending_delta: i64,
    pub alerts_delta: i64,
    pub gpu_used_vram_gb_delta: f64,
    pub drift_detected: bool,
    pub gate_passed: bool,
    pub reasons: Vec<String>,
}

/// Compute a deterministic diff and Operations verification gate status between two snapshots.
pub fn compute_snapshot_diff(pre: &OperationsSnapshot, post: &OperationsSnapshot) -> SnapshotDiff {
    let argocd_synced_delta =
        post.briefing.argocd.apps_synced as i64 - pre.briefing.argocd.apps_synced as i64;
    let argocd_degraded_delta =
        post.briefing.argocd.apps_degraded as i64 - pre.briefing.argocd.apps_degraded as i64;
    let argocd_progressing_delta =
        post.briefing.argocd.apps_progressing as i64 - pre.briefing.argocd.apps_progressing as i64;
    let trivy_critical_delta =
        post.briefing.trivy.critical_vulns as i64 - pre.briefing.trivy.critical_vulns as i64;
    let trivy_high_delta =
        post.briefing.trivy.high_vulns as i64 - pre.briefing.trivy.high_vulns as i64;
    let pods_running_delta = post.briefing.pods.running as i64 - pre.briefing.pods.running as i64;
    let pods_failed_delta = post.briefing.pods.failed as i64 - pre.briefing.pods.failed as i64;
    let pods_pending_delta = post.briefing.pods.pending as i64 - pre.briefing.pods.pending as i64;
    let alerts_delta = post.briefing.alerts.len() as i64 - pre.briefing.alerts.len() as i64;
    let gpu_used_vram_gb_delta =
        ((post.briefing.gpu.used_vram_gb - pre.briefing.gpu.used_vram_gb) * 100.0).round() / 100.0;

    let mut reasons = Vec::new();
    if argocd_degraded_delta > 0 {
        reasons.push(format!(
            "ArgoCD degraded apps increased by {}",
            argocd_degraded_delta
        ));
    }
    if trivy_critical_delta > 0 {
        reasons.push(format!(
            "Trivy critical vulnerabilities increased by {}",
            trivy_critical_delta
        ));
    }
    if pods_failed_delta > 0 {
        reasons.push(format!("Failed pods increased by {}", pods_failed_delta));
    }
    if alerts_delta > 0 {
        reasons.push(format!("Active alerts increased by {}", alerts_delta));
    }

    let gate_passed = reasons.is_empty();
    let drift_detected = argocd_synced_delta != 0
        || argocd_degraded_delta != 0
        || argocd_progressing_delta != 0
        || trivy_critical_delta != 0
        || trivy_high_delta != 0
        || pods_running_delta != 0
        || pods_failed_delta != 0
        || pods_pending_delta != 0
        || alerts_delta != 0
        || gpu_used_vram_gb_delta.abs() > f64::EPSILON;

    SnapshotDiff {
        pre_snapshot_id: pre.id.clone(),
        post_snapshot_id: post.id.clone(),
        pre_created_at: pre.created_at.clone(),
        post_created_at: post.created_at.clone(),
        argocd_synced_delta,
        argocd_degraded_delta,
        argocd_progressing_delta,
        trivy_critical_delta,
        trivy_high_delta,
        pods_running_delta,
        pods_failed_delta,
        pods_pending_delta,
        alerts_delta,
        gpu_used_vram_gb_delta,
        drift_detected,
        gate_passed,
        reasons,
    }
}

#[async_trait]
pub trait SnapshotRepository: Send + Sync {
    /// Persist a new Operations/drift snapshot.
    async fn save_snapshot(&self, snapshot: &OperationsSnapshot) -> Result<(), String>;

    /// List recent snapshots ordered newest-first, optionally filtered by `workflow_id` or `snapshot_type`.
    async fn list_snapshots(
        &self,
        limit: usize,
        workflow_id: Option<&str>,
        snapshot_type: Option<&str>,
    ) -> Result<Vec<OperationsSnapshot>, String>;

    /// Retrieve a single snapshot by ID.
    async fn get_snapshot(&self, id: &str) -> Result<Option<OperationsSnapshot>, String>;

    /// Name of the active storage backend (`"postgres"` or `"in-memory"`).
    fn backend_name(&self) -> &'static str;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::services::section9_service::{
        ArgoCdBriefing, BriefingResponse, GpuBriefing, PodsBriefing, TrivyBriefing,
    };

    fn sample_snapshot(
        id: &str,
        degraded: u64,
        critical: u64,
        failed_pods: u64,
        alerts_count: usize,
        used_vram: f64,
    ) -> OperationsSnapshot {
        OperationsSnapshot {
            id: id.to_string(),
            created_at: "2026-12-05T08:00:00Z".to_string(),
            snapshot_type: "pre_deploy".to_string(),
            workflow_id: Some("wf-193".to_string()),
            bolt_id: Some("bolt-1".to_string()),
            briefing: BriefingResponse {
                timestamp: "2026-12-05T08:00:00Z".to_string(),
                argocd: ArgoCdBriefing {
                    apps_synced: 10,
                    apps_degraded: degraded,
                    apps_progressing: 0,
                },
                trivy: TrivyBriefing {
                    critical_vulns: critical,
                    high_vulns: 2,
                    images_scanned: 5,
                },
                gpu: GpuBriefing {
                    nodes: vec![],
                    total_vram_gb: 16.0,
                    used_vram_gb: used_vram,
                },
                alerts: vec![serde_json::json!({"name": "a"}); alerts_count],
                pods: PodsBriefing {
                    running: 40,
                    failed: failed_pods,
                    pending: 0,
                },
                mqtt_section9_events: vec![],
                home_assistant: None,
            },
        }
    }

    #[test]
    fn diff_passes_when_no_regression() {
        let pre = sample_snapshot("pre", 1, 2, 1, 1, 4.0);
        let post = sample_snapshot("post", 0, 1, 0, 1, 4.0);
        let diff = compute_snapshot_diff(&pre, &post);
        assert!(diff.gate_passed);
        assert!(diff.drift_detected);
        assert_eq!(diff.argocd_degraded_delta, -1);
        assert_eq!(diff.trivy_critical_delta, -1);
        assert_eq!(diff.pods_failed_delta, -1);
        assert!(diff.reasons.is_empty());
    }

    #[test]
    fn diff_fails_gate_on_regression() {
        let pre = sample_snapshot("pre", 0, 0, 0, 0, 4.0);
        let post = sample_snapshot("post", 2, 1, 3, 1, 8.0);
        let diff = compute_snapshot_diff(&pre, &post);
        assert!(!diff.gate_passed);
        assert!(diff.drift_detected);
        assert_eq!(diff.argocd_degraded_delta, 2);
        assert_eq!(diff.trivy_critical_delta, 1);
        assert_eq!(diff.pods_failed_delta, 3);
        assert_eq!(diff.alerts_delta, 1);
        assert_eq!(diff.gpu_used_vram_gb_delta, 4.0);
        assert_eq!(diff.reasons.len(), 4);
    }

    #[test]
    fn diff_reports_no_drift_when_identical() {
        let pre = sample_snapshot("pre", 0, 0, 0, 0, 4.0);
        let post = sample_snapshot("post", 0, 0, 0, 0, 4.0);
        let diff = compute_snapshot_diff(&pre, &post);
        assert!(diff.gate_passed);
        assert!(!diff.drift_detected);
    }
}
