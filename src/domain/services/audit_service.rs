//! Immutable Audit Service
//!
//! Records an append-only audit trail for all mutating/destructive operations
//! (actor, role, action, approval_id, dry_run, outcome, status_code).

use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex, OnceLock,
};
use tracing::{info, warn};

const MAX_IN_MEMORY_ENTRIES: usize = 1000;
static AUDIT_COUNTER: AtomicU64 = AtomicU64::new(1);
static GLOBAL_AUDIT: OnceLock<AuditService> = OnceLock::new();

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuditOutcome {
    Allowed,
    Denied,
    DryRun,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub audit_id: String,
    pub timestamp: String,
    pub actor: String,
    pub role: String,
    pub action: String,
    pub approval_id: String,
    pub dry_run: bool,
    pub outcome: AuditOutcome,
    pub status_code: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl AuditEntry {
    /// Generate a unique audit identifier
    pub fn next_id() -> String {
        let seq = AUDIT_COUNTER.fetch_add(1, Ordering::Relaxed);
        format!("aud-{}-{}", Utc::now().timestamp_millis(), seq)
    }
}

/// Append-only audit log service
pub struct AuditService {
    entries: Mutex<VecDeque<AuditEntry>>,
    log_path: Option<PathBuf>,
}

impl AuditService {
    /// Create a new AuditService from environment configuration
    pub fn from_env() -> Self {
        let path = std::env::var("KUSANAGI_AUDIT_LOG_PATH")
            .ok()
            .filter(|p| !p.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from("/tmp/kusanagi-audit.jsonl")));
        Self::with_path(path)
    }

    /// Create an AuditService with an explicit optional JSONL file path
    pub fn with_path(log_path: Option<PathBuf>) -> Self {
        Self {
            entries: Mutex::new(VecDeque::with_capacity(MAX_IN_MEMORY_ENTRIES)),
            log_path,
        }
    }

    /// Record an immutable audit entry
    pub fn record(&self, entry: AuditEntry) {
        info!(
            target: "kusanagi::audit",
            audit_id = %entry.audit_id,
            actor = %entry.actor,
            role = %entry.role,
            action = %entry.action,
            approval_id = %entry.approval_id,
            dry_run = entry.dry_run,
            outcome = ?entry.outcome,
            status_code = entry.status_code,
            "AUDIT"
        );

        if let Some(ref path) = self.log_path {
            if let Ok(line) = serde_json::to_string(&entry) {
                match OpenOptions::new().create(true).append(true).open(path) {
                    Ok(mut file) => {
                        if let Err(e) = writeln!(file, "{}", line) {
                            warn!("Failed to write audit log entry: {}", e);
                        }
                    }
                    Err(e) => {
                        warn!("Failed to open audit log {:?}: {}", path, e);
                    }
                }
            }
        }

        if let Ok(mut guard) = self.entries.lock() {
            if guard.len() >= MAX_IN_MEMORY_ENTRIES {
                guard.pop_front();
            }
            guard.push_back(entry);
        }
    }

    /// Return the most recent audit entries (newest first)
    pub fn recent(&self, limit: usize) -> Vec<AuditEntry> {
        let Ok(guard) = self.entries.lock() else {
            return Vec::new();
        };
        guard.iter().rev().take(limit).cloned().collect()
    }
}

/// Global audit service singleton
pub fn global_audit_service() -> &'static AuditService {
    GLOBAL_AUDIT.get_or_init(AuditService::from_env)
}
