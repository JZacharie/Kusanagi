//! Section 9 — Amaraki & Mnemosyne Integration Service
//!
//! Handles:
//! - Issue #181: Background registration & 5-minute heartbeat to Amaraki (`/api/agents/register`)
//! - Issue #182: Unified agent briefing aggregation with 30s TTL cache (`GET /api/agent/briefing`)
//! - Issue #185: Section 9 status proxy aggregating Amaraki agents & Mnemosyne decisions (`GET /api/section9/status`)

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::RwLock;

use crate::application::use_cases::GetAlertsInput;
use crate::domain::services::{argocd_service, trivy_service};
use crate::interfaces::http::handlers::k8s::gpu_handlers::fetch_dcgm_metrics_by_node;
use crate::state::AppState;

/// Default Amaraki service URL inside the jo3 cluster.
pub const DEFAULT_AMARAKI_URL: &str = "http://amaraki.amaraki.svc.cluster.local:80";
/// Default Mnemosyne service URL inside the jo3 cluster.
pub const DEFAULT_MNEMOSYNE_URL: &str = "http://mnemosyne.mnemosyne.svc.cluster.local:8080";
/// Default Kusanagi self URL advertised to Amaraki.
pub const DEFAULT_KUSANAGI_SELF_URL: &str = "http://kusanagi.kusanagi.svc.cluster.local:8080";
/// Heartbeat interval (5 minutes).
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(300);
/// Briefing cache TTL (30 seconds).
pub const BRIEFING_CACHE_TTL: Duration = Duration::from_secs(30);

/// Cache type for the unified agent briefing.
pub type BriefingCache = Arc<RwLock<Option<(Instant, BriefingResponse)>>>;

/// Create a new empty briefing cache.
pub fn new_briefing_cache() -> BriefingCache {
    Arc::new(RwLock::new(None))
}

/// Payload sent to `POST {AMARAKI_URL}/api/agents/register`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentRegistrationPayload {
    pub name: String,
    pub url: String,
    pub actor_type: String,
    pub capabilities: Vec<String>,
    pub sensitivity_level: String,
    pub wave: String,
}

/// ArgoCD summary inside `BriefingResponse`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArgoCdBriefing {
    pub apps_synced: u64,
    pub apps_degraded: u64,
    pub apps_progressing: u64,
}

/// Trivy vulnerability summary inside `BriefingResponse`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrivyBriefing {
    pub critical_vulns: u64,
    pub high_vulns: u64,
    pub images_scanned: u64,
}

/// GPU telemetry summary inside `BriefingResponse`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GpuBriefing {
    pub nodes: Vec<Value>,
    pub total_vram_gb: f64,
    pub used_vram_gb: f64,
}

/// Pod counts summary inside `BriefingResponse`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PodsBriefing {
    pub running: u64,
    pub failed: u64,
    pub pending: u64,
}

/// Unified briefing response for `GET /api/agent/briefing`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BriefingResponse {
    pub timestamp: String,
    pub argocd: ArgoCdBriefing,
    pub trivy: TrivyBriefing,
    pub gpu: GpuBriefing,
    pub alerts: Vec<Value>,
    pub pods: PodsBriefing,
    #[serde(default)]
    pub mqtt_section9_events: Vec<Value>,
    #[serde(default)]
    pub home_assistant: Option<Value>,
}

/// GPU recommendation response for `GET /api/k8s/gpu/recommendation` (Issue #184, #193).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GpuRecommendationResponse {
    pub timestamp: String,
    pub action: String,
    pub reason: String,
    pub free_vram_gb: f64,
    pub total_vram_gb: f64,
    pub avg_utilization_pct: f64,
    pub max_temperature_c: f64,
    pub nodes_count: usize,
    #[serde(default)]
    pub gitops_pr_required: bool,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub amaraki_bolt: Option<AmarakiBoltTriggerResult>,
}

/// Result of triggering a governed Construction/GitOps Bolt in Amaraki (Issue #193).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AmarakiBoltTriggerResult {
    pub triggered: bool,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub bolt_id: Option<String>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub error: Option<String>,
}

