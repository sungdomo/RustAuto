"""Host unit tests for scripts/verify-traceability.py."""

from __future__ import annotations

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT_DIR = Path(__file__).resolve().parent.parent
SCRIPT = ROOT_DIR / "scripts" / "verify-traceability.py"


class TestTraceability(unittest.TestCase):
    def test_help_and_self_test(self) -> None:
        help_proc = subprocess.run(
            [sys.executable, str(SCRIPT), "--help"],
            cwd=ROOT_DIR,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(help_proc.returncode, 0, msg=help_proc.stderr)
        self.assertIn("--self-test", help_proc.stdout)
        self.assertIn("--prefix", help_proc.stdout)
        self.assertIn("--tqr", help_proc.stdout)
        self.assertIn("--fls-report", help_proc.stdout)

        st_proc = subprocess.run(
            [sys.executable, str(SCRIPT), "--self-test"],
            cwd=ROOT_DIR,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(
            st_proc.returncode,
            0,
            msg=f"STDOUT:\n{st_proc.stdout}\nSTDERR:\n{st_proc.stderr}",
        )
        self.assertIn("[traceability-selftest] PASS", st_proc.stdout)

    def test_live_traceability_validates(self) -> None:
        proc = subprocess.run(
            [sys.executable, str(SCRIPT)],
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

    def test_installed_prefix_mode_outside_repo(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "installed"
            (prefix / "scripts").mkdir(parents=True)
            shutil.copy2(SCRIPT, prefix / "scripts" / "verify-traceability.py")
            shutil.copy2(ROOT_DIR / "scripts" / "cli_util.py", prefix / "scripts" / "cli_util.py")
            shutil.copytree(
                ROOT_DIR / "qualification",
                prefix / "share" / "rustauto" / "qualification",
            )
            val_dst = prefix / "share" / "rustauto" / "validation"
            val_dst.mkdir(parents=True, exist_ok=True)
            for val_name in (
                "val_fls_suite.rs",
                "val_fls_panic_abort.rs",
                "val_fls_stack_canary.rs",
                "val_compiler_builtins.rs",
                "val_core_alloc_suite.rs",
                "nostd_test_harness.rs",
            ):
                shutil.copy2(ROOT_DIR / "tests" / "validation" / val_name, val_dst / val_name)

            tqr_ok = root / "TQR.json"
            tqr_ok.write_text(
                json.dumps(
                    {
                        "verdict": "PASS",
                        "gates": [
                            {"id": "QKIT-BIN-INVENTORY", "status": "PASS"},
                            {"id": "QKIT-REPRO-COMPILE", "status": "PASS"},
                            {"id": "QKIT-SAFETY-CHECK", "status": "PASS"},
                            {"id": "QKIT-SELF-TEST", "status": "PASS"},
                        ],
                    }
                ),
                encoding="utf-8",
            )
            fls_clauses = [
                {"id": cid}
                for cid in (
                    "FLS-04.02",
                    "FLS-04.03",
                    "FLS-05.03",
                    "FLS-06.05",
                    "FLS-07.03",
                    "FLS-15.16",
                    "FLS-15.14",
                    "FLS-21.03",
                )
            ]
            fls_ok = root / "fls_ok.json"
            fls_ok.write_text(
                json.dumps({"verdict": "PASS", "failed": 0, "fls_clauses": fls_clauses}),
                encoding="utf-8",
            )

            proc_ok = subprocess.run(
                [
                    sys.executable,
                    str(prefix / "scripts" / "verify-traceability.py"),
                    "--prefix",
                    str(prefix),
                    "--tqr",
                    str(tqr_ok),
                    "--fls-report",
                    str(fls_ok),
                ],
                cwd=root,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(
                proc_ok.returncode,
                0,
                msg=f"STDOUT:\n{proc_ok.stdout}\nSTDERR:\n{proc_ok.stderr}",
            )

            fls_bad = root / "fls_bad.json"
            fls_bad.write_text(
                json.dumps({"verdict": "FAIL", "failed": 1, "fls_clauses": fls_clauses}),
                encoding="utf-8",
            )
            proc_bad = subprocess.run(
                [
                    sys.executable,
                    str(prefix / "scripts" / "verify-traceability.py"),
                    "--prefix",
                    str(prefix),
                    "--tqr",
                    str(tqr_ok),
                    "--fls-report",
                    str(fls_bad),
                ],
                cwd=root,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(proc_bad.returncode, 0)


if __name__ == "__main__":
    unittest.main()
