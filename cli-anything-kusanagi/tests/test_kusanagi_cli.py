"""Unit and integration tests for cli-anything-kusanagi."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from typing import Any

PACKAGE_ROOT = Path(__file__).resolve().parent.parent


class _MockKusanagiHandler(BaseHTTPRequestHandler):
    """Minimal HTTP handler mimicking Kusanagi API endpoints."""

    routes: dict[str, tuple[int, Any]] = {
        "/health": (200, {"status": "healthy", "version": "0.3.0"}),
        "/api": (200, {"architecture": "axum-migration", "endpoints": {"core": ["GET /health"]}}),
        "/api/doctor/quick": (200, {"status": "ok", "checks": 5}),
        "/api/system/status": (200, {"uptime_secs": 1200, "memory_mb": 128}),
        "/api/cache/stats": (200, {"hits": 42, "misses": 3}),
        "/api/k8s/cluster": (200, {"nodes": 3, "pods": 45}),
        "/api/k8s/nodes": (200, {"items": [{"name": "jo3", "ready": True}]}),
        "/api/k8s/pods": (200, {"items": [{"name": "kusanagi-0", "namespace": "kusanagi"}]}),
        "/api/k8s/pods?namespace=amaraki-qa": (
            200,
            {"items": [{"name": "qa-pod", "namespace": "amaraki-qa"}]},
        ),
        "/api/k8s/pods/amaraki-qa/qa-pod/logs?tail=50": (
            200,
            {"namespace": "amaraki-qa", "pod": "qa-pod", "logs": "ready\n"},
        ),
        "/api/k8s/gpu": (200, {"gpus": [{"name": "RTX 4090", "utilization": 12}]}),
        "/api/argocd/status": (200, {"apps": [{"name": "kusanagi", "health": "Healthy"}]}),
        "/api/alerts": (200, {"alerts": [], "count": 0}),
        "/api/security/summary": (200, {"critical": 0, "high": 1}),
        "/api/cilium/status": (200, {"healthy": True, "nodes": 3}),
        "/api/storage": (200, {"volumes": [{"name": "data", "used_pct": 40}]}),
        "/api/error-500": (500, {"error": "internal server error"}),
        "/api/invalid-json": (200, "not-valid-json{{{"),
    }

    def do_GET(self) -> None:  # noqa: N802
        if self.path in self.routes:
            code, payload = self.routes[self.path]
            body = payload.encode("utf-8") if isinstance(payload, str) else json.dumps(payload).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return

        body = json.dumps({"error": "not found", "path": self.path}).encode("utf-8")
        self.send_response(404)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, format: str, *args: object) -> None:  # noqa: A002
        return


class TestCliAnythingKusanagi(unittest.TestCase):
    """Test suite for CLI-Anything Kusanagi wrapper."""

    server: HTTPServer
    thread: threading.Thread
    base_url: str

    @classmethod
    def setUpClass(cls) -> None:
        cls.server = HTTPServer(("127.0.0.1", 0), _MockKusanagiHandler)
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()
        host, port = cls.server.server_address
        cls.base_url = f"http://{host}:{port}"

    @classmethod
    def tearDownClass(cls) -> None:
        cls.server.shutdown()
        cls.server.server_close()

    def _run_cli(self, *args: str, env_override: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
        env = os.environ.copy()
        env["PYTHONPATH"] = str(PACKAGE_ROOT)
        env["KUSANAGI_URL"] = self.base_url
        if env_override:
            env.update(env_override)
        return subprocess.run(
            [sys.executable, "-m", "cli_anything.kusanagi", *args],
            capture_output=True,
            text=True,
            env=env,
            timeout=10,
        )

    def test_help_is_self_descriptive(self) -> None:
        res = self._run_cli("--help")
        self.assertEqual(res.returncode, 0)
        for keyword in ("health", "system", "k8s", "argocd", "alerts", "security", "cilium", "storage", "--json"):
            self.assertIn(keyword, res.stdout)

    def test_health_returns_deterministic_json(self) -> None:
        res = self._run_cli("health", "check", "--json")
        self.assertEqual(res.returncode, 0, msg=res.stderr)
        payload = json.loads(res.stdout)
        self.assertTrue(payload["ok"])
        self.assertEqual(payload["status_code"], 200)
        self.assertEqual(payload["endpoint"], "/health")
        self.assertEqual(payload["data"]["status"], "healthy")

    def test_json_flag_works_before_or_after_subcommand(self) -> None:
        res_before = self._run_cli("--json", "system", "status")
        res_after = self._run_cli("system", "status", "--json")
        self.assertEqual(res_before.returncode, 0, msg=res_before.stderr)
        self.assertEqual(res_after.returncode, 0, msg=res_after.stderr)
        self.assertEqual(json.loads(res_before.stdout), json.loads(res_after.stdout))

    def test_k8s_pods_with_namespace_filter(self) -> None:
        res = self._run_cli("k8s", "pods", "--namespace", "amaraki-qa", "--json")
        self.assertEqual(res.returncode, 0, msg=res.stderr)
        payload = json.loads(res.stdout)
        self.assertEqual(payload["data"]["items"][0]["namespace"], "amaraki-qa")

    def test_k8s_pod_logs_with_tail(self) -> None:
        res = self._run_cli("k8s", "pod-logs", "amaraki-qa", "qa-pod", "--tail", "50", "--json")
        self.assertEqual(res.returncode, 0, msg=res.stderr)
        payload = json.loads(res.stdout)
        self.assertEqual(payload["data"]["pod"], "qa-pod")

    def test_all_domain_commands_succeed(self) -> None:
        commands = [
            ("health", "doctor"),
            ("system", "info"),
            ("system", "cache"),
            ("k8s", "cluster"),
            ("k8s", "nodes"),
            ("k8s", "gpu"),
            ("argocd", "status"),
            ("alerts", "list"),
            ("security", "summary"),
            ("cilium", "status"),
            ("storage", "overview"),
        ]
        for cmd in commands:
            with self.subTest(cmd=cmd):
                res = self._run_cli(*cmd, "--json")
                self.assertEqual(res.returncode, 0, msg=f"{cmd} failed: {res.stderr}")
                payload = json.loads(res.stdout)
                self.assertTrue(payload["ok"])

    def test_connection_error_returns_exit_code_3(self) -> None:
        res = self._run_cli("health", "check", "--base-url", "http://127.0.0.1:1", "--timeout", "1", "--json")
        self.assertEqual(res.returncode, 3)
        err = json.loads(res.stderr)
        self.assertFalse(err["ok"])
        self.assertEqual(err["error"]["code"], "KUSANAGI_CONNECTION_ERROR")

    def test_http_error_returns_exit_code_4(self) -> None:
        from cli_anything.kusanagi.utils.kusanagi_backend import KusanagiClient, KusanagiApiError

        client = KusanagiClient(base_url=self.base_url, timeout=2.0)
        with self.assertRaises(KusanagiApiError) as ctx:
            client.get("/api/error-500")
        self.assertEqual(ctx.exception.status_code, 500)
        self.assertEqual(ctx.exception.exit_code, 4)

    def test_invalid_json_returns_exit_code_5(self) -> None:
        from cli_anything.kusanagi.utils.kusanagi_backend import KusanagiClient, KusanagiParseError

        client = KusanagiClient(base_url=self.base_url, timeout=2.0)
        with self.assertRaises(KusanagiParseError) as ctx:
            client.get("/api/invalid-json")
        self.assertEqual(ctx.exception.exit_code, 5)

    def test_invalid_arguments_return_exit_code_2(self) -> None:
        res = self._run_cli("k8s", "unknown-subcmd")
        self.assertEqual(res.returncode, 2)


if __name__ == "__main__":
    unittest.main()
