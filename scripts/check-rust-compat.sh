#!/usr/bin/env bash
# Check Kusanagi compatibility against:
# 1. crates.io API v1 breaking change (2027-02-01)
# 2. rustup minimum recommended version (1.29.4)
#
# Usage:
#   ./scripts/check-rust-compat.sh [--strict-rustup]

set -euo pipefail

MIN_RUSTUP_VERSION="1.29.4"
STRICT_RUSTUP=false

for arg in "$@"; do
    case "$arg" in
        --strict-rustup)
            STRICT_RUSTUP=true
            ;;
        -h|--help)
            echo "Usage: $0 [--strict-rustup]"
            exit 0
            ;;
        *)
            echo "Unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

FAILURES=0

echo "=== 1. Auditing crates.io API v1 direct calls (2027-02-01 breaking change) ==="
API_MATCHES="$(git grep -n -i -E 'crates\.io/api/v1/crates|/api/v1/crates/' -- \
    ':!docs/RUST-COMPATIBILITY-2026-12.md' \
    ':!scripts/check-rust-compat.sh' \
    ':!tests/test_rust_compat.py' \
    ':!metadata.json' \
    ':!graphify-out' \
    ':!.repowise' || true)"

if [ -n "$API_MATCHES" ]; then
    echo "ERROR: Found direct crates.io API v1 calls (review before 2027-02-01):" >&2
    echo "$API_MATCHES" >&2
    FAILURES=$((FAILURES + 1))
else
    echo "OK: No direct crates.io API v1 calls found."
fi

echo "=== 2. Auditing Cargo dependencies for crates.io REST API clients ==="
CLIENT_MATCHES="$(grep -n -E '^name = "(crates[-_]io|crates_io_api|tame-index|crates-index|cargo-outdated|cargo-deny|cargo-metadata)"' Cargo.lock || true)"
TOML_MATCHES="$(grep -n -i -E '^\s*(crates[-_]io|crates_io_api|tame-index|crates-index|cargo-outdated|cargo-deny|cargo-metadata)\s*=' Cargo.toml || true)"

if [ -n "$CLIENT_MATCHES" ] || [ -n "$TOML_MATCHES" ]; then
    echo "ERROR: Found crates.io API client crate(s); verify 2027-02-01 compatibility:" >&2
    [ -n "$TOML_MATCHES" ] && echo "Cargo.toml: $TOML_MATCHES" >&2
    [ -n "$CLIENT_MATCHES" ] && echo "Cargo.lock: $CLIENT_MATCHES" >&2
    FAILURES=$((FAILURES + 1))
else
    echo "OK: No crates.io REST API client crates found in Cargo.toml/Cargo.lock."
fi

echo "=== 3. Checking rust-toolchain.toml ==="
if [ -f rust-toolchain.toml ]; then
    echo "rust-toolchain.toml: $(grep '^channel' rust-toolchain.toml || echo 'channel not set')"
else
    echo "WARNING: rust-toolchain.toml not found." >&2
fi

echo "=== 4. Checking rustup version (recommended >= ${MIN_RUSTUP_VERSION}) ==="
version_ge() {
    # Returns 0 if $1 >= $2 (semver major.minor.patch)
    printf '%s\n%s\n' "$2" "$1" | sort -V -C
}

if command -v rustup >/dev/null 2>&1; then
    RUSTUP_RAW="$(rustup --version 2>/dev/null | head -n 1 || true)"
    RUSTUP_VER="$(echo "$RUSTUP_RAW" | awk '{print $2}')"
    if [ -n "$RUSTUP_VER" ] && version_ge "$RUSTUP_VER" "$MIN_RUSTUP_VERSION"; then
        echo "OK: $RUSTUP_RAW (>= ${MIN_RUSTUP_VERSION})."
    else
        MSG="rustup ${RUSTUP_VER:-unknown} is older than recommended ${MIN_RUSTUP_VERSION}. Run 'rustup self update'."
        if [ "$STRICT_RUSTUP" = true ]; then
            echo "ERROR: $MSG" >&2
            FAILURES=$((FAILURES + 1))
        else
            echo "WARNING: $MSG" >&2
        fi
    fi
else
    MSG="rustup is not installed in PATH."
    if [ "$STRICT_RUSTUP" = true ]; then
        echo "ERROR: $MSG" >&2
        FAILURES=$((FAILURES + 1))
    else
        echo "WARNING: $MSG" >&2
    fi
fi

if [ "$FAILURES" -gt 0 ]; then
    echo "FAILED: $FAILURES compatibility check(s) failed." >&2
    exit 1
fi

echo "PASS: All Rust compatibility checks passed."