/// Section 9 dashboard status response for `GET /api/section9/status`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Section9StatusResponse {
    pub timestamp: String,
    pub amaraki_available: bool,
    pub mnemosyne_available: bool,
    pub agents: Vec<Value>,
    pub active_jobs: Vec<Value>,
    pub missions: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub errors: Vec<String>,
}

/// Build the canonical Kusanagi registration payload for Amaraki.
pub fn build_registration_payload(self_url: &str) -> AgentRegistrationPayload {
    AgentRegistrationPayload {
        name: "kusanagi".to_string(),
        url: self_url.to_string(),
        actor_type: "sonde".to_string(),
        capabilities: vec![
            "argocd".to_string(),
            "trivy".to_string(),
            "gpu".to_string(),
            "prometheus".to_string(),
            "pods".to_string(),
            "alerts".to_string(),
        ],
        sensitivity_level: "medium".to_string(),
        wave: "2".to_string(),
    }
}

/// Send a single registration request to Amaraki.
pub async fn register_once(
    client: &reqwest::Client,
    amaraki_url: &str,
    api_key: Option<&str>,
    payload: &AgentRegistrationPayload,
) -> Result<(), String> {
    let endpoint = format!("{}/api/agents/register", amaraki_url.trim_end_matches('/'));
    let mut req = client
        .post(&endpoint)
        .timeout(Duration::from_secs(10))
        .json(payload);

    if let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
        req = req.bearer_auth(key);
    }
    req = crate::infrastructure::telemetry::inject_trace_context(req);

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Amaraki request error ({}): {}", endpoint, e))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Amaraki returned HTTP {}: {}", status, body));
    }

    Ok(())
}

/// Attempt registration with exponential backoff on transient failures.
/// Returns `true` if registration succeeded, `false` if all attempts failed.
pub async fn register_with_retry(
    client: &reqwest::Client,
    amaraki_url: &str,
    api_key: Option<&str>,
    payload: &AgentRegistrationPayload,
    max_attempts: u32,
    initial_backoff: Duration,
) -> bool {
    let attempts = max_attempts.max(1);
    let mut backoff = initial_backoff;

    for attempt in 1..=attempts {
        match register_once(client, amaraki_url, api_key, payload).await {
            Ok(()) => {
                tracing::info!(
                    "✅ Registered Kusanagi sonde with Amaraki at {} (attempt {}/{})",
                    amaraki_url,
                    attempt,
                    attempts
                );
                return true;
            }
            Err(err) => {
                if attempt < attempts {
                    tracing::warn!(
                        "⚠️ Amaraki registration attempt {}/{} failed: {}. Retrying in {:?}",
                        attempt,
                        attempts,
                        err,
                        backoff
                    );
                    tokio::time::sleep(backoff).await;
                    backoff = backoff.saturating_mul(2);
                } else {
                    tracing::warn!(
                        "⚠️ Amaraki unavailable after {} attempts: {}. Will retry on next 5m heartbeat.",
                        attempts,
                        err
                    );
                }
            }
        }
    }

    false
}

/// Spawn the background registration and 5-minute heartbeat task.
pub fn start_amaraki_registration_task(client: Arc<reqwest::Client>) {
    let amaraki_url =
        std::env::var("AMARAKI_URL").unwrap_or_else(|_| DEFAULT_AMARAKI_URL.to_string());
    let api_key = std::env::var("AMARAKI_API_KEY").ok();
    let self_url = std::env::var("KUSANAGI_SELF_URL")
        .unwrap_or_else(|_| DEFAULT_KUSANAGI_SELF_URL.to_string());

    let payload = build_registration_payload(&self_url);

    tokio::spawn(async move {
        // Small startup delay to allow local server listener to bind
        tokio::time::sleep(Duration::from_secs(2)).await;

        loop {
            register_with_retry(
                &client,
                &amaraki_url,
                api_key.as_deref(),
                &payload,
                3,
                Duration::from_secs(2),
            )
            .await;

            tokio::time::sleep(HEARTBEAT_INTERVAL).await;
        }
    });
}

/// Aggregate unified cluster briefing with a 30-second TTL cache.
pub async fn get_agent_briefing(state: &AppState) -> BriefingResponse {
    get_agent_briefing_with_ttl(state, BRIEFING_CACHE_TTL).await
}

