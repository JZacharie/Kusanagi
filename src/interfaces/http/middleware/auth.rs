//! Authentication, RBAC, HITL Gate, and Audit Middleware
//!
//! Protects mutating and destructive infrastructure routes with:
//! 1. Bearer token authentication & Role-Based Access Control (Admin / Operator / Viewer)
//! 2. Human-in-the-Loop (HITL) gate requiring `approval_token` or explicit `dry_run: true`
//! 3. Immutable audit trail recording actor, role, action, approval_id, and outcome

use axum::{
    body::{to_bytes, Body},
    extract::Request,
    http::{header, HeaderMap, StatusCode},
    middleware::Next,
    response::Response,
};
use chrono::Utc;
use serde_json::{json, Value};
use std::sync::Arc;

use crate::domain::services::audit_service::{AuditEntry, AuditOutcome, AuditService};
use crate::interfaces::http::response::{api_error, api_success};

const MAX_INSPECT_BODY_BYTES: usize = 1024 * 1024; // 1 MiB

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Viewer = 1,
    Operator = 2,
    Admin = 3,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Operator => "operator",
            Role::Admin => "admin",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "admin" => Some(Role::Admin),
            "operator" => Some(Role::Operator),
            "viewer" => Some(Role::Viewer),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TokenEntry {
    pub token: String,
    pub role: Role,
    pub actor: String,
}

#[derive(Debug, Clone, Default)]
pub struct AuthConfig {
    pub tokens: Vec<TokenEntry>,
    pub approval_tokens: Vec<String>,
}

impl AuthConfig {
    /// Load RBAC tokens and HITL approval tokens from environment variables
    pub fn from_env() -> Self {
        let mut tokens = Vec::new();

        if let Ok(tok) = std::env::var("KUSANAGI_ADMIN_TOKEN") {
            if !tok.trim().is_empty() {
                tokens.push(TokenEntry {
                    token: tok.trim().to_string(),
                    role: Role::Admin,
                    actor: "admin".to_string(),
                });
            }
        }
        if let Ok(tok) = std::env::var("KUSANAGI_OPERATOR_TOKEN") {
            if !tok.trim().is_empty() {
                tokens.push(TokenEntry {
                    token: tok.trim().to_string(),
                    role: Role::Operator,
                    actor: "operator".to_string(),
                });
            }
        }
        if let Ok(tok) = std::env::var("KUSANAGI_VIEWER_TOKEN") {
            if !tok.trim().is_empty() {
                tokens.push(TokenEntry {
                    token: tok.trim().to_string(),
                    role: Role::Viewer,
                    actor: "viewer".to_string(),
                });
            }
        }

        if let Ok(list) = std::env::var("KUSANAGI_API_TOKENS") {
            for item in list.split(',') {
                let parts: Vec<&str> = item.split(':').collect();
                if parts.len() >= 2 {
                    let tok = parts[0].trim();
                    if let Some(role) = Role::parse(parts[1]) {
                        if !tok.is_empty() {
                            let actor = parts
                                .get(2)
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| role.as_str().to_string());
                            tokens.push(TokenEntry {
                                token: tok.to_string(),
                                role,
                                actor,
                            });
                        }
                    }
                }
            }
        }

        let mut approval_tokens = Vec::new();
        if let Ok(list) = std::env::var("KUSANAGI_APPROVAL_TOKENS") {
            for tok in list.split(',') {
                let trimmed = tok.trim();
                if !trimmed.is_empty() {
                    approval_tokens.push(trimmed.to_string());
                }
            }
        }
        if let Ok(tok) = std::env::var("KUSANAGI_HITL_TOKEN") {
            let trimmed = tok.trim();
            if !trimmed.is_empty() {
                approval_tokens.push(trimmed.to_string());
            }
        }

        Self {
            tokens,
            approval_tokens,
        }
    }

    pub fn authenticate(&self, bearer: &str) -> Option<&TokenEntry> {
        self.tokens
            .iter()
            .find(|entry| constant_time_eq(entry.token.as_bytes(), bearer.as_bytes()))
    }

    pub fn is_valid_approval(&self, candidate: &str) -> bool {
        !self.approval_tokens.is_empty()
            && self
                .approval_tokens
                .iter()
                .any(|tok| constant_time_eq(tok.as_bytes(), candidate.as_bytes()))
    }
}

