"""Host unit tests for scripts/audit-target-libs.py."""

from __future__ import annotations

from pathlib import Path
import subprocess
import sys
import unittest

ROOT_DIR = Path(__file__).resolve().parent.parent
SCRIPT = ROOT_DIR / "scripts" / "audit-target-libs.py"


class TestAuditTargetLibs(unittest.TestCase):
    def test_help_exits_zero(self) -> None:
        proc = subprocess.run(
            [sys.executable, str(SCRIPT), "--help"],
            cwd=ROOT_DIR,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, msg=proc.stderr)
        self.assertIn("--self-test", proc.stdout)
        self.assertIn("--prefix", proc.stdout)
        self.assertIn("--json", proc.stdout)
        self.assertIn("--md", proc.stdout)

    def test_missing_prefix_fails_closed(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as td:
            proc = subprocess.run(
                [sys.executable, str(SCRIPT), "--prefix", str(Path(td) / "missing")],
                cwd=td,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(proc.returncode, 0)

    def test_builtin_self_test_passes(self) -> None:
        proc = subprocess.run(
            [sys.executable, str(SCRIPT), "--self-test"],
            cwd=ROOT_DIR,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(
            proc.returncode,
            0,
            msg=f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}",
        )
        self.assertIn("[clause12-selftest] PASS", proc.stdout)


if __name__ == "__main__":
    unittest.main()
