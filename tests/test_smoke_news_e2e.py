"""Unit tests for scripts/smoke_news_e2e.py (Issue #210)."""

from __future__ import annotations

import json
import sys
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "scripts"))
import smoke_news_e2e  # noqa: E402


def _serve_once(payload: object, status: int = 200):
    body = json.dumps(payload).encode("utf-8")

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):  # noqa: N802
            if self.path != "/api/news":
                self.send_response(404)
                self.end_headers()
                return
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, format, *args):  # noqa: A002
            pass

    srv = HTTPServer(("127.0.0.1", 0), Handler)
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    return srv


def test_smoke_passes_on_valid_news_payload() -> None:
    payload = {
        "items": [
            {
                "title": "Ask HN: Best Rust async tips?",
                "source": "hackernews",
                "url": "https://news.ycombinator.com/item?id=12345",
            },
            {
                "title": "Actualité Linux francophone",
                "source": "korben",
                "url": "https://korben.info/linux-news.html",
            },
        ]
    }
    srv = _serve_once(payload)
    try:
        stats = smoke_news_e2e.run_smoke(f"http://127.0.0.1:{srv.server_address[1]}", max_latency_secs=5.0)
        assert stats["total"] == 2
        assert stats["ask_hn"] == 1
        assert stats["french"] == 1
        assert stats["latency_secs"] < 5.0
    finally:
        srv.shutdown()


def test_smoke_rejects_invalid_ask_hn_url_and_hash_href() -> None:
    with pytest.raises(AssertionError, match="Ask HN"):
        smoke_news_e2e.validate_news_items(
            [{"title": "Ask HN: Missing item link", "source": "hackernews", "url": "https://example.com"}]
        )

    with pytest.raises(AssertionError, match="invalid url"):
        smoke_news_e2e.validate_news_items(
            [{"title": "Broken card", "source": "cncf", "url": "#"}]
        )
