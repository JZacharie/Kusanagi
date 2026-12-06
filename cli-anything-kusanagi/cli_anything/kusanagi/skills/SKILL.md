---
name: cli-anything-kusanagi
description: Agent-native CLI wrapper for Kusanagi cluster diagnostics and monitoring. Use when checking Kubernetes cluster health, nodes, pods, pod logs, GPU status, ArgoCD sync state, alerts, security summaries, Cilium status, or storage.
---

# cli-anything-kusanagi

Deterministic, JSON-first CLI wrapper over the Kusanagi REST API.

## Quick Reference

Always pass `--json` for structured machine-readable output:

```bash
cli-anything-kusanagi --json <group> <command> [args]
```

Set `KUSANAGI_URL` (or `--base-url`) to target a specific instance (default: `http://kusanagi.kusanagi.svc.cluster.local`).

## Command Groups

- `health check` — Service health (`/health`)
- `health doctor` — Quick diagnostic checks (`/api/doctor/quick`)
- `system info` — API architecture & endpoints (`/api`)
- `system status` — System uptime & memory (`/api/system/status`)
- `system cache` — Cache hit/miss stats (`/api/cache/stats`)
- `k8s cluster` — Cluster overview (`/api/k8s/cluster`)
- `k8s nodes` — Node list & readiness (`/api/k8s/nodes`)
- `k8s pods [--namespace NS]` — Pod list (`/api/k8s/pods`)
- `k8s pod-logs <namespace> <name> [--tail N]` — Pod logs
- `k8s gpu` — GPU utilization (`/api/k8s/gpu`)
- `argocd status` — ArgoCD applications (`/api/argocd/status`)
- `alerts list` — Active alerts (`/api/alerts`)
- `security summary` — Trivy/security summary (`/api/security/summary`)
- `cilium status` — Cilium CNI status (`/api/cilium/status`)
- `storage overview` — Storage overview (`/api/storage`)

## Exit Codes

- `0`: Success
- `2`: Invalid CLI arguments
- `3`: Connection or timeout error (`KUSANAGI_CONNECTION_ERROR`)
- `4`: HTTP 4xx/5xx API error (`KUSANAGI_API_ERROR`)
- `5`: Invalid JSON response (`KUSANAGI_PARSE_ERROR`)