/// Aggregate unified cluster briefing with a configurable TTL (useful for testing).
pub async fn get_agent_briefing_with_ttl(state: &AppState, ttl: Duration) -> BriefingResponse {
    {
        let guard = state.briefing_cache.read().await;
        if let Some((cached_at, cached_briefing)) = guard.as_ref() {
            if cached_at.elapsed() < ttl {
                tracing::debug!("Returning cached agent briefing");
                return cached_briefing.clone();
            }
        }
    }

    let (argocd_res, trivy_res, gpu, alerts_res, pods_res, ha_res) = tokio::join!(
        argocd_service::get_argocd_status(&state.http_client, &state.argocd_cache, false),
        trivy_service::get_vulnerabilities(&state.k8s_cache),
        collect_gpu_briefing(state),
        state.alerts_use_case.execute(GetAlertsInput {
            force_refresh: false
        }),
        state.kubernetes_repository.get_pods_status(false),
        state.ha_use_case.get_devices(),
    );

    let argocd = match argocd_res {
        Ok(val) => ArgoCdBriefing {
            apps_synced: val.get("synced").and_then(|v| v.as_u64()).unwrap_or(0),
            apps_degraded: val.get("degraded").and_then(|v| v.as_u64()).unwrap_or(0),
            apps_progressing: val.get("progressing").and_then(|v| v.as_u64()).unwrap_or(0),
        },
        Err(e) => {
            tracing::warn!("Briefing: ArgoCD status unavailable: {}", e);
            ArgoCdBriefing::default()
        }
    };

    let trivy = match trivy_res {
        Ok(val) => TrivyBriefing {
            critical_vulns: val.get("critical").and_then(|v| v.as_u64()).unwrap_or(0),
            high_vulns: val.get("high").and_then(|v| v.as_u64()).unwrap_or(0),
            images_scanned: val
                .get("images")
                .and_then(|v| v.as_array())
                .map(|arr| arr.len() as u64)
                .unwrap_or(0),
        },
        Err(e) => {
            tracing::warn!("Briefing: Trivy vulnerabilities unavailable: {}", e);
            TrivyBriefing::default()
        }
    };

    let alerts = match alerts_res {
        Ok(resp) => resp
            .critical
            .into_iter()
            .chain(resp.warning)
            .filter_map(|a| serde_json::to_value(a).ok())
            .collect(),
        Err(e) => {
            tracing::warn!("Briefing: Alerts unavailable: {}", e);
            Vec::new()
        }
    };

    let pods = match pods_res {
        Ok(val) => PodsBriefing {
            running: val
                .get("running_pods")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            failed: val.get("error_pods").and_then(|v| v.as_u64()).unwrap_or(0),
            pending: val
                .get("pending_pods")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
        },
        Err(e) => {
            tracing::warn!("Briefing: Pods status unavailable: {}", e);
            PodsBriefing::default()
        }
    };

    let mqtt_section9_events: Vec<Value> = state
        .mqtt_state
        .get_section9_events(20)
        .into_iter()
        .filter_map(|m| serde_json::to_value(m).ok())
        .collect();

    let home_assistant = match ha_res {
        Ok(ha) => serde_json::to_value(ha).ok(),
        Err(e) => {
            tracing::debug!("Briefing: Home Assistant unavailable: {}", e);
            None
        }
    };

    let briefing = BriefingResponse {
        timestamp: chrono::Utc::now().to_rfc3339(),
        argocd,
        trivy,
        gpu,
        alerts,
        pods,
        mqtt_section9_events,
        home_assistant,
    };

    {
        let mut guard = state.briefing_cache.write().await;
        *guard = Some((Instant::now(), briefing.clone()));
    }

    let snapshot = crate::domain::ports::snapshot_repository::OperationsSnapshot {
        id: uuid::Uuid::new_v4().to_string(),
        created_at: briefing.timestamp.clone(),
        snapshot_type: "briefing".to_string(),
        workflow_id: None,
        bolt_id: None,
        briefing: briefing.clone(),
    };
    if let Err(err) = state.snapshot_repository.save_snapshot(&snapshot).await {
        tracing::warn!("Briefing: Failed to persist Operations snapshot: {}", err);
    }

    briefing
}

