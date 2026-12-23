//! Phase 4 — Agentic SRE Run H24 (Pre-Prod Canary & Production) (Kusanagi#243)
//!
//! Monitors both Pre-Prod (Canari Key Users) and Production environments 24/7,
//! enforces bounded auto-remediation with human escalation on critical incidents,
//! and feeds detected resource/FinOps drift back to the Software Factory & BMAD issue.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;
use tracing::{info, warn};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SreEnvironment {
    PreProdCanary,
    Production,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceDriftMetrics {
    pub mission_id: String,
    pub service_name: String,
    pub environment: SreEnvironment,
    pub baseline_cpu_millicores: f64,
    pub observed_cpu_millicores: f64,
    pub baseline_memory_mb: f64,
    pub observed_memory_mb: f64,
    pub baseline_hourly_cost_usd: f64,
    pub observed_hourly_cost_usd: f64,
    pub error_rate_pct: f64,
    pub p95_latency_ms: f64,
    pub is_critical_slo_breach: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoundedRemediationDecision {
    NoActionNeeded,
    AutoRemediate { action: String, reason: String },
    EscalateHumanOnCall { reason: String },
}

/// Decides a bounded remediation action while enforcing strict human-in-the-loop ceilings.
pub fn decide_bounded_remediation(
    metrics: &ResourceDriftMetrics,
    auto_actions_last_hour: u32,
    max_auto_actions_per_hour: u32,
) -> BoundedRemediationDecision {
    if metrics.is_critical_slo_breach && metrics.environment == SreEnvironment::Production {
        return BoundedRemediationDecision::EscalateHumanOnCall {
            reason: format!(
                "Critical SLO breach in Production for '{}' (error_rate={:.2}%, p95={:.0}ms)",
                metrics.service_name, metrics.error_rate_pct, metrics.p95_latency_ms
            ),
        };
    }

    if auto_actions_last_hour >= max_auto_actions_per_hour {
        return BoundedRemediationDecision::EscalateHumanOnCall {
            reason: format!(
                "Auto-remediation ceiling reached ({}/{}) for '{}'",
                auto_actions_last_hour, max_auto_actions_per_hour, metrics.service_name
            ),
        };
    }

    if metrics.error_rate_pct >= 5.0 {
        let action = match metrics.environment {
            SreEnvironment::PreProdCanary => "rollback_canary",
            SreEnvironment::Production => "throttle_and_restart_unhealthy_pod",
        };
        return BoundedRemediationDecision::AutoRemediate {
            action: action.to_string(),
            reason: format!(
                "Elevated error rate {:.2}% on {:?}/{}",
                metrics.error_rate_pct, metrics.environment, metrics.service_name
            ),
        };
    }

    if metrics.p95_latency_ms >= 2500.0 {
        return BoundedRemediationDecision::AutoRemediate {
            action: "scale_horizontal_within_quota".to_string(),
            reason: format!(
                "High p95 latency {:.0}ms on {:?}/{}",
                metrics.p95_latency_ms, metrics.environment, metrics.service_name
            ),
        };
    }

    BoundedRemediationDecision::NoActionNeeded
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactoryFeedbackEvent {
    pub mission_id: String,
    pub service_name: String,
    pub environment: SreEnvironment,
    pub cpu_drift_pct: f64,
    pub memory_drift_pct: f64,
    pub cost_drift_pct: f64,
    pub recommended_actions: Vec<String>,
    pub detected_at: DateTime<Utc>,
}

fn pct_drift(baseline: f64, observed: f64) -> f64 {
    if baseline <= 0.0 {
        return 0.0;
    }
    ((observed - baseline) / baseline) * 100.0
}

/// Detects when a Pre-Prod or Prod deployment introduces extra resource or FinOps costs
/// exceeding `drift_threshold_pct`, returning feedback to refine the BMAD issue & budget.
pub fn detect_finops_resource_drift(
    metrics: &ResourceDriftMetrics,
    drift_threshold_pct: f64,
) -> Option<FactoryFeedbackEvent> {
    let cpu_drift = pct_drift(
        metrics.baseline_cpu_millicores,
        metrics.observed_cpu_millicores,
    );
    let mem_drift = pct_drift(metrics.baseline_memory_mb, metrics.observed_memory_mb);
    let cost_drift = pct_drift(
        metrics.baseline_hourly_cost_usd,
        metrics.observed_hourly_cost_usd,
    );

    let mut recommendations = Vec::new();
    if cpu_drift >= drift_threshold_pct {
        recommendations.push(format!(
            "Ajuster les requests/limits CPU (+{:.1}% observés en {:?})",
            cpu_drift, metrics.environment
        ));
    }
    if mem_drift >= drift_threshold_pct {
        recommendations.push(format!(
            "Ajuster les ressources mémoire (+{:.1}% observés en {:?})",
            mem_drift, metrics.environment
        ));
    }
    if cost_drift >= drift_threshold_pct {
        recommendations.push(format!(
            "Réviser le budget FinOps de l'issue BMAD (+{:.1}% de coût horaire)",
            cost_drift
        ));
    }

    if recommendations.is_empty() {
        return None;
    }

    Some(FactoryFeedbackEvent {
        mission_id: metrics.mission_id.clone(),
        service_name: metrics.service_name.clone(),
        environment: metrics.environment,
        cpu_drift_pct: cpu_drift,
        memory_drift_pct: mem_drift,
        cost_drift_pct: cost_drift,
        recommended_actions: recommendations,
        detected_at: Utc::now(),
    })
}

/// Emits a FinOps/resource drift feedback event back to Amaraki / BMAD issue tracking.
pub async fn emit_factory_feedback(
    amaraki_base_url: &str,
    amaraki_api_key: Option<&str>,
    event: &FactoryFeedbackEvent,
) {
    let url = format!(
        "{}/api/v1/bmad/sre-feedback",
        amaraki_base_url.trim_end_matches('/')
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let mut req = client.post(&url).json(&json!(event));
    if let Some(key) = amaraki_api_key {
        req = req.bearer_auth(key);
    }

    match req.send().await {
        Ok(resp) if resp.status().is_success() => {
            info!(
                mission_id = %event.mission_id,
                service = %event.service_name,
                env = ?event.environment,
                "Emitted Run H24 FinOps/resource drift feedback to Software Factory"
            );
        }
        Ok(resp) => {
            warn!(mission_id = %event.mission_id, status = %resp.status(), "Software Factory feedback endpoint returned non-success");
        }
        Err(e) => {
            warn!(mission_id = %event.mission_id, error = %e, "Failed to deliver Run H24 feedback to Software Factory");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_metrics(env: SreEnvironment) -> ResourceDriftMetrics {
        ResourceDriftMetrics {
            mission_id: "m-243".to_string(),
            service_name: "checkout-api".to_string(),
            environment: env,
            baseline_cpu_millicores: 200.0,
            observed_cpu_millicores: 280.0,
            baseline_memory_mb: 512.0,
            observed_memory_mb: 520.0,
            baseline_hourly_cost_usd: 0.50,
            observed_hourly_cost_usd: 0.70,
            error_rate_pct: 0.5,
            p95_latency_ms: 180.0,
            is_critical_slo_breach: false,
        }
    }

    #[test]
    fn test_critical_prod_breach_always_escalates_human() {
        let mut m = sample_metrics(SreEnvironment::Production);
        m.is_critical_slo_breach = true;
        let d = decide_bounded_remediation(&m, 0, 3);
        assert!(matches!(
            d,
            BoundedRemediationDecision::EscalateHumanOnCall { .. }
        ));
    }

    #[test]
    fn test_preprod_canary_auto_rolls_back_within_ceiling() {
        let mut m = sample_metrics(SreEnvironment::PreProdCanary);
        m.error_rate_pct = 8.0;
        let d = decide_bounded_remediation(&m, 1, 3);
        assert!(matches!(
            d,
            BoundedRemediationDecision::AutoRemediate { ref action, .. } if action == "rollback_canary"
        ));

        let capped = decide_bounded_remediation(&m, 3, 3);
        assert!(matches!(
            capped,
            BoundedRemediationDecision::EscalateHumanOnCall { .. }
        ));
    }

    #[test]
    fn test_detect_finops_resource_drift_in_preprod_and_prod() {
        let m = sample_metrics(SreEnvironment::PreProdCanary);
        let ev = detect_finops_resource_drift(&m, 20.0).expect("40% CPU and cost drift detected");
        assert_eq!(ev.mission_id, "m-243");
        assert!(ev.cpu_drift_pct >= 39.9);
        assert!(ev.cost_drift_pct >= 39.9);
        assert_eq!(ev.recommended_actions.len(), 2);
    }
}