/// Constant-time byte slice comparison to prevent timing side-channels
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn extract_bearer(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    raw.strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

#[derive(Default)]
struct HitlParams {
    dry_run: bool,
    approval_token: Option<String>,
    approval_id: Option<String>,
}

fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    let q = query?;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key && !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

async fn extract_hitl_params(request: Request) -> Result<(HitlParams, Request), StatusCode> {
    let headers = request.headers();
    let query = request.uri().query();

    let mut params = HitlParams {
        dry_run: headers
            .get("X-Dry-Run")
            .and_then(|v| v.to_str().ok())
            .map(|v| v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
            || query_param(query, "dry_run")
                .map(|v| v.eq_ignore_ascii_case("true"))
                .unwrap_or(false),
        approval_token: headers
            .get("X-Approval-Token")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| query_param(query, "approval_token")),
        approval_id: headers
            .get("X-Approval-Id")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    };

    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|ct| ct.to_ascii_lowercase().contains("application/json"))
        .unwrap_or(false);

    if !is_json {
        return Ok((params, request));
    }

    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, MAX_INSPECT_BODY_BYTES)
        .await
        .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?;

    if let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&bytes) {
        if let Some(true) = map.get("dry_run").and_then(|v| v.as_bool()) {
            params.dry_run = true;
        }
        if params.approval_token.is_none() {
            params.approval_token = map
                .get("approval_token")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        if params.approval_id.is_none() {
            params.approval_id = map
                .get("approval_id")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
    }

    let rebuilt = Request::from_parts(parts, Body::from(bytes));
    Ok((params, rebuilt))
}

fn safe_approval_id(params: &HitlParams) -> String {
    if let Some(ref id) = params.approval_id {
        return id.clone();
    }
    if params.dry_run {
        return "dry-run".to_string();
    }
    if let Some(ref tok) = params.approval_token {
        // Non-reversible fingerprint so the raw secret is never written to audit logs
        let mut hash: u64 = 0xcbf29ce484222325;
        for &b in tok.as_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        return format!("hitl-{:016x}", hash);
    }
    "none".to_string()
}

struct AuditRecordInput<'a> {
    actor: &'a str,
    role: &'a str,
    action: &'a str,
    approval_id: &'a str,
    dry_run: bool,
    outcome: AuditOutcome,
    status_code: u16,
    detail: Option<String>,
}

fn record_audit(audit: &AuditService, input: AuditRecordInput<'_>) -> String {
    let audit_id = AuditEntry::next_id();
    audit.record(AuditEntry {
        audit_id: audit_id.clone(),
        timestamp: Utc::now().to_rfc3339(),
        actor: input.actor.to_string(),
        role: input.role.to_string(),
        action: input.action.to_string(),
        approval_id: input.approval_id.to_string(),
        dry_run: input.dry_run,
        outcome: input.outcome,
        status_code: input.status_code,
        detail: input.detail,
    });
    audit_id
}

/// Authorization context returned by `authorize_mutating_call`
pub struct MutatingAuthContext {
    pub actor: String,
    pub role: &'static str,
    pub approval_id: String,
    pub dry_run_response: Option<Value>,
}

