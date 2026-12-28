#!/usr/bin/env python3
"""Unit tests for scripts/gen-bsp-linker-scripts.py."""

from __future__ import annotations

from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
GEN_SCRIPT = ROOT / "scripts" / "gen-bsp-linker-scripts.py"

GENERATED_SCRIPTS = (
    "bsp/tricore-tc3xx/aurix-tc3xx-illd.ld",
    "bsp/tricore-tc4xx/aurix-tc4dx-illd.ld",
    "bsp/tricore-tc3xx/memory.x",
    "bsp/tricore-tc4xx/memory.x",
    "bsp/rh850-u2x/ram-hil-u2b.x",
    "bsp/rh850-u2x/ram-hil-u2b-std.x",
)


class TestGenBspLinkerScripts(unittest.TestCase):
    def _run_gen(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(GEN_SCRIPT), *args],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=False,
        )

    def test_check_passes_on_clean_repo(self) -> None:
        proc = self._run_gen("--check")
        self.assertEqual(proc.returncode, 0, msg=proc.stderr + proc.stdout)
        self.assertIn("OK: all 6 generated BSP linker scripts match templates.", proc.stdout)

    def test_generated_headers_present(self) -> None:
        for rel in GENERATED_SCRIPTS:
            text = (ROOT / rel).read_text(encoding="utf-8")
            self.assertTrue(
                text.startswith("/* GENERATED FILE -- DO NOT EDIT DIRECTLY."),
                msg=f"{rel}: missing generated-file header comment",
            )
            self.assertIn("Template:   bsp/common/ld/", text, msg=f"{rel}: missing template reference")
            self.assertIn(
                "Regenerate: python3 scripts/gen-bsp-linker-scripts.py",
                text,
                msg=f"{rel}: missing regeneration command",
            )

    def test_check_detects_drift_and_write_mode_restores(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-gen-ld-test-") as td:
            tmp_root = Path(td)
            shutil.copytree(ROOT / "bsp", tmp_root / "bsp")

            # Clean copy passes --check
            clean_proc = self._run_gen("--check", "--root", str(tmp_root))
            self.assertEqual(clean_proc.returncode, 0, msg=clean_proc.stderr + clean_proc.stdout)

            # Manual edit triggers nonzero exit with template + regeneration command
            target = tmp_root / "bsp/rh850-u2x/ram-hil-u2b-std.x"
            orig = target.read_text(encoding="utf-8")
            target.write_text(orig.replace("24K", "32K", 1), encoding="utf-8")

            drift_proc = self._run_gen("--check", "--root", str(tmp_root))
            self.assertNotEqual(drift_proc.returncode, 0)
            self.assertIn("bsp/rh850-u2x/ram-hil-u2b-std.x", drift_proc.stderr)
            self.assertIn("bsp/common/ld/rh850-ram-hil.x.in", drift_proc.stderr)
            self.assertIn("python3 scripts/gen-bsp-linker-scripts.py", drift_proc.stderr)

            # Write mode regenerates deterministically and restores exact match
            write_proc = self._run_gen("--root", str(tmp_root))
            self.assertEqual(write_proc.returncode, 0, msg=write_proc.stderr + write_proc.stdout)
            self.assertEqual(target.read_text(encoding="utf-8"), orig)

            recheck_proc = self._run_gen("--check", "--root", str(tmp_root))
            self.assertEqual(recheck_proc.returncode, 0, msg=recheck_proc.stderr + recheck_proc.stdout)


if __name__ == "__main__":
    unittest.main()
