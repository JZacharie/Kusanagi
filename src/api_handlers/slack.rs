//! Slack notification & interactive SRE approval gate handler (Kusanagi#247 / T-P4-03)

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde::Deserialize;
use tracing::{debug, error, info};

use kusanagi::application::use_cases::bounded_remediation_use_case::{
    RemediationActionKind, RemediationRiskTier,
};
use kusanagi::state::AppState;

#[derive(Debug, Deserialize)]
pub struct SlackNotification {
    pub message: String,
    pub channel: Option<String>,
}

/// Interactive Slack human approval request for critical SRE actions (`T-P4-03`).
#[derive(Debug, Deserialize)]
pub struct SlackCriticalGateRequest {
    pub approval_id: String,
    pub action: RemediationActionKind,
    pub reason: String,
    pub channel: Option<String>,
}

/// Builds a Slack Block Kit interactive approval payload for critical SRE actions
/// (ArgoCD rollback, NetworkPolicy change, DB StatefulSet restart, GPU node eviction).
pub fn build_sre_approval_blocks(req: &SlackCriticalGateRequest) -> serde_json::Value {
    let target = req.action.target_key();
    let tier = match req.action.risk_tier() {
        RemediationRiskTier::CriticalHumanGate => "CRITICAL (Slack Human Gate Required)",
        RemediationRiskTier::AutonomousBounded => "AUTONOMOUS (Bounded)",
    };

    serde_json::json!({
        "channel": req.channel.clone().unwrap_or_else(|| "#section9-sre-gates".to_string()),
        "text": format!("SRE Approval Required [{}]: {} — {}", req.approval_id, target, req.reason),
        "blocks": [
            {
                "type": "header",
                "text": {
                    "type": "plain_text",
                    "text": format!("Section 9 SRE Gate: {}", target)
                }
            },
            {
                "type": "section",
                "text": {
                    "type": "mrkdwn",
                    "text": format!("*Approval ID:* `{}`\n*Risk Tier:* {}\n*Reason:* {}", req.approval_id, tier, req.reason)
                }
            },
            {
                "type": "actions",
                "elements": [
                    {
                        "type": "button",
                        "style": "primary",
                        "text": { "type": "plain_text", "text": "Approve Action" },
                        "action_id": "sre_gate_approve",
                        "value": req.approval_id
                    },
                    {
                        "type": "button",
                        "style": "danger",
                        "text": { "type": "plain_text", "text": "Reject Action" },
                        "action_id": "sre_gate_reject",
                        "value": req.approval_id
                    }
                ]
            }
        ]
    })
}

/// Dispatches a critical SRE approval gate prompt to Slack (`T-P4-03`).
pub async fn send_sre_approval_gate(
    State(state): State<AppState>,
    Json(req): Json<SlackCriticalGateRequest>,
) -> impl IntoResponse {
    if req.action.risk_tier() != RemediationRiskTier::CriticalHumanGate {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "success": false,
                "error": "Slack human gate is only required for critical SRE actions"
            })),
        );
    }

    let payload = build_sre_approval_blocks(&req);
    let webhook_url = match std::env::var("SLACK_WEBHOOK_URL") {
        Ok(url) if !url.trim().is_empty() => url,
        _ => {
            return (
                StatusCode::ACCEPTED,
                Json(serde_json::json!({
                    "success": false,
                    "blocked": true,
                    "approval_id": req.approval_id,
                    "error": "SLACK_WEBHOOK_URL not configured; action remains blocked pending approval",
                    "slack_payload": payload
                })),
            );
        }
    };

    match state
        .http_client
        .post(&webhook_url)
        .json(&payload)
        .send()
        .await
    {
        Ok(response) if response.status().is_success() => {
            info!(approval_id = %req.approval_id, "Sent SRE critical gate request to Slack");
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "success": true,
                    "blocked": true,
                    "approval_id": req.approval_id
                })),
            )
        }
        Ok(response) => (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({
                "success": false,
                "blocked": true,
                "approval_id": req.approval_id,
                "error": format!("Slack returned status: {}", response.status())
            })),
        ),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({
                "success": false,
                "blocked": true,
                "approval_id": req.approval_id,
                "error": format!("Failed to send Slack gate: {}", e)
            })),
        ),
    }
}

/// Send Slack notification
pub async fn send_slack_notification(
    State(state): State<AppState>,
    Json(notification): Json<SlackNotification>,
) -> impl IntoResponse {
    // Get webhook URL from env
    let webhook_url = match std::env::var("SLACK_WEBHOOK_URL") {
        Ok(url) => url,
        Err(_) => {
            return Json(serde_json::json!({
                "success": false,
                "error": "SLACK_WEBHOOK_URL not configured"
            }));
        }
    };

    debug!("Sending Slack notification");

    // Build the payload
    let payload = serde_json::json!({
        "text": notification.message,
        "channel": notification.channel
    });

    // Send the notification using native-tls reqwest
    match state
        .http_client
        .post(&webhook_url)
        .json(&payload)
        .send()
        .await
    {
        Ok(response) => {
            let status = response.status();
            if status.is_success() {
                info!("Slack notification sent successfully");
                Json(serde_json::json!({
                    "success": true,
                    "message": "Notification sent"
                }))
            } else {
                error!("Slack notification failed: {}", status);
                Json(serde_json::json!({
                    "success": false,
                    "error": format!("Slack returned status: {}", status)
                }))
            }
        }
        Err(e) => {
            error!("Failed to send Slack notification: {}", e);
            Json(serde_json::json!({
                "success": false,
                "error": format!("Failed to send: {}", e)
            }))
        }
    }
}