/// Capture and persist an explicit Operations snapshot (e.g. `pre_deploy`, `post_deploy`, `drift`).
pub async fn capture_operations_snapshot(
    state: &AppState,
    snapshot_type: &str,
    workflow_id: Option<String>,
    bolt_id: Option<String>,
) -> Result<crate::domain::ports::snapshot_repository::OperationsSnapshot, String> {
    // Force fresh collection by bypassing TTL (Duration::ZERO)
    let briefing = get_agent_briefing_with_ttl(state, Duration::ZERO).await;
    let snapshot = crate::domain::ports::snapshot_repository::OperationsSnapshot {
        id: uuid::Uuid::new_v4().to_string(),
        created_at: briefing.timestamp.clone(),
        snapshot_type: snapshot_type.to_string(),
        workflow_id,
        bolt_id,
        briefing,
    };
    state.snapshot_repository.save_snapshot(&snapshot).await?;
    Ok(snapshot)
}

/// List persisted Operations snapshots ordered newest-first.
pub async fn list_operations_snapshots(
    state: &AppState,
    limit: usize,
    workflow_id: Option<&str>,
    snapshot_type: Option<&str>,
) -> Result<Vec<crate::domain::ports::snapshot_repository::OperationsSnapshot>, String> {
    state
        .snapshot_repository
        .list_snapshots(limit, workflow_id, snapshot_type)
        .await
}

/// Compare two Operations snapshots (or the two most recent snapshots if IDs are omitted).
pub async fn compare_operations_snapshots(
    state: &AppState,
    pre_id: Option<&str>,
    post_id: Option<&str>,
) -> Result<crate::domain::ports::snapshot_repository::SnapshotDiff, String> {
    let (pre, post) = match (pre_id, post_id) {
        (Some(pre_id), Some(post_id)) => {
            let pre = state
                .snapshot_repository
                .get_snapshot(pre_id)
                .await?
                .ok_or_else(|| format!("Pre-snapshot '{}' not found", pre_id))?;
            let post = state
                .snapshot_repository
                .get_snapshot(post_id)
                .await?
                .ok_or_else(|| format!("Post-snapshot '{}' not found", post_id))?;
            (pre, post)
        }
        _ => {
            let recent = state
                .snapshot_repository
                .list_snapshots(2, None, None)
                .await?;
            if recent.len() < 2 {
                return Err(
                    "At least 2 persisted snapshots are required for comparison".to_string()
                );
            }
            (recent[1].clone(), recent[0].clone())
        }
    };

    Ok(crate::domain::ports::snapshot_repository::compute_snapshot_diff(&pre, &post))
}

async fn collect_gpu_briefing(state: &AppState) -> GpuBriefing {
    // 1. Check existing GPU status cache first
    if let Some(cached) = state.general_cache.get("kusanagi_gpu_status").await {
        if let Ok(val) = serde_json::from_str::<Value>(&cached) {
            if let Some(nodes) = val.get("nodes").and_then(|n| n.as_array()) {
                return summarize_gpu_nodes(nodes.clone());
            }
        }
    }

    // 2. Fallback to live Prometheus DCGM / GPU-HOT query
    let prometheus_url = std::env::var("PROMETHEUS_URL").unwrap_or_else(|_| {
        "http://kube-prometheus-stack-prometheus.kube-prometheus-stack.svc:9090".to_string()
    });
    let metrics_map = fetch_dcgm_metrics_by_node(&state.http_client, &prometheus_url).await;
    if metrics_map.is_empty() {
        return GpuBriefing::default();
    }

    let nodes: Vec<Value> = metrics_map
        .into_iter()
        .map(|(name, m)| {
            json!({
                "name": name,
                "status": if m.utilization >= 0.0 { "Ready" } else { "Unknown" },
                "utilization": (m.utilization * 10.0).round() / 10.0,
                "temperature": (m.temperature * 10.0).round() / 10.0,
                "power_usage": (m.power_draw * 10.0).round() / 10.0,
                "memory_used_mb": (m.memory_used * 10.0).round() / 10.0,
                "memory_total_mb": (m.memory_total * 10.0).round() / 10.0,
            })
        })
        .collect();

    summarize_gpu_nodes(nodes)
}

