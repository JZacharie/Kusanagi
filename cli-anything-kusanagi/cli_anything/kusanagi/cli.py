"""Agent-native CLI entry point for Kusanagi (HKUDS/CLI-Anything pattern)."""

from __future__ import annotations

import argparse
import json
import os
import sys
from dataclasses import dataclass, field
from typing import Any, Callable, Sequence

from cli_anything.kusanagi import __version__
from cli_anything.kusanagi.utils.kusanagi_backend import (
    DEFAULT_BASE_URL,
    DEFAULT_TIMEOUT,
    KusanagiClient,
    KusanagiError,
)


@dataclass(frozen=True)
class ArgSpec:
    """Declarative argument specification for a subcommand."""

    flags: tuple[str, ...]
    kwargs: dict[str, Any] = field(default_factory=dict)


@dataclass(frozen=True)
class CommandSpec:
    """Declarative mapping from CLI subcommand to Kusanagi API endpoint."""

    group: str
    name: str
    help_text: str
    endpoint_fn: Callable[[argparse.Namespace], str]
    params_fn: Callable[[argparse.Namespace], dict[str, str | int]] | None = None
    args: tuple[ArgSpec, ...] = ()


COMMAND_SPECS: tuple[CommandSpec, ...] = (
    CommandSpec("health", "check", "Check basic service health (/health)", lambda _: "/health"),
    CommandSpec("health", "doctor", "Run quick diagnostic checks (/api/doctor/quick)", lambda _: "/api/doctor/quick"),
    CommandSpec("system", "info", "List API architecture and endpoints (/api)", lambda _: "/api"),
    CommandSpec("system", "status", "Get Kusanagi system status (/api/system/status)", lambda _: "/api/system/status"),
    CommandSpec("system", "cache", "Get cache hit/miss statistics (/api/cache/stats)", lambda _: "/api/cache/stats"),
    CommandSpec("k8s", "cluster", "Get Kubernetes cluster overview (/api/k8s/cluster)", lambda _: "/api/k8s/cluster"),
    CommandSpec("k8s", "nodes", "List Kubernetes nodes and status (/api/k8s/nodes)", lambda _: "/api/k8s/nodes"),
    CommandSpec(
        "k8s",
        "pods",
        "List Kubernetes pods, optionally filtered by namespace (/api/k8s/pods)",
        lambda _: "/api/k8s/pods",
        params_fn=lambda a: {"namespace": a.namespace} if a.namespace else {},
        args=(ArgSpec(("--namespace", "-n"), {"help": "Filter pods by namespace", "default": None}),),
    ),
    CommandSpec(
        "k8s",
        "pod-logs",
        "Fetch logs for a specific Kubernetes pod (/api/k8s/pods/{ns}/{name}/logs)",
        lambda a: f"/api/k8s/pods/{a.namespace}/{a.name}/logs",
        params_fn=lambda a: {"tail": a.tail} if a.tail is not None else {},
        args=(
            ArgSpec(("namespace",), {"help": "Kubernetes namespace"}),
            ArgSpec(("name",), {"help": "Pod name"}),
            ArgSpec(("--tail",), {"type": int, "default": 100, "help": "Number of log lines (default: 100)"}),
        ),
    ),
    CommandSpec("k8s", "gpu", "Get GPU utilization and status (/api/k8s/gpu)", lambda _: "/api/k8s/gpu"),
    CommandSpec("argocd", "status", "Get ArgoCD applications sync/health status (/api/argocd/status)", lambda _: "/api/argocd/status"),
    CommandSpec("alerts", "list", "List active external/cluster alerts (/api/alerts)", lambda _: "/api/alerts"),
    CommandSpec("security", "summary", "Get Trivy/security summary (/api/security/summary)", lambda _: "/api/security/summary"),
    CommandSpec("cilium", "status", "Get Cilium network/Hubble status (/api/cilium/status)", lambda _: "/api/cilium/status"),
    CommandSpec("storage", "overview", "Get cluster storage overview (/api/storage)", lambda _: "/api/storage"),
)


GROUP_DESCRIPTIONS: dict[str, str] = {
    "health": "Health and quick diagnostic checks",
    "system": "System status, cache stats, and API discovery",
    "k8s": "Kubernetes cluster, nodes, pods, logs, and GPU",
    "argocd": "ArgoCD GitOps application status",
    "alerts": "Cluster and external alerts",
    "security": "Security and Trivy vulnerability summaries",
    "cilium": "Cilium CNI and Hubble observability status",
    "storage": "Cluster storage and volume usage",
}


