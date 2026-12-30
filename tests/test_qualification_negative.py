"""Host unit tests for scripts/test-qualification-negative.py."""

from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT_DIR = Path(__file__).resolve().parent.parent
SCRIPT = ROOT_DIR / "scripts" / "test-qualification-negative.py"


class TestQualificationNegative(unittest.TestCase):
    def test_host_only_negative_suite_and_json_report(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            report_path = Path(td) / "neg-report.json"
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--host-only",
                    "--json",
                    str(report_path),
                ],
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
            self.assertTrue(report_path.is_file())
            doc = json.loads(report_path.read_text(encoding="utf-8"))
            self.assertEqual(doc["schema_version"], "1.0")
            self.assertEqual(doc["mode"], "host-only")
            self.assertEqual(doc["verdict"], "PASS")
            self.assertEqual(doc["failed"], 0)
            self.assertGreaterEqual(doc["total"], 28)
            ids = {case["case_id"] for case in doc["cases"]}
            for required in (
                "NEG-SC-01",
                "NEG-SC-02",
                "NEG-SC-03",
                "NEG-SC-04",
                "NEG-SC-05A",
                "NEG-SC-05B",
                "NEG-SC-05C",
                "NEG-SC-06A",
                "NEG-SC-06B",
                "NEG-SC-07",
                "NEG-SC-08",
                "NEG-SC-09",
                "NEG-SC-10",
                "NEG-SC-11",
                "NEG-SC-12",
                "NEG-SC-13",
                "NEG-SC-14",
                "NEG-SC-15",
                "NEG-SC-16",
                "NEG-SA-01",
                "NEG-SA-02",
                "NEG-SA-03",
                "NEG-SA-04",
                "NEG-COV-01",
                "NEG-COV-02",
                "NEG-COV-03",
                "NEG-COV-04",
                "NEG-COV-05",
            ):
                self.assertIn(required, ids)

            # Verify --jobs 1 matches default parallel execution identically.
            serial_report = Path(td) / "neg-report-serial.json"
            proc_serial = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--host-only",
                    "--jobs",
                    "1",
                    "--json",
                    str(serial_report),
                ],
                cwd=ROOT_DIR,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc_serial.returncode, 0, msg=proc_serial.stderr)
            serial_doc = json.loads(serial_report.read_text(encoding="utf-8"))
            self.assertEqual(
                [(c["case_id"], c["passed"], c["returncode"]) for c in doc["cases"]],
                [(c["case_id"], c["passed"], c["returncode"]) for c in serial_doc["cases"]],
            )
            self.assertEqual(doc["verdict"], serial_doc["verdict"])


if __name__ == "__main__":
    unittest.main()