fn summarize_gpu_nodes(nodes: Vec<Value>) -> GpuBriefing {
    let mut total_mb = 0.0;
    let mut used_mb = 0.0;

    for node in &nodes {
        total_mb += node
            .get("memory_total_mb")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        used_mb += node
            .get("memory_used_mb")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
    }

    GpuBriefing {
        nodes,
        total_vram_gb: ((total_mb / 1024.0) * 100.0).round() / 100.0,
        used_vram_gb: ((used_mb / 1024.0) * 100.0).round() / 100.0,
    }
}

/// Fetch Section 9 status (Amaraki agents + Mnemosyne decisions) with graceful fallback.
pub async fn get_section9_status(
    client: &reqwest::Client,
    amaraki_url: &str,
    amaraki_api_key: Option<&str>,
    mnemosyne_url: &str,
    mnemosyne_api_key: Option<&str>,
) -> Section9StatusResponse {
    let agents_url = format!("{}/api/agents", amaraki_url.trim_end_matches('/'));
    let decisions_url = format!("{}/api/v1/decisions", mnemosyne_url.trim_end_matches('/'));

    let (agents_res, decisions_res) = tokio::join!(
        fetch_json_with_auth(client, &agents_url, amaraki_api_key),
        fetch_json_with_auth(client, &decisions_url, mnemosyne_api_key),
    );

    let mut errors = Vec::new();

    let (amaraki_available, agents) = match agents_res {
        Ok(val) => (true, extract_list(&val, &["agents", "data", "items"])),
        Err(err) => {
            tracing::warn!("Section 9: Amaraki unavailable: {}", err);
            errors.push(format!("Amaraki unavailable: {}", err));
            (false, Vec::new())
        }
    };

    let (mnemosyne_available, raw_decisions) = match decisions_res {
        Ok(val) => (
            true,
            extract_list(&val, &["decisions", "missions", "data", "items"]),
        ),
        Err(err) => {
            tracing::warn!("Section 9: Mnemosyne unavailable: {}", err);
            errors.push(format!("Mnemosyne unavailable: {}", err));
            (false, Vec::new())
        }
    };

    let mut active_jobs = Vec::new();
    for agent in &agents {
        if let Some(job) = agent.get("current_job").filter(|j| !j.is_null()) {
            active_jobs.push(json!({
                "agent": agent.get("name").and_then(|v| v.as_str()).unwrap_or("unknown"),
                "job": job,
                "status": "running",
            }));
        }
        if let Some(jobs) = agent.get("active_jobs").and_then(|j| j.as_array()) {
            let agent_name = agent
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            for job in jobs {
                active_jobs.push(json!({
                    "agent": agent_name,
                    "job": job,
                    "status": job.get("status").and_then(|v| v.as_str()).unwrap_or("running"),
                }));
            }
        }
    }

    for decision in &raw_decisions {
        let status = decision
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        if matches!(
            status.as_str(),
            "running" | "in_progress" | "pending" | "active"
        ) {
            active_jobs.push(decision.clone());
        }
    }

    let missions: Vec<Value> = raw_decisions.into_iter().take(10).collect();

    Section9StatusResponse {
        timestamp: chrono::Utc::now().to_rfc3339(),
        amaraki_available,
        mnemosyne_available,
        agents,
        active_jobs,
        missions,
        errors,
    }
}

async fn fetch_json_with_auth(
    client: &reqwest::Client,
    url: &str,
    api_key: Option<&str>,
) -> Result<Value, String> {
    let mut req = client.get(url).timeout(Duration::from_secs(5));
    if let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
        req = req.bearer_auth(key);
    }
    req = crate::infrastructure::telemetry::inject_trace_context(req);

    let resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }

    resp.json::<Value>().await.map_err(|e| e.to_string())
}

fn extract_list(val: &Value, candidate_keys: &[&str]) -> Vec<Value> {
    if let Some(arr) = val.as_array() {
        return arr.clone();
    }
    for key in candidate_keys {
        if let Some(arr) = val.get(*key).and_then(|v| v.as_array()) {
            return arr.clone();
        }
    }
    Vec::new()
}

