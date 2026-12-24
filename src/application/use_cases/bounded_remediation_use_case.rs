//! Bounded 24/7 Agentic SRE Remediation, Slack Critical Gate & OTLP Post-Mortem Loop
//! (Kusanagi#247 / T-P4-02, T-P4-03, T-P4-04)
//!
//! Enforces strict SRE guardrails:
//! - Autonomous actions are bounded by per-deployment hourly ceilings and a circuit-breaker
//!   (e.g. max 3 restarts/hour/deployment for non-critical `CrashLoopBackOff` pods).
//! - Critical actions (ArgoCD rollback, NetworkPolicy mutation, DB StatefulSet restart,
//!   GPU node eviction) ALWAYS require an interactive Slack human approval gate.
//! - Incident closure generates a structured OTLP-correlated Post-Mortem draft with
//!   timeline, root cause, and proposed SIT regression test for Mnemosyne `memory_episodes`.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, warn};
use uuid::Uuid;

use crate::infrastructure::telemetry::inject_trace_context;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemediationRiskTier {
    AutonomousBounded,
    CriticalHumanGate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RemediationActionKind {
    RestartCrashLoopPod {
        namespace: String,
        deployment: String,
        pod: String,
    },
    CollectDiagnostics {
        namespace: String,
        target: String,
    },
    ArgoCdRollback {
        application: String,
        target_revision: String,
    },
    ModifyNetworkPolicy {
        namespace: String,
        policy_name: String,
    },
    RestartDatabaseStatefulSet {
        namespace: String,
        statefulset: String,
        engine: String,
    },
    EvictGpuNode {
        node_name: String,
    },
}

impl RemediationActionKind {
    pub fn risk_tier(&self) -> RemediationRiskTier {
        match self {
            Self::RestartCrashLoopPod { .. } | Self::CollectDiagnostics { .. } => {
                RemediationRiskTier::AutonomousBounded
            }
            Self::ArgoCdRollback { .. }
            | Self::ModifyNetworkPolicy { .. }
            | Self::RestartDatabaseStatefulSet { .. }
            | Self::EvictGpuNode { .. } => RemediationRiskTier::CriticalHumanGate,
        }
    }

    pub fn target_key(&self) -> String {
        match self {
            Self::RestartCrashLoopPod {
                namespace,
                deployment,
                ..
            } => format!("{}/{}", namespace, deployment),
            Self::CollectDiagnostics { namespace, target } => format!("{}/{}", namespace, target),
            Self::ArgoCdRollback { application, .. } => format!("argocd/{}", application),
            Self::ModifyNetworkPolicy {
                namespace,
                policy_name,
            } => format!("netpol/{}/{}", namespace, policy_name),
            Self::RestartDatabaseStatefulSet {
                namespace,
                statefulset,
                ..
            } => format!("db/{}/{}", namespace, statefulset),
            Self::EvictGpuNode { node_name } => format!("gpu-node/{}", node_name),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemediationPolicy {
    pub max_restarts_per_hour_per_deployment: u32,
    pub circuit_breaker_window_secs: i64,
    pub slack_channel: String,
}

impl Default for RemediationPolicy {
    fn default() -> Self {
        Self {
            max_restarts_per_hour_per_deployment: 3,
            circuit_breaker_window_secs: 3600,
            slack_channel: std::env::var("SLACK_SRE_CHANNEL")
                .unwrap_or_else(|_| "#section9-sre-gates".to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingSlackApproval {
    pub approval_id: String,
    pub action: RemediationActionKind,
    pub reason: String,
    pub requested_at: DateTime<Utc>,
    pub status: ApprovalStatus,
    pub decided_by: Option<String>,
    pub decided_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum RemediationExecutionDecision {
    ExecutedAutonomously {
        target: String,
        actions_in_window: u32,
        ceiling: u32,
    },
    CircuitBreakerEscalated {
        target: String,
        actions_in_window: u32,
        ceiling: u32,
        reason: String,
    },
    BlockedAwaitingSlackApproval {
        approval_id: String,
        channel: String,
        reason: String,
    },
    ExecutedAfterSlackApproval {
        approval_id: String,
        approved_by: String,
    },
    RejectedByHumanGate {
        approval_id: String,
        rejected_by: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtlpTimelineEvent {
    pub timestamp: DateTime<Utc>,
    pub trace_id: String,
    pub span_name: String,
    pub service: String,
    pub status: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncidentClosureInput {
    pub incident_id: String,
    pub title: String,
    pub service_name: String,
    pub namespace: String,
    pub severity: String,
    pub root_cause: String,
    pub remediation_taken: String,
    pub otlp_events: Vec<OtlpTimelineEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostMortemDraft {
    pub incident_id: String,
    pub title: String,
    pub service_name: String,
    pub namespace: String,
    pub severity: String,
    pub root_cause: String,
    pub remediation_taken: String,
    pub timeline: Vec<OtlpTimelineEvent>,
    pub proposed_sit_test: String,
    pub markdown_body: String,
    pub generated_at: DateTime<Utc>,
}

/// Generates a structured Post-Mortem draft correlated with OTLP trace spans and a concrete
/// SIT regression test proposal (`T-P4-04`).
pub fn generate_post_mortem_draft(input: &IncidentClosureInput) -> PostMortemDraft {
    let mut timeline = input.otlp_events.clone();
    timeline.sort_by_key(|ev| ev.timestamp);

    let proposed_sit_test = format!(
        "T-SIT-{}: Replay failure mode '{}' against {}/{} and assert bounded remediation / SLO recovery without regression.",
        input
            .incident_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect::<String>()
            .to_uppercase(),
        input.root_cause,
        input.namespace,
        input.service_name
    );

    let mut md = format!(
        "# Post-Mortem: {} (`{}`)\n\n- **Service:** `{}/{}`\n- **Severity:** `{}`\n- **Root Cause:** {}\n- **Remediation:** {}\n\n## OTLP Correlated Timeline\n",
        input.title,
        input.incident_id,
        input.namespace,
        input.service_name,
        input.severity,
        input.root_cause,
        input.remediation_taken
    );

    if timeline.is_empty() {
        md.push_str("- _No OTLP spans correlated._\n");
    } else {
        for ev in &timeline {
            md.push_str(&format!(
                "- `{}` | trace=`{}` | `{}` (`{}`) [{}] — {}\n",
                ev.timestamp.to_rfc3339(),
                ev.trace_id,
                ev.service,
                ev.span_name,
                ev.status,
                ev.summary
            ));
        }
    }

    md.push_str(&format!(
        "\n## Proposed SIT Regression Test\n- {}\n",
        proposed_sit_test
    ));

    PostMortemDraft {
        incident_id: input.incident_id.clone(),
        title: input.title.clone(),
        service_name: input.service_name.clone(),
        namespace: input.namespace.clone(),
        severity: input.severity.clone(),
        root_cause: input.root_cause.clone(),
        remediation_taken: input.remediation_taken.clone(),
        timeline,
        proposed_sit_test,
        markdown_body: md,
        generated_at: Utc::now(),
    }
}

/// Builds the Mnemosyne `POST /api/v1/memories/episodic` payload for a Post-Mortem draft.
pub fn build_mnemosyne_episode_payload(draft: &PostMortemDraft) -> Value {
    json!({
        "episode_type": "sre_post_mortem",
        "title": format!("Post-Mortem {}: {}", draft.incident_id, draft.title),
        "content": draft.markdown_body,
        "metadata": {
            "incident_id": draft.incident_id,
            "service_name": draft.service_name,
            "namespace": draft.namespace,
            "severity": draft.severity,
            "proposed_sit_test": draft.proposed_sit_test,
            "otlp_trace_ids": draft.timeline.iter().map(|e| e.trace_id.clone()).collect::<Vec<_>>(),
        }
    })
}

/// Stateful use case enforcing bounded remediation ceilings, circuit-breaker escalation,
/// and interactive Slack human approval gates for critical actions.
#[derive(Clone)]
pub struct BoundedRemediationUseCase {
    policy: RemediationPolicy,
    action_history: Arc<RwLock<HashMap<String, Vec<DateTime<Utc>>>>>,
    approvals: Arc<RwLock<HashMap<String, PendingSlackApproval>>>,
}

impl BoundedRemediationUseCase {
    pub fn new(policy: RemediationPolicy) -> Self {
        Self {
            policy,
            action_history: Arc::new(RwLock::new(HashMap::new())),
            approvals: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn policy(&self) -> &RemediationPolicy {
        &self.policy
    }

    /// Requests execution of a remediation action.
    /// - Autonomous bounded actions execute up to `max_restarts_per_hour_per_deployment`
    ///   within `circuit_breaker_window_secs`, then open the circuit breaker and escalate.
    /// - Critical actions ALWAYS block with `BlockedAwaitingSlackApproval` unless an
    ///   already-approved `approval_id` is presented.
    pub async fn evaluate_and_request(
        &self,
        action: RemediationActionKind,
        reason: impl Into<String>,
        approval_id: Option<&str>,
    ) -> RemediationExecutionDecision {
        let reason = reason.into();
        let now = Utc::now();

        match action.risk_tier() {
            RemediationRiskTier::AutonomousBounded => {
                let key = action.target_key();
                let cutoff = now - Duration::seconds(self.policy.circuit_breaker_window_secs);
                let mut history = self.action_history.write().await;
                let timestamps = history.entry(key.clone()).or_default();
                timestamps.retain(|ts| *ts >= cutoff);

                let ceiling = self.policy.max_restarts_per_hour_per_deployment;
                if timestamps.len() as u32 >= ceiling {
                    warn!(
                        target = %key,
                        count = timestamps.len(),
                        ceiling = ceiling,
                        "SRE circuit breaker tripped; escalating to human on-call"
                    );
                    return RemediationExecutionDecision::CircuitBreakerEscalated {
                        target: key,
                        actions_in_window: timestamps.len() as u32,
                        ceiling,
                        reason: format!(
                            "Circuit-breaker open: {} exceeded ceiling ({}/{}/h) — {}",
                            action.target_key(),
                            timestamps.len(),
                            ceiling,
                            reason
                        ),
                    };
                }

                timestamps.push(now);
                let count = timestamps.len() as u32;
                info!(
                    target = %key,
                    count = count,
                    ceiling = ceiling,
                    "Executed bounded autonomous SRE remediation"
                );
                RemediationExecutionDecision::ExecutedAutonomously {
                    target: key,
                    actions_in_window: count,
                    ceiling,
                }
            }
            RemediationRiskTier::CriticalHumanGate => {
                if let Some(id) = approval_id {
                    let approvals = self.approvals.read().await;
                    if let Some(record) = approvals.get(id) {
                        return match record.status {
                            ApprovalStatus::Approved => {
                                RemediationExecutionDecision::ExecutedAfterSlackApproval {
                                    approval_id: record.approval_id.clone(),
                                    approved_by: record
                                        .decided_by
                                        .clone()
                                        .unwrap_or_else(|| "unknown".to_string()),
                                }
                            }
                            ApprovalStatus::Rejected => {
                                RemediationExecutionDecision::RejectedByHumanGate {
                                    approval_id: record.approval_id.clone(),
                                    rejected_by: record
                                        .decided_by
                                        .clone()
                                        .unwrap_or_else(|| "unknown".to_string()),
                                }
                            }
                            ApprovalStatus::Pending => {
                                RemediationExecutionDecision::BlockedAwaitingSlackApproval {
                                    approval_id: record.approval_id.clone(),
                                    channel: self.policy.slack_channel.clone(),
                                    reason: format!(
                                        "Approval '{}' is still pending Slack human sign-off",
                                        record.approval_id
                                    ),
                                }
                            }
                        };
                    }
                }

                let new_id = format!("sre-gate-{}", Uuid::new_v4());
                let record = PendingSlackApproval {
                    approval_id: new_id.clone(),
                    action,
                    reason: reason.clone(),
                    requested_at: now,
                    status: ApprovalStatus::Pending,
                    decided_by: None,
                    decided_at: None,
                };
                self.approvals.write().await.insert(new_id.clone(), record);

                RemediationExecutionDecision::BlockedAwaitingSlackApproval {
                    approval_id: new_id,
                    channel: self.policy.slack_channel.clone(),
                    reason,
                }
            }
        }
    }

    /// Records a human decision from the Slack interactive gate (`approve` or `reject`).
    pub async fn record_slack_decision(
        &self,
        approval_id: &str,
        approved: bool,
        decided_by: impl Into<String>,
    ) -> Option<PendingSlackApproval> {
        let mut approvals = self.approvals.write().await;
        let entry = approvals.get_mut(approval_id)?;
        entry.status = if approved {
            ApprovalStatus::Approved
        } else {
            ApprovalStatus::Rejected
        };
        entry.decided_by = Some(decided_by.into());
        entry.decided_at = Some(Utc::now());
        Some(entry.clone())
    }

    /// Publishes a generated Post-Mortem draft to Mnemosyne's episodic memory endpoint.
    pub async fn publish_post_mortem_to_mnemosyne(
        http_client: &reqwest::Client,
        mnemosyne_base_url: &str,
        mnemosyne_api_key: Option<&str>,
        draft: &PostMortemDraft,
    ) -> bool {
        let url = format!(
            "{}/api/v1/memories/episodic",
            mnemosyne_base_url.trim_end_matches('/')
        );
        let payload = build_mnemosyne_episode_payload(draft);
        let mut req = http_client
            .post(&url)
            .header("X-Tenant-Id", "section9")
            .header("X-User-Id", "kusanagi-sre")
            .json(&payload);
        if let Some(key) = mnemosyne_api_key {
            req = req.bearer_auth(key);
        }
        req = inject_trace_context(req);

        match req.send().await {
            Ok(resp) if resp.status().is_success() => {
                info!(incident_id = %draft.incident_id, "Published SRE Post-Mortem to Mnemosyne");
                true
            }
            Ok(resp) => {
                warn!(incident_id = %draft.incident_id, status = %resp.status(), "Mnemosyne episodic post-mortem publish failed");
                false
            }
            Err(err) => {
                warn!(incident_id = %draft.incident_id, error = %err, "Failed to reach Mnemosyne for post-mortem publish");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_t_p4_02_crashloop_bounded_restarts_and_circuit_breaker() {
        let uc = BoundedRemediationUseCase::new(RemediationPolicy::default());
        let action = RemediationActionKind::RestartCrashLoopPod {
            namespace: "sandbox".to_string(),
            deployment: "demo-worker".to_string(),
            pod: "demo-worker-7c9d".to_string(),
        };

        for expected_count in 1..=3 {
            let decision = uc
                .evaluate_and_request(action.clone(), "CrashLoopBackOff detected", None)
                .await;
            assert_eq!(
                decision,
                RemediationExecutionDecision::ExecutedAutonomously {
                    target: "sandbox/demo-worker".to_string(),
                    actions_in_window: expected_count,
                    ceiling: 3,
                }
            );
        }

        // 4th restart in the same hour must trip circuit breaker & escalate
        let escalated = uc
            .evaluate_and_request(action, "CrashLoopBackOff persists", None)
            .await;
        assert!(matches!(
            escalated,
            RemediationExecutionDecision::CircuitBreakerEscalated {
                actions_in_window: 3,
                ceiling: 3,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn test_t_p4_03_critical_actions_require_slack_human_gate() {
        let uc = BoundedRemediationUseCase::new(RemediationPolicy::default());
        let critical_actions = vec![
            RemediationActionKind::ArgoCdRollback {
                application: "mnemosyne".to_string(),
                target_revision: "v0.4.1".to_string(),
            },
            RemediationActionKind::ModifyNetworkPolicy {
                namespace: "s9-exec-sensitive".to_string(),
                policy_name: "zero-egress".to_string(),
            },
            RemediationActionKind::RestartDatabaseStatefulSet {
                namespace: "pg-prd".to_string(),
                statefulset: "cluster-pg".to_string(),
                engine: "PostgreSQL".to_string(),
            },
            RemediationActionKind::EvictGpuNode {
                node_name: "vm165-8399cae9".to_string(),
            },
        ];

        for action in critical_actions {
            let first = uc
                .evaluate_and_request(action.clone(), "Critical incident mitigation", None)
                .await;
            let approval_id = match first {
                RemediationExecutionDecision::BlockedAwaitingSlackApproval {
                    approval_id, ..
                } => approval_id,
                other => panic!("Expected Slack block, got {:?}", other),
            };

            // Still blocked before human clicks Approve in Slack
            let still_blocked = uc
                .evaluate_and_request(action.clone(), "Retry before approval", Some(&approval_id))
                .await;
            assert!(matches!(
                still_blocked,
                RemediationExecutionDecision::BlockedAwaitingSlackApproval { .. }
            ));

            // Approve via Slack interactive callback
            let approved = uc
                .record_slack_decision(&approval_id, true, "joseph@section9")
                .await
                .expect("approval record exists");
            assert_eq!(approved.status, ApprovalStatus::Approved);

            let unlocked = uc
                .evaluate_and_request(action, "Execute after Slack approval", Some(&approval_id))
                .await;
            assert_eq!(
                unlocked,
                RemediationExecutionDecision::ExecutedAfterSlackApproval {
                    approval_id,
                    approved_by: "joseph@section9".to_string(),
                }
            );
        }
    }

    #[test]
    fn test_t_p4_04_post_mortem_correlates_otlp_timeline_and_proposes_sit_test() {
        let t1 = Utc::now() - Duration::minutes(5);
        let t2 = Utc::now() - Duration::minutes(2);
        let input = IncidentClosureInput {
            incident_id: "inc-247".to_string(),
            title: "Sandbox worker OOM & CrashLoopBackOff".to_string(),
            service_name: "sandbox-worker".to_string(),
            namespace: "s9-exec-standard".to_string(),
            severity: "P2".to_string(),
            root_cause: "Unbounded batch embedding memory spike".to_string(),
            remediation_taken: "Bounded pod restart (2/3) + memory limit raised".to_string(),
            otlp_events: vec![
                OtlpTimelineEvent {
                    timestamp: t2,
                    trace_id: "4bf92f3577b34da6a3ce929d0e0e4736".to_string(),
                    span_name: "sre.bounded_restart".to_string(),
                    service: "kusanagi".to_string(),
                    status: "OK".to_string(),
                    summary: "Restarted pod within hourly ceiling".to_string(),
                },
                OtlpTimelineEvent {
                    timestamp: t1,
                    trace_id: "4bf92f3577b34da6a3ce929d0e0e4736".to_string(),
                    span_name: "embed.batch".to_string(),
                    service: "sandbox-worker".to_string(),
                    status: "ERROR".to_string(),
                    summary: "OOMKilled exit code 137".to_string(),
                },
            ],
        };

        let draft = generate_post_mortem_draft(&input);
        assert_eq!(draft.timeline.len(), 2);
        // Chronologically sorted (t1 before t2)
        assert_eq!(draft.timeline[0].span_name, "embed.batch");
        assert_eq!(draft.timeline[1].span_name, "sre.bounded_restart");
        assert!(draft.proposed_sit_test.contains("T-SIT-INC-247"));
        assert!(draft
            .markdown_body
            .contains("4bf92f3577b34da6a3ce929d0e0e4736"));
        assert!(draft
            .markdown_body
            .contains("## Proposed SIT Regression Test"));

        let episode = build_mnemosyne_episode_payload(&draft);
        assert_eq!(episode["episode_type"], json!("sre_post_mortem"));
        assert_eq!(episode["metadata"]["incident_id"], json!("inc-247"));
    }
}
