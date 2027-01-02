#!/usr/bin/env python3
"""Unit tests for scripts/gen-bsp-gdbinit.py."""

from __future__ import annotations

from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
GEN_SCRIPT = ROOT / "scripts" / "gen-bsp-gdbinit.py"

GENERATED_GDBINITS = (
    "bsp/tricore-tc3xx/.gdbinit",
    "bsp/tricore-tc4xx/.gdbinit",
    "bsp/rh850-u2x/.gdbinit",
)


class TestGenBspGdbinit(unittest.TestCase):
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
        self.assertIn("OK: all 3 generated BSP GDB init scripts match templates.", proc.stdout)

    def test_generated_headers_present_and_regular_files(self) -> None:
        for rel in GENERATED_GDBINITS:
            path = ROOT / rel
            self.assertTrue(path.is_file() and not path.is_symlink(), msg=f"{rel}: must be a standalone regular file")
            text = path.read_text(encoding="utf-8")
            self.assertTrue(
                text.startswith("# GENERATED FILE -- DO NOT EDIT DIRECTLY."),
                msg=f"{rel}: missing generated-file header comment",
            )
            self.assertIn(
                "Template:   bsp/common/gdb/bsp_gdbinit.gdb.in",
                text,
                msg=f"{rel}: missing template reference",
            )
            self.assertIn(
                "Parameters: bsp/common/gdb/targets.json",
                text,
                msg=f"{rel}: missing parameters reference",
            )
            self.assertIn(
                "Regenerate: python3 scripts/gen-bsp-gdbinit.py",
                text,
                msg=f"{rel}: missing regeneration command",
            )

    def test_check_detects_drift_and_write_mode_restores(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-gen-gdbinit-test-") as td:
            tmp_root = Path(td)
            shutil.copytree(ROOT / "bsp", tmp_root / "bsp")

            clean_proc = self._run_gen("--check", "--root", str(tmp_root))
            self.assertEqual(clean_proc.returncode, 0, msg=clean_proc.stderr + clean_proc.stdout)

            for rel, old, new in (
                ("bsp/tricore-tc3xx/.gdbinit", "localhost:1234", "localhost:9999"),
                ("bsp/tricore-tc4xx/.gdbinit", "set $rustauto_tc18 = 1", "set $rustauto_tc18 = 0"),
                ("bsp/rh850-u2x/.gdbinit", "break _default_exception_handler", "break _custom_handler"),
            ):
                target = tmp_root / rel
                orig = target.read_text(encoding="utf-8")
                self.assertIn(old, orig, msg=f"{rel}: expected substring {old!r} not found")
                target.write_text(orig.replace(old, new, 1), encoding="utf-8")

                drift_proc = self._run_gen("--check", "--root", str(tmp_root))
                self.assertNotEqual(drift_proc.returncode, 0)
                self.assertIn(rel, drift_proc.stderr)
                self.assertIn("bsp/common/gdb/bsp_gdbinit.gdb.in", drift_proc.stderr)
                self.assertIn("python3 scripts/gen-bsp-gdbinit.py", drift_proc.stderr)

                write_proc = self._run_gen("--root", str(tmp_root))
                self.assertEqual(write_proc.returncode, 0, msg=write_proc.stderr + write_proc.stdout)
                self.assertEqual(target.read_text(encoding="utf-8"), orig)

                recheck_proc = self._run_gen("--check", "--root", str(tmp_root))
                self.assertEqual(recheck_proc.returncode, 0, msg=recheck_proc.stderr + recheck_proc.stdout)

    def test_rendered_gdbinit_commands_and_ordering(self) -> None:
        cases = (
            (
                "bsp/tricore-tc3xx/.gdbinit",
                "localhost:1234",
                "set $rustauto_tc18 = 0",
                False,
                ("break rust_main", "break _halt", "break _default_trap_handler"),
            ),
            (
                "bsp/tricore-tc4xx/.gdbinit",
                "localhost:2331",
                "set $rustauto_tc18 = 1",
                True,
                (
                    "break rust_main",
                    "break _halt",
                    "break _default_trap_handler",
                    "break _default_hv_trap_handler",
                ),
            ),
            (
                "bsp/rh850-u2x/.gdbinit",
                "localhost:2331",
                None,
                True,
                ("break rust_main", "break _halt", "break _default_exception_handler"),
            ),
        )
        for rel, expected_endpoint, expected_tc18, has_mailbox, expected_bps in cases:
            text = (ROOT / rel).read_text(encoding="utf-8")
            self.assertNotIn("{{", text, msg=f"{rel}: unexpanded placeholder found")
            self.assertIn(f"target remote {expected_endpoint}", text)
            self.assertIn(
                f"WARNING: Could not connect to remote GDB server on {expected_endpoint} (",
                text,
            )
            if expected_tc18 is not None:
                self.assertIn(expected_tc18, text)
            else:
                self.assertNotIn("$rustauto_tc18", text)
            if has_mailbox:
                self.assertIn("define rustauto-mailbox", text)
            else:
                self.assertNotIn("define rustauto-mailbox", text)
            for bp in expected_bps:
                self.assertIn(bp, text)

            regs_pos = text.index("define rustauto-regs")
            rtt_pos = text.index("define rustauto-rtt")
            connect_pos = text.index("define rustauto-connect")
            helper_pos = text.index("def _rustauto_find_helper():")
            auto_connect_pos = text.index('gdb.execute("rustauto-connect")')
            self.assertLess(regs_pos, rtt_pos)
            self.assertLess(rtt_pos, connect_pos)
            self.assertLess(connect_pos, helper_pos)
            self.assertLess(helper_pos, auto_connect_pos)


if __name__ == "__main__":
    unittest.main()