/// Evaluate GPU recommendation for Pylos model evolution (Issue #184).
pub fn evaluate_gpu_recommendation(
    gpu: &GpuBriefing,
    min_free_vram_gb: f64,
    max_unload_util_pct: f64,
    high_temp_c: f64,
) -> GpuRecommendationResponse {
    let free_vram_gb = ((gpu.total_vram_gb - gpu.used_vram_gb).max(0.0) * 100.0).round() / 100.0;
    let nodes_count = gpu.nodes.len();

    let mut sum_util = 0.0;
    let mut max_temp = 0.0;
    for node in &gpu.nodes {
        let u = node
            .get("utilization")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let t = node
            .get("temperature")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        sum_util += u;
        if t > max_temp {
            max_temp = t;
        }
    }
    let avg_utilization_pct = if nodes_count > 0 {
        ((sum_util / nodes_count as f64) * 10.0).round() / 10.0
    } else {
        0.0
    };

    let (action, reason) = if nodes_count == 0 {
        (
            "NO_GPU_TELEMETRY".to_string(),
            "Aucun noeud GPU detecte via Prometheus/DCGM".to_string(),
        )
    } else if max_temp >= high_temp_c {
        (
            "SCALE_DOWN_THERMAL".to_string(),
            format!(
                "Temperature GPU critique ({:.1}C >= {:.1}C)",
                max_temp, high_temp_c
            ),
        )
    } else if free_vram_gb >= min_free_vram_gb && avg_utilization_pct < 75.0 {
        (
            "LOAD_MODEL".to_string(),
            format!(
                "{:.2} Go VRAM libre (>= {:.1} Go) et utilisation {:.1}%",
                free_vram_gb, min_free_vram_gb, avg_utilization_pct
            ),
        )
    } else if avg_utilization_pct <= max_unload_util_pct && gpu.used_vram_gb > 0.0 {
        (
            "UNLOAD_IDLE_MODEL".to_string(),
            format!(
                "Utilisation GPU faible ({:.1}% <= {:.1}%) avec {:.2} Go occupes",
                avg_utilization_pct, max_unload_util_pct, gpu.used_vram_gb
            ),
        )
    } else {
        (
            "KEEP".to_string(),
            format!(
                "Charge nominale ({:.1}% util, {:.2} Go VRAM libre)",
                avg_utilization_pct, free_vram_gb
            ),
        )
    };

    let gitops_pr_required = matches!(
        action.as_str(),
        "LOAD_MODEL" | "UNLOAD_IDLE_MODEL" | "SCALE_DOWN_THERMAL"
    );

    GpuRecommendationResponse {
        timestamp: chrono::Utc::now().to_rfc3339(),
        action,
        reason,
        free_vram_gb,
        total_vram_gb: gpu.total_vram_gb,
        avg_utilization_pct,
        max_temperature_c: max_temp,
        nodes_count,
        gitops_pr_required,
        amaraki_bolt: None,
    }
}

