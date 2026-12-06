"""HTTP backend client for the Kusanagi API."""

from __future__ import annotations

import json
import os
import urllib.error
import urllib.parse
import urllib.request
from typing import Any

DEFAULT_BASE_URL = "http://kusanagi.kusanagi.svc.cluster.local"
DEFAULT_TIMEOUT = 10.0


class KusanagiError(Exception):
    """Base error for Kusanagi CLI operations with explicit exit codes."""

    exit_code: int = 1
    code: str = "KUSANAGI_ERROR"

    def __init__(self, message: str, details: Any = None) -> None:
        super().__init__(message)
        self.message = message
        self.details = details

    def to_dict(self) -> dict[str, Any]:
        payload: dict[str, Any] = {
            "ok": False,
            "error": {
                "code": self.code,
                "message": self.message,
            },
        }
        if self.details is not None:
            payload["error"]["details"] = self.details
        return payload


class KusanagiConnectionError(KusanagiError):
    """Raised on network, DNS, or timeout failures."""

    exit_code = 3
    code = "KUSANAGI_CONNECTION_ERROR"


class KusanagiApiError(KusanagiError):
    """Raised when Kusanagi returns a non-2xx HTTP status."""

    exit_code = 4
    code = "KUSANAGI_API_ERROR"

    def __init__(self, status_code: int, message: str, details: Any = None) -> None:
        super().__init__(message, details=details)
        self.status_code = status_code

    def to_dict(self) -> dict[str, Any]:
        payload = super().to_dict()
        payload["error"]["status_code"] = self.status_code
        return payload


class KusanagiParseError(KusanagiError):
    """Raised when the Kusanagi response body is not valid JSON."""

    exit_code = 5
    code = "KUSANAGI_PARSE_ERROR"


class KusanagiClient:
    """Zero-dependency HTTP client for Kusanagi REST endpoints."""

    def __init__(
        self,
        base_url: str | None = None,
        timeout: float = DEFAULT_TIMEOUT,
    ) -> None:
        raw_url = base_url or os.environ.get("KUSANAGI_URL") or DEFAULT_BASE_URL
        self.base_url = raw_url.rstrip("/")
        self.timeout = timeout

    def get(
        self,
        endpoint: str,
        params: dict[str, str | int] | None = None,
    ) -> tuple[int, str, Any]:
        """Execute a GET request and return (status_code, endpoint_with_query, parsed_json)."""
        clean_params = {k: str(v) for k, v in (params or {}).items() if v is not None}
        query = f"?{urllib.parse.urlencode(clean_params)}" if clean_params else ""
        full_endpoint = f"{endpoint}{query}"
        url = f"{self.base_url}{full_endpoint}"
        req = urllib.request.Request(
            url,
            method="GET",
            headers={"Accept": "application/json", "User-Agent": "cli-anything-kusanagi/0.1.0"},
        )
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as resp:
                status = resp.getcode()
                raw_body = resp.read().decode("utf-8", errors="replace")
        except urllib.error.HTTPError as exc:
            err_body = exc.read().decode("utf-8", errors="replace") if exc.fp else ""
            details: Any = err_body
            try:
                details = json.loads(err_body)
            except json.JSONDecodeError:
                pass
            raise KusanagiApiError(
                status_code=exc.code,
                message=f"HTTP {exc.code} returned by {full_endpoint}",
                details=details,
            ) from exc
        except (urllib.error.URLError, TimeoutError, OSError) as exc:
            raise KusanagiConnectionError(
                message=f"Failed to reach {url}: {exc}",
                details={"url": url},
            ) from exc

        try:
            data = json.loads(raw_body)
        except json.JSONDecodeError as exc:
            raise KusanagiParseError(
                message=f"Invalid JSON from {full_endpoint}: {exc}",
                details={"raw_preview": raw_body[:200]},
            ) from exc

        return status, full_endpoint, data