def _make_global_parent() -> argparse.ArgumentParser:
    parent = argparse.ArgumentParser(add_help=False)
    parent.add_argument(
        "--json",
        action="store_true",
        default=argparse.SUPPRESS,
        help="Emit deterministic JSON envelope to stdout",
    )
    parent.add_argument(
        "--raw",
        action="store_true",
        default=argparse.SUPPRESS,
        help="Emit raw API JSON payload without envelope (implies --json)",
    )
    parent.add_argument(
        "--base-url",
        default=argparse.SUPPRESS,
        help=f"Kusanagi base URL (env: KUSANAGI_URL, default: {DEFAULT_BASE_URL})",
    )
    parent.add_argument(
        "--timeout",
        type=float,
        default=argparse.SUPPRESS,
        help=f"HTTP timeout in seconds (default: {DEFAULT_TIMEOUT})",
    )
    return parent


def build_parser() -> argparse.ArgumentParser:
    """Build the self-descriptive CLI parser."""
    global_parent = _make_global_parent()
    epilog = (
        "Exit codes:\n"
        "  0  Success\n"
        "  2  Invalid CLI arguments\n"
        "  3  Connection / timeout error (KUSANAGI_CONNECTION_ERROR)\n"
        "  4  HTTP 4xx/5xx API error (KUSANAGI_API_ERROR)\n"
        "  5  Invalid JSON response (KUSANAGI_PARSE_ERROR)\n\n"
        "Examples:\n"
        "  cli-anything-kusanagi health check --json\n"
        "  cli-anything-kusanagi k8s pods --namespace kusanagi --json\n"
        "  cli-anything-kusanagi argocd status --json\n"
    )
    parser = argparse.ArgumentParser(
        prog="cli-anything-kusanagi",
        description="Agent-native CLI wrapper for the Kusanagi API (HKUDS/CLI-Anything pattern).",
        epilog=epilog,
        parents=[global_parent],
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")

    group_subparsers = parser.add_subparsers(dest="group", metavar="<group>")
    group_subparsers.required = True

    groups: dict[str, argparse._SubParsersAction[argparse.ArgumentParser]] = {}
    for group_name, desc in GROUP_DESCRIPTIONS.items():
        grp = group_subparsers.add_parser(
            group_name,
            help=desc,
            description=desc,
            parents=[global_parent],
        )
        sub = grp.add_subparsers(dest="command", metavar="<command>")
        sub.required = True
        groups[group_name] = sub

    for spec in COMMAND_SPECS:
        cmd_parser = groups[spec.group].add_parser(
            spec.name,
            help=spec.help_text,
            description=spec.help_text,
            parents=[global_parent],
        )
        for arg in spec.args:
            cmd_parser.add_argument(*arg.flags, **arg.kwargs)
        cmd_parser.set_defaults(_spec=spec)

    return parser


def _format_human(endpoint: str, data: Any) -> str:
    if isinstance(data, dict):
        lines = [f"OK {endpoint}"]
        for k, v in list(data.items())[:12]:
            val_preview = json.dumps(v, ensure_ascii=False)
            if len(val_preview) > 100:
                val_preview = f"{val_preview[:97]}..."
            lines.append(f"  {k}: {val_preview}")
        return "\n".join(lines)
    return json.dumps(data, indent=2, ensure_ascii=False)


def main(argv: Sequence[str] | None = None) -> int:
    """CLI entry point returning explicit exit codes."""
    parser = build_parser()
    args = parser.parse_args(list(argv) if argv is not None else None)

    spec: CommandSpec = args._spec
    use_raw = getattr(args, "raw", False)
    use_json = getattr(args, "json", False) or use_raw
    base_url = getattr(args, "base_url", None) or os.environ.get("KUSANAGI_URL") or DEFAULT_BASE_URL
    timeout = getattr(args, "timeout", DEFAULT_TIMEOUT)

    client = KusanagiClient(base_url=base_url, timeout=timeout)
    endpoint = spec.endpoint_fn(args)
    params = spec.params_fn(args) if spec.params_fn else None

    try:
        status_code, full_endpoint, data = client.get(endpoint, params=params)
    except KusanagiError as exc:
        if use_json:
            print(json.dumps(exc.to_dict(), ensure_ascii=False), file=sys.stderr)
        else:
            print(f"[{exc.code}] {exc.message}", file=sys.stderr)
        return exc.exit_code

    if use_raw:
        print(json.dumps(data, ensure_ascii=False, sort_keys=True))
    elif use_json:
        envelope = {
            "ok": True,
            "endpoint": full_endpoint,
            "status_code": status_code,
            "data": data,
        }
        print(json.dumps(envelope, ensure_ascii=False, sort_keys=True))
    else:
        print(_format_human(full_endpoint, data))

    return 0
