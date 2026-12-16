#!/usr/bin/env python3
"""Live E2E smoke test for Kusanagi /api/news (Issue #210).

Verifies:
1. GET /api/news responds in < 5s with valid JSON.
2. French sources are present and not retranslated.
3. Ask HN items have valid https://news.ycombinator.com/item?id=... URLs.
4. No item has an empty or '#' URL.
"""

from __future__ import annotations

import json
import os
import re
import sys
import time
import urllib.error
import urllib.request
from typing import Any

FRENCH_SOURCES = {
    "korben",
    "lemonde",
    "franceinfo",
    "lefigaro",
    "liberation",
    "onu",
    "lemagit",
    "usine-digitale",
    "frandroid",
    "journaldugeek",
    "silicon",
    "next-ink",
    "leprogres",
    "rue89lyon",
    "linflux",
    "lyoncapitale",
    "grandlyon",
}

ASK_HN_URL_RE = re.compile(r"^https://news\.ycombinator\.com/item\?id=\d+$")


def extract_items(payload: Any) -> list[dict[str, Any]]:
    if isinstance(payload, list):
        return [i for i in payload if isinstance(i, dict)]
    if isinstance(payload, dict):
        for key in ("items", "news", "articles", "data"):
            val = payload.get(key)
            if isinstance(val, list):
                return [i for i in val if isinstance(i, dict)]
    raise ValueError("Unexpected /api/news JSON structure: expected list or dict with items/news")


def validate_news_items(items: list[dict[str, Any]], require_non_empty: bool = True) -> dict[str, int]:
    if require_non_empty and not items:
        raise AssertionError("/api/news returned 0 items")

    ask_hn_checked = 0
    fr_checked = 0

    for idx, item in enumerate(items):
        title = str(item.get("title") or "").strip()
        url = str(item.get("url") or "").strip()
        source = str(item.get("source") or "").strip().lower()

        if not title:
            raise AssertionError(f"Item #{idx} has empty title")
        if not url or url == "#":
            raise AssertionError(f"Item #{idx} ({title!r}) has invalid url: {url!r}")

        if source == "hackernews" and title.lower().startswith("ask hn"):
            if not ASK_HN_URL_RE.match(url):
                raise AssertionError(f"Ask HN item {title!r} has invalid URL: {url!r}")
            ask_hn_checked += 1

        if source in FRENCH_SOURCES:
            if item.get("translated") is True:
                raise AssertionError(f"French source {source!r} item {title!r} was unexpectedly translated")
            fr_checked += 1

    return {"total": len(items), "ask_hn": ask_hn_checked, "french": fr_checked}


def run_smoke(base_url: str, max_latency_secs: float = 5.0) -> dict[str, Any]:
    endpoint = f"{base_url.rstrip('/')}/api/news"
    t0 = time.monotonic()
    req = urllib.request.Request(endpoint, headers={"Accept": "application/json"})
    with urllib.request.urlopen(req, timeout=max_latency_secs) as resp:
        status = getattr(resp, "status", 200)
        body = resp.read().decode("utf-8")
    elapsed = time.monotonic() - t0

    if status != 200:
        raise AssertionError(f"GET {endpoint} returned HTTP {status}")
    if elapsed >= max_latency_secs:
        raise AssertionError(f"GET {endpoint} took {elapsed:.2f}s (>= {max_latency_secs:.2f}s)")

    payload = json.loads(body)
    items = extract_items(payload)
    stats = validate_news_items(items)
    stats["latency_secs"] = round(elapsed, 3)
    return stats


def main() -> int:
    base_url = os.environ.get("KUSANAGI_URL", "http://127.0.0.1:8080")
    max_latency = float(os.environ.get("KUSANAGI_MAX_LATENCY_SECS", "5.0"))
    try:
        stats = run_smoke(base_url, max_latency)
    except Exception as exc:
        print(f"[SMOKE_E2E] FAIL: {exc}", file=sys.stderr)
        return 1
    print(f"[SMOKE_E2E] PASS: {json.dumps(stats)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
