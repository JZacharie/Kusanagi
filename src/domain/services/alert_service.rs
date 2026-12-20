//! Alert Domain Service
//!
//! Core business logic for alert operations.
//! This service is independent of infrastructure concerns.

use crate::domain::entities::{Alert, AlertsResponse};
use chrono::{DateTime, Utc};
use std::collections::HashMap;

/// Service for alert domain operations
pub struct AlertDomainService;

impl AlertDomainService {
    /// Create a new instance
    pub fn new() -> Self {
        Self
    }

    /// Create a mock alerts response for local mode
    pub fn create_mock_alerts(&self) -> AlertsResponse {
        AlertsResponse {
            critical: vec![],
            warning: vec![],
            info: vec![],
            total: 0,
            firing: 0,
            pending: 0,
        }
    }

    /// Parse severity level from string
    pub fn parse_severity(&self, severity: Option<&str>) -> &'static str {
        match severity {
            Some("critical") => "critical",
            Some("warning") => "warning",
            _ => "info",
        }
    }

    /// Parse alert state from string (Alertmanager v2 uses "active", "suppressed", "unprocessed", "pending")
    pub fn parse_state(&self, state: &str) -> &'static str {
        match state {
            "firing" | "active" => "firing",
            "pending" => "pending",
            "suppressed" => "suppressed",
            "unprocessed" => "unprocessed",
            _ => "pending",
        }
    }

    /// Build an Alert from raw data
    #[allow(clippy::too_many_arguments)]
    pub fn build_alert(
        &self,
        name: String,
        severity: String,
        state: String,
        summary: String,
        description: Option<String>,
        namespace: Option<String>,
        pod: Option<String>,
        started_at: DateTime<Utc>,
        fingerprint: String,
        generator_url: Option<String>,
    ) -> Alert {
        Alert {
            name,
            severity,
            state,
            summary,
            description,
            namespace,
            pod,
            started_at,
            fingerprint,
            generator_url,
        }
    }

    /// Categorize and sort alerts by severity
    pub fn categorize_alerts(&self, alerts: Vec<Alert>) -> AlertsResponse {
        let mut critical = Vec::new();
        let mut warning = Vec::new();
        let mut info = Vec::new();
        let mut firing = 0i32;
        let mut pending = 0i32;

        for alert in alerts {
            // Count firing/pending (Alertmanager reports active alerts with state="active")
            match alert.state.as_str() {
                "firing" | "active" => firing += 1,
                "pending" => pending += 1,
                "suppressed" | "unprocessed" => {}
                _ => pending += 1,
            }

            // Categorize by severity
            match alert.severity.as_str() {
                "critical" => critical.push(alert),
                "warning" => warning.push(alert),
                _ => info.push(alert),
            }
        }

        // Sort by started_at (most recent first)
        critical.sort_by_key(|b| std::cmp::Reverse(b.started_at));
        warning.sort_by_key(|b| std::cmp::Reverse(b.started_at));
        info.sort_by_key(|b| std::cmp::Reverse(b.started_at));

        let total = (critical.len() + warning.len() + info.len()) as i32;

        AlertsResponse {
            critical,
            warning,
            info,
            total,
            firing,
            pending,
        }
    }

    /// Extract alert name from labels
    pub fn extract_alert_name(&self, labels: &HashMap<String, String>) -> String {
        labels
            .get("alertname")
            .cloned()
            .unwrap_or_else(|| "Unknown".to_string())
    }

    /// Extract namespace from labels
    pub fn extract_namespace(&self, labels: &HashMap<String, String>) -> Option<String> {
        labels.get("namespace").cloned()
    }

    /// Extract pod name from labels
    pub fn extract_pod(&self, labels: &HashMap<String, String>) -> Option<String> {
        labels.get("pod").cloned()
    }

    /// Extract summary from annotations
    pub fn extract_summary(&self, annotations: &HashMap<String, String>) -> String {
        annotations
            .get("summary")
            .cloned()
            .unwrap_or_else(|| "No summary".to_string())
    }

    /// Extract description from annotations
    pub fn extract_description(&self, annotations: &HashMap<String, String>) -> Option<String> {
        annotations.get("description").cloned()
    }

    /// Parse datetime from string
    pub fn parse_datetime(&self, datetime_str: &str) -> DateTime<Utc> {
        datetime_str
            .parse::<DateTime<Utc>>()
            .unwrap_or_else(|_| Utc::now())
    }
}

impl Default for AlertDomainService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_alert(name: &str, severity: &str, state: &str) -> Alert {
        AlertDomainService::new().build_alert(
            name.to_string(),
            severity.to_string(),
            state.to_string(),
            format!("{} summary", name),
            None,
            Some("default".to_string()),
            None,
            Utc::now(),
            format!("fp-{}", name),
            None,
        )
    }

    #[test]
    fn parse_state_maps_alertmanager_states() {
        let svc = AlertDomainService::new();
        assert_eq!(svc.parse_state("active"), "firing");
        assert_eq!(svc.parse_state("firing"), "firing");
        assert_eq!(svc.parse_state("pending"), "pending");
        assert_eq!(svc.parse_state("suppressed"), "suppressed");
        assert_eq!(svc.parse_state("unprocessed"), "unprocessed");
    }

    #[test]
    fn categorize_alerts_counts_active_as_firing_and_ignores_suppressed_unprocessed() {
        let svc = AlertDomainService::new();
        let alerts = vec![
            make_alert("a1", "critical", "active"),
            make_alert("a2", "warning", "firing"),
            make_alert("a3", "warning", "pending"),
            make_alert("a4", "info", "suppressed"),
            make_alert("a5", "info", "unprocessed"),
        ];

        let resp = svc.categorize_alerts(alerts);
        assert_eq!(resp.total, 5);
        assert_eq!(resp.firing, 2);
        assert_eq!(resp.pending, 1);
        assert_eq!(resp.critical.len(), 1);
        assert_eq!(resp.warning.len(), 2);
        assert_eq!(resp.info.len(), 2);
    }
}