/// Authorize a mutating action using Bearer token, RBAC, HITL gate, and audit logging.
/// Checks both HTTP headers (`X-Dry-Run`, `X-Approval-Token`, `X-Approval-Id`, `X-Actor`)
/// and optional JSON arguments (`dry_run`, `approval_token`, `approval_id`).
pub fn authorize_mutating_call(
    auth: &AuthConfig,
    audit: &AuditService,
    min_role: Role,
    headers: &HeaderMap,
    action: &str,
    json_args: Option<&Value>,
) -> Result<MutatingAuthContext, (StatusCode, String)> {
    let Some(bearer) = extract_bearer(headers) else {
        record_audit(
            audit,
            AuditRecordInput {
                actor: "anonymous",
                role: "none",
                action,
                approval_id: "none",
                dry_run: false,
                outcome: AuditOutcome::Denied,
                status_code: StatusCode::UNAUTHORIZED.as_u16(),
                detail: Some("Missing or invalid Bearer token".to_string()),
            },
        );
        return Err((
            StatusCode::UNAUTHORIZED,
            "Authentication required".to_string(),
        ));
    };

    let Some(token_entry) = auth.authenticate(bearer) else {
        record_audit(
            audit,
            AuditRecordInput {
                actor: "unknown",
                role: "none",
                action,
                approval_id: "none",
                dry_run: false,
                outcome: AuditOutcome::Denied,
                status_code: StatusCode::UNAUTHORIZED.as_u16(),
                detail: Some("Invalid Bearer token".to_string()),
            },
        );
        return Err((
            StatusCode::UNAUTHORIZED,
            "Invalid authentication token".to_string(),
        ));
    };

    let actor = headers
        .get("X-Actor")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&token_entry.actor)
        .to_string();
    let role_str = token_entry.role.as_str();

    if token_entry.role == Role::Viewer || token_entry.role < min_role {
        record_audit(
            audit,
            AuditRecordInput {
                actor: &actor,
                role: role_str,
                action,
                approval_id: "none",
                dry_run: false,
                outcome: AuditOutcome::Denied,
                status_code: StatusCode::FORBIDDEN.as_u16(),
                detail: Some(format!(
                    "Role {} insufficient (requires {})",
                    role_str,
                    min_role.as_str()
                )),
            },
        );
        return Err((
            StatusCode::FORBIDDEN,
            "Insufficient permissions".to_string(),
        ));
    }

    let mut hitl = HitlParams {
        dry_run: headers
            .get("X-Dry-Run")
            .and_then(|v| v.to_str().ok())
            .map(|v| v.eq_ignore_ascii_case("true"))
            .unwrap_or(false),
        approval_token: headers
            .get("X-Approval-Token")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        approval_id: headers
            .get("X-Approval-Id")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    };

    if let Some(Value::Object(map)) = json_args {
        if let Some(true) = map.get("dry_run").and_then(|v| v.as_bool()) {
            hitl.dry_run = true;
        }
        if hitl.approval_token.is_none() {
            hitl.approval_token = map
                .get("approval_token")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        if hitl.approval_id.is_none() {
            hitl.approval_id = map
                .get("approval_id")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
    }

    let approval_id = safe_approval_id(&hitl);

    if hitl.dry_run {
        let audit_id = record_audit(
            audit,
            AuditRecordInput {
                actor: &actor,
                role: role_str,
                action,
                approval_id: &approval_id,
                dry_run: true,
                outcome: AuditOutcome::DryRun,
                status_code: StatusCode::OK.as_u16(),
                detail: None,
            },
        );
        return Ok(MutatingAuthContext {
            actor: actor.clone(),
            role: role_str,
            approval_id: approval_id.clone(),
            dry_run_response: Some(json!({
                "dry_run": true,
                "would_execute": action,
                "actor": actor,
                "role": role_str,
                "approval_id": approval_id,
                "audit_id": audit_id,
            })),
        });
    }

    let approved = hitl
        .approval_token
        .as_deref()
        .map(|tok| auth.is_valid_approval(tok))
        .unwrap_or(false);

    if !approved {
        record_audit(
            audit,
            AuditRecordInput {
                actor: &actor,
                role: role_str,
                action,
                approval_id: &approval_id,
                dry_run: false,
                outcome: AuditOutcome::Denied,
                status_code: StatusCode::FORBIDDEN.as_u16(),
                detail: Some("HITL approval_token missing or invalid".to_string()),
            },
        );
        return Err((
            StatusCode::FORBIDDEN,
            "HITL approval_token required (or pass dry_run: true)".to_string(),
        ));
    }

    Ok(MutatingAuthContext {
        actor,
        role: role_str,
        approval_id,
        dry_run_response: None,
    })
}

/// Record the final outcome of an authorized mutating operation
pub fn record_mutating_outcome(
    audit: &AuditService,
    ctx: &MutatingAuthContext,
    action: &str,
    success: bool,
    status_code: u16,
) {
    record_audit(
        audit,
        AuditRecordInput {
            actor: &ctx.actor,
            role: ctx.role,
            action,
            approval_id: &ctx.approval_id,
            dry_run: false,
            outcome: if success {
                AuditOutcome::Allowed
            } else {
                AuditOutcome::Error
            },
            status_code,
            detail: None,
        },
    );
}

/// Middleware protecting mutating/destructive routes with Bearer Auth, RBAC, HITL, and Audit
pub async fn mutating_guard(
    auth: Arc<AuthConfig>,
    audit: Arc<AuditService>,
    min_role: Role,
    request: Request,
    next: Next,
) -> Response {
    let action = format!("{} {}", request.method(), request.uri().path());

    // 1. Bearer authentication
    let Some(bearer) = extract_bearer(request.headers()) else {
        record_audit(
            &audit,
            AuditRecordInput {
                actor: "anonymous",
                role: "none",
                action: &action,
                approval_id: "none",
                dry_run: false,
                outcome: AuditOutcome::Denied,
                status_code: StatusCode::UNAUTHORIZED.as_u16(),
                detail: Some("Missing or invalid Bearer token".to_string()),
            },
        );
        return api_error(StatusCode::UNAUTHORIZED, "Authentication required");
    };

    let Some(token_entry) = auth.authenticate(bearer) else {
        record_audit(
            &audit,
            AuditRecordInput {
                actor: "unknown",
                role: "none",
                action: &action,
                approval_id: "none",
                dry_run: false,
                outcome: AuditOutcome::Denied,
                status_code: StatusCode::UNAUTHORIZED.as_u16(),
                detail: Some("Invalid Bearer token".to_string()),
            },
        );
        return api_error(StatusCode::UNAUTHORIZED, "Invalid authentication token");
    };

    let actor = request
        .headers()
        .get("X-Actor")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&token_entry.actor)
        .to_string();
    let role_str = token_entry.role.as_str();

    // 2. RBAC check (Viewer can never mutate; Admin > Operator > Viewer)
    if token_entry.role == Role::Viewer || token_entry.role < min_role {
        record_audit(
            &audit,
            AuditRecordInput {
                actor: &actor,
                role: role_str,
                action: &action,
                approval_id: "none",
                dry_run: false,
                outcome: AuditOutcome::Denied,
                status_code: StatusCode::FORBIDDEN.as_u16(),
                detail: Some(format!(
                    "Role {} insufficient (requires {})",
                    role_str,
                    min_role.as_str()
                )),
            },
        );
        return api_error(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    // 3. Extract HITL params (dry_run, approval_token, approval_id)
    let (hitl, rebuilt_request) = match extract_hitl_params(request).await {
        Ok(res) => res,
        Err(status) => {
            return api_error(status, "Request body too large to inspect");
        }
    };

    let approval_id = safe_approval_id(&hitl);

    // 4. Dry-run short-circuit
    if hitl.dry_run {
        let audit_id = record_audit(
            &audit,
            AuditRecordInput {
                actor: &actor,
                role: role_str,
                action: &action,
                approval_id: &approval_id,
                dry_run: true,
                outcome: AuditOutcome::DryRun,
                status_code: StatusCode::OK.as_u16(),
                detail: None,
            },
        );
        return api_success(json!({
            "dry_run": true,
            "would_execute": action,
            "actor": actor,
            "role": role_str,
            "approval_id": approval_id,
            "audit_id": audit_id,
        }));
    }

    // 5. HITL approval_token verification (fail-closed)
    let approved = hitl
        .approval_token
        .as_deref()
        .map(|tok| auth.is_valid_approval(tok))
        .unwrap_or(false);

    if !approved {
        record_audit(
            &audit,
            AuditRecordInput {
                actor: &actor,
                role: role_str,
                action: &action,
                approval_id: &approval_id,
                dry_run: false,
                outcome: AuditOutcome::Denied,
                status_code: StatusCode::FORBIDDEN.as_u16(),
                detail: Some("HITL approval_token missing or invalid".to_string()),
            },
        );
        return api_error(
            StatusCode::FORBIDDEN,
            "HITL approval_token required (or pass dry_run: true)",
        );
    }

    // 6. Execute handler and audit outcome
    let response = next.run(rebuilt_request).await;
    let status = response.status();
    let outcome = if status.is_success() || status.is_redirection() {
        AuditOutcome::Allowed
    } else {
        AuditOutcome::Error
    };

    record_audit(
        &audit,
        AuditRecordInput {
            actor: &actor,
            role: role_str,
            action: &action,
            approval_id: &approval_id,
            dry_run: false,
            outcome,
            status_code: status.as_u16(),
            detail: None,
        },
    );

    response
}

/// Middleware protecting audit log read endpoint (requires Operator or Admin Bearer token)
pub async fn require_audit_read_auth(
    auth: Arc<AuthConfig>,
    request: Request,
    next: Next,
) -> Response {
    let Some(bearer) = extract_bearer(request.headers()) else {
        return api_error(StatusCode::UNAUTHORIZED, "Authentication required");
    };
    let Some(entry) = auth.authenticate(bearer) else {
        return api_error(StatusCode::UNAUTHORIZED, "Invalid authentication token");
    };
    if entry.role < Role::Operator {
        return api_error(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    next.run(request).await
}
