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

    def test_repo_mode_reuses_cli_util_find_rustc(self) -> None:
        import importlib.util
        import tempfile
        from unittest import mock

        self.assertNotIn("rustc-tricore", SCRIPT.read_text(encoding="utf-8"))
        spec = importlib.util.spec_from_file_location("audit_target_libs_mod", str(SCRIPT))
        assert spec is not None and spec.loader is not None
        mod = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = mod
        try:
            spec.loader.exec_module(mod)
        finally:
            sys.modules.pop(spec.name, None)

        class _StopAfterRustc(RuntimeError):
            pass

        with tempfile.TemporaryDirectory() as td:
            out_dir = Path(td)
            with (
                mock.patch.object(mod.cli_util, "require_tools", return_value=None),
                mock.patch.object(
                    mod.cli_util,
                    "find_rustc",
                    side_effect=_StopAfterRustc("stop"),
                ) as mock_find_rustc,
            ):
                with self.assertRaises(_StopAfterRustc):
                    mod.run_audit(out_dir / "out.json", out_dir / "out.md", prefix=None)
            mock_find_rustc.assert_called_once_with(mod.ROOT_DIR, None, strict_prefix=False)


if __name__ == "__main__":
    unittest.main()