/// Trigger a governed Construction/GitOps Bolt in Amaraki for an actionable GPU recommendation.
pub async fn trigger_amaraki_gpu_bolt(
    client: &reqwest::Client,
    amaraki_url: &str,
    api_key: Option<&str>,
    rec: &GpuRecommendationResponse,
    workflow_id: Option<&str>,
) -> AmarakiBoltTriggerResult {
    if !rec.gitops_pr_required {
        return AmarakiBoltTriggerResult {
            triggered: false,
            bolt_id: None,
            status: "skipped_no_action_required".to_string(),
            error: None,
        };
    }

    let endpoint = format!("{}/api/bolts", amaraki_url.trim_end_matches('/'));
    let body = json!({
        "source": "kusanagi",
        "kind": "construction_gitops",
        "domain": "gpu_model_evolution",
        "action": rec.action,
        "reason": rec.reason,
        "workflow_id": workflow_id,
        "telemetry": {
            "free_vram_gb": rec.free_vram_gb,
            "total_vram_gb": rec.total_vram_gb,
            "avg_utilization_pct": rec.avg_utilization_pct,
            "max_temperature_c": rec.max_temperature_c,
            "nodes_count": rec.nodes_count,
        }
    });

    let mut req = client
        .post(&endpoint)
        .timeout(Duration::from_secs(10))
        .json(&body);
    if let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
        req = req.bearer_auth(key);
    }
    if let Some(wf) = workflow_id {
        req = req.header("x-aidlc-workflow-id", wf);
    }
    req = crate::infrastructure::telemetry::inject_trace_context(req);

    match req.send().await {
        Ok(resp) if resp.status().is_success() => {
            let val = resp.json::<Value>().await.unwrap_or_else(|_| json!({}));
            let bolt_id = val
                .get("bolt_id")
                .or_else(|| val.get("id"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            AmarakiBoltTriggerResult {
                triggered: true,
                bolt_id,
                status: "triggered".to_string(),
                error: None,
            }
        }
        Ok(resp) => {
            let status = resp.status();
            let err_body = resp.text().await.unwrap_or_default();
            tracing::warn!("Amaraki GPU Bolt trigger failed ({}): {}", status, err_body);
            AmarakiBoltTriggerResult {
                triggered: false,
                bolt_id: None,
                status: "failed".to_string(),
                error: Some(format!("HTTP {}: {}", status, err_body)),
            }
        }
        Err(err) => {
            tracing::warn!("Amaraki GPU Bolt trigger request error: {}", err);
            AmarakiBoltTriggerResult {
                triggered: false,
                bolt_id: None,
                status: "unavailable".to_string(),
                error: Some(err.to_string()),
            }
        }
    }
}

/// Collect live GPU metrics, compute recommendation, and optionally trigger an Amaraki Bolt.
pub async fn get_gpu_recommendation_with_options(
    state: &AppState,
    trigger_bolt: bool,
    workflow_id: Option<&str>,
) -> GpuRecommendationResponse {
    let gpu = collect_gpu_briefing(state).await;
    let min_free_vram_gb = std::env::var("GPU_LOAD_VRAM_MIN_GB")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(6.0);
    let max_unload_util_pct = std::env::var("GPU_UNLOAD_UTIL_MAX")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(10.0);
    let high_temp_c = std::env::var("GPU_HIGH_TEMP_C")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(82.0);

    let mut rec =
        evaluate_gpu_recommendation(&gpu, min_free_vram_gb, max_unload_util_pct, high_temp_c);

    if trigger_bolt && rec.gitops_pr_required {
        let amaraki_url =
            std::env::var("AMARAKI_URL").unwrap_or_else(|_| DEFAULT_AMARAKI_URL.to_string());
        let api_key = std::env::var("AMARAKI_API_KEY").ok();
        let bolt = trigger_amaraki_gpu_bolt(
            &state.http_client,
            &amaraki_url,
            api_key.as_deref(),
            &rec,
            workflow_id,
        )
        .await;
        rec.amaraki_bolt = Some(bolt);
    }

    rec
}

/// Collect live GPU metrics and compute model evolution recommendation (`GET /api/k8s/gpu/recommendation`).
pub async fn get_gpu_recommendation(state: &AppState) -> GpuRecommendationResponse {
    let auto_trigger = std::env::var("GPU_AUTO_TRIGGER_BOLT")
        .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
        .unwrap_or(false);
    get_gpu_recommendation_with_options(state, auto_trigger, None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_recommendation_load_model_when_vram_free() {
        let gpu = GpuBriefing {
            nodes: vec![json!({
                "name": "vm169",
                "utilization": 25.0,
                "temperature": 58.0,
                "memory_used_mb": 4096.0,
                "memory_total_mb": 16384.0
            })],
            total_vram_gb: 16.0,
            used_vram_gb: 4.0,
        };
        let rec = evaluate_gpu_recommendation(&gpu, 6.0, 10.0, 82.0);
        assert_eq!(rec.action, "LOAD_MODEL");
        assert!(rec.gitops_pr_required);
        assert_eq!(rec.free_vram_gb, 12.0);
    }

    #[test]
    fn gpu_recommendation_thermal_throttle() {
        let gpu = GpuBriefing {
            nodes: vec![json!({
                "name": "vm169",
                "utilization": 90.0,
                "temperature": 86.0
            })],
            total_vram_gb: 16.0,
            used_vram_gb: 14.0,
        };
        let rec = evaluate_gpu_recommendation(&gpu, 6.0, 10.0, 82.0);
        assert_eq!(rec.action, "SCALE_DOWN_THERMAL");
        assert!(rec.gitops_pr_required);
    }

    #[test]
    fn gpu_recommendation_no_telemetry_when_empty() {
        let gpu = GpuBriefing::default();
        let rec = evaluate_gpu_recommendation(&gpu, 6.0, 10.0, 82.0);
        assert_eq!(rec.action, "NO_GPU_TELEMETRY");
        assert!(!rec.gitops_pr_required);
        assert_eq!(rec.nodes_count, 0);
        assert_eq!(rec.avg_utilization_pct, 0.0);
        assert_eq!(rec.free_vram_gb, 0.0);
    }

    #[test]
    fn gpu_recommendation_unload_idle_model() {
        let gpu = GpuBriefing {
            nodes: vec![json!({
                "name": "vm169",
                "utilization": 4.0,
                "temperature": 45.0
            })],
            total_vram_gb: 16.0,
            used_vram_gb: 12.0,
        };
        let rec = evaluate_gpu_recommendation(&gpu, 6.0, 10.0, 82.0);
        assert_eq!(rec.action, "UNLOAD_IDLE_MODEL");
        assert!(rec.gitops_pr_required);
        assert_eq!(rec.free_vram_gb, 4.0);
    }

    #[test]
    fn gpu_recommendation_keep_nominal() {
        let gpu = GpuBriefing {
            nodes: vec![json!({
                "name": "vm169",
                "utilization": 55.0,
                "temperature": 65.0
            })],
            total_vram_gb: 16.0,
            used_vram_gb: 12.0,
        };
        let rec = evaluate_gpu_recommendation(&gpu, 6.0, 10.0, 82.0);
        assert_eq!(rec.action, "KEEP");
        assert!(!rec.gitops_pr_required);
    }

    #[tokio::test]
    async fn trigger_amaraki_gpu_bolt_skips_when_not_required() {
        let gpu = GpuBriefing::default();
        let rec = evaluate_gpu_recommendation(&gpu, 6.0, 10.0, 82.0);
        let client = reqwest::Client::new();
        let res =
            trigger_amaraki_gpu_bolt(&client, "http://127.0.0.1:9", None, &rec, Some("wf-193"))
                .await;
        assert!(!res.triggered);
        assert_eq!(res.status, "skipped_no_action_required");
    }

    #[tokio::test]
    async fn trigger_amaraki_gpu_bolt_posts_to_amaraki() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf).await;
                let body = r#"{"bolt_id":"bolt-gpu-42","status":"queued"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let gpu = GpuBriefing {
            nodes: vec![json!({"name": "vm169", "utilization": 20.0, "temperature": 55.0})],
            total_vram_gb: 16.0,
            used_vram_gb: 4.0,
        };
        let rec = evaluate_gpu_recommendation(&gpu, 6.0, 10.0, 82.0);
        let client = reqwest::Client::new();
        let res = trigger_amaraki_gpu_bolt(
            &client,
            &format!("http://{}", addr),
            Some("test-key"),
            &rec,
            Some("wf-193"),
        )
        .await;

        assert!(res.triggered);
        assert_eq!(res.bolt_id.as_deref(), Some("bolt-gpu-42"));
        assert_eq!(res.status, "triggered");
    }

    #[test]
    fn gpu_recommendation_multi_node_averages_util_and_takes_max_temp() {
        let gpu = GpuBriefing {
            nodes: vec![
                json!({ "name": "gpu-1", "utilization": 20.0, "temperature": 50.0 }),
                json!({ "name": "gpu-2", "utilization": 40.0, "temperature": 72.0 }),
            ],
            total_vram_gb: 32.0,
            used_vram_gb: 8.0,
        };
        let rec = evaluate_gpu_recommendation(&gpu, 6.0, 10.0, 82.0);
        assert_eq!(rec.action, "LOAD_MODEL");
        assert_eq!(rec.nodes_count, 2);
        assert_eq!(rec.avg_utilization_pct, 30.0);
        assert_eq!(rec.max_temperature_c, 72.0);
        assert_eq!(rec.free_vram_gb, 24.0);
    }
}
