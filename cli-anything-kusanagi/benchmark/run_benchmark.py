#!/usr/bin/env python3
"""Benchmark opencode-ai reliability, token usage, and latency: curl vs cli-anything-kusanagi."""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import time
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any

DEFAULT_KUSANAGI_URL = "http://kusanagi-dev.kusanagi-dev.svc.cluster.local"

TASKS: list[dict[str, str]] = [
    {
        "id": "T1_health",
        "goal": "Check Kusanagi service health and quick doctor diagnostics, then report status in one short sentence.",
    },
    {
        "id": "T2_cluster_nodes",
        "goal": "Get the Kubernetes cluster overview and list node names with their readiness status from Kusanagi.",
    },
    {
        "id": "T3_pods_ns",
        "goal": "List the pods in namespace 'kusanagi-dev' using Kusanagi and report how many pods are returned.",
    },
    {
        "id": "T4_cilium",
        "goal": "Check Cilium network status via Kusanagi and summarize whether Cilium is healthy.",
    },
    {
        "id": "T5_alerts_security",
        "goal": "Check active alerts and security summary via Kusanagi, and report alert count and critical vulnerability count.",
    },
]


@dataclass
class RunMetrics:
    task_id: str
    mode: str
    success: bool
    first_call_success: bool
    tool_calls: int
    tool_errors: int
    tokens_input: int
    tokens_output: int
    tokens_cache_read: int
    tokens_total: int
    latency_ms: int
    answer_preview: str


def _build_prompt(mode: str, goal: str, base_url: str) -> str:
    if mode == "curl":
        return (
            f"Use bash with curl against the Kusanagi API at {base_url}. "
            f"If you need endpoint paths, inspect GET {base_url}/api first. "
            f"Task: {goal}"
        )
    return (
        f"Use bash with `KUSANAGI_URL={base_url} cli-anything-kusanagi --json ...`. "
        f"Run `cli-anything-kusanagi --help` if you need command syntax. "
        f"Task: {goal}"
    )


def _parse_opencode_jsonl(stdout: str) -> dict[str, Any]:
    tokens_in = 0
    tokens_out = 0
    tokens_cache_read = 0
    tool_calls = 0
    tool_errors = 0
    first_call_success: bool | None = None
    texts: list[str] = []
    timestamps: list[int] = []

    for line in stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            ev = json.loads(line)
        except json.JSONDecodeError:
            continue

        ts = ev.get("timestamp")
        if isinstance(ts, int):
            timestamps.append(ts)

        ev_type = ev.get("type")
        part = ev.get("part") or {}

        if ev_type == "text" and isinstance(part.get("text"), str):
            texts.append(part["text"])
        elif ev_type == "step_finish":
            tok = part.get("tokens") or {}
            tokens_in += int(tok.get("input", 0))
            tokens_out += int(tok.get("output", 0))
            cache = tok.get("cache") or {}
            tokens_cache_read += int(cache.get("read", 0))
        elif ev_type == "tool_use" or part.get("type") == "tool":
            state = part.get("state") or {}
            status = state.get("status")
            if status in ("completed", "error"):
                tool_calls += 1
                meta = state.get("metadata") or {}
                exit_code = meta.get("exit")
                is_err = status == "error" or (exit_code is not None and exit_code != 0)
                if first_call_success is None:
                    first_call_success = not is_err
                if is_err:
                    tool_errors += 1

    latency_ms = (max(timestamps) - min(timestamps)) if len(timestamps) >= 2 else 0
    return {
        "tokens_input": tokens_in,
        "tokens_output": tokens_out,
        "tokens_cache_read": tokens_cache_read,
        "tokens_total": tokens_in + tokens_out,
        "tool_calls": tool_calls,
        "tool_errors": tool_errors,
        "first_call_success": bool(first_call_success) if first_call_success is not None else False,
        "latency_ms": latency_ms,
        "answer_preview": " ".join(texts).strip()[:160],
    }


def run_single(task: dict[str, str], mode: str, base_url: str, model: str | None) -> RunMetrics:
    prompt = _build_prompt(mode, task["goal"], base_url)
    cmd = ["opencode", "run", "--format", "json", "--auto", "--archived"]
    if model:
        cmd.extend(["--model", model])
    cmd.append(prompt)

    env = os.environ.copy()
    local_bin = str(Path.home() / ".local" / "bin")
    if local_bin not in env.get("PATH", ""):
        env["PATH"] = f"{local_bin}:{env.get('PATH', '')}"

    t0 = time.monotonic()
    proc = subprocess.run(cmd, capture_output=True, text=True, env=env, timeout=120)
    wall_ms = int((time.monotonic() - t0) * 1000)

    parsed = _parse_opencode_jsonl(proc.stdout)
    latency_ms = parsed["latency_ms"] or wall_ms
    success = proc.returncode == 0 and bool(parsed["answer_preview"])

    return RunMetrics(
        task_id=task["id"],
        mode=mode,
        success=success,
        first_call_success=parsed["first_call_success"],
        tool_calls=parsed["tool_calls"],
        tool_errors=parsed["tool_errors"],
        tokens_input=parsed["tokens_input"],
        tokens_output=parsed["tokens_output"],
        tokens_cache_read=parsed["tokens_cache_read"],
        tokens_total=parsed["tokens_total"],
        latency_ms=latency_ms,
        answer_preview=parsed["answer_preview"],
    )


def summarize(results: list[RunMetrics]) -> dict[str, Any]:
    summary: dict[str, Any] = {}
    for mode in ("curl", "cli"):
        rows = [r for r in results if r.mode == mode]
        if not rows:
            continue
        n = len(rows)
        summary[mode] = {
            "tasks": n,
            "task_success_rate": round(sum(1 for r in rows if r.success) / n, 3),
            "first_call_success_rate": round(sum(1 for r in rows if r.first_call_success) / n, 3),
            "total_tool_calls": sum(r.tool_calls for r in rows),
            "total_tool_errors": sum(r.tool_errors for r in rows),
            "avg_tokens_input": round(sum(r.tokens_input for r in rows) / n, 1),
            "avg_tokens_output": round(sum(r.tokens_output for r in rows) / n, 1),
            "avg_tokens_total": round(sum(r.tokens_total for r in rows) / n, 1),
            "avg_latency_ms": round(sum(r.latency_ms for r in rows) / n, 1),
        }
    return summary


def main() -> int:
    parser = argparse.ArgumentParser(description="Benchmark opencode-ai: curl vs cli-anything-kusanagi")
    parser.add_argument("--base-url", default=DEFAULT_KUSANAGI_URL)
    parser.add_argument("--model", default=None, help="Optional opencode --model provider/model")
    parser.add_argument("--output", default="benchmark_results.json")
    args = parser.parse_args()

    results: list[RunMetrics] = []
    for task in TASKS:
        for mode in ("curl", "cli"):
            print(f"Running {task['id']} [{mode}]...", flush=True)
            metrics = run_single(task, mode, args.base_url, args.model)
            results.append(metrics)
            print(
                f"  -> ok={metrics.success} first_call_ok={metrics.first_call_success} "
                f"calls={metrics.tool_calls} errs={metrics.tool_errors} "
                f"tokens={metrics.tokens_total} latency={metrics.latency_ms}ms",
                flush=True,
            )

    report = {
        "base_url": args.base_url,
        "model": args.model or "default",
        "summary": summarize(results),
        "runs": [asdict(r) for r in results],
    }
    Path(args.output).write_text(json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"\nSaved benchmark report to {args.output}")
    print(json.dumps(report["summary"], indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
