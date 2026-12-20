"""Tests for Rust/crates.io compatibility audit (issue #232)."""

from pathlib import Path
import subprocess
import unittest


REPO_ROOT = Path(__file__).resolve().parent.parent


class RustCompatibilityAuditTests(unittest.TestCase):
    def test_compatibility_doc_exists_and_covers_both_topics(self) -> None:
        doc = REPO_ROOT / "docs" / "RUST-COMPATIBILITY-2026-12.md"
        self.assertTrue(doc.is_file(), f"Missing audit doc: {doc}")
        content = doc.read_text(encoding="utf-8")
        self.assertIn("2027-02-01", content)
        self.assertIn("1.29.4", content)
        self.assertIn("index.crates.io", content)
        self.assertIn("rust-toolchain.toml", content)

    def test_check_script_passes(self) -> None:
        script = REPO_ROOT / "scripts" / "check-rust-compat.sh"
        self.assertTrue(script.is_file(), f"Missing script: {script}")
        result = subprocess.run(
            ["bash", str(script)],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(
            result.returncode,
            0,
            f"check-rust-compat.sh failed:\nSTDOUT:\n{result.stdout}\nSTDERR:\n{result.stderr}",
        )
        self.assertIn("OK: No direct crates.io API v1 calls found.", result.stdout)
        self.assertIn("OK: No crates.io REST API client crates found", result.stdout)

    def test_no_direct_crates_io_api_v1_in_cargo_manifest_or_src(self) -> None:
        for rel in ("Cargo.toml", "src", ".github/workflows"):
            target = REPO_ROOT / rel
            result = subprocess.run(
                ["git", "grep", "-n", "-i", "crates.io/api/v1/crates", "--", str(target)],
                cwd=REPO_ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(
                result.returncode,
                1,
                f"Unexpected crates.io API v1 reference in {rel}:\n{result.stdout}",
            )


if __name__ == "__main__":
    unittest.main()
