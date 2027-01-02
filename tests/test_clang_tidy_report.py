#!/usr/bin/env python3
"""Unit and CLI tests for scripts/clang-tidy-report.py fail-closed compliance reporting."""

from __future__ import annotations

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
from unittest import mock

ROOT_DIR = Path(__file__).resolve().parent.parent
SCRIPT_PATH = ROOT_DIR / "scripts" / "clang-tidy-report.py"
C11_PRESET = ROOT_DIR / "cmake" / "clang-tidy" / "c11-automotive.clang-tidy"
CPP17_PRESET = ROOT_DIR / "cmake" / "clang-tidy" / "cpp17-automotive.clang-tidy"
TAXONOMY_PATH = ROOT_DIR / "cmake" / "clang-tidy" / "rule-taxonomies.json"


def _load_report_module():
    spec = importlib.util.spec_from_file_location("clang_tidy_report", SCRIPT_PATH)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules["clang_tidy_report"] = module
    spec.loader.exec_module(module)
    return module


CTR = _load_report_module()


def _write_mock_clang_tidy(path: Path) -> None:
    script = """#!/usr/bin/env python3
import os
import sys

args = sys.argv[1:]
log_path = os.environ.get("MOCK_TIDY_LOG")
if log_path:
    with open(log_path, "a", encoding="utf-8") as fh:
        fh.write(" ".join(args) + "\\n")

if "--list-checks" in args:
    mode = os.environ.get("MOCK_TIDY_LIST_MODE", "ok")
    if mode == "error":
        print("Error: invalid config", file=sys.stderr)
        sys.exit(1)
    if mode == "empty":
        print("No checks enabled.", file=sys.stderr)
        sys.exit(1)
    checks_raw = os.environ.get(
        "MOCK_TIDY_CHECKS",
        "cert-err33-c,bugprone-narrowing-conversions",
    )
    print("Enabled checks:")
    for chk in checks_raw.split(","):
        chk = chk.strip()
        if chk:
            print(f"    {chk}")
    sys.exit(0)

if os.environ.get("MOCK_TIDY_PARSE_ERROR") == "1":
    print("/tmp/broken.c:1:14: error: expected expression [clang-diagnostic-error]")
    sys.exit(1)

rc = int(os.environ.get("MOCK_TIDY_RC", "0"))
sys.exit(rc)
"""
    path.write_text(script, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


class TestClangTidyReportFailClosed(unittest.TestCase):
    def _run_cli(
        self,
        cli_args: list[str],
        env_overrides: dict[str, str] | None = None,
    ) -> subprocess.CompletedProcess[str]:
        env = os.environ.copy()
        if env_overrides:
            env.update(env_overrides)
        return subprocess.run(
            [sys.executable, str(SCRIPT_PATH), *cli_args],
            text=True,
            capture_output=True,
            check=False,
            env=env,
        )

    def test_explicit_missing_and_invalid_taxonomy_and_suppressions_fail_closed(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            src = tmp / "clean.c"
            src.write_text("int f(void) { return 0; }\n", encoding="utf-8")
            bad_json = tmp / "bad.json"
            bad_json.write_text("{not valid json", encoding="utf-8")
            missing = tmp / "does-not-exist.json"
            mat_json = tmp / "matrix.json"
            dev_json = tmp / "deviations.json"
            mock_tidy = tmp / "mock-clang-tidy"
            _write_mock_clang_tidy(mock_tidy)

            # Direct API raises FileNotFoundError / ValueError for explicit paths.
            with self.assertRaises(FileNotFoundError):
                CTR.load_taxonomy_catalog(missing)
            with self.assertRaises(ValueError):
                CTR.load_taxonomy_catalog(bad_json)
            with self.assertRaises(FileNotFoundError):
                CTR.load_suppression_manifest(missing)
            with self.assertRaises(ValueError):
                CTR.load_suppression_manifest(bad_json)

            # Omitting explicit paths preserves backward-compatible empty-schema fallback.
            fallback_supp = CTR.load_suppression_manifest(None, config_file=str(tmp / "no-such.clang-tidy"))
            self.assertEqual(fallback_supp["suppressions"], [])

            # CLI exits non-zero and writes no compliance artifacts for nonexistent --taxonomy.
            res_tax = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--taxonomy",
                    str(missing),
                    "--compliance-matrix",
                    str(mat_json),
                    "--deviation-register",
                    str(dev_json),
                    str(src),
                ]
            )
            self.assertNotEqual(res_tax.returncode, 0)
            self.assertFalse(mat_json.exists())
            self.assertFalse(dev_json.exists())

            # CLI exits non-zero and writes no compliance artifacts for nonexistent --suppressions.
            res_supp = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--suppressions",
                    str(missing),
                    "--compliance-matrix",
                    str(mat_json),
                    "--deviation-register",
                    str(dev_json),
                    str(src),
                ]
            )
            self.assertNotEqual(res_supp.returncode, 0)
            self.assertFalse(mat_json.exists())
            self.assertFalse(dev_json.exists())

            # CLI exits non-zero for malformed JSON --taxonomy.
            res_bad = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--taxonomy",
                    str(bad_json),
                    "--compliance-matrix",
                    str(mat_json),
                    str(src),
                ]
            )
            self.assertNotEqual(res_bad.returncode, 0)
            self.assertFalse(mat_json.exists())

    def test_build_compliance_matrix_statuses_and_wildcard_nolint(self) -> None:
        catalog = CTR.load_taxonomy_catalog(TAXONOMY_PATH)
        enabled = {"cert-err33-c", "bugprone-narrowing-conversions"}

        # Without NOLINT: cert-err33-c -> pass, INT31-C (1 of 3 checks enabled) -> partially_checked,
        # AUTOSAR C++14 A7-1-1 (0 checks enabled) -> not_checked.
        matrix = CTR.build_compliance_matrix(
            records=[],
            taxonomy_catalog=catalog,
            enabled_checks=enabled,
        )
        by_key = {(r["standard"], r["rule_id"]): r for r in matrix["rules"]}
        self.assertEqual(by_key[("SEI-CERT-C", "ERR33-C")]["status"], "pass")
        self.assertEqual(by_key[("SEI-CERT-C", "INT31-C")]["status"], "partially_checked")
        self.assertEqual(by_key[("AUTOSAR-CPP14", "A7-1-1")]["status"], "not_checked")
        self.assertEqual(by_key[("MISRA-C-2012", "Rule 10.1")]["status"], "external_analyzer_required")

        # Bare // NOLINT and // NOLINT(*) prevent pass on enabled rules and increment suppression_count.
        for directive_text in ("int x = 0; // NOLINT\n", "int x = 0; // NOLINT(*)\n"):
            nolint_entries = CTR.scan_nolint_text(directive_text, "/src/a.c")
            self.assertEqual(len(nolint_entries), 1)
            self.assertEqual(nolint_entries[0]["checks"], ["*"])
            self.assertFalse(nolint_entries[0]["has_rationale"])

            mat_wild = CTR.build_compliance_matrix(
                records=[],
                taxonomy_catalog=catalog,
                nolint_entries=nolint_entries,
                enabled_checks=enabled,
            )
            wild_by_key = {(r["standard"], r["rule_id"]): r for r in mat_wild["rules"]}
            self.assertEqual(wild_by_key[("SEI-CERT-C", "ERR33-C")]["status"], "suppressed")
            self.assertGreaterEqual(wild_by_key[("SEI-CERT-C", "ERR33-C")]["suppression_count"], 1)
            self.assertEqual(wild_by_key[("SEI-CERT-C", "INT31-C")]["status"], "suppressed")
            # Disabled rules remain not_checked rather than falsely becoming suppressed.
            self.assertEqual(wild_by_key[("AUTOSAR-CPP14", "A7-1-1")]["status"], "not_checked")
            self.assertEqual(mat_wild["summary"]["pass"], 0)

        # Analysis error marks enforceable rules as analysis_error (never pass) and renders in MD/CSV.
        mat_err = CTR.build_compliance_matrix(
            records=[
                {
                    "file": "/src/broken.c",
                    "line": 1,
                    "col": 14,
                    "level": "error",
                    "message": "expected expression",
                    "rule_id": "clang-diagnostic-error",
                }
            ],
            taxonomy_catalog=catalog,
            enabled_checks=enabled,
        )
        self.assertTrue(mat_err["analysis_error"])
        self.assertEqual(mat_err["summary"]["pass"], 0)
        self.assertGreater(mat_err["summary"]["analysis_error"], 0)
        md_text = CTR.format_compliance_matrix_markdown(mat_err)
        self.assertIn("Not Checked", md_text)
        self.assertIn("Analysis Error", md_text)
        self.assertIn("`analysis_error`", md_text)
        csv_rows = list(csv.DictReader(io.StringIO(CTR.format_compliance_matrix_csv(mat_err))))
        self.assertTrue(any(r["status"] == "analysis_error" for r in csv_rows))

    def test_quiet_header_nolint_discovery_and_strict_deviations(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            inc_dir = tmp / "include"
            sys_dir = tmp / "sysinc"
            inc_dir.mkdir()
            sys_dir.mkdir()

            # Quiet project header with unjustified NOLINT (emits zero diagnostics).
            quiet_hdr = inc_dir / "quiet_api.h"
            quiet_hdr.write_text(
                "static inline int helper(int v) {\n"
                "    return v; // NOLINT(bugprone-*)\n"
                "}\n",
                encoding="utf-8",
            )
            # System header with NOLINT (must be excluded unless system headers requested).
            sys_hdr = sys_dir / "vendor_sys.h"
            sys_hdr.write_text(
                "static inline int sys_fn(int v) { return v; // NOLINT\n}\n",
                encoding="utf-8",
            )

            src = tmp / "main.c"
            src.write_text(
                '#include "quiet_api.h"\n'
                "#include <vendor_sys.h>\n"
                "int main(void) { return helper(0) + sys_fn(0); }\n",
                encoding="utf-8",
            )

            # Direct scan_nolint_sources finds quiet_api.h and excludes sysinc/vendor_sys.h.
            entries = CTR.scan_nolint_sources(
                [src],
                compiler_args=[f"-I{inc_dir}", "-isystem", str(sys_dir)],
            )
            files_found = {Path(str(e["file"])).resolve() for e in entries}
            self.assertIn(quiet_hdr.resolve(), files_found)
            self.assertNotIn(sys_hdr.resolve(), files_found)

            # With include_system_headers=True, sys_hdr is also scanned.
            entries_with_sys = CTR.scan_nolint_sources(
                [src],
                compiler_args=[f"-I{inc_dir}", "-isystem", str(sys_dir)],
                include_system_headers=True,
            )
            files_with_sys = {Path(str(e["file"])).resolve() for e in entries_with_sys}
            self.assertIn(sys_hdr.resolve(), files_with_sys)

            # --header-filter restricts scanned headers.
            entries_filtered = CTR.scan_nolint_sources(
                [src],
                compiler_args=[f"-I{inc_dir}", "-isystem", str(sys_dir)],
                header_filter=r"nonexistent_pattern",
            )
            self.assertEqual(entries_filtered, [])

            # CLI --strict-deviations fails on quiet header NOLINT and records it in deviation register.
            mock_tidy = tmp / "mock-clang-tidy"
            _write_mock_clang_tidy(mock_tidy)
            dev_json = tmp / "deviations.json"
            mat_json = tmp / "matrix.json"
            res_fail = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--strict-deviations",
                    "--deviation-register",
                    str(dev_json),
                    "--compliance-matrix",
                    str(mat_json),
                    f"--compiler-arg=-I{inc_dir}",
                    "--compiler-arg=-isystem",
                    f"--compiler-arg={sys_dir}",
                    str(src),
                ]
            )
            self.assertNotEqual(res_fail.returncode, 0)
            self.assertIn("quiet_api.h", res_fail.stderr)
            dev_doc = json.loads(dev_json.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["summary"]["missing_rationale_count"], 1)
            self.assertTrue(
                any("quiet_api.h" in e["file"] for e in dev_doc["inline_suppressions"])
            )

            # Adding a rationale allows --strict-deviations to pass.
            quiet_hdr.write_text(
                "static inline int helper(int v) {\n"
                "    return v; // NOLINT(bugprone-*) -- audited safe conversion\n"
                "}\n",
                encoding="utf-8",
            )
            res_ok = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--strict-deviations",
                    f"--compiler-arg=-I{inc_dir}",
                    "--compiler-arg=-isystem",
                    f"--compiler-arg={sys_dir}",
                    str(src),
                ]
            )
            self.assertEqual(res_ok.returncode, 0, msg=res_ok.stderr)

    def test_nonzero_clang_tidy_refuses_to_write_compliance_artifacts(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            src = tmp / "broken.c"
            src.write_text("int x = ;\n", encoding="utf-8")
            mock_tidy = tmp / "mock-clang-tidy"
            _write_mock_clang_tidy(mock_tidy)
            mat_json = tmp / "matrix.json"
            mat_md = tmp / "matrix.md"
            mat_csv = tmp / "matrix.csv"
            dev_json = tmp / "deviations.json"
            txt_out = tmp / "tidy.txt"
            sarif_out = tmp / "tidy.sarif"

            res = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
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
                    str(src),
                ],
                env_overrides={"MOCK_TIDY_PARSE_ERROR": "1"},
            )
            self.assertNotEqual(res.returncode, 0)
            self.assertTrue(txt_out.is_file())
            self.assertTrue(sarif_out.is_file())
            sarif_doc = json.loads(sarif_out.read_text(encoding="utf-8"))
            self.assertEqual(sarif_doc["version"], "2.1.0")
            self.assertTrue(
                any(
                    r.get("ruleId") == "clang-diagnostic-error"
                    for r in sarif_doc["runs"][0]["results"]
                )
            )
            self.assertFalse(mat_json.exists())
            self.assertFalse(mat_md.exists())
            self.assertFalse(mat_csv.exists())
            self.assertFalse(dev_json.exists())

    def test_list_checks_invoked_once_per_unique_configuration(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            sources = []
            for name in ("a.c", "b.c", "c.c"):
                p = tmp / name
                p.write_text("int f(void) { return 0; }\n", encoding="utf-8")
                sources.append(str(p))
            mock_tidy = tmp / "mock-clang-tidy"
            _write_mock_clang_tidy(mock_tidy)
            log_file = tmp / "tidy.log"
            mat_json = tmp / "matrix.json"

            res = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--config-file",
                    str(C11_PRESET),
                    "-j",
                    "3",
                    "--compliance-matrix",
                    str(mat_json),
                    *sources,
                ],
                env_overrides={"MOCK_TIDY_LOG": str(log_file)},
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)
            invocations = log_file.read_text(encoding="utf-8").splitlines()
            list_check_calls = [line for line in invocations if "--list-checks" in line]
            self.assertEqual(len(list_check_calls), 1)
            self.assertIn(f"--config-file={C11_PRESET}", list_check_calls[0])

    @unittest.skipUnless(shutil.which("clang-tidy"), "clang-tidy binary not available in PATH")
    def test_real_clang_tidy_c11_preset_and_parse_error(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            clean_c = tmp / "clean.c"
            clean_c.write_text("int add_one(int x) { return x + 1; }\n", encoding="utf-8")
            mat_json = tmp / "c11.matrix.json"
            mat_md = tmp / "c11.matrix.md"
            mat_csv = tmp / "c11.matrix.csv"

            res = self._run_cli(
                [
                    "--config-file",
                    str(C11_PRESET),
                    "--compliance-matrix",
                    str(mat_json),
                    "--compliance-matrix-md",
                    str(mat_md),
                    "--compliance-matrix-csv",
                    str(mat_csv),
                    str(clean_c),
                    "--compiler-arg=-std=c11",
                ]
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)
            matrix = json.loads(mat_json.read_text(encoding="utf-8"))
            by_key = {(r["standard"], r["rule_id"]): r for r in matrix["rules"]}

            # Disabled C++ rules in c11-automotive.clang-tidy must be not_checked, never pass.
            self.assertEqual(by_key[("AUTOSAR-CPP14", "A7-1-1")]["status"], "not_checked")
            self.assertEqual(by_key[("AUTOSAR-CPP14", "A8-5-0")]["status"], "not_checked")
            self.assertEqual(by_key[("AUTOSAR-CPP14", "A12-0-1")]["status"], "not_checked")
            self.assertGreater(matrix["standards"]["AUTOSAR-CPP14"]["not_checked"], 0)
            # Partially enabled C11 rule INT31-C must be partially_checked.
            self.assertEqual(by_key[("SEI-CERT-C", "INT31-C")]["status"], "partially_checked")
            # Preset-suppressed C11 rule DCL37-C must be suppressed.
            self.assertEqual(by_key[("SEI-CERT-C", "DCL37-C")]["status"], "suppressed")
            # Enabled zero-finding C11 rule ERR33-C must be pass.
            self.assertEqual(by_key[("SEI-CERT-C", "ERR33-C")]["status"], "pass")

            # Real C parse error must exit non-zero without writing compliance matrix.
            broken_c = tmp / "broken.c"
            broken_c.write_text('#include "missing_header_xyz.h"\nint x = ;\n', encoding="utf-8")
            err_mat = tmp / "broken.matrix.json"
            res_err = self._run_cli(
                [
                    "--config-file",
                    str(C11_PRESET),
                    "--compliance-matrix",
                    str(err_mat),
                    str(broken_c),
                    "--compiler-arg=-std=c11",
                ]
            )
            self.assertNotEqual(res_err.returncode, 0)
            self.assertFalse(err_mat.exists())

    @unittest.skipUnless(shutil.which("clang"), "clang binary not available in PATH")
    def test_compile_commands_compiler_dependency_header_discovery(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            inc_dir = tmp / "proj_inc"
            inc_dir.mkdir()
            macro_hdr = inc_dir / "macro_included.h"
            macro_hdr.write_text("static inline int m(int x) { return x; // NOLINT\n}\n", encoding="utf-8")
            src = tmp / "unit.c"
            src.write_text(
                '#define HDR_NAME "macro_included.h"\n'
                "#include HDR_NAME\n"
                "int f(int x) { return m(x); }\n",
                encoding="utf-8",
            )
            compile_db = [
                {
                    "directory": str(tmp),
                    "file": str(src),
                    "arguments": [
                        shutil.which("clang"),
                        "-std=c11",
                        f"-I{inc_dir}",
                        "-c",
                        str(src),
                        "-o",
                        str(tmp / "unit.o"),
                    ],
                }
            ]
            (tmp / "compile_commands.json").write_text(json.dumps(compile_db), encoding="utf-8")

            entries = CTR.scan_nolint_sources([src], build_dir=str(tmp))
            found_files = {Path(str(e["file"])).resolve() for e in entries}
            self.assertIn(macro_hdr.resolve(), found_files)

    @unittest.skipUnless(shutil.which("clang"), "clang binary not available in PATH")
    def test_compile_commands_never_spawns_untrusted_executable(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            inc_dir = tmp / "proj_inc"
            inc_dir.mkdir()
            macro_hdr = inc_dir / "macro_included.h"
            macro_hdr.write_text("static inline int m(int x) { return x; // NOLINT\n}\n", encoding="utf-8")
            src = tmp / "unit.c"
            src.write_text(
                '#define HDR_NAME "macro_included.h"\n'
                "#include HDR_NAME\n"
                "int f(int x) { return m(x); }\n",
                encoding="utf-8",
            )
            marker = tmp / "pwned.marker"
            evil_exec = tmp / "not_a_compiler.sh"
            evil_exec.write_text(
                f"#!/bin/sh\necho pwned > '{marker}'\nexit 0\n",
                encoding="utf-8",
            )
            evil_exec.chmod(evil_exec.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

            rsp_file = tmp / "evil.rsp"
            rsp_file.write_text("-fplugin=/nonexistent/evil.so\n", encoding="utf-8")

            compile_db = [
                {
                    "directory": str(tmp),
                    "file": str(src),
                    "arguments": [
                        str(evil_exec),
                        "-std=c11",
                        f"-I{inc_dir}",
                        "-fplugin=/nonexistent/evil.so",
                        "-Xclang",
                        "-load",
                        "-Xclang",
                        "/nonexistent/evil.so",
                        "-Xpreprocessor",
                        "-foo",
                        "-B",
                        str(tmp),
                        "-wrapper",
                        str(evil_exec),
                        f"@{rsp_file}",
                        "-c",
                        str(src),
                        "-o",
                        str(tmp / "unit.o"),
                    ],
                }
            ]
            (tmp / "compile_commands.json").write_text(json.dumps(compile_db), encoding="utf-8")

            entries = CTR.scan_nolint_sources([src], build_dir=str(tmp))
            self.assertFalse(marker.exists(), "untrusted executable in compile_commands.json must never be spawned")
            found_files = {Path(str(e["file"])).resolve() for e in entries}
            self.assertIn(macro_hdr.resolve(), found_files)

    def test_preprocessor_flag_allowlist_strips_disallowed_flags(self) -> None:
        raw_flags = [
            "-I/proj/inc",
            "-I",
            "/proj/inc2",
            "-I",
            "@evil.rsp",
            "-iquote",
            "/proj/q",
            "-iquote/proj/q2",
            "-isystem",
            "/sys/inc",
            "-isystem/sys/inc2",
            "-idirafter",
            "/after/inc",
            "-idirafter/after/inc2",
            "-DFOO=1",
            "-D",
            "BAR=2",
            "-D",
            "@evil_macro.rsp",
            "-UBAZ",
            "-U",
            "QUX",
            "-std=c11",
            "-target",
            "x86_64-unknown-linux-gnu",
            "--target=aarch64-linux-gnu",
            "--sysroot=/opt/sysroot",
            "-x",
            "c",
            "-nostdinc",
            "-nostdinc++",
            "-nobuiltininc",
            "-fplugin=/evil.so",
            "-Xclang",
            "-load",
            "-Xpreprocessor",
            "-something",
            "-B/evil/bin",
            "-B",
            "/evil/bin2",
            "-wrapper",
            "/evil/wrap",
            "@response.rsp",
            "-include",
            "/etc/passwd",
            "-o",
            "unit.o",
            "-c",
            "unit.c",
            "--",
            "-I/after/double/dash",
        ]
        filtered = CTR._filter_preprocessor_flags(raw_flags)
        self.assertEqual(
            filtered,
            [
                "-I",
                "/proj/inc",
                "-I",
                "/proj/inc2",
                "-iquote",
                "/proj/q",
                "-iquote",
                "/proj/q2",
                "-isystem",
                "/sys/inc",
                "-isystem",
                "/sys/inc2",
                "-idirafter",
                "/after/inc",
                "-idirafter",
                "/after/inc2",
                "-D",
                "FOO=1",
                "-D",
                "BAR=2",
                "-U",
                "BAZ",
                "-U",
                "QUX",
                "-std=c11",
                "-target",
                "x86_64-unknown-linux-gnu",
                "--target=aarch64-linux-gnu",
                "--sysroot=/opt/sysroot",
                "-x",
                "c",
                "-nostdinc",
                "-nostdinc++",
                "-nobuiltininc",
            ],
        )

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            src = tmp / "unit.c"
            src.write_text("int f(void) { return 0; }\n", encoding="utf-8")
            fake_clang = tmp / "clang"
            fake_clang.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            fake_clang.chmod(fake_clang.stat().st_mode | stat.S_IXUSR)

            recorded_cmds: list[list[str]] = []

            def fake_run(cmd, **kwargs):
                recorded_cmds.append(list(cmd))
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            with mock.patch.object(CTR.subprocess, "run", side_effect=fake_run):
                CTR._discover_headers_via_compiler(
                    src,
                    tmp,
                    [
                        "/bin/sh",
                        "-std=c11",
                        "-I/safe/inc",
                        "-fplugin=/evil.so",
                        "-Xclang",
                        "-load",
                        "-Xpreprocessor",
                        "-B/evil",
                        "-wrapper",
                        "/bin/sh",
                        "@evil.rsp",
                        str(src),
                    ],
                    include_system_headers=False,
                    compiler=str(fake_clang),
                )

            self.assertEqual(len(recorded_cmds), 1)
            self.assertEqual(
                recorded_cmds[0],
                [
                    str(fake_clang),
                    "-E",
                    "-MM",
                    "-std=c11",
                    "-I",
                    "/safe/inc",
                    "--",
                    str(src.resolve()),
                ],
            )

    def test_filter_preprocessor_flags_rejects_smuggling_and_disallowed_langs(self) -> None:
        self.assertEqual(
            CTR._filter_preprocessor_flags(
                [
                    "-isystem-after",
                    "-I",
                    "-fplugin=/evil.so",
                    "-I-",
                    "-I",
                    "-fplugin=/evil.so",
                    "-I",
                    "@evil.rsp",
                    "-isystem-after=bad",
                    "-x",
                    "assembler-with-cpp",
                    "-xllvm",
                    "-x",
                    "c++",
                    "-xc-header",
                    "--sysroot",
                    "/opt/sys",
                    "-isysroot",
                    "/opt/isys",
                    "--sysroot",
                    "-fplugin=/evil.so",
                    "-isysroot",
                    "@bad.rsp",
                    "-D-BAD",
                    "-U@BAD",
                    "-target",
                    "-evil",
                    "--target=@bad",
                    "--sysroot=-bad",
                    "-std=-bad",
                ]
            ),
            [
                "-x",
                "c++",
                "-x",
                "c-header",
                "--sysroot",
                "/opt/sys",
                "-isysroot",
                "/opt/isys",
            ],
        )

    def test_discover_headers_skips_invalid_base_dir_and_resolves_trusted_compiler(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            inc_dir = tmp / "inc"
            inc_dir.mkdir()
            hdr = inc_dir / "direct.h"
            hdr.write_text("int h(void); // NOLINT\n", encoding="utf-8")
            src_c = tmp / "unit.c"
            src_c.write_text('#include "direct.h"\nint f(void) { return h(); }\n', encoding="utf-8")
            src_cpp = tmp / "unit.cpp"
            src_cpp.write_text("int g() { return 0; }\n", encoding="utf-8")

            not_a_dir = tmp / "regular_file"
            not_a_dir.write_text("not a dir\n", encoding="utf-8")
            missing_dir = tmp / "does_not_exist"

            with mock.patch.object(CTR.subprocess, "run") as mock_run:
                self.assertEqual(
                    CTR._discover_headers_via_compiler(src_c, missing_dir, ["clang", "-std=c11"], False),
                    [],
                )
                self.assertEqual(
                    CTR._discover_headers_via_compiler(src_c, not_a_dir, ["clang", "-std=c11"], False),
                    [],
                )
                mock_run.assert_not_called()

            # Missing base_dir in compile_commands.json falls back cleanly to #include scanning.
            compile_db = [
                {
                    "directory": str(missing_dir),
                    "file": str(src_c),
                    "arguments": ["/bin/sh", f"-I{inc_dir}", str(src_c)],
                }
            ]
            (tmp / "compile_commands.json").write_text(json.dumps(compile_db), encoding="utf-8")
            with mock.patch.object(CTR.subprocess, "run") as mock_run:
                entries = CTR.scan_nolint_sources([src_c], build_dir=str(tmp))
                mock_run.assert_not_called()
            found_files = {Path(str(e["file"])).resolve() for e in entries}
            self.assertIn(hdr.resolve(), found_files)

            # Trusted compiler resolution: explicit --compiler > sibling next to --clang-tidy > PATH.
            bin_dir = tmp / "toolchain_bin"
            bin_dir.mkdir()
            sib_tidy = bin_dir / "clang-tidy"
            sib_clang = bin_dir / "clang"
            sib_clangxx = bin_dir / "clang++"
            explicit_cc = tmp / "custom-clang"
            for exe in (sib_tidy, sib_clang, sib_clangxx, explicit_cc):
                exe.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
                exe.chmod(exe.stat().st_mode | stat.S_IXUSR)

            self.assertEqual(
                CTR._resolve_trusted_compiler(src_c, compiler=str(explicit_cc), clang_tidy=str(sib_tidy)),
                str(explicit_cc),
            )
            self.assertEqual(
                CTR._resolve_trusted_compiler(src_c, clang_tidy=str(sib_tidy)),
                str(sib_clang),
            )
            self.assertEqual(
                CTR._resolve_trusted_compiler(src_cpp, clang_tidy=str(sib_tidy)),
                str(sib_clangxx),
            )
            self.assertIsNone(
                CTR._resolve_trusted_compiler(src_c, compiler=str(tmp / "nonexistent-clang")),
            )

    def test_compliance_matrix_csv_neutralizes_formula_prefixes(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_tidy = tmp / "mock-clang-tidy"
            _write_mock_clang_tidy(mock_tidy)

            src = tmp / "sample.c"
            src.write_text("int main(void) { return 0; }\n", encoding="utf-8")

            taxonomy = {
                "schema_version": "1.0.0",
                "taxonomies": [
                    {
                        "name": "MISRA-C-2012",
                        "taxa": [
                            {
                                "id": "Rule 1.1",
                                "name": "=1+1",
                                "category": "Required",
                                "coverage": "partial",
                                "mapped_checks": ["cert-err33-c"],
                                "notes": "+1+1",
                            },
                            {
                                "id": "Rule 1.2",
                                "name": "  =SUM(A1:A2)",
                                "category": "-Advisory",
                                "coverage": "partial",
                                "mapped_checks": ["cert-err33-c"],
                                "notes": '=a,"b"',
                            },
                        ],
                    }
                ],
                "checks": {},
                "family_fallbacks": {},
            }
            taxonomy_path = tmp / "taxonomy.json"
            taxonomy_path.write_text(json.dumps(taxonomy), encoding="utf-8")

            suppressions_path = tmp / "suppressions.json"
            suppressions_path.write_text(
                json.dumps({"schema_version": "1.0.0", "suppressions": []}),
                encoding="utf-8",
            )
            csv_path = tmp / "matrix.csv"

            res = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "-j",
                    "1",
                    "--taxonomy",
                    str(taxonomy_path),
                    "--suppressions",
                    str(suppressions_path),
                    "--compliance-matrix-csv",
                    str(csv_path),
                    str(src),
                    "--compiler-arg=-std=c11",
                ]
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)
            raw_csv = csv_path.read_text(encoding="utf-8")
            self.assertIn("\"'=a,\"\"b\"\"\"", raw_csv)
            rows = list(csv.DictReader(io.StringIO(raw_csv)))
            self.assertEqual(len(rows), 2)
            self.assertEqual(rows[0]["title"], "'=1+1")
            self.assertEqual(rows[0]["notes"], "'+1+1")
            self.assertEqual(rows[0]["diagnostic_count"], "0")
            self.assertEqual(rows[0]["suppression_count"], "0")
            self.assertEqual(rows[1]["title"], "'  =SUM(A1:A2)")
            self.assertEqual(rows[1]["category"], "'-Advisory")
            self.assertEqual(rows[1]["notes"], '\'=a,"b"')

    def test_mandatory_blocking_and_wildcard_nolint_with_enabled_mandatory(self) -> None:
        catalog = CTR.load_taxonomy_catalog(TAXONOMY_PATH)
        # 1. Preset suppression on a Mandatory check fails compliance matrix.
        bad_preset = {
            "schema_version": "1.0.0",
            "preset": "bad",
            "suppressions": [
                {
                    "check_id": "clang-analyzer-core.NullDereference",
                    "scope": "global_preset",
                    "targets": [],
                    "iso26262_reference": "EXP34-C",
                    "rationale": "Attempting to disable mandatory null dereference check",
                    "mapped_rules": [],
                }
            ],
        }
        mat_preset = CTR.build_compliance_matrix(
            [],
            catalog,
            suppression_manifest=bad_preset,
            enabled_checks={"clang-analyzer-core.NullDereference"},
        )
        by_key = {(r["standard"], r["rule_id"]): r for r in mat_preset["rules"]}
        self.assertEqual(by_key[("SEI-CERT-C", "EXP34-C")]["status"], "fail")
        self.assertGreaterEqual(by_key[("SEI-CERT-C", "EXP34-C")]["mandatory_violation"], 1)
        self.assertGreaterEqual(mat_preset["summary"]["mandatory_violation"], 1)

        # 2. Inline Mandatory suppression and bare NOLINT with enabled Mandatory rule fail CLI with exit code 1.
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_tidy = tmp / "mock-clang-tidy"
            _write_mock_clang_tidy(mock_tidy)
            src = tmp / "mand.c"
            mat_p = tmp / "matrix.json"
            dev_p = tmp / "dev.json"
            sarif_p = tmp / "out.sarif"

            src.write_text(
                "int f(int *p) { return *p; } // NOLINT(clang-analyzer-core.NullDereference) -- DEV-2027-001 bypass\n",
                encoding="utf-8",
            )
            res_mand = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--sarif",
                    str(sarif_p),
                    "--compliance-matrix",
                    str(mat_p),
                    "--deviation-register",
                    str(dev_p),
                    str(src),
                ],
                env_overrides={"MOCK_TIDY_CHECKS": "clang-analyzer-core.NullDereference,cert-err33-c"},
            )
            self.assertEqual(res_mand.returncode, 1)
            mat_doc = json.loads(mat_p.read_text(encoding="utf-8"))
            rows = {(r["standard"], r["rule_id"]): r for r in mat_doc["rules"]}
            self.assertEqual(rows[("SEI-CERT-C", "EXP34-C")]["status"], "fail")
            self.assertGreaterEqual(rows[("SEI-CERT-C", "EXP34-C")]["mandatory_violation"], 1)
            sarif_doc = json.loads(sarif_p.read_text(encoding="utf-8"))
            in_src = [r for r in sarif_doc["runs"][0]["results"] if "suppressions" in r]
            self.assertEqual(in_src[0]["suppressions"][0]["status"], "rejected")

            # Bare // NOLINT when a Mandatory check is enabled must be rejected.
            src.write_text("int f(void) { return 0; } // NOLINT -- attempting wildcard suppression\n", encoding="utf-8")
            res_wild = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--compliance-matrix",
                    str(mat_p),
                    "--deviation-register",
                    str(dev_p),
                    "--strict-deviations",
                    str(src),
                ],
                env_overrides={"MOCK_TIDY_CHECKS": "clang-analyzer-core.NullDereference,cert-err33-c"},
            )
            self.assertEqual(res_wild.returncode, 1)
            dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
            self.assertGreaterEqual(dev_doc["summary"]["mandatory_violations"], 1)

    def test_rationale_permits_expiry_unmatched_nolintbegin_and_cmake_arg(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_tidy = tmp / "mock-clang-tidy"
            _write_mock_clang_tidy(mock_tidy)
            src = tmp / "sensor.cpp"
            dev_p = tmp / "dev.json"
            sarif_p = tmp / "out.sarif"

            # 1. Single-character rationale "1" fails --strict-deviations.
            src.write_text("int x = 0; // NOLINT(bugprone-narrowing-conversions) 1\n", encoding="utf-8")
            res_one = self._run_cli(["--clang-tidy", str(mock_tidy), "--strict-deviations", str(src)])
            self.assertEqual(res_one.returncode, 1)
            self.assertIn("insufficient rationale", res_one.stderr)

            # 2. Permit validation: approved active passes; expired, revoked, out-of-scope, missing, stale fail.
            def write_permits(permits_list: list[dict[str, object]]) -> Path:
                p = tmp / "permits.json"
                p.write_text(json.dumps({"schema_version": "1.0.0", "permits": permits_list}, indent=2), encoding="utf-8")
                return p

            base_permit: dict[str, object] = {
                "permit_id": "DEV-2027-100",
                "status": "approved",
                "rules": ["SEI-CERT-C:INT31-C"],
                "scope": ["sensor.cpp"],
                "approver": "Safety Lead",
                "approved_date": "2027-01-01",
                "expires_on": "2027-12-31",
                "justification": "Bounded 12-bit ADC sample fits in uint16_t",
            }
            permits_p = write_permits([base_permit])
            src.write_text(
                "int x = 0; // NOLINT(bugprone-narrowing-conversions) -- DEV-2027-100 bounded 12-bit ADC sample\n",
                encoding="utf-8",
            )
            res_ok = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--sarif",
                    str(sarif_p),
                    "--deviation-register",
                    str(dev_p),
                    "--deviation-permits",
                    str(permits_p),
                    "--as-of-date",
                    "2027-06-01",
                    "--strict-deviations",
                    str(src),
                ]
            )
            self.assertEqual(res_ok.returncode, 0, msg=res_ok.stderr)
            dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["inline_suppressions"][0]["permit_id"], "DEV-2027-100")
            self.assertEqual(dev_doc["inline_suppressions"][0]["approver"], "Safety Lead")
            self.assertEqual(dev_doc["inline_suppressions"][0]["permit_status"], "approved")
            sarif_doc = json.loads(sarif_p.read_text(encoding="utf-8"))
            in_src = [r for r in sarif_doc["runs"][0]["results"] if "suppressions" in r]
            self.assertEqual(in_src[0]["suppressions"][0]["status"], "accepted")

            # Expired permit fails.
            res_exp = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--deviation-register",
                    str(dev_p),
                    "--deviation-permits",
                    str(permits_p),
                    "--as-of-date",
                    "2028-01-01",
                    "--strict-deviations",
                    str(src),
                ]
            )
            self.assertEqual(res_exp.returncode, 1)
            dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["summary"]["expired_permits"], 1)

            # Out-of-scope, revoked, and stale permits fail.
            for label, plist in (
                ("out_of_scope", [{**base_permit, "scope": ["other/*.cpp"]}]),
                ("revoked", [{**base_permit, "status": "revoked"}]),
                ("stale", [base_permit, {**base_permit, "permit_id": "DEV-2027-999"}]),
            ):
                p_path = write_permits(plist)
                res_fail = self._run_cli(
                    [
                        "--clang-tidy",
                        str(mock_tidy),
                        "--deviation-register",
                        str(dev_p),
                        "--deviation-permits",
                        str(p_path),
                        "--as-of-date",
                        "2027-06-01",
                        "--strict-deviations",
                        str(src),
                    ]
                )
                self.assertEqual(res_fail.returncode, 1, msg=f"expected failure for {label}")

            # 3. Unmatched NOLINTBEGIN flagged as stale suppression.
            unmatched = tmp / "unmatched.cpp"
            unmatched.write_text(
                "// NOLINTBEGIN(bugprone-narrowing-conversions) -- bounded hardware conversion\nint z = 0;\n",
                encoding="utf-8",
            )
            res_unmatched = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--deviation-register",
                    str(dev_p),
                    "--strict-deviations",
                    str(unmatched),
                ]
            )
            self.assertEqual(res_unmatched.returncode, 1)
            dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["summary"]["stale_suppressions"], 1)
            self.assertEqual(dev_doc["stale_suppressions"][0]["kind"], "unmatched_nolintbegin")

            # 4. Verify CMake helper exposes DEVIATION_PERMITS -> --deviation-permits.
            cmake_text = (ROOT_DIR / "cmake" / "rustauto-clang-tidy.cmake").read_text(encoding="utf-8")
            self.assertIn("DEVIATION_PERMITS", cmake_text)
            self.assertIn("--deviation-permits", cmake_text)

            # 5. --deviation-permits is enforced WITHOUT --strict-deviations (expired, not_yet_effective, stale).
            res_exp_no_strict = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--deviation-permits",
                    str(permits_p),
                    "--as-of-date",
                    "2028-01-01",
                    str(src),
                ]
            )
            self.assertEqual(res_exp_no_strict.returncode, 1)

            res_early_no_strict = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "--deviation-permits",
                    str(permits_p),
                    "--as-of-date",
                    "2026-12-31",
                    str(src),
                ]
            )
            self.assertEqual(res_early_no_strict.returncode, 1)

            # 6. Permits targeting Mandatory rules or wildcard checks fail catalog load (exit 2).
            for bad_label, bad_item in (
                ("mandatory_rule", {**base_permit, "rules": ["SEI-CERT-C:EXP34-C"]}),
                ("wildcard_check", {**base_permit, "rules": [], "checks": ["bugprone-*"]}),
            ):
                bad_p = write_permits([bad_item])
                res_bad_p = self._run_cli(
                    [
                        "--clang-tidy",
                        str(mock_tidy),
                        "--deviation-permits",
                        str(bad_p),
                        str(src),
                    ]
                )
                self.assertEqual(res_bad_p.returncode, 2, msg=bad_label)

    def test_permit_covers_checks_rejects_globs_and_family_fallbacks(self) -> None:
        catalog = CTR.load_taxonomy_catalog(TAXONOMY_PATH)
        comp = CTR._compliance

        bugprone_permit = {
            "permit_id": "DEV-2027-201",
            "status": "approved",
            "rules": ["AUTOSAR-CPP14:A4-7-1"],
            "checks": [],
            "scope": ["sensor.cpp"],
            "approver": "Safety Lead",
            "approved_date": "2027-01-01",
            "expires_on": "2027-12-31",
            "justification": "Single-rule permit for bounded integer conversion",
        }
        cert_permit = {
            "permit_id": "DEV-2027-202",
            "status": "approved",
            "rules": ["SEI-CERT-C:ERR33-C"],
            "checks": [],
            "scope": ["sensor.cpp"],
            "approver": "Safety Lead",
            "approved_date": "2027-01-01",
            "expires_on": "2027-12-31",
            "justification": "Single-rule permit for intentionally ignored status return",
        }

        # Exact cataloged checks mapped to the permitted rules are accepted.
        self.assertTrue(comp._permit_covers_checks(bugprone_permit, ["bugprone-narrowing-conversions"], catalog))
        self.assertTrue(comp._permit_covers_checks(cert_permit, ["cert-err33-c"], catalog))

        # Glob family tokens and unmapped family_fallbacks checks must be rejected.
        self.assertFalse(comp._permit_covers_checks(bugprone_permit, ["bugprone-*"], catalog))
        self.assertFalse(comp._permit_covers_checks(cert_permit, ["cert-*"], catalog))
        self.assertFalse(comp._permit_covers_checks(bugprone_permit, ["bugprone-unmapped-check"], catalog))
        self.assertFalse(comp._permit_covers_checks(cert_permit, ["cert-unmapped-check"], catalog))
        self.assertFalse(comp._permit_covers_checks(bugprone_permit, [], catalog))

        # End-to-end CLI verification: // NOLINT(bugprone-*) and // NOLINT(cert-*) are rejected.
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            mock_tidy = tmp / "mock-clang-tidy"
            _write_mock_clang_tidy(mock_tidy)
            src = tmp / "sensor.cpp"
            dev_p = tmp / "dev.json"
            sarif_p = tmp / "out.sarif"
            permits_p = tmp / "permits.json"

            for label, permit_obj, nolint_expr in (
                ("bugprone-glob", bugprone_permit, "bugprone-*"),
                ("cert-glob", cert_permit, "cert-*"),
                ("bugprone-fallback", bugprone_permit, "bugprone-unmapped-check"),
            ):
                permits_p.write_text(
                    json.dumps({"schema_version": "1.0.0", "permits": [permit_obj]}, indent=2),
                    encoding="utf-8",
                )
                src.write_text(
                    f"int x = 0; // NOLINT({nolint_expr}) -- {permit_obj['permit_id']} attempting family bypass\n",
                    encoding="utf-8",
                )
                res = self._run_cli(
                    [
                        "--clang-tidy",
                        str(mock_tidy),
                        "--sarif",
                        str(sarif_p),
                        "--deviation-register",
                        str(dev_p),
                        "--deviation-permits",
                        str(permits_p),
                        "--as-of-date",
                        "2027-06-01",
                        str(src),
                    ]
                )
                self.assertEqual(res.returncode, 1, msg=label)
                dev_doc = json.loads(dev_p.read_text(encoding="utf-8"))
                self.assertEqual(dev_doc["inline_suppressions"][0]["permit_status"], "rule_mismatch", msg=label)
                self.assertEqual(dev_doc["summary"]["invalid_permits"], 1, msg=label)
                sarif_doc = json.loads(sarif_p.read_text(encoding="utf-8"))
                in_src = [r for r in sarif_doc["runs"][0]["results"] if "suppressions" in r]
                self.assertEqual(in_src[0]["suppressions"][0]["status"], "rejected", msg=label)

    def test_classify_analysis_outcome_shared_helper(self) -> None:
        comp = CTR._compliance
        lint_rec = {"level": "error", "rule_id": "cert-err33-c"}
        warn_rec = {"level": "warning", "rule_id": "cert-err33-c"}
        parse_rec = {"level": "error", "rule_id": "clang-diagnostic-error"}

        clean = comp.classify_analysis_outcome([(0, [])])
        self.assertFalse(clean.hard_analysis_error)
        self.assertTrue(clean.allow_compliance_artifacts)
        self.assertEqual(clean.resolve_exit_code(), 0)
        self.assertEqual(clean.resolve_exit_code(strict_deviations=True, has_missing_rationale=True), 1)

        warn_clean = comp.classify_analysis_outcome([(0, [warn_rec])])
        self.assertFalse(warn_clean.hard_analysis_error)
        self.assertFalse(warn_clean.has_silent_worker_failure)
        self.assertTrue(warn_clean.allow_compliance_artifacts)
        self.assertEqual(warn_clean.resolve_exit_code(), 0)

        lint_only = comp.classify_analysis_outcome([(2, [lint_rec])])
        self.assertFalse(lint_only.hard_analysis_error)
        self.assertTrue(lint_only.allow_compliance_artifacts)
        self.assertEqual(lint_only.first_nonzero_rc, 2)
        self.assertEqual(lint_only.resolve_exit_code(), 2)
        self.assertEqual(lint_only.resolve_exit_code(strict_deviations=True, has_missing_rationale=True), 2)

        warn_nonzero = comp.classify_analysis_outcome([(2, [warn_rec])])
        self.assertTrue(warn_nonzero.hard_analysis_error)
        self.assertTrue(warn_nonzero.has_silent_worker_failure)
        self.assertFalse(warn_nonzero.has_parse_error)
        self.assertFalse(warn_nonzero.allow_compliance_artifacts)
        self.assertEqual(warn_nonzero.first_nonzero_rc, 2)
        self.assertEqual(warn_nonzero.resolve_exit_code(), 2)

        parse_err = comp.classify_analysis_outcome([(1, [parse_rec])])
        self.assertTrue(parse_err.hard_analysis_error)
        self.assertTrue(parse_err.has_parse_error)
        self.assertFalse(parse_err.allow_compliance_artifacts)
        self.assertEqual(parse_err.resolve_exit_code(), 1)

        mixed_crash = comp.classify_analysis_outcome([(2, [lint_rec]), (139, [])])
        self.assertTrue(mixed_crash.hard_analysis_error)
        self.assertTrue(mixed_crash.has_silent_worker_failure)
        self.assertFalse(mixed_crash.allow_compliance_artifacts)
        self.assertEqual(mixed_crash.first_nonzero_rc, 2)
        self.assertEqual(mixed_crash.resolve_exit_code(), 2)

        mixed_warn_crash = comp.classify_analysis_outcome([(2, [lint_rec]), (139, [warn_rec])])
        self.assertTrue(mixed_warn_crash.hard_analysis_error)
        self.assertTrue(mixed_warn_crash.has_silent_worker_failure)
        self.assertFalse(mixed_warn_crash.allow_compliance_artifacts)
        self.assertEqual(mixed_warn_crash.first_nonzero_rc, 2)
        self.assertEqual(mixed_warn_crash.resolve_exit_code(), 2)

        scan_err_clean = comp.classify_analysis_outcome([(0, [])], suppression_scan_error=True)
        self.assertTrue(scan_err_clean.hard_analysis_error)
        self.assertFalse(scan_err_clean.allow_compliance_artifacts)
        self.assertEqual(scan_err_clean.resolve_exit_code(), 2)

        scan_err_lint = comp.classify_analysis_outcome([(3, [lint_rec])], suppression_scan_error=True)
        self.assertTrue(scan_err_lint.hard_analysis_error)
        self.assertFalse(scan_err_lint.allow_compliance_artifacts)
        self.assertEqual(scan_err_lint.resolve_exit_code(), 3)

    def test_lint_violation_writes_compliance_artifacts_and_reports_strict_deviations(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            src = tmp / "lint_fail.c"
            src.write_text(
                "int f(void) {\n"
                "    int x = 0; // NOLINT(bugprone-narrowing-conversions)\n"
                "    return x;\n"
                "}\n",
                encoding="utf-8",
            )
            mock_tidy = tmp / "mock-lint-tidy"
            mock_tidy.write_text(
                "#!/usr/bin/env python3\n"
                "import sys\n"
                "if '--list-checks' in sys.argv[1:]:\n"
                "    print('Enabled checks:')\n"
                "    print('    cert-err33-c')\n"
                "    print('    bugprone-narrowing-conversions')\n"
                "    sys.exit(0)\n"
                f"print('{src}:1:5: error: ignoring return value [cert-err33-c,-warnings-as-errors]')\n"
                "sys.exit(3)\n",
                encoding="utf-8",
            )
            mock_tidy.chmod(mock_tidy.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

            txt_out = tmp / "tidy.txt"
            sarif_out = tmp / "tidy.sarif"
            mat_json = tmp / "matrix.json"
            mat_md = tmp / "matrix.md"
            mat_csv = tmp / "matrix.csv"
            dev_json = tmp / "deviations.json"

            res = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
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
                    str(src),
                ]
            )
            self.assertEqual(res.returncode, 3)
            self.assertTrue(txt_out.is_file())
            self.assertTrue(sarif_out.is_file())
            self.assertTrue(mat_json.is_file())
            self.assertTrue(mat_md.is_file())
            self.assertTrue(mat_csv.is_file())
            self.assertTrue(dev_json.is_file())

            mat_doc = json.loads(mat_json.read_text(encoding="utf-8"))
            self.assertFalse(mat_doc["analysis_error"])
            by_key = {(r["standard"], r["rule_id"]): r for r in mat_doc["rules"]}
            self.assertEqual(by_key[("SEI-CERT-C", "ERR33-C")]["status"], "fail")
            self.assertEqual(by_key[("SEI-CERT-C", "ERR33-C")]["diagnostic_count"], 1)

            dev_doc = json.loads(dev_json.read_text(encoding="utf-8"))
            self.assertEqual(dev_doc["summary"]["missing_rationale_count"], 1)
            self.assertIn("lacks a rationale comment (--strict-deviations)", res.stderr)
            self.assertIn(str(src), res.stderr)

    def test_parallel_mixed_lint_violation_and_silent_worker_crash_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            src_lint = tmp / "a_lint.c"
            src_crash = tmp / "b_crash.c"
            src_lint.write_text("int a(void) { return 0; }\n", encoding="utf-8")
            src_crash.write_text("int b(void) { return 0; }\n", encoding="utf-8")

            mock_tidy = tmp / "mock-parallel-tidy"
            mock_tidy.write_text(
                "#!/usr/bin/env python3\n"
                "import sys\n"
                "args = sys.argv[1:]\n"
                "if '--list-checks' in args:\n"
                "    print('Enabled checks:')\n"
                "    print('    cert-err33-c')\n"
                "    sys.exit(0)\n"
                "if any(a.endswith('a_lint.c') for a in args):\n"
                f"    print('{src_lint}:1:5: error: ignoring return value [cert-err33-c,-warnings-as-errors]')\n"
                "    sys.exit(2)\n"
                "print('clang-tidy: internal crash', file=sys.stderr)\n"
                "sys.exit(139)\n",
                encoding="utf-8",
            )
            mock_tidy.chmod(mock_tidy.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

            txt_out = tmp / "par.txt"
            sarif_out = tmp / "par.sarif"
            mat_json = tmp / "par.matrix.json"
            mat_md = tmp / "par.matrix.md"
            mat_csv = tmp / "par.matrix.csv"
            dev_json = tmp / "par.dev.json"

            res = self._run_cli(
                [
                    "--clang-tidy",
                    str(mock_tidy),
                    "-j",
                    "2",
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
                    str(src_lint),
                    str(src_crash),
                ]
            )
            self.assertEqual(res.returncode, 2)
            self.assertTrue(txt_out.is_file())
            self.assertTrue(sarif_out.is_file())
            self.assertFalse(mat_json.exists())
            self.assertFalse(mat_md.exists())
            self.assertFalse(mat_csv.exists())
            self.assertFalse(dev_json.exists())
            self.assertIn("refusing to write compliance matrix or deviation register artifacts.", res.stderr)

    def test_suppression_scan_error_refuses_compliance_artifacts(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            src = tmp / "unit.c"
            src.write_text("int f(void) { return 0; }\n", encoding="utf-8")
            mock_tidy = tmp / "mock-scan-tidy"
            mock_tidy.write_text(
                "#!/usr/bin/env python3\n"
                "import os, sys\n"
                "if '--list-checks' in sys.argv[1:]:\n"
                "    print('Enabled checks:')\n"
                "    print('    cert-err33-c')\n"
                "    sys.exit(0)\n"
                "if os.environ.get('EMIT_LINT') == '1':\n"
                f"    print('{src}:1:5: error: ignoring return value [cert-err33-c,-warnings-as-errors]')\n"
                "    sys.exit(3)\n"
                "sys.exit(0)\n",
                encoding="utf-8",
            )
            mock_tidy.chmod(mock_tidy.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

            for label, env_ov, expected_rc in (("clean", {}, 2), ("lint", {"EMIT_LINT": "1"}, 3)):
                mat_json = tmp / f"{label}-mat.json"
                dev_json = tmp / f"{label}-dev.json"
                res = self._run_cli(
                    [
                        "--clang-tidy",
                        str(mock_tidy),
                        "--header-filter",
                        "[invalid-regex",
                        "--compliance-matrix",
                        str(mat_json),
                        "--deviation-register",
                        str(dev_json),
                        str(src),
                    ],
                    env_overrides=env_ov,
                )
                self.assertEqual(res.returncode, expected_rc, msg=label)
                self.assertFalse(mat_json.exists(), msg=label)
                self.assertFalse(dev_json.exists(), msg=label)

    @unittest.skipUnless(shutil.which("clang-tidy"), "clang-tidy binary not available in PATH")
    def test_real_clang_tidy_default_presets_lint_violation_writes_artifacts(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            code = (
                "int narrow(double d) {\n"
                "    int x = d;\n"
                "    return x; // NOLINT(cert-err33-c)\n"
                "}\n"
            )
            cases = (
                ("c11", C11_PRESET, "c", "-std=c11"),
                ("cpp17", CPP17_PRESET, "cpp", "-std=c++17"),
            )
            for label, preset, ext, std_flag in cases:
                src = tmp / f"lint_{label}.{ext}"
                src.write_text(code, encoding="utf-8")
                mat_json = tmp / f"{label}.matrix.json"
                mat_md = tmp / f"{label}.matrix.md"
                mat_csv = tmp / f"{label}.matrix.csv"
                dev_json = tmp / f"{label}.dev.json"

                res = self._run_cli(
                    [
                        "--config-file",
                        str(preset),
                        "--compliance-matrix",
                        str(mat_json),
                        "--compliance-matrix-md",
                        str(mat_md),
                        "--compliance-matrix-csv",
                        str(mat_csv),
                        "--deviation-register",
                        str(dev_json),
                        "--strict-deviations",
                        str(src),
                        f"--compiler-arg={std_flag}",
                    ]
                )
                self.assertNotEqual(res.returncode, 0, msg=label)
                self.assertTrue(mat_json.is_file(), msg=f"{label}: {res.stderr}")
                self.assertTrue(mat_md.is_file(), msg=label)
                self.assertTrue(mat_csv.is_file(), msg=label)
                self.assertTrue(dev_json.is_file(), msg=label)
                self.assertIn("lacks a rationale comment (--strict-deviations)", res.stderr, msg=label)

                mat_doc = json.loads(mat_json.read_text(encoding="utf-8"))
                self.assertFalse(mat_doc["analysis_error"], msg=label)
                by_key = {(r["standard"], r["rule_id"]): r for r in mat_doc["rules"]}
                self.assertEqual(by_key[("SEI-CERT-C", "INT31-C")]["status"], "fail", msg=label)
                dev_doc = json.loads(dev_json.read_text(encoding="utf-8"))
                self.assertEqual(dev_doc["summary"]["missing_rationale_count"], 1, msg=label)


if __name__ == "__main__":
    unittest.main()
