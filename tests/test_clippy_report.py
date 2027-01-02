#!/usr/bin/env python3
"""Unit, integration, and negative tests for scripts/clippy-report.py."""

from __future__ import annotations

import contextlib
import csv
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

ROOT_DIR = Path(__file__).resolve().parent.parent
CLIPPY_SCRIPT = ROOT_DIR / "scripts" / "clippy-report.py"
CLANG_TIDY_SCRIPT = ROOT_DIR / "scripts" / "clang-tidy-report.py"
TAXONOMY_PATH = ROOT_DIR / "qualification" / "clippy" / "rule-taxonomies.json"
SUPPRESSIONS_PATH = ROOT_DIR / "qualification" / "clippy" / "nostd-automotive.suppressions.json"
NOSTD_DEMO_TOML = ROOT_DIR / "examples" / "cargo-nostd-demo" / "Cargo.toml"


def _load_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


CR = _load_module("clippy_report", CLIPPY_SCRIPT)
CTR = _load_module("clang_tidy_report_for_parity", CLANG_TIDY_SCRIPT)


def _write_mock_cargo(path: Path) -> None:
    script = """#!/usr/bin/env python3
import json
import os
import sys

args = sys.argv[1:]
log_path = os.environ.get("MOCK_CARGO_LOG")
if log_path:
    with open(log_path, "a", encoding="utf-8") as fh:
        fh.write(" ".join(args) + "\\n")

mode = os.environ.get("MOCK_CARGO_MODE", "clean")
if mode == "compile-error":
    print(json.dumps({
        "reason": "compiler-message",
        "message": {
            "rendered": "error[E0308]: mismatched types\\n",
            "message": "mismatched types",
            "code": {"code": "E0308"},
            "level": "error",
            "spans": [{"file_name": "src/main.rs", "line_start": 3, "column_start": 10, "is_primary": True}],
        },
    }))
    sys.exit(101)

if mode == "lint-fail":
    print(json.dumps({
        "reason": "compiler-message",
        "message": {
            "rendered": "error: used `unwrap()` on an `Option` value\\n",
            "message": "used `unwrap()` on an `Option` value",
            "code": {"code": "clippy::unwrap_used"},
            "level": "error",
            "spans": [{"file_name": "src/main.rs", "line_start": 14, "column_start": 9, "is_primary": True}],
        },
    }))
    sys.exit(101)

if mode == "tool-crash":
    print("error: target spec not found", file=sys.stderr)
    sys.exit(101)

if mode == "warning":
    print(json.dumps({
        "reason": "compiler-message",
        "message": {
            "rendered": "warning: casting `f32` to `u32` may truncate\\n",
            "message": "casting `f32` to `u32` may truncate",
            "code": {"code": "clippy::cast_possible_truncation"},
            "level": "warning",
            "spans": [{"file_name": "src/main.rs", "line_start": 45, "column_start": 14, "is_primary": True}],
        },
    }))
    sys.exit(0)

if mode == "unfulfilled-expect":
    print(json.dumps({
        "reason": "compiler-message",
        "message": {
            "rendered": "warning: this lint expectation is unfulfilled\\n",
            "message": "this lint expectation is unfulfilled",
            "code": {"code": "unfulfilled_lint_expectations"},
            "level": "warning",
            "spans": [{"file_name": "src/lib.rs", "line_start": 1, "column_start": 1, "is_primary": True}],
        },
    }))
    sys.exit(0)

if mode == "warning-crash":
    print(json.dumps({
        "reason": "compiler-message",
        "message": {
            "rendered": "warning: casting `f32` to `u32` may truncate\\n",
            "message": "casting `f32` to `u32` may truncate",
            "code": {"code": "clippy::cast_possible_truncation"},
            "level": "warning",
            "spans": [{"file_name": "src/main.rs", "line_start": 45, "column_start": 14, "is_primary": True}],
        },
    }))
    print("error: internal compiler crash after warning", file=sys.stderr)
    sys.exit(101)

print(json.dumps({"reason": "build-finished", "success": True}))
sys.exit(0)
"""
    path.write_text(script, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def _has_working_cargo_clippy() -> bool:
    if not shutil.which("cargo"):
        return False
    try:
        proc = subprocess.run(
            ["cargo", "clippy", "--version"],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError:
        return False
    return proc.returncode == 0


class TestClippyReport(unittest.TestCase):
    def _run_cli(
        self,
        cli_args: list[str],
        env_overrides: dict[str, str] | None = None,
    ) -> subprocess.CompletedProcess[str]:
        env = os.environ.copy()
        if env_overrides:
            env.update(env_overrides)
        return subprocess.run(
            [sys.executable, str(CLIPPY_SCRIPT), *cli_args],
            text=True,
            capture_output=True,
            check=False,
            env=env,
        )

    def test_self_test_passes_offline(self) -> None:
        res = self._run_cli(["--self-test"])
        self.assertEqual(res.returncode, 0, msg=res.stderr)
        self.assertIn("clippy-report.py self-test PASSED.", res.stdout)

    def test_explicit_missing_and_invalid_catalogs_fail_closed(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)
            bad_json = tmp / "bad.json"
            bad_json.write_text("{invalid json", encoding="utf-8")
            missing = tmp / "nonexistent.json"
            mat_json = tmp / "matrix.json"
            dev_json = tmp / "deviations.json"

            with self.assertRaises(FileNotFoundError):
                CR.load_taxonomy_catalog(missing)
            with self.assertRaises(ValueError):
                CR.load_taxonomy_catalog(bad_json)
            with self.assertRaises(FileNotFoundError):
                CR.load_suppression_manifest(missing)
            with self.assertRaises(ValueError):
                CR.load_suppression_manifest(bad_json)

            res_tax = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(NOSTD_DEMO_TOML),
                    "--taxonomy",
                    str(missing),
                    "--compliance-matrix",
                    str(mat_json),
                    "--deviation-register",
                    str(dev_json),
                ]
            )
            self.assertEqual(res_tax.returncode, 2)
            self.assertFalse(mat_json.exists())
            self.assertFalse(dev_json.exists())

            res_supp = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(NOSTD_DEMO_TOML),
                    "--suppressions",
                    str(bad_json),
                    "--compliance-matrix",
                    str(mat_json),
                ]
            )
            self.assertEqual(res_supp.returncode, 2)
            self.assertFalse(mat_json.exists())

    def test_fail_closed_matrix_zero_false_pass(self) -> None:
        catalog = CR.load_taxonomy_catalog(TAXONOMY_PATH)
        manifest = CR.load_suppression_manifest(SUPPRESSIONS_PATH)

        # With zero enabled lints, NO rule may report pass.
        matrix_empty = CR.build_compliance_matrix(
            [],
            catalog,
            suppression_manifest=manifest,
            enabled_checks=set(),
        )
        self.assertEqual(matrix_empty["summary"]["pass"], 0)
        self.assertGreater(matrix_empty["summary"]["not_checked"], 0)
        self.assertGreater(matrix_empty["summary"]["external_analyzer_required"], 0)
        self.assertGreater(matrix_empty["summary"]["manual_review_required"], 0)

        # Compiler error forces analysis_error on all enforced rules, zero pass.
        err_records = [
            {
                "file": "src/main.rs",
                "line": 5,
                "col": 1,
                "level": "error",
                "message": "mismatched types",
                "rule_id": "E0308",
            }
        ]
        matrix_err = CR.build_compliance_matrix(
            err_records,
            catalog,
            suppression_manifest=manifest,
            enabled_checks={"clippy::panic", "unused_must_use"},
        )
        self.assertTrue(matrix_err["analysis_error"])
        self.assertEqual(matrix_err["summary"]["pass"], 0)
        self.assertGreater(matrix_err["summary"]["analysis_error"], 0)

    def test_compiler_error_and_tool_crash_refuse_matrix_export(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)
            for mode in ("compile-error", "tool-crash"):
                mat_json = tmp / f"matrix-{mode}.json"
                dev_json = tmp / f"dev-{mode}.json"
                sarif_json = tmp / f"out-{mode}.sarif"
                res = self._run_cli(
                    [
                        "--cargo",
                        str(mock_cargo),
                        "--manifest-path",
                        str(NOSTD_DEMO_TOML),
                        "--sarif",
                        str(sarif_json),
                        "--compliance-matrix",
                        str(mat_json),
                        "--deviation-register",
                        str(dev_json),
                    ],
                    env_overrides={"MOCK_CARGO_MODE": mode},
                )
                self.assertEqual(res.returncode, 101)
                self.assertTrue(sarif_json.is_file())
                self.assertFalse(mat_json.exists())
                self.assertFalse(dev_json.exists())

    def test_rust_inline_suppression_scanner_edge_cases(self) -> None:
        src = "\n".join(
            [
                'const A: &str = "#[allow(clippy::unwrap_used)]";',
                'const B: &str = r##"#[expect(clippy::panic)]"##;',
                "// #[allow(clippy::expect_used)]",
                "/* nested /* #[allow(clippy::todo)] */ comment */",
                "fn with_lifetime<'a>(x: &'a u8, c: char) -> &'a u8 { let _ = 'z'; let _ = '\\''; x }",
                "#![allow(clippy::large_stack_arrays, reason = \"DMA buffer sized to 4 KiB\")]",
                "#[expect(",
                "    clippy::cast_possible_truncation,",
                "    clippy::cast_sign_loss,",
                ")] // bounded 0..=100 sensor value",
                "fn sensor() {}",
                "#[allow(clippy::unwrap_used)] // ---",
                "fn punctuation_only_rationale() {}",
                '#[allow(clippy::expect_used, reason = "")]',
                "fn empty_reason() {}",
                "#[cfg_attr(not(test), allow(clippy::indexing_slicing))] /* static table len verified */",
                "fn cfg_attr_ok() {}",
            ]
        )
        entries = CR.scan_rust_suppressions_text(src, "src/edge.rs")
        self.assertEqual(len(entries), 5)

        by_line = {e["line"]: e for e in entries}
        self.assertEqual(by_line[6]["directive"], "#![allow]")
        self.assertTrue(by_line[6]["has_rationale"])
        self.assertIn("DMA buffer", str(by_line[6]["rationale"]))

        self.assertEqual(by_line[7]["directive"], "#[expect]")
        self.assertEqual(by_line[7]["end_line"], 10)
        self.assertEqual(by_line[7]["checks"], ["clippy::cast_possible_truncation", "clippy::cast_sign_loss"])
        self.assertTrue(by_line[7]["has_rationale"])

        self.assertFalse(by_line[12]["has_rationale"])
        self.assertFalse(by_line[14]["has_rationale"])

        self.assertTrue(by_line[16]["has_rationale"])
        self.assertEqual(by_line[16]["checks"], ["clippy::indexing_slicing"])

    def test_strict_deviations_fail_then_pass_with_reason_or_comment(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)
            crate_dir = tmp / "strict_crate"
            (crate_dir / "src").mkdir(parents=True)
            manifest = crate_dir / "Cargo.toml"
            manifest.write_text(
                '[package]\nname = "strict_crate"\nversion = "0.1.0"\nedition = "2024"\n\n'
                '[lints.clippy]\nunwrap_used = "deny"\n',
                encoding="utf-8",
            )
            src_rs = crate_dir / "src" / "lib.rs"

            # 1. Undocumented #[allow(dead_code)] -> exit 1 with file:line.
            src_rs.write_text("#[allow(dead_code)]\npub fn f(v: u32) -> u32 { v }\n", encoding="utf-8")
            res_fail = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res_fail.returncode, 1)
            self.assertIn("src/lib.rs:1:", res_fail.stderr)

            # 2. Adding substantive reason = "..." on Required lint -> exit 0.
            src_rs.write_text(
                '#[allow(dead_code, reason = "precondition checked by caller")]\n'
                "pub fn f(v: u32) -> u32 { v }\n",
                encoding="utf-8",
            )
            res_reason = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res_reason.returncode, 0, msg=res_reason.stderr)

            # 3. Adding trailing inline rationale comment on Required lint -> exit 0.
            src_rs.write_text(
                "#[allow(dead_code)] // precondition checked by caller\n"
                "pub fn f(v: u32) -> u32 { v }\n",
                encoding="utf-8",
            )
            res_comment = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res_comment.returncode, 0, msg=res_comment.stderr)

    def test_nostd_demo_tricore_and_rh850_reports_and_determinism(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)

            for target in ("tricore-tc18-unknown-none-eabi", "rh850-g4mh-unknown-none-eabi"):
                log_file = tmp / f"cargo-{target}.log"
                sarif_a = tmp / f"{target}-a.sarif"
                sarif_b = tmp / f"{target}-b.sarif"
                mat_a = tmp / f"{target}-a.json"
                mat_b = tmp / f"{target}-b.json"
                md_out = tmp / f"{target}.md"
                csv_out = tmp / f"{target}.csv"
                dev_out = tmp / f"{target}-dev.json"
                txt_out = tmp / f"{target}.txt"

                for sarif_p, mat_p in ((sarif_a, mat_a), (sarif_b, mat_b)):
                    res = self._run_cli(
                        [
                            "--cargo",
                            str(mock_cargo),
                            "--manifest-path",
                            str(NOSTD_DEMO_TOML),
                            "--target",
                            target,
                            "--offline",
                            "--text",
                            str(txt_out),
                            "--sarif",
                            str(sarif_p),
                            "--compliance-matrix",
                            str(mat_p),
                            "--compliance-matrix-md",
                            str(md_out),
                            "--compliance-matrix-csv",
                            str(csv_out),
                            "--deviation-register",
                            str(dev_out),
                            "--strict-deviations",
                        ],
                        env_overrides={"MOCK_CARGO_MODE": "warning", "MOCK_CARGO_LOG": str(log_file)},
                    )
                    # examples/cargo-nostd-demo/src/main.rs suppresses Mandatory cast lints, so exit code is 1.
                    self.assertEqual(res.returncode, 1, msg=res.stderr)

                # Deterministic output across repeated runs.
                self.assertEqual(sarif_a.read_text(encoding="utf-8"), sarif_b.read_text(encoding="utf-8"))
                self.assertEqual(mat_a.read_text(encoding="utf-8"), mat_b.read_text(encoding="utf-8"))

                # Verify cargo arguments included --target and --offline and --message-format=json.
                logged = log_file.read_text(encoding="utf-8")
                self.assertIn(f"--target {target}", logged)
                self.assertIn("--offline", logged)
                self.assertIn("--message-format=json", logged)

                # Verify SARIF 2.1.0 structure.
                sarif_doc = json.loads(sarif_a.read_text(encoding="utf-8"))
                self.assertEqual(sarif_doc["version"], "2.1.0")
                run = sarif_doc["runs"][0]
                self.assertEqual(run["tool"]["driver"]["name"], "clippy")
                tax_names = {t["name"] for t in run["taxonomies"]}
                self.assertEqual(tax_names, {"ISO-26262-6-2018", "SAFETY-CRITICAL-RUST", "FLS"})
                diagnostics = [r for r in run["results"] if "suppressions" not in r]
                suppressed = [r for r in run["results"] if "suppressions" in r]
                self.assertEqual(len(diagnostics), 1)
                self.assertEqual(diagnostics[0]["ruleId"], "clippy::cast_possible_truncation")
                self.assertEqual(len(suppressed), 1)
                self.assertEqual(suppressed[0]["suppressions"][0]["status"], "rejected")
                rules_by_id = {r["id"]: r for r in run["tool"]["driver"]["rules"]}
                self.assertTrue(rules_by_id["clippy::cast_possible_truncation"].get("relationships"))

                # Verify compliance matrix JSON, Markdown, CSV, and deviation register.
                mat_doc = json.loads(mat_a.read_text(encoding="utf-8"))
                self.assertEqual(mat_doc["schema_version"], "1.0.0")
                self.assertEqual(mat_doc["tool"], "clippy")
                self.assertEqual(mat_doc["preset"], "nostd-automotive")
                self.assertGreater(mat_doc["summary"]["pass"], 0)
                self.assertGreater(mat_doc["summary"]["fail"], 0)
                self.assertGreater(mat_doc["summary"]["external_analyzer_required"], 0)
                self.assertGreater(mat_doc["summary"]["manual_review_required"], 0)
                self.assertIn("ISO-26262-6-2018", md_out.read_text(encoding="utf-8"))
                csv_rows = list(csv.DictReader(io.StringIO(csv_out.read_text(encoding="utf-8"))))
                self.assertEqual(len(csv_rows), mat_doc["summary"]["total_rules"])
                dev_doc = json.loads(dev_out.read_text(encoding="utf-8"))
                self.assertEqual(dev_doc["schema_version"], "1.0.0")
                self.assertGreater(dev_doc["summary"]["preset_suppressions"], 0)

    def test_schema_parity_with_clang_tidy_report(self) -> None:
        clippy_cat = CR.load_taxonomy_catalog(TAXONOMY_PATH)
        clippy_supp = CR.load_suppression_manifest(SUPPRESSIONS_PATH)
        ct_cat = CTR.load_taxonomy_catalog()
        ct_supp = CTR.load_suppression_manifest()

        clippy_sarif = CR.build_sarif([], taxonomy_catalog=clippy_cat)
        ct_sarif = CTR.build_sarif([], taxonomy_catalog=ct_cat)
        self.assertEqual(set(clippy_sarif.keys()), set(ct_sarif.keys()))
        self.assertEqual(set(clippy_sarif["runs"][0].keys()), set(ct_sarif["runs"][0].keys()))

        clippy_dev = CR.build_deviation_register(clippy_supp, [], clippy_cat)
        ct_dev = CTR.build_deviation_register(ct_supp, [], ct_cat)
        self.assertEqual(set(clippy_dev.keys()), set(ct_dev.keys()))

        clippy_mat = CR.build_compliance_matrix([], clippy_cat, clippy_supp, enabled_checks=set())
        ct_mat = CTR.build_compliance_matrix([], ct_cat, ct_supp, enabled_checks=set())
        # Shared core matrix keys (aside from tool-specific boundary notice key).
        common_keys = {
            "schema_version",
            "tool",
            "config_file",
            "preset",
            "sources",
            "analysis_error",
            "enabled_checks_count",
            "summary",
            "standards",
            "rules",
        }
        self.assertTrue(common_keys.issubset(clippy_mat.keys()))
        self.assertTrue(common_keys.issubset(ct_mat.keys()))
        self.assertEqual(set(clippy_mat["rules"][0].keys()), set(ct_mat["rules"][0].keys()))

    @unittest.skipUnless(_has_working_cargo_clippy(), "cargo-clippy component not installed")
    def test_real_cargo_clippy_end_to_end(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            crate_dir = tmp / "real_crate"
            (crate_dir / "src").mkdir(parents=True)
            manifest = crate_dir / "Cargo.toml"
            manifest.write_text(
                '[package]\nname = "real_crate"\nversion = "0.1.0"\nedition = "2024"\n\n'
                '[lints.clippy]\npanic = "deny"\nunwrap_used = "deny"\nexpect_used = "deny"\n'
                'indexing_slicing = "deny"\nundocumented_unsafe_blocks = "deny"\n',
                encoding="utf-8",
            )
            lib_rs = crate_dir / "src" / "lib.rs"
            lib_rs.write_text(
                '#[allow(dead_code, reason = "reserved hardware callback entry point")]\n'
                "fn safe_add(a: u32) -> u32 {\n"
                "    a.wrapping_add(1)\n"
                "}\n",
                encoding="utf-8",
            )
            sarif_p = tmp / "real.sarif"
            mat_p = tmp / "real-matrix.json"
            dev_p = tmp / "real-dev.json"
            res = self._run_cli(
                [
                    "--manifest-path",
                    str(manifest),
                    "--offline",
                    "--sarif",
                    str(sarif_p),
                    "--compliance-matrix",
                    str(mat_p),
                    "--deviation-register",
                    str(dev_p),
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)
            sarif_doc = json.loads(sarif_p.read_text(encoding="utf-8"))
            in_src = [r for r in sarif_doc["runs"][0]["results"] if "suppressions" in r]
            self.assertEqual(len(in_src), 1)
            self.assertEqual(in_src[0]["suppressions"][0]["status"], "accepted")
            dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["summary"]["missing_rationale_count"], 0)
            self.assertEqual(dev_doc["summary"]["inline_suppressions"], 1)

    def test_compliance_matrix_csv_neutralizes_formula_prefixes(self) -> None:
        matrix = {
            "rules": [
                {
                    "standard": "=STD",
                    "rule_id": "+RULE",
                    "title": "-TITLE",
                    "category": "@CAT",
                    "coverage": "\tCOV",
                    "status": "\rSTATUS",
                    "diagnostic_count": 1,
                    "suppression_count": 0,
                    "mapped_checks": ["=clippy::foo"],
                    "enabled_checks": ["+clippy::bar"],
                    "notes": "  =note",
                }
            ]
        }
        csv_text = CR.format_compliance_matrix_csv(matrix)
        self.assertIn("'=STD", csv_text)
        self.assertIn("'+RULE", csv_text)
        self.assertIn("'-TITLE", csv_text)
        self.assertIn("'@CAT", csv_text)
        self.assertIn("'\tCOV", csv_text)
        self.assertIn("'\rSTATUS", csv_text)
        self.assertIn("'=clippy::foo", csv_text)
        self.assertIn("'+clippy::bar", csv_text)
        self.assertIn("'  =note", csv_text)

    def test_virtual_workspace_lints_and_edition_discovery(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)

            ws_dir = tmp / "virtual_ws"
            (ws_dir / "crates" / "core" / "src").mkdir(parents=True)
            ws_toml = ws_dir / "Cargo.toml"
            ws_toml.write_text(
                '[workspace]\nresolver = "2"\nmembers = ["crates/core"]\ndefault-members = ["crates/core"]\n\n'
                '[workspace.package]\nversion = "0.1.0"\nedition = "2024"\n\n'
                '[workspace.lints.clippy]\npanic = "deny"\nunwrap_used = "deny"\n'
                'expect_used = "deny"\nunreachable = "deny"\nunimplemented = "deny"\ntodo = "deny"\n'
                'indexing_slicing = "deny"\nundocumented_unsafe_blocks = "deny"\n'
                'multiple_unsafe_ops_per_block = "deny"\n',
                encoding="utf-8",
            )
            (ws_dir / "crates" / "core" / "Cargo.toml").write_text(
                '[package]\nname = "demo-core"\nversion.workspace = true\nedition.workspace = true\n\n'
                "[lints]\nworkspace = true\n",
                encoding="utf-8",
            )
            (ws_dir / "crates" / "core" / "src" / "lib.rs").write_text("pub fn ok() -> u32 { 1 }\n", encoding="utf-8")

            enabled = CR.discover_enabled_lints(str(ws_toml))
            for lint in (
                "unsafe_op_in_unsafe_fn",
                "clippy::panic",
                "clippy::unwrap_used",
                "clippy::expect_used",
                "clippy::indexing_slicing",
                "clippy::undocumented_unsafe_blocks",
            ):
                self.assertIn(lint, enabled)

            mat_path = tmp / "ws-matrix.json"
            res = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(ws_toml),
                    "--compliance-matrix",
                    str(mat_path),
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)
            mat_doc = json.loads(mat_path.read_text(encoding="utf-8"))
            rows_by_key = {(r["standard"], r["rule_id"]): r for r in mat_doc["rules"]}
            self.assertEqual(rows_by_key[("SAFETY-CRITICAL-RUST", "SCR-PANIC-01")]["status"], "pass")
            self.assertEqual(rows_by_key[("SAFETY-CRITICAL-RUST", "SCR-BOUNDS-01")]["status"], "pass")
            self.assertEqual(rows_by_key[("SAFETY-CRITICAL-RUST", "SCR-UNSAFE-01")]["status"], "pass")

    def test_workspace_edition_inheritance_2021_vs_2024_and_missing(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            for label, ws_pkg_section, expect_unsafe_op in (
                ("ed2021", '[workspace.package]\nedition = "2021"\n', False),
                ("ed2024", '[workspace.package]\nedition = "2024"\n', True),
                ("missing_edition", '[workspace.package]\nversion = "0.1.0"\n', False),
                ("no_ws_pkg", "", False),
            ):
                ws_dir = tmp / label
                member_dir = ws_dir / "crates" / "app"
                (member_dir / "src").mkdir(parents=True)
                ws_toml = ws_dir / "Cargo.toml"
                ws_toml.write_text(
                    '[workspace]\nmembers = ["crates/app"]\n\n' + ws_pkg_section,
                    encoding="utf-8",
                )
                member_toml = member_dir / "Cargo.toml"
                member_toml.write_text(
                    '[package]\nname = "app"\nversion = "0.1.0"\nedition.workspace = true\n',
                    encoding="utf-8",
                )

                ws_enabled = CR.discover_enabled_lints(str(ws_toml))
                member_enabled = CR.discover_enabled_lints(str(member_toml))
                if expect_unsafe_op:
                    self.assertIn("unsafe_op_in_unsafe_fn", ws_enabled, msg=label)
                    self.assertIn("unsafe_op_in_unsafe_fn", member_enabled, msg=label)
                else:
                    self.assertNotIn("unsafe_op_in_unsafe_fn", ws_enabled, msg=label)
                    self.assertNotIn("unsafe_op_in_unsafe_fn", member_enabled, msg=label)

    def test_vendor_directory_excluded_under_strict_deviations(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)

            crate_dir = tmp / "vendored_crate"
            (crate_dir / "src").mkdir(parents=True)
            (crate_dir / "vendor" / "rustauto-tricore" / "src").mkdir(parents=True)
            manifest = crate_dir / "Cargo.toml"
            manifest.write_text(
                '[package]\nname = "vendored_crate"\nversion = "0.1.0"\nedition = "2024"\n',
                encoding="utf-8",
            )
            (crate_dir / "src" / "lib.rs").write_text("pub fn clean() {}\n", encoding="utf-8")
            (crate_dir / "vendor" / "rustauto-tricore" / "src" / "endinit.rs").write_text(
                "#[allow(deprecated)]\npub fn legacy() {}\n",
                encoding="utf-8",
            )

            sources = CR.discover_crate_rust_sources(str(manifest))
            self.assertEqual([p.name for p in sources], ["lib.rs"])

            res = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)

    def test_workspace_package_filtering_and_globs(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)

            ws_dir = tmp / "multi_ws"
            for sub in ("crates/core/src", "crates/firmware/src", "crates/excluded/src", "vendor/tricore/src"):
                (ws_dir / sub).mkdir(parents=True)

            ws_toml = ws_dir / "Cargo.toml"
            ws_toml.write_text(
                '[workspace]\nresolver = "2"\n'
                'members = ["crates/*"]\n'
                'exclude = ["crates/excluded"]\n'
                'default-members = ["crates/core"]\n',
                encoding="utf-8",
            )
            (ws_dir / "crates" / "core" / "Cargo.toml").write_text(
                '[package]\nname = "demo-core"\nversion = "0.1.0"\nedition = "2024"\n',
                encoding="utf-8",
            )
            (ws_dir / "crates" / "core" / "src" / "lib.rs").write_text("pub fn core_ok() {}\n", encoding="utf-8")

            (ws_dir / "crates" / "firmware" / "Cargo.toml").write_text(
                '[package]\nname = "demo-firmware"\nversion = "0.1.0"\nedition = "2024"\n',
                encoding="utf-8",
            )
            (ws_dir / "crates" / "firmware" / "src" / "main.rs").write_text(
                "#[allow(clippy::unwrap_used)]\nfn main() {}\n",
                encoding="utf-8",
            )

            (ws_dir / "crates" / "excluded" / "Cargo.toml").write_text(
                '[package]\nname = "demo-excluded"\nversion = "0.1.0"\nedition = "2024"\n',
                encoding="utf-8",
            )
            (ws_dir / "crates" / "excluded" / "src" / "lib.rs").write_text(
                "#[allow(clippy::panic)]\npub fn excluded_fn() {}\n",
                encoding="utf-8",
            )
            (ws_dir / "vendor" / "tricore" / "src" / "endinit.rs").write_text(
                "#[allow(deprecated)]\npub fn vendored_fn() {}\n",
                encoding="utf-8",
            )

            def rel_sources(extra_args: list[str] | None = None) -> list[str]:
                return [
                    str(p.relative_to(ws_dir.resolve()))
                    for p in CR.discover_crate_rust_sources(str(ws_toml), extra_args=extra_args)
                ]

            # Default-members only scans crates/core.
            self.assertEqual(rel_sources(), ["crates/core/src/lib.rs"])

            # -p / --package filters to selected member(s).
            self.assertEqual(rel_sources(["-p", "demo-firmware"]), ["crates/firmware/src/main.rs"])
            self.assertEqual(rel_sources(["--package=demo-firmware"]), ["crates/firmware/src/main.rs"])
            self.assertEqual(rel_sources(["-pdemo-core"]), ["crates/core/src/lib.rs"])

            # --workspace and --all include all non-excluded members, skipping excluded and vendor.
            self.assertEqual(
                rel_sources(["--workspace"]),
                ["crates/core/src/lib.rs", "crates/firmware/src/main.rs"],
            )
            self.assertEqual(
                rel_sources(["--all"]),
                ["crates/core/src/lib.rs", "crates/firmware/src/main.rs"],
            )

            # Unknown -p package returns no spurious files and emits a warning.
            with contextlib.redirect_stderr(io.StringIO()) as err_buf:
                self.assertEqual(rel_sources(["-p", "does-not-exist"]), [])
            self.assertIn("does-not-exist", err_buf.getvalue())

            # CLI --strict-deviations passes on default-members (crates/core only).
            res_default = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(ws_toml),
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res_default.returncode, 0, msg=res_default.stderr)

            # CLI --strict-deviations fails when -p demo-firmware is selected, citing only firmware.
            res_fw = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(ws_toml),
                    "--extra-arg=-p",
                    "--extra-arg",
                    "demo-firmware",
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res_fw.returncode, 1)
            self.assertIn("crates/firmware/src/main.rs:1:", res_fw.stderr)
            self.assertNotIn("vendor/", res_fw.stderr)
            self.assertNotIn("crates/excluded/", res_fw.stderr)

    def test_virtual_workspace_member_overrides_fail_closed(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)

            ws_dir = tmp / "override_ws"
            for name in ("core", "no_lints", "allow_panic", "ed2021"):
                (ws_dir / "crates" / name / "src").mkdir(parents=True)
                (ws_dir / "crates" / name / "src" / "lib.rs").write_text("pub fn f() -> u32 { 1 }\n", encoding="utf-8")

            ws_toml = ws_dir / "Cargo.toml"
            ws_toml.write_text(
                '[workspace]\nresolver = "2"\n'
                'members = ["crates/*"]\n\n'
                '[workspace.package]\nversion = "0.1.0"\nedition = "2024"\n\n'
                '[workspace.lints.clippy]\npanic = "deny"\nunwrap_used = "deny"\n'
                'expect_used = "deny"\nunreachable = "deny"\nunimplemented = "deny"\ntodo = "deny"\n',
                encoding="utf-8",
            )
            (ws_dir / "crates" / "core" / "Cargo.toml").write_text(
                '[package]\nname = "core"\nversion.workspace = true\nedition.workspace = true\n\n'
                "[lints]\nworkspace = true\n",
                encoding="utf-8",
            )
            (ws_dir / "crates" / "no_lints" / "Cargo.toml").write_text(
                '[package]\nname = "no_lints"\nversion.workspace = true\nedition.workspace = true\n',
                encoding="utf-8",
            )
            (ws_dir / "crates" / "allow_panic" / "Cargo.toml").write_text(
                '[package]\nname = "allow_panic"\nversion.workspace = true\nedition.workspace = true\n\n'
                '[lints]\nworkspace = true\n[lints.clippy]\npanic = "allow"\n',
                encoding="utf-8",
            )
            (ws_dir / "crates" / "ed2021" / "Cargo.toml").write_text(
                '[package]\nname = "ed2021"\nversion.workspace = true\nedition = "2021"\n\n'
                "[lints]\nworkspace = true\n",
                encoding="utf-8",
            )

            core_only = CR.discover_enabled_lints(str(ws_toml), extra_args=["-p", "core"])
            self.assertIn("clippy::panic", core_only)
            self.assertIn("clippy::unwrap_used", core_only)
            self.assertIn("unsafe_op_in_unsafe_fn", core_only)

            with_no_lints = CR.discover_enabled_lints(str(ws_toml), extra_args=["-p", "core", "-p", "no_lints"])
            self.assertNotIn("clippy::panic", with_no_lints)
            self.assertNotIn("clippy::unwrap_used", with_no_lints)
            self.assertIn("unsafe_op_in_unsafe_fn", with_no_lints)

            with_allow_panic = CR.discover_enabled_lints(str(ws_toml), extra_args=["-p", "core", "-p", "allow_panic"])
            self.assertNotIn("clippy::panic", with_allow_panic)
            self.assertIn("clippy::unwrap_used", with_allow_panic)

            with_ed2021 = CR.discover_enabled_lints(str(ws_toml), extra_args=["-p", "core", "-p", "ed2021"])
            self.assertIn("clippy::panic", with_ed2021)
            self.assertNotIn("unsafe_op_in_unsafe_fn", with_ed2021)

            # CLI compliance matrix fails closed across --workspace, passes when scoped to -p core.
            mat_all = tmp / "mat-all.json"
            res_all = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(ws_toml),
                    "--extra-arg=--workspace",
                    "--compliance-matrix",
                    str(mat_all),
                ]
            )
            self.assertEqual(res_all.returncode, 0, msg=res_all.stderr)
            rows_all = {(r["standard"], r["rule_id"]): r for r in json.loads(mat_all.read_text(encoding="utf-8"))["rules"]}
            self.assertEqual(rows_all[("SAFETY-CRITICAL-RUST", "SCR-PANIC-01")]["status"], "not_checked")

            mat_core = tmp / "mat-core.json"
            res_core = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(ws_toml),
                    "--extra-arg=-p",
                    "--extra-arg",
                    "core",
                    "--compliance-matrix",
                    str(mat_core),
                ]
            )
            self.assertEqual(res_core.returncode, 0, msg=res_core.stderr)
            rows_core = {(r["standard"], r["rule_id"]): r for r in json.loads(mat_core.read_text(encoding="utf-8"))["rules"]}
            self.assertEqual(rows_core[("SAFETY-CRITICAL-RUST", "SCR-PANIC-01")]["status"], "pass")

    def test_non_virtual_root_workspace_member_inherits_workspace_lints(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)

            ws_dir = tmp / "root_pkg_ws"
            (ws_dir / "src").mkdir(parents=True)
            (ws_dir / "crates" / "member" / "src").mkdir(parents=True)
            ws_toml = ws_dir / "Cargo.toml"
            ws_toml.write_text(
                '[package]\nname = "root-pkg"\nversion = "0.1.0"\nedition = "2021"\n\n'
                '[workspace]\nmembers = ["crates/member"]\n\n'
                '[workspace.package]\nversion = "0.1.0"\nedition = "2024"\n\n'
                '[workspace.lints.clippy]\npanic = "deny"\nunwrap_used = "deny"\n'
                'expect_used = "deny"\nunreachable = "deny"\nunimplemented = "deny"\ntodo = "deny"\n',
                encoding="utf-8",
            )
            (ws_dir / "src" / "lib.rs").write_text("pub fn root() {}\n", encoding="utf-8")
            (ws_dir / "crates" / "member" / "Cargo.toml").write_text(
                '[package]\nname = "member-crate"\nversion.workspace = true\nedition.workspace = true\n\n'
                "[lints]\nworkspace = true\n",
                encoding="utf-8",
            )
            (ws_dir / "crates" / "member" / "src" / "lib.rs").write_text("pub fn member() {}\n", encoding="utf-8")

            root_enabled = CR.discover_enabled_lints(str(ws_toml))
            self.assertNotIn("clippy::panic", root_enabled)
            self.assertNotIn("unsafe_op_in_unsafe_fn", root_enabled)

            member_enabled = CR.discover_enabled_lints(str(ws_toml), extra_args=["-p", "member-crate"])
            self.assertIn("clippy::panic", member_enabled)
            self.assertIn("clippy::unwrap_used", member_enabled)
            self.assertIn("unsafe_op_in_unsafe_fn", member_enabled)

            mat_member = tmp / "mat-member.json"
            res = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(ws_toml),
                    "--extra-arg=-p",
                    "--extra-arg",
                    "member-crate",
                    "--compliance-matrix",
                    str(mat_member),
                ]
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)
            rows = {(r["standard"], r["rule_id"]): r for r in json.loads(mat_member.read_text(encoding="utf-8"))["rules"]}
            self.assertEqual(rows[("SAFETY-CRITICAL-RUST", "SCR-PANIC-01")]["status"], "pass")

    def test_nested_workspace_boundary_stops_at_nearest_workspace(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            outer_ws = tmp / "outer"
            inner_ws = outer_ws / "inner"
            member_dir = inner_ws / "crates" / "app"
            (member_dir / "src").mkdir(parents=True)

            (outer_ws / "Cargo.toml").write_text(
                '[workspace]\nmembers = []\n\n'
                '[workspace.package]\nedition = "2024"\n\n'
                '[workspace.lints.clippy]\npanic = "deny"\n',
                encoding="utf-8",
            )
            inner_toml = inner_ws / "Cargo.toml"
            inner_toml.write_text(
                '[workspace]\nmembers = ["crates/app"]\n',
                encoding="utf-8",
            )
            member_toml = member_dir / "Cargo.toml"
            member_toml.write_text(
                '[package]\nname = "app"\nversion = "0.1.0"\nedition.workspace = true\n\n'
                "[lints]\nworkspace = true\n",
                encoding="utf-8",
            )
            (member_dir / "src" / "lib.rs").write_text("pub fn app() {}\n", encoding="utf-8")

            member_enabled = CR.discover_enabled_lints(str(member_toml))
            inner_enabled = CR.discover_enabled_lints(str(inner_toml))
            self.assertNotIn("unsafe_op_in_unsafe_fn", member_enabled)
            self.assertNotIn("clippy::panic", member_enabled)
            self.assertNotIn("unsafe_op_in_unsafe_fn", inner_enabled)
            self.assertNotIn("clippy::panic", inner_enabled)

    def test_out_of_tree_relative_member_under_skipped_ancestor_dir(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            # Ancestor directory is named "build" (which is in SKIP_SOURCE_DIRS).
            repo_parent = Path(td) / "build" / "repo"
            ws_dir = repo_parent / "ws"
            sibling_dir = repo_parent / "sibling"
            vendored_dir = repo_parent / "vendor" / "third_party"
            (ws_dir).mkdir(parents=True)
            (sibling_dir / "src").mkdir(parents=True)
            (vendored_dir / "src").mkdir(parents=True)

            ws_toml = ws_dir / "Cargo.toml"
            ws_toml.write_text(
                '[workspace]\nmembers = ["../sibling", "../vendor/third_party"]\n\n'
                '[workspace.package]\nedition = "2024"\n\n'
                '[workspace.lints.clippy]\npanic = "deny"\n',
                encoding="utf-8",
            )
            (sibling_dir / "Cargo.toml").write_text(
                '[package]\nname = "sibling"\nversion = "0.1.0"\nedition.workspace = true\n\n'
                "[lints]\nworkspace = true\n",
                encoding="utf-8",
            )
            (sibling_dir / "src" / "lib.rs").write_text("pub fn sib() {}\n", encoding="utf-8")
            (vendored_dir / "Cargo.toml").write_text(
                '[package]\nname = "third_party"\nversion = "0.1.0"\nedition = "2021"\n',
                encoding="utf-8",
            )
            (vendored_dir / "src" / "lib.rs").write_text("#[allow(deprecated)]\npub fn v() {}\n", encoding="utf-8")

            sources = CR.discover_crate_rust_sources(str(ws_toml))
            self.assertEqual(sources, [(sibling_dir / "src" / "lib.rs").resolve()])

            enabled = CR.discover_enabled_lints(str(ws_toml))
            self.assertIn("clippy::panic", enabled)
            self.assertIn("unsafe_op_in_unsafe_fn", enabled)

    def test_url_style_pkgids_and_unknown_package_warning(self) -> None:
        selected, excluded, select_all = CR._parse_cargo_package_filters(
            [
                "-p",
                "path+file:///tmp/ws/crates/core#demo-core@0.1.0",
                "--package=https://example.com/repo#demo-fw",
                "-p",
                "file:///tmp/ws/crates/demo-hal#0.2.0",
                "-p",
                "demo-legacy:0.3.0",
                "--exclude",
                "registry+https://github.com/rust-lang/crates.io-index#demo-excl@1.0.0",
            ]
        )
        self.assertEqual(selected, ["demo-core", "demo-fw", "demo-hal", "demo-legacy"])
        self.assertEqual(excluded, ["demo-excl"])
        self.assertFalse(select_all)

        with tempfile.TemporaryDirectory() as td:
            ws_dir = Path(td) / "ws"
            (ws_dir / "crates" / "core" / "src").mkdir(parents=True)
            ws_toml = ws_dir / "Cargo.toml"
            ws_toml.write_text('[workspace]\nmembers = ["crates/core"]\n', encoding="utf-8")
            (ws_dir / "crates" / "core" / "Cargo.toml").write_text(
                '[package]\nname = "demo-core"\nversion = "0.1.0"\nedition = "2024"\n',
                encoding="utf-8",
            )
            (ws_dir / "crates" / "core" / "src" / "lib.rs").write_text("pub fn f() {}\n", encoding="utf-8")

            stderr_buf = io.StringIO()
            with contextlib.redirect_stderr(stderr_buf):
                sources = CR.discover_crate_rust_sources(str(ws_toml), extra_args=["-p", "does-not-exist"])
            self.assertEqual(sources, [])
            self.assertIn("WARNING:", stderr_buf.getvalue())
            self.assertIn("does-not-exist", stderr_buf.getvalue())

    def test_mandatory_blocking_and_wildcard_rejection(self) -> None:
        catalog = CR.load_taxonomy_catalog(TAXONOMY_PATH)
        # 1. Preset suppression on a Mandatory lint fails compliance matrix with mandatory_violation.
        bad_preset = {
            "schema_version": "1.0.0",
            "preset": "bad-preset",
            "suppressions": [
                {
                    "check_id": "clippy::panic",
                    "scope": "global_preset",
                    "targets": [],
                    "iso26262_reference": "Table 1",
                    "rationale": "Attempting to disable mandatory panic lint globally",
                    "mapped_rules": [],
                }
            ],
        }
        mat_preset = CR.build_compliance_matrix(
            [],
            catalog,
            suppression_manifest=bad_preset,
            enabled_checks={"clippy::panic"},
        )
        rows = {(r["standard"], r["rule_id"]): r for r in mat_preset["rules"]}
        self.assertEqual(rows[("ISO-26262-6-2018", "Table1-1b")]["status"], "fail")
        self.assertGreaterEqual(rows[("ISO-26262-6-2018", "Table1-1b")]["mandatory_violation"], 1)
        self.assertGreaterEqual(mat_preset["summary"]["mandatory_violation"], 1)
        md_text = CR.format_compliance_matrix_markdown(mat_preset)
        self.assertIn("Mandatory Violations", md_text)
        csv_rows = list(csv.DictReader(io.StringIO(CR.format_compliance_matrix_csv(mat_preset))))
        self.assertEqual(
            list(csv_rows[0].keys()),
            [
                "standard",
                "rule_id",
                "title",
                "category",
                "coverage",
                "status",
                "diagnostic_count",
                "suppression_count",
                "mapped_checks",
                "enabled_checks",
                "notes",
            ],
        )

        # 2. Inline Mandatory suppression and wildcard suppression fail CLI with exit code 1.
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)
            crate_dir = tmp / "mand_crate"
            (crate_dir / "src").mkdir(parents=True)
            manifest = crate_dir / "Cargo.toml"
            manifest.write_text(
                '[package]\nname = "mand_crate"\nversion = "0.1.0"\nedition = "2024"\n\n'
                '[lints.clippy]\npanic = "deny"\n',
                encoding="utf-8",
            )
            lib_rs = crate_dir / "src" / "lib.rs"
            mat_p = tmp / "matrix.json"
            dev_p = tmp / "dev.json"
            sarif_p = tmp / "out.sarif"

            for src_code in (
                '#[allow(clippy::panic, reason = "DEV-2027-001 trying to suppress panic")]\npub fn f() {}\n',
                '#[allow(clippy::all, reason = "DEV-2027-001 wildcard suppression")]\npub fn f() {}\n',
            ):
                lib_rs.write_text(src_code, encoding="utf-8")
                res = self._run_cli(
                    [
                        "--cargo",
                        str(mock_cargo),
                        "--manifest-path",
                        str(manifest),
                        "--sarif",
                        str(sarif_p),
                        "--compliance-matrix",
                        str(mat_p),
                        "--deviation-register",
                        str(dev_p),
                    ]
                )
                self.assertEqual(res.returncode, 1, msg=res.stderr)
                mat_doc = json.loads(mat_p.read_text(encoding="utf-8"))
                self.assertGreaterEqual(mat_doc["summary"]["mandatory_violation"], 1)
                by_key = {(r["standard"], r["rule_id"]): r for r in mat_doc["rules"]}
                self.assertEqual(by_key[("ISO-26262-6-2018", "Table1-1b")]["status"], "fail")
                dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
                self.assertGreaterEqual(dev_doc["summary"]["mandatory_violations"], 1)
                sarif_doc = json.loads(sarif_p.read_text(encoding="utf-8"))
                in_src = [r for r in sarif_doc["runs"][0]["results"] if "suppressions" in r]
                self.assertEqual(in_src[0]["suppressions"][0]["status"], "rejected")

    def test_rationale_validator_permits_expiry_scope_and_stale_checks(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)
            crate_dir = tmp / "permit_crate"
            (crate_dir / "src").mkdir(parents=True)
            manifest = crate_dir / "Cargo.toml"
            manifest.write_text(
                '[package]\nname = "permit_crate"\nversion = "0.1.0"\nedition = "2024"\n',
                encoding="utf-8",
            )
            lib_rs = crate_dir / "src" / "lib.rs"
            dev_p = tmp / "dev.json"
            sarif_p = tmp / "out.sarif"

            # 1. Single-character rationale ("x") fails --strict-deviations.
            lib_rs.write_text('#[allow(dead_code, reason = "x")]\nfn f() {}\n', encoding="utf-8")
            res_trivial = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res_trivial.returncode, 1)
            self.assertIn("insufficient rationale", res_trivial.stderr)

            # 2. Invalid permit catalog schema and bad --as-of-date fail closed with exit code 2.
            bad_permits = tmp / "bad-permits.json"
            bad_permits.write_text(json.dumps({"permits": [{"permit_id": "DEV-1", "status": "bogus"}]}), encoding="utf-8")
            res_bad_cat = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--deviation-permits",
                    str(bad_permits),
                ]
            )
            self.assertEqual(res_bad_cat.returncode, 2)

            res_bad_date = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--as-of-date",
                    "not-a-date",
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res_bad_date.returncode, 2)

            def write_permits(permits_list: list[dict[str, object]]) -> Path:
                p = tmp / "permits.json"
                p.write_text(json.dumps({"schema_version": "1.0.0", "permits": permits_list}, indent=2), encoding="utf-8")
                return p

            base_permit: dict[str, object] = {
                "permit_id": "DEV-2027-001",
                "status": "approved",
                "checks": ["dead_code"],
                "scope": ["src/*.rs"],
                "approver": "Jane Doe (Safety Manager)",
                "approved_date": "2027-01-01",
                "expires_on": "2027-12-31",
                "justification": "Reserved HAL callback entry point for AUTOSAR integration",
            }

            # 3. Approved, unexpired, in-scope permit passes.
            permits_p = write_permits([base_permit])
            lib_rs.write_text(
                '#[allow(dead_code, reason = "DEV-2027-001 reserved HAL callback entry")]\nfn f() {}\n',
                encoding="utf-8",
            )
            res_ok = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--sarif",
                    str(sarif_p),
                    "--deviation-register",
                    str(dev_p),
                    "--deviation-permits",
                    str(permits_p),
                    "--as-of-date",
                    "2027-06-15",
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res_ok.returncode, 0, msg=res_ok.stderr)
            dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["inline_suppressions"][0]["permit_id"], "DEV-2027-001")
            self.assertEqual(dev_doc["inline_suppressions"][0]["approver"], "Jane Doe (Safety Manager)")
            self.assertEqual(dev_doc["inline_suppressions"][0]["expires_on"], "2027-12-31")
            self.assertEqual(dev_doc["inline_suppressions"][0]["permit_status"], "approved")
            sarif_doc = json.loads(sarif_p.read_text(encoding="utf-8"))
            in_src = [r for r in sarif_doc["runs"][0]["results"] if "suppressions" in r]
            self.assertEqual(in_src[0]["suppressions"][0]["status"], "accepted")

            # 4. Expired permit fails with exit code 1 and SARIF status rejected.
            res_exp = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--sarif",
                    str(sarif_p),
                    "--deviation-register",
                    str(dev_p),
                    "--deviation-permits",
                    str(permits_p),
                    "--as-of-date",
                    "2028-01-01",
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res_exp.returncode, 1)
            dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["summary"]["expired_permits"], 1)
            sarif_doc = json.loads(sarif_p.read_text(encoding="utf-8"))
            in_src = [r for r in sarif_doc["runs"][0]["results"] if "suppressions" in r]
            self.assertEqual(in_src[0]["suppressions"][0]["status"], "rejected")

            # 5. Revoked, draft, out-of-scope, missing, and stale permits all fail.
            for label, mod_permit in (
                ("revoked", {**base_permit, "status": "revoked"}),
                ("draft", {**base_permit, "status": "draft"}),
                ("out_of_scope", {**base_permit, "scope": ["other/*.rs"]}),
                ("rule_mismatch", {**base_permit, "checks": ["non_snake_case"]}),
            ):
                p_path = write_permits([mod_permit])
                res_bad = self._run_cli(
                    [
                        "--cargo",
                        str(mock_cargo),
                        "--manifest-path",
                        str(manifest),
                        "--deviation-register",
                        str(dev_p),
                        "--deviation-permits",
                        str(p_path),
                        "--as-of-date",
                        "2027-06-15",
                        "--strict-deviations",
                    ]
                )
                self.assertEqual(res_bad.returncode, 1, msg=f"expected fail for {label}")
                dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
                self.assertEqual(dev_doc["summary"]["invalid_permits"], 1, msg=label)

            # Stale (unused) permit in catalog fails --strict-deviations.
            stale_p = write_permits(
                [
                    base_permit,
                    {**base_permit, "permit_id": "DEV-2027-999"},
                ]
            )
            res_stale = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--deviation-register",
                    str(dev_p),
                    "--deviation-permits",
                    str(stale_p),
                    "--as-of-date",
                    "2027-06-15",
                    "--strict-deviations",
                ]
            )
            self.assertEqual(res_stale.returncode, 1)
            dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["summary"]["stale_permits"], 1)
            self.assertEqual(dev_doc["stale_permits"][0]["permit_id"], "DEV-2027-999")

            # 6. Rust unfulfilled_lint_expectations diagnostic flagged as stale suppression.
            res_unfulfilled = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--deviation-register",
                    str(dev_p),
                    "--strict-deviations",
                ],
                env_overrides={"MOCK_CARGO_MODE": "unfulfilled-expect"},
            )
            self.assertEqual(res_unfulfilled.returncode, 1)
            dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["summary"]["stale_suppressions"], 1)
            self.assertEqual(dev_doc["stale_suppressions"][0]["kind"], "unfulfilled_lint_expectations")

    def test_review_blocking_fixes_lint_groups_scope_dates_permits_and_multicite(self) -> None:
        catalog = CR.load_taxonomy_catalog(TAXONOMY_PATH)
        compliance = CR._compliance

        # 1. Lint groups (clippy::pedantic, unused, clippy::nursery, etc.) cannot bypass Mandatory rules.
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)
            crate_dir = tmp / "grp_crate"
            (crate_dir / "src").mkdir(parents=True)
            manifest = crate_dir / "Cargo.toml"
            manifest.write_text(
                '[package]\nname = "grp_crate"\nversion = "0.1.0"\nedition = "2024"\n\n'
                '[lints.clippy]\npanic = "deny"\n',
                encoding="utf-8",
            )
            lib_rs = crate_dir / "src" / "lib.rs"
            dev_p = tmp / "dev.json"
            for lint_group in ("clippy::pedantic", "unused", "clippy::correctness", "clippy::nursery", "future_incompatible"):
                lib_rs.write_text(
                    f'#[allow({lint_group}, reason = "DEV-2027-001 attempting lint group bypass")]\npub fn f() {{}}\n',
                    encoding="utf-8",
                )
                res = self._run_cli(
                    [
                        "--cargo",
                        str(mock_cargo),
                        "--manifest-path",
                        str(manifest),
                        "--deviation-register",
                        str(dev_p),
                    ]
                )
                self.assertEqual(res.returncode, 1, msg=f"expected Mandatory block for {lint_group}")
                dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
                self.assertGreaterEqual(dev_doc["summary"]["mandatory_violations"], 1, msg=lint_group)

            # 2. _file_matches_scope rejects '..', '*' crossing '/', and arbitrary '*/{pat}' suffix matching.
            self.assertTrue(compliance._file_matches_scope("src/lib.rs", ["src/*.rs"]))
            self.assertFalse(compliance._file_matches_scope("src/sub/lib.rs", ["src/*.rs"]))
            self.assertTrue(compliance._file_matches_scope("src/sub/lib.rs", ["src/**/*.rs"]))
            self.assertFalse(compliance._file_matches_scope("src/../other/lib.rs", ["src/*.rs"]))
            self.assertFalse(compliance._file_matches_scope("../src/lib.rs", ["src/*.rs"]))
            self.assertFalse(compliance._file_matches_scope("src/lib.rs", ["../src/*.rs"]))
            self.assertFalse(
                compliance._file_matches_scope(
                    "/untrusted/evil/src/lib.rs",
                    ["src/*.rs"],
                    scope_root=crate_dir,
                )
            )
            self.assertTrue(
                compliance._file_matches_scope(
                    str(crate_dir / "src" / "lib.rs"),
                    ["src/*.rs"],
                    scope_root=crate_dir,
                )
            )

            # 3. Date window: approved_date > expires_on fails catalog load (exit 2); eval_date < approved_date fails (exit 1).
            base_permit: dict[str, object] = {
                "permit_id": "DEV-2027-200",
                "status": "approved",
                "checks": ["dead_code"],
                "scope": ["src/*.rs"],
                "approver": "Safety Manager",
                "approved_date": "2027-03-01",
                "expires_on": "2027-12-31",
                "justification": "Reserved HAL entry point",
            }
            bad_range_p = tmp / "bad-range.json"
            bad_range_p.write_text(
                json.dumps({"permits": [{**base_permit, "approved_date": "2027-12-31", "expires_on": "2027-01-01"}]}),
                encoding="utf-8",
            )
            res_bad_range = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--deviation-permits",
                    str(bad_range_p),
                ]
            )
            self.assertEqual(res_bad_range.returncode, 2)

            # 4. Permits forbid wildcards, lint groups, '..' scope, and Mandatory rules/checks (exit 2).
            for label, bad_p in (
                ("wildcard_check", {**base_permit, "checks": ["*"]}),
                ("glob_check", {**base_permit, "checks": ["clippy::*"]}),
                ("lint_group_check", {**base_permit, "checks": ["clippy::pedantic"]}),
                ("wildcard_rule", {**base_permit, "rules": ["*"], "checks": []}),
                ("dotdot_scope", {**base_permit, "scope": ["../src/*.rs"]}),
                ("mandatory_check", {**base_permit, "checks": ["clippy::panic"]}),
                ("mandatory_rule", {**base_permit, "rules": ["ISO-26262-6-2018:Table1-1b"], "checks": []}),
            ):
                p_file = tmp / f"bad-{label}.json"
                p_file.write_text(json.dumps({"permits": [bad_p]}), encoding="utf-8")
                res_rej = self._run_cli(
                    [
                        "--cargo",
                        str(mock_cargo),
                        "--manifest-path",
                        str(manifest),
                        "--deviation-permits",
                        str(p_file),
                    ]
                )
                self.assertEqual(res_rej.returncode, 2, msg=f"expected exit 2 for {label}")

            # --deviation-permits is enforced WITHOUT --strict-deviations (not_yet_effective, expired, missing).
            valid_p = tmp / "valid-permits.json"
            valid_p.write_text(json.dumps({"permits": [base_permit]}), encoding="utf-8")
            lib_rs.write_text(
                '#[allow(dead_code, reason = "DEV-2027-200 reserved HAL callback entry")]\npub fn f() {}\n',
                encoding="utf-8",
            )
            # Before approved_date -> fails with exit 1 even without --strict-deviations.
            res_early = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--deviation-register",
                    str(dev_p),
                    "--deviation-permits",
                    str(valid_p),
                    "--as-of-date",
                    "2027-02-15",
                ]
            )
            self.assertEqual(res_early.returncode, 1)
            dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["inline_suppressions"][0]["permit_status"], "not_yet_effective")
            self.assertEqual(dev_doc["summary"]["invalid_permits"], 1)

            # After expires_on -> fails with exit 1 even without --strict-deviations.
            res_late = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--deviation-permits",
                    str(valid_p),
                    "--as-of-date",
                    "2028-01-01",
                ]
            )
            self.assertEqual(res_late.returncode, 1)

            # 5. Multi-permit citation cannot evade stale_permits or expired_permits.
            expired_other = {
                **base_permit,
                "permit_id": "DEV-2026-999",
                "approved_date": "2026-01-01",
                "expires_on": "2026-12-31",
            }
            multi_p = tmp / "multi-permits.json"
            multi_p.write_text(json.dumps({"permits": [expired_other, base_permit]}), encoding="utf-8")
            lib_rs.write_text(
                '#[allow(dead_code, reason = "DEV-2026-999 DEV-2027-200 multi-permit citation test")]\npub fn f() {}\n',
                encoding="utf-8",
            )
            res_multi = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--deviation-register",
                    str(dev_p),
                    "--deviation-permits",
                    str(multi_p),
                    "--as-of-date",
                    "2027-06-01",
                ]
            )
            self.assertEqual(res_multi.returncode, 1)
            dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["summary"]["stale_permits"], 1)
            self.assertEqual(dev_doc["stale_permits"][0]["permit_id"], "DEV-2026-999")
            self.assertEqual(dev_doc["summary"]["expired_permits"], 1)
            self.assertEqual(dev_doc["expired_permits"][0]["permit_id"], "DEV-2026-999")

            # Preset permit_id must check _permit_covers_checks.
            preset_manifest = {
                "schema_version": "1.0.0",
                "preset": "test-preset",
                "suppressions": [
                    {
                        "check_id": "non_snake_case",
                        "permit_id": "DEV-2027-200",
                        "rationale": "Preset citing a permit that only covers dead_code",
                    }
                ],
            }
            reg = CR.build_deviation_register(
                preset_manifest,
                [],
                catalog,
                permit_catalog={"permits": [base_permit]},
                as_of_date="2027-06-01",
            )
            self.assertEqual(reg["preset_suppressions"][0]["permit_status"], "rule_mismatch")
            self.assertEqual(reg["summary"]["invalid_permits"], 1)
            self.assertEqual(reg["summary"]["stale_permits"], 1)

            # Empty preset check_id referencing a permit must fail with rule_mismatch (not silently pass).
            empty_check_preset = {
                "schema_version": "1.0.0",
                "preset": "test",
                "suppressions": [
                    {
                        "check_id": "",
                        "scope": "global_preset",
                        "targets": [],
                        "iso26262_reference": "Table 1",
                        "rationale": "Empty check_id should not satisfy permit check coverage",
                        "mapped_rules": [],
                        "permit_id": "DEV-2027-200",
                    }
                ],
            }
            reg_empty = CR.build_deviation_register(
                empty_check_preset,
                [],
                catalog,
                permit_catalog={"permits": [base_permit]},
                as_of_date="2027-06-01",
            )
            self.assertEqual(reg_empty["preset_suppressions"][0]["permit_status"], "rule_mismatch")
            self.assertEqual(reg_empty["summary"]["invalid_permits"], 1)
            self.assertEqual(reg_empty["summary"]["stale_permits"], 1)

    def test_denied_lint_writes_artifacts_and_reports_strict_deviations(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)

            crate_dir = tmp / "denied_lint_crate"
            (crate_dir / "src").mkdir(parents=True)
            manifest = crate_dir / "Cargo.toml"
            manifest.write_text(
                '[package]\nname = "denied_lint_crate"\nversion = "0.1.0"\nedition = "2024"\n\n'
                '[lints.clippy]\nunwrap_used = "deny"\nexpect_used = "deny"\n',
                encoding="utf-8",
            )
            (crate_dir / "src" / "main.rs").write_text(
                "#[allow(clippy::expect_used)]\n"
                "fn main() { let _ = Some(1u32).unwrap(); }\n",
                encoding="utf-8",
            )

            txt_out = tmp / "clippy.txt"
            sarif_out = tmp / "clippy.sarif"
            mat_json = tmp / "matrix.json"
            mat_md = tmp / "matrix.md"
            mat_csv = tmp / "matrix.csv"
            dev_json = tmp / "deviations.json"

            res = self._run_cli(
                [
                    "--cargo",
                    str(mock_cargo),
                    "--manifest-path",
                    str(manifest),
                    "--text",
                    str(txt_out),
                    "--sarif",
                    str(sarif_out),
                    "--compliance-matrix",
                    str(mat_json),
                    "--compliance-matrix-md",
                    str(mat_md),
                    "--compliance-matrix-csv",
                    str(mat_csv),
                    "--deviation-register",
                    str(dev_json),
                    "--strict-deviations",
                ],
                env_overrides={"MOCK_CARGO_MODE": "lint-fail"},
            )
            self.assertEqual(res.returncode, 101)
            self.assertTrue(txt_out.is_file())
            self.assertTrue(sarif_out.is_file())
            self.assertTrue(mat_json.is_file())
            self.assertTrue(mat_md.is_file())
            self.assertTrue(mat_csv.is_file())
            self.assertTrue(dev_json.is_file())
            self.assertIn("src/main.rs:1:", res.stderr)
            self.assertIn("(--strict-deviations)", res.stderr)

            mat_doc = json.loads(mat_json.read_text(encoding="utf-8"))
            self.assertFalse(mat_doc["analysis_error"])
            by_key = {(r["standard"], r["rule_id"]): r for r in mat_doc["rules"]}
            self.assertEqual(by_key[("SAFETY-CRITICAL-RUST", "SCR-PANIC-01")]["status"], "fail")

            dev_doc = json.loads(dev_json.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["summary"]["missing_rationale_count"], 1)

    def test_gating_parity_with_clang_tidy_report(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_cargo = tmp / "mock-cargo"
            _write_mock_cargo(mock_cargo)

            src_c = tmp / "unit.c"
            src_c.write_text("int f(void) { return 0; }\n", encoding="utf-8")
            mock_tidy = tmp / "mock-clang-tidy"
            mock_tidy.write_text(
                "#!/usr/bin/env python3\n"
                "import os, sys\n"
                "if '--list-checks' in sys.argv[1:]:\n"
                "    print('Enabled checks:')\n"
                "    print('    cert-err33-c')\n"
                "    sys.exit(0)\n"
                "mode = os.environ.get('MOCK_TIDY_MODE', 'lint-fail')\n"
                "if mode == 'lint-fail':\n"
                f"    print('{src_c}:1:5: error: ignoring return value [cert-err33-c,-warnings-as-errors]')\n"
                "    sys.exit(1)\n"
                "if mode == 'compile-error':\n"
                f"    print('{src_c}:1:5: error: expected expression [clang-diagnostic-error]')\n"
                "    sys.exit(1)\n"
                "if mode == 'warning-crash':\n"
                f"    print('{src_c}:1:5: warning: ignoring return value [cert-err33-c]')\n"
                "    print('clang-tidy: fatal crash after warning', file=sys.stderr)\n"
                "    sys.exit(1)\n"
                "print('clang-tidy: fatal crash', file=sys.stderr)\n"
                "sys.exit(1)\n",
                encoding="utf-8",
            )
            mock_tidy.chmod(mock_tidy.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

            for mode, expect_artifacts in (
                ("lint-fail", True),
                ("compile-error", False),
                ("warning-crash", False),
                ("tool-crash", False),
            ):
                clippy_mat = tmp / f"clippy-{mode}.mat.json"
                clippy_dev = tmp / f"clippy-{mode}.dev.json"
                clippy_sarif = tmp / f"clippy-{mode}.sarif"
                res_clippy = self._run_cli(
                    [
                        "--cargo",
                        str(mock_cargo),
                        "--manifest-path",
                        str(NOSTD_DEMO_TOML),
                        "--sarif",
                        str(clippy_sarif),
                        "--compliance-matrix",
                        str(clippy_mat),
                        "--deviation-register",
                        str(clippy_dev),
                    ],
                    env_overrides={"MOCK_CARGO_MODE": mode},
                )

                ct_mat = tmp / f"ct-{mode}.mat.json"
                ct_dev = tmp / f"ct-{mode}.dev.json"
                ct_sarif = tmp / f"ct-{mode}.sarif"
                ct_env = os.environ.copy()
                ct_env["MOCK_TIDY_MODE"] = mode
                res_ct = subprocess.run(
                    [
                        sys.executable,
                        str(CLANG_TIDY_SCRIPT),
                        "--clang-tidy",
                        str(mock_tidy),
                        "--sarif",
                        str(ct_sarif),
                        "--compliance-matrix",
                        str(ct_mat),
                        "--deviation-register",
                        str(ct_dev),
                        str(src_c),
                    ],
                    text=True,
                    capture_output=True,
                    check=False,
                    env=ct_env,
                )

                self.assertNotEqual(res_clippy.returncode, 0, msg=mode)
                self.assertNotEqual(res_ct.returncode, 0, msg=mode)
                self.assertTrue(clippy_sarif.is_file(), msg=mode)
                self.assertTrue(ct_sarif.is_file(), msg=mode)
                self.assertEqual(clippy_mat.exists(), expect_artifacts, msg=mode)
                self.assertEqual(clippy_dev.exists(), expect_artifacts, msg=mode)
                self.assertEqual(ct_mat.exists(), expect_artifacts, msg=mode)
                self.assertEqual(ct_dev.exists(), expect_artifacts, msg=mode)


if __name__ == "__main__":
    unittest.main()
