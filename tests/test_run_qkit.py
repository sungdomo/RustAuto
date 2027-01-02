"""Host unit tests for scripts/run-qkit.py."""

from __future__ import annotations

import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from unittest import mock

ROOT_DIR = Path(__file__).resolve().parent.parent
SCRIPTS_DIR = ROOT_DIR / "scripts"
SCRIPT = SCRIPTS_DIR / "run-qkit.py"


def _load_run_qkit():
    if str(SCRIPTS_DIR) not in sys.path:
        sys.path.insert(0, str(SCRIPTS_DIR))
    spec = importlib.util.spec_from_file_location("test_run_qkit_mod", str(SCRIPT))
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


run_qkit_mod = _load_run_qkit()


def _make_elf32_with_stack_sizes(payload: bytes = b"") -> bytes:
    """Build a minimal valid little-endian ELF32 object containing .stack_sizes."""
    import elf32_util

    stack_data = payload or b"\x00\x00\x00\x00\x10"
    return elf32_util.build_elf32(
        e_type=elf32_util.ET_REL,
        e_machine=elf32_util.EM_TRICORE,
        sections=(elf32_util.Elf32SectionSpec(name=".stack_sizes", data=stack_data),),
    )


def _write_exec(path: Path, content: str) -> None:
    path.write_text(content, encoding="utf-8")
    path.chmod(0o755)


def _create_mock_prefix(
    prefix: Path,
    *,
    target: str = "tricore-tc18-unknown-none-eabi",
    extra_bins: list[str] | None = None,
    sleep_sec: float = 0.0,
) -> None:
    bin_dir = prefix / "bin"
    sysroot_dir = prefix / "lib" / "rustlib" / target / "lib"
    bin_dir.mkdir(parents=True, exist_ok=True)
    sysroot_dir.mkdir(parents=True, exist_ok=True)
    (sysroot_dir / "libcore.rlib").write_bytes(b"mock-core")
    (sysroot_dir / "libcompiler_builtins.rlib").write_bytes(b"mock-builtins")

    sleep_line = f"time.sleep({sleep_sec!r})\n" if sleep_sec > 0 else ""

    _write_exec(
        bin_dir / "rustauto-self-test",
        f"#!{sys.executable}\n"
        "import json, sys, time\n"
        f"{sleep_line}"
        "print(json.dumps({'schema_version': '1', 'tool': 'rustauto-self-test', 'passed': True, 'exit_code': 0, 'checks': [{'category': 'manifest', 'exit_code': 0, 'status': 'pass'}], 'warnings': []}))\n"
        "sys.exit(0)\n",
    )
    _write_exec(
        bin_dir / "rustauto-safety-check",
        f"#!{sys.executable}\n"
        "import json, os, pathlib, sys, time\n"
        f"{sleep_line}"
        "args = sys.argv[1:]\n"
        "if 'panic=unwind' in args:\n"
        "    sys.stderr.write('rejected: panic=unwind not allowed\\n')\n"
        "    sys.exit(1)\n"
        "if '-C' in args and 'overflow-checks=yes' not in args:\n"
        "    sys.stderr.write('rejected: overflow-checks required\\n')\n"
        "    sys.exit(1)\n"
        "mp = os.environ.get('RUSTAUTO_AUDIT_MANIFEST')\n"
        "if mp:\n"
        "    pathlib.Path(mp).write_text(json.dumps({'ok': True}), encoding='utf-8')\n"
        "sys.exit(0)\n",
    )

    elf_hex_by_opt = {
        opt: _make_elf32_with_stack_sizes(f"opt={opt}".encode("ascii")).hex()
        for opt in ("0", "1", "2", "3", "s", "z")
    }
    _write_exec(
        bin_dir / "rustc",
        f"#!{sys.executable}\n"
        "import pathlib, sys, time\n"
        f"{sleep_line}"
        f"ELFS = {elf_hex_by_opt!r}\n"
        "args = sys.argv[1:]\n"
        "out_path = pathlib.Path(args[args.index('-o') + 1])\n"
        "src_path = next(a for a in args if a.endswith('.rs'))\n"
        "if pathlib.Path(src_path).name == 'bad.rs':\n"
        "    sys.stderr.write('syntax error\\n')\n"
        "    sys.exit(1)\n"
        "opt = '2'\n"
        "for a in args:\n"
        "    if a.startswith('opt-level='):\n"
        "        opt = a.split('=', 1)[1]\n"
        "out_path.write_bytes(bytes.fromhex(ELFS.get(opt, ELFS['2'])))\n"
        "sys.exit(0)\n",
    )

    for name in extra_bins or []:
        _write_exec(bin_dir / name, f"#!/bin/sh\n# {name}\nexit 0\n")


def _load_run_qkit_module():
    spec = importlib.util.spec_from_file_location("run_qkit_under_test", SCRIPT)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _write_exec(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    path.chmod(0o755)


def _build_elf32_with_symbols(symbols: list[tuple[str, int]]) -> bytes:
    """Build a minimal little-endian ELF32 file with SHT_SYMTAB entries."""
    import elf32_util

    return elf32_util.build_elf32(
        e_type=elf32_util.ET_EXEC,
        e_machine=elf32_util.EM_TRICORE,
        e_entry=0x80000000,
        symbols=[
            elf32_util.Elf32SymbolSpec(name=name, st_value=value, st_size=0, st_info=0x12)
            for name, value in symbols
        ],
    )


class TestRunQkit(unittest.TestCase):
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
        self.assertIn("[qkit-selftest] PASS", proc.stdout)

    def test_tqr_schema_and_fail_closed_on_missing_prefix(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            out_dir = Path(td) / "qkit_out"
            missing_prefix = Path(td) / "no_such_toolchain"
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--prefix",
                    str(missing_prefix),
                    "--out-dir",
                    str(out_dir),
                    "--skip-compile",
                    "--source-date-epoch",
                    "1735689600",
                ],
                cwd=ROOT_DIR,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(proc.returncode, 0)
            tqr_json = out_dir / "TQR.json"
            tqr_md = out_dir / "TQR.md"
            self.assertTrue(tqr_json.is_file())
            self.assertTrue(tqr_md.is_file())
            doc = json.loads(tqr_json.read_text(encoding="utf-8"))
            self.assertEqual(doc["schema_version"], "1.0")
            self.assertEqual(doc["standard"], "ISO 26262-8:2018 Clause 11")
            self.assertEqual(doc["verdict"], "FAIL")
            self.assertEqual(doc["timestamp_utc"], "2025-01-01T00:00:00Z")
            self.assertIn("Tool Qualification Report", tqr_md.read_text(encoding="utf-8"))

    def test_skip_compile_emits_incomplete_verdict_and_nonzero_exit(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "toolchain"
            out_dir = root / "qkit_out"
            _write_exec(
                prefix / "bin" / "rustauto-self-test",
                f"#!{sys.executable}\n"
                "import json, sys\n"
                "print(json.dumps({\n"
                "    'schema_version': '1',\n"
                "    'tool': 'rustauto-self-test',\n"
                "    'passed': True,\n"
                "    'exit_code': 0,\n"
                "    'checks': [{'category': 'manifest', 'exit_code': 0, 'status': 'pass'}],\n"
                "    'warnings': [],\n"
                "}))\n"
                "sys.exit(0)\n",
            )
            _write_exec(
                prefix / "bin" / "rustauto-safety-check",
                f"#!{sys.executable}\n"
                "import json, os, pathlib, sys\n"
                "args = sys.argv[1:]\n"
                "if 'panic=unwind' in args:\n"
                "    sys.stderr.write(\"error: got '-C panic=unwind'\\n\")\n"
                "    sys.exit(1)\n"
                "if '-C' in args and 'overflow-checks=yes' not in args:\n"
                "    sys.stderr.write(\"error: pass '-C overflow-checks=yes'\\n\")\n"
                "    sys.exit(1)\n"
                "mp = os.environ.get('RUSTAUTO_AUDIT_MANIFEST')\n"
                "if mp:\n"
                "    pathlib.Path(mp).write_text(json.dumps({'ok': True}), encoding='utf-8')\n"
                "sys.exit(0)\n",
            )

            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--prefix",
                    str(prefix),
                    "--out-dir",
                    str(out_dir),
                    "--skip-compile",
                    "--source-date-epoch",
                    "1735689600",
                ],
                cwd=ROOT_DIR,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("INCOMPLETE", proc.stderr)
            doc = json.loads((out_dir / "TQR.json").read_text(encoding="utf-8"))
            self.assertEqual(doc["verdict"], "INCOMPLETE")
            gates = {g["id"]: g for g in doc["gates"]}
            self.assertEqual(gates["QKIT-REPRO-COMPILE"]["status"], "SKIPPED")
            self.assertEqual(gates["QKIT-SELF-TEST"]["status"], "PASS")
            self.assertIn("passed=True", gates["QKIT-SELF-TEST"]["detail"])
            self.assertNotIn("status=None", gates["QKIT-SELF-TEST"]["detail"])

    def test_self_test_gate_validates_real_json_contract(self) -> None:
        mod = _load_run_qkit_module()
        cases = [
            (
                "valid_pass",
                0,
                {
                    "schema_version": "1",
                    "tool": "rustauto-self-test",
                    "passed": True,
                    "exit_code": 0,
                    "checks": [
                        {"category": "manifest", "exit_code": 0, "status": "pass"},
                        {"category": "compile", "exit_code": 0, "status": "skipped"},
                    ],
                },
                "PASS",
            ),
            (
                "passed_false_with_zero_exit",
                0,
                {
                    "schema_version": "1",
                    "tool": "rustauto-self-test",
                    "passed": False,
                    "exit_code": 0,
                    "checks": [{"category": "manifest", "exit_code": 1, "status": "fail"}],
                },
                "FAIL",
            ),
            (
                "nonzero_report_exit_code_with_zero_exit",
                0,
                {
                    "schema_version": "1",
                    "tool": "rustauto-self-test",
                    "passed": True,
                    "exit_code": 13,
                    "checks": [],
                },
                "FAIL",
            ),
            (
                "boolean_false_exit_code_rejected",
                0,
                {
                    "schema_version": "1",
                    "tool": "rustauto-self-test",
                    "passed": True,
                    "exit_code": False,
                    "checks": [],
                },
                "FAIL",
            ),
            (
                "legacy_status_only_schema_rejected",
                0,
                {"status": "pass"},
                "FAIL",
            ),
        ]
        for label, rc, payload, expected_status in cases:
            with self.subTest(case=label), tempfile.TemporaryDirectory() as td:
                prefix = Path(td)
                _write_exec(
                    prefix / "bin" / "rustauto-self-test",
                    f"#!{sys.executable}\n"
                    "import json, sys\n"
                    f"print(json.dumps({payload!r}))\n"
                    f"sys.exit({rc})\n",
                )
                gate = mod._gate_self_test(prefix, skip_compile=True)
                self.assertEqual(gate["status"], expected_status, msg=gate)
                self.assertNotIn("status=None", gate["detail"])
                if expected_status == "PASS":
                    self.assertIn("passed=True", gate["detail"])
                    self.assertIn("checks=2 (pass=1, fail=0, skipped=1)", gate["detail"])

    def test_safety_check_rh850_ack_and_diagnostic_matching(self) -> None:
        mod = _load_run_qkit_module()
        target = "rh850-g4mh-unknown-none-eabi"

        # 1. Realistic RH850 safety-check passes when ACK is set on all checks
        with tempfile.TemporaryDirectory() as td:
            prefix = Path(td)
            _write_exec(
                prefix / "bin" / "rustauto-safety-check",
                f"#!{sys.executable}\n"
                "import json, os, pathlib, sys\n"
                "args = sys.argv[1:]\n"
                "if os.environ.get('RUSTAUTO_ACK_HOST_ONLY_TARGET') != '1':\n"
                "    sys.stderr.write('KB-001: set RUSTAUTO_ACK_HOST_ONLY_TARGET=1\\n')\n"
                "    sys.exit(1)\n"
                "if 'panic=unwind' in args:\n"
                "    sys.stderr.write(\"target requires '-C panic=abort', got '-C panic=unwind'\\n\")\n"
                "    sys.exit(1)\n"
                "if '-C' in args and 'overflow-checks=yes' not in args:\n"
                "    sys.stderr.write(\"release build disables overflow checks; pass '-C overflow-checks=yes'\\n\")\n"
                "    sys.exit(1)\n"
                "mp = os.environ.get('RUSTAUTO_AUDIT_MANIFEST')\n"
                "if mp:\n"
                "    pathlib.Path(mp).write_text(json.dumps({'ok': True}), encoding='utf-8')\n"
                "sys.exit(0)\n",
            )
            gate = mod._gate_safety_check(prefix, target)
            self.assertEqual(gate["status"], "PASS", msg=gate)

        # 2. Mock that rejects only on missing RUSTAUTO_ACK_HOST_ONLY_TARGET must FAIL
        with tempfile.TemporaryDirectory() as td:
            prefix = Path(td)
            _write_exec(
                prefix / "bin" / "rustauto-safety-check",
                f"#!{sys.executable}\n"
                "import json, os, pathlib, sys\n"
                "if os.environ.get('RUSTAUTO_ACK_HOST_ONLY_TARGET') != '1':\n"
                "    sys.stderr.write('KB-001: set RUSTAUTO_ACK_HOST_ONLY_TARGET=1\\n')\n"
                "    sys.exit(1)\n"
                "mp = os.environ.get('RUSTAUTO_AUDIT_MANIFEST')\n"
                "if mp:\n"
                "    pathlib.Path(mp).write_text(json.dumps({'ok': True}), encoding='utf-8')\n"
                "sys.exit(0)\n",
            )
            gate = mod._gate_safety_check(prefix, target)
            self.assertEqual(gate["status"], "FAIL", msg=gate)
            self.assertIn("panic=unwind", gate["detail"])

        # 3. Mock that rejects with generic stderr (no panic=unwind / overflow-checks) must FAIL
        with tempfile.TemporaryDirectory() as td:
            prefix = Path(td)
            _write_exec(
                prefix / "bin" / "rustauto-safety-check",
                f"#!{sys.executable}\n"
                "import json, os, pathlib, sys\n"
                "args = sys.argv[1:]\n"
                "if 'panic=unwind' in args:\n"
                "    sys.stderr.write('generic rejection\\n')\n"
                "    sys.exit(1)\n"
                "mp = os.environ.get('RUSTAUTO_AUDIT_MANIFEST')\n"
                "if mp:\n"
                "    pathlib.Path(mp).write_text(json.dumps({'ok': True}), encoding='utf-8')\n"
                "sys.exit(0)\n",
            )
            gate = mod._gate_safety_check(prefix, target)
            self.assertEqual(gate["status"], "FAIL", msg=gate)
            self.assertIn("panic=unwind", gate["detail"])

        # 4. Mock that rejects missing overflow-checks with wrong stderr must FAIL
        with tempfile.TemporaryDirectory() as td:
            prefix = Path(td)
            _write_exec(
                prefix / "bin" / "rustauto-safety-check",
                f"#!{sys.executable}\n"
                "import json, os, pathlib, sys\n"
                "args = sys.argv[1:]\n"
                "if 'panic=unwind' in args:\n"
                "    sys.stderr.write(\"got '-C panic=unwind'\\n\")\n"
                "    sys.exit(1)\n"
                "if '-C' in args and 'overflow-checks=yes' not in args:\n"
                "    sys.stderr.write('unrelated error\\n')\n"
                "    sys.exit(1)\n"
                "mp = os.environ.get('RUSTAUTO_AUDIT_MANIFEST')\n"
                "if mp:\n"
                "    pathlib.Path(mp).write_text(json.dumps({'ok': True}), encoding='utf-8')\n"
                "sys.exit(0)\n",
            )
            gate = mod._gate_safety_check(prefix, target)
            self.assertEqual(gate["status"], "FAIL", msg=gate)
            self.assertIn("overflow-checks", gate["detail"])

    def test_qemu_tricore_fails_closed_when_qemu_missing(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            out_dir = Path(td) / "qkit_qemu"
            prefix = Path(td) / "no_such_toolchain"
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--prefix",
                    str(prefix),
                    "--out-dir",
                    str(out_dir),
                    "--skip-compile",
                    "--qemu-tricore",
                ],
                cwd=ROOT_DIR,
                env={"PATH": "/usr/bin:/bin"},
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(proc.returncode, 0)
            doc = json.loads((out_dir / "TQR.json").read_text(encoding="utf-8"))
            qemu_gates = [g for g in doc["gates"] if g["id"] == "QKIT-QEMU-TRICORE"]
            self.assertEqual(len(qemu_gates), 1)
            self.assertEqual(qemu_gates[0]["status"], "FAIL")

    def test_qemu_tricore_uses_installed_sysroot_without_llvm_mc(self) -> None:
        mod = _load_run_qkit_module()
        halt_addr = 0x80000100
        elf_hex = _build_elf32_with_symbols([("_halt", halt_addr)]).hex()

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "installed"
            sysroot = prefix / "lib" / "rustlib" / "tricore-tc162-unknown-none-eabi" / "lib"
            sysroot.mkdir(parents=True)
            (sysroot / "libcore.rlib").write_bytes(b"mock-core")
            (sysroot / "libcompiler_builtins.rlib").write_bytes(b"mock-builtins")
            expected_start = sysroot / "start.o"
            expected_ld = sysroot / "default.ld"
            expected_start.write_bytes(b"mock-start-o")
            expected_ld.write_text("/* mock default.ld */\n", encoding="utf-8")

            recorded_args = root / "rustc_args.json"
            _write_exec(
                prefix / "bin" / "rustc",
                f"#!{sys.executable}\n"
                "import json, pathlib, sys\n"
                "args = sys.argv[1:]\n"
                f"pathlib.Path({str(recorded_args)!r}).write_text(json.dumps(args), encoding='utf-8')\n"
                "out = args[args.index('-o') + 1]\n"
                f"pathlib.Path(out).write_bytes(bytes.fromhex({elf_hex!r}))\n"
                "sys.exit(0)\n",
            )

            mock_bin = root / "mock_path"
            _write_exec(
                mock_bin / "qemu-system-tricore",
                f"#!{sys.executable}\n"
                "import pathlib, sys\n"
                "args = sys.argv[1:]\n"
                "log_file = pathlib.Path(args[args.index('-D') + 1])\n"
                f"log_file.write_text('PC: {halt_addr:08x}\\nGPR D00: 00000000 00000000 0000002a 00000000\\n', encoding='utf-8')\n"
                "sys.exit(0)\n",
            )

            with (
                mock.patch.dict(os.environ, {"PATH": str(mock_bin)}),
                mock.patch.object(mod, "SCRIPT_DIR", prefix / "scripts"),
            ):
                gate = mod._gate_qemu_tricore(
                    prefix, requested_target="tricore-tc162-unknown-none-eabi"
                )
                self.assertEqual(gate["status"], "PASS", msg=gate)
                args = json.loads(recorded_args.read_text(encoding="utf-8"))
                self.assertIn(f"link-arg=-T{expected_ld}", args)
                self.assertIn(f"link-arg={expected_start}", args)

                gate_other = mod._gate_qemu_tricore(
                    prefix, requested_target="rh850-g4mh-unknown-none-eabi"
                )
                self.assertEqual(gate_other["status"], "PASS", msg=gate_other)
                self.assertIn("tricore-tc162-unknown-none-eabi", gate_other["detail"])
                self.assertIn("rh850-g4mh-unknown-none-eabi", gate_other["detail"])

    def test_qemu_tricore_missing_halt_symbol_fails_cleanly(self) -> None:
        mod = _load_run_qkit_module()
        elf_no_halt_hex = _build_elf32_with_symbols([("other_sym", 0x80000010)]).hex()

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "installed"
            sysroot = prefix / "lib" / "rustlib" / "tricore-tc162-unknown-none-eabi" / "lib"
            sysroot.mkdir(parents=True)
            (sysroot / "libcore.rlib").write_bytes(b"mock-core")
            (sysroot / "libcompiler_builtins.rlib").write_bytes(b"mock-builtins")
            (sysroot / "start.o").write_bytes(b"mock-start-o")
            (sysroot / "default.ld").write_text("/* mock default.ld */\n", encoding="utf-8")

            _write_exec(
                prefix / "bin" / "rustc",
                f"#!{sys.executable}\n"
                "import pathlib, sys\n"
                "args = sys.argv[1:]\n"
                "out = args[args.index('-o') + 1]\n"
                f"pathlib.Path(out).write_bytes(bytes.fromhex({elf_no_halt_hex!r}))\n"
                "sys.exit(0)\n",
            )
            mock_bin = root / "mock_path"
            _write_exec(
                mock_bin / "qemu-system-tricore",
                f"#!{sys.executable}\nimport sys\nsys.exit(0)\n",
            )

            # Case 1: find_symbol returns None -> FAIL without TypeError
            with (
                mock.patch.dict(os.environ, {"PATH": str(mock_bin)}),
                mock.patch.object(mod, "SCRIPT_DIR", prefix / "scripts"),
                mock.patch.object(mod, "find_symbol", return_value=None),
            ):
                gate = mod._gate_qemu_tricore(prefix)
                self.assertEqual(gate["status"], "FAIL", msg=gate)
                self.assertIn("_halt", gate["detail"])

            # Case 2: real find_symbol raises RuntimeError on ELF lacking _halt -> FAIL cleanly
            with (
                mock.patch.dict(os.environ, {"PATH": str(mock_bin)}),
                mock.patch.object(mod, "SCRIPT_DIR", prefix / "scripts"),
            ):
                gate = mod._gate_qemu_tricore(prefix)
                self.assertEqual(gate["status"], "FAIL", msg=gate)
                self.assertIn("_halt", gate["detail"])

    def test_jobs_cli_validation_and_help(self) -> None:
        help_proc = subprocess.run(
            [sys.executable, str(SCRIPT), "--help"],
            cwd=ROOT_DIR,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(help_proc.returncode, 0, msg=help_proc.stderr)
        self.assertIn("-j", help_proc.stdout)
        self.assertIn("--jobs", help_proc.stdout)

        for cpus, expected in [(None, 4), (2, 2), (4, 4), (16, 8)]:
            with mock.patch("os.cpu_count", return_value=cpus):
                self.assertEqual(run_qkit_mod.parse_args([]).jobs, expected)

        self.assertEqual(run_qkit_mod.parse_args(["-j", "3"]).jobs, 3)
        self.assertEqual(run_qkit_mod.parse_args(["--jobs", "5"]).jobs, 5)

        for bad in (["--jobs", "0"], ["-j", "0"], ["--jobs", "-1"], ["-j", "-4"], ["--jobs", "abc"]):
            with self.subTest(args=bad):
                proc = subprocess.run(
                    [sys.executable, str(SCRIPT), *bad],
                    cwd=ROOT_DIR,
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertNotEqual(proc.returncode, 0)
                self.assertNotIn("Traceback", proc.stderr)
                self.assertIn("usage:", proc.stderr.lower())

        with tempfile.TemporaryDirectory() as td:
            with self.assertRaises(ValueError):
                run_qkit_mod.run_qkit(
                    prefix=Path(td) / "tc",
                    out_dir=Path(td) / "out",
                    target="tricore-tc18-unknown-none-eabi",
                    opt_levels=["2"],
                    skip_compile=True,
                    source_date_epoch=1735689600,
                    jobs=0,
                )

    def test_jobs_one_bypasses_thread_pool_executor(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "toolchain"
            _create_mock_prefix(prefix, extra_bins=["z_tool", "a_tool"])

            def _forbid_pool(*_args, **_kwargs):
                raise AssertionError("ThreadPoolExecutor must not be used when jobs == 1")

            with mock.patch.object(run_qkit_mod, "ThreadPoolExecutor", side_effect=_forbid_pool):
                rc, tqr = run_qkit_mod.run_qkit(
                    prefix=prefix,
                    out_dir=root / "out_serial",
                    target="tricore-tc18-unknown-none-eabi",
                    opt_levels=["0", "2", "z"],
                    skip_compile=False,
                    source_date_epoch=1735689600,
                    jobs=1,
                )
            self.assertEqual(rc, 0, msg=tqr)
            self.assertEqual(tqr["verdict"], "PASS")
            self.assertEqual(
                [g["id"] for g in tqr["gates"]],
                [
                    "QKIT-BIN-INVENTORY",
                    "QKIT-SELF-TEST",
                    "QKIT-SAFETY-CHECK",
                    "QKIT-REPRO-COMPILE",
                ],
            )

    def test_collect_binaries_parallel_overlap_and_sorted_order(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            prefix = Path(td) / "tc"
            bin_dir = prefix / "bin"
            bin_dir.mkdir(parents=True)
            names = ["z_bin", "a_bin", "m_bin", "b_bin"]
            for name in names:
                _write_exec(bin_dir / name, f"#!/bin/sh\necho {name}\n")

            barrier = threading.Barrier(len(names), timeout=2.0)
            real_sha = run_qkit_mod._sha256_file

            def _barrier_sha(path: Path, *, sem=None) -> str:
                barrier.wait()
                return real_sha(path, sem=sem)

            with mock.patch.object(run_qkit_mod, "_sha256_file", side_effect=_barrier_sha):
                entries = run_qkit_mod._collect_binaries(prefix, jobs=4)

            self.assertEqual([e["name"] for e in entries], sorted(names))
            for entry in entries:
                self.assertEqual(entry["sha256"], real_sha(bin_dir / entry["name"]))

    def test_gate_safety_check_parallel_overlap_and_failure_precedence(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            prefix = Path(td) / "tc"
            _create_mock_prefix(prefix)

            barrier = threading.Barrier(3, timeout=2.0)
            real_run = run_qkit_mod._run

            def _barrier_run(cmd, *, env=None, cwd=None, sem=None):
                barrier.wait()
                return real_run(cmd, env=env, cwd=cwd, sem=sem)

            with mock.patch.object(run_qkit_mod, "_run", side_effect=_barrier_run):
                res = run_qkit_mod._gate_safety_check(
                    prefix, "tricore-tc18-unknown-none-eabi", jobs=3
                )
            self.assertEqual(res["status"], "PASS", msg=res)

            # Permissive mock that accepts everything AND fails to write manifest:
            # positive failure must take precedence over unwind/overflow failures.
            _write_exec(
                prefix / "bin" / "rustauto-safety-check",
                f"#!{sys.executable}\nimport sys\nsys.exit(0)\n",
            )
            res_pos = run_qkit_mod._gate_safety_check(
                prefix, "tricore-tc18-unknown-none-eabi", jobs=3
            )
            self.assertEqual(res_pos["status"], "FAIL")
            self.assertIn("positive check failed", res_pos["detail"])

            # Writes manifest on positive, but accepts both unwind and missing overflow:
            # unwind failure must take precedence over overflow failure.
            _write_exec(
                prefix / "bin" / "rustauto-safety-check",
                f"#!{sys.executable}\n"
                "import json, os, pathlib, sys\n"
                "mp = os.environ.get('RUSTAUTO_AUDIT_MANIFEST')\n"
                "if mp:\n"
                "    pathlib.Path(mp).write_text(json.dumps({'ok': True}), encoding='utf-8')\n"
                "sys.exit(0)\n",
            )
            res_unwind = run_qkit_mod._gate_safety_check(
                prefix, "tricore-tc18-unknown-none-eabi", jobs=3
            )
            self.assertEqual(res_unwind["status"], "FAIL")
            self.assertIn("panic=unwind", res_unwind["detail"])

    def test_gate_repro_compile_parallel_overlap_and_order(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            prefix = Path(td) / "tc"
            _create_mock_prefix(prefix)

            barrier = threading.Barrier(4, timeout=2.0)
            real_run = run_qkit_mod._run
            first_four_lock = threading.Lock()
            entered = 0

            def _barrier_run(cmd, *, env=None, cwd=None, sem=None):
                nonlocal entered
                should_wait = False
                with first_four_lock:
                    if entered < 4:
                        entered += 1
                        should_wait = True
                if should_wait:
                    barrier.wait()
                return real_run(cmd, env=env, cwd=cwd, sem=sem)

            with mock.patch.object(run_qkit_mod, "_run", side_effect=_barrier_run):
                res = run_qkit_mod._gate_repro_compile(
                    prefix,
                    "tricore-tc18-unknown-none-eabi",
                    ["z", "0", "2"],
                    jobs=4,
                )
            self.assertEqual(res["status"], "PASS", msg=res)
            self.assertEqual(list(res["artifact_sha256"].keys()), ["Oz", "O0", "O2"])

    def test_run_qkit_concurrent_gates_and_semaphore_cap(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "toolchain"
            _create_mock_prefix(prefix, extra_bins=["bin_a", "bin_b", "bin_c"], sleep_sec=0.02)

            # 1. Verify no deadlock and semaphore cap respected when jobs == 2.
            lock = threading.Lock()
            active = 0
            max_active = 0
            real_acquire = run_qkit_mod._acquire_slot

            def _tracked_acquire(sem):
                from contextlib import contextmanager

                @contextmanager
                def _cm():
                    nonlocal active, max_active
                    with real_acquire(sem):
                        with lock:
                            active += 1
                            max_active = max(max_active, active)
                        try:
                            yield
                        finally:
                            with lock:
                                active -= 1

                return _cm()

            with mock.patch.object(run_qkit_mod, "_acquire_slot", side_effect=_tracked_acquire):
                rc, tqr = run_qkit_mod.run_qkit(
                    prefix=prefix,
                    out_dir=root / "out_cap",
                    target="tricore-tc18-unknown-none-eabi",
                    opt_levels=["0", "2"],
                    skip_compile=False,
                    source_date_epoch=1735689600,
                    jobs=2,
                )
            self.assertEqual(rc, 0, msg=tqr)
            self.assertLessEqual(max_active, 2)
            self.assertEqual(max_active, 2)

            # 2. Verify all 4 top-level tasks execute concurrently when jobs == 4
            #    and tqr["gates"] remains in fixed order.
            gate_barrier = threading.Barrier(4, timeout=2.0)
            real_collect = run_qkit_mod._collect_binaries
            real_self_test = run_qkit_mod._gate_self_test
            real_safety = run_qkit_mod._gate_safety_check
            real_repro = run_qkit_mod._gate_repro_compile

            def _wrap(fn):
                def _inner(*args, **kwargs):
                    gate_barrier.wait()
                    return fn(*args, **kwargs)

                return _inner

            with (
                mock.patch.object(run_qkit_mod, "_collect_binaries", side_effect=_wrap(real_collect)),
                mock.patch.object(run_qkit_mod, "_gate_self_test", side_effect=_wrap(real_self_test)),
                mock.patch.object(run_qkit_mod, "_gate_safety_check", side_effect=_wrap(real_safety)),
                mock.patch.object(run_qkit_mod, "_gate_repro_compile", side_effect=_wrap(real_repro)),
            ):
                rc4, tqr4 = run_qkit_mod.run_qkit(
                    prefix=prefix,
                    out_dir=root / "out_barrier",
                    target="tricore-tc18-unknown-none-eabi",
                    opt_levels=["0", "2"],
                    skip_compile=False,
                    source_date_epoch=1735689600,
                    jobs=4,
                )
            self.assertEqual(rc4, 0, msg=tqr4)
            self.assertEqual(
                [g["id"] for g in tqr4["gates"]],
                [
                    "QKIT-BIN-INVENTORY",
                    "QKIT-SELF-TEST",
                    "QKIT-SAFETY-CHECK",
                    "QKIT-REPRO-COMPILE",
                ],
            )

    def test_standalone_with_packaged_helper_modules(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            standalone_dir = Path(td) / "standalone"
            standalone_dir.mkdir()
            shutil.copy2(SCRIPT, standalone_dir / "run-qkit.py")
            shutil.copy2(SCRIPTS_DIR / "cli_util.py", standalone_dir / "cli_util.py")
            shutil.copy2(SCRIPTS_DIR / "qemu_util.py", standalone_dir / "qemu_util.py")
            shutil.copy2(SCRIPTS_DIR / "elf32_util.py", standalone_dir / "elf32_util.py")

            env = os.environ.copy()
            env.pop("PYTHONPATH", None)

            ok_proc = subprocess.run(
                [sys.executable, str(standalone_dir / "run-qkit.py"), "--self-test"],
                cwd=standalone_dir,
                env=env,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(
                ok_proc.returncode,
                0,
                msg=f"STDOUT:\n{ok_proc.stdout}\nSTDERR:\n{ok_proc.stderr}",
            )
            self.assertIn("[qkit-selftest] PASS", ok_proc.stdout)

            bad_proc = subprocess.run(
                [sys.executable, str(standalone_dir / "run-qkit.py"), "--jobs", "0"],
                cwd=standalone_dir,
                env=env,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(bad_proc.returncode, 0)
            self.assertNotIn("ModuleNotFoundError", bad_proc.stderr)
            self.assertNotIn("Traceback", bad_proc.stderr)
            self.assertIn("usage:", bad_proc.stderr.lower())

    def test_tqr_json_and_md_byte_identical_between_serial_and_parallel(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "toolchain"
            _create_mock_prefix(
                prefix,
                extra_bins=["z_bin", "a_bin", "m_bin", "c_bin", "k_bin"],
            )
            out_serial = root / "out_j1"
            out_parallel = root / "out_j4"

            for jobs, out_dir in ((1, out_serial), (4, out_parallel)):
                proc = subprocess.run(
                    [
                        sys.executable,
                        str(SCRIPT),
                        "--prefix",
                        str(prefix),
                        "--out-dir",
                        str(out_dir),
                        "--opt-levels",
                        "0,2,z",
                        "--source-date-epoch",
                        "1735689600",
                        "--jobs",
                        str(jobs),
                    ],
                    cwd=ROOT_DIR,
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertEqual(
                    proc.returncode,
                    0,
                    msg=f"jobs={jobs}\nSTDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}",
                )

            self.assertEqual(
                (out_serial / "TQR.json").read_bytes(),
                (out_parallel / "TQR.json").read_bytes(),
            )
            self.assertEqual(
                (out_serial / "TQR.md").read_bytes(),
                (out_parallel / "TQR.md").read_bytes(),
            )

    def test_parallel_speedup_on_mock_prefix_and_compile_gates(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "toolchain"
            _create_mock_prefix(
                prefix,
                extra_bins=["bin1", "bin2", "bin3", "bin4"],
                sleep_sec=0.05,
            )

            t0 = time.monotonic()
            rc1, _ = run_qkit_mod.run_qkit(
                prefix=prefix,
                out_dir=root / "out1",
                target="tricore-tc18-unknown-none-eabi",
                opt_levels=["0", "2", "z"],
                skip_compile=False,
                source_date_epoch=1735689600,
                jobs=1,
            )
            elapsed_serial = time.monotonic() - t0

            t1 = time.monotonic()
            rc4, _ = run_qkit_mod.run_qkit(
                prefix=prefix,
                out_dir=root / "out4",
                target="tricore-tc18-unknown-none-eabi",
                opt_levels=["0", "2", "z"],
                skip_compile=False,
                source_date_epoch=1735689600,
                jobs=4,
            )
            elapsed_parallel = time.monotonic() - t1

            self.assertEqual(rc1, 0)
            self.assertEqual(rc4, 0)
            self.assertEqual(
                (root / "out1" / "TQR.json").read_bytes(),
                (root / "out4" / "TQR.json").read_bytes(),
            )
            self.assertLess(
                elapsed_parallel,
                elapsed_serial * 0.75,
                msg=(
                    f"expected parallel speedup: serial={elapsed_serial:.3f}s, "
                    f"parallel={elapsed_parallel:.3f}s"
                ),
            )
    def test_qemu_tricore_delegates_to_qemu_util_and_fails_closed_on_error(self) -> None:
        import importlib.util
        from unittest import mock

        spec = importlib.util.spec_from_file_location("run_qkit_mod", str(SCRIPT))
        assert spec is not None and spec.loader is not None
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)

        self.assertFalse(hasattr(mod, "_parse_qemu_d2_at_pc"))

        with tempfile.TemporaryDirectory() as td:
            prefix = Path(td) / "prefix"
            (prefix / "bin").mkdir(parents=True)
            (prefix / "bin" / "rustc").write_text("#!/bin/sh\n", encoding="utf-8")
            sysroot = prefix / "lib" / "rustlib" / "tricore-tc162-unknown-none-eabi" / "lib"
            sysroot.mkdir(parents=True)
            (sysroot / "libcore.rlib").write_bytes(b"")
            (prefix / "bin" / "llvm-mc").write_text("#!/bin/sh\n", encoding="utf-8")

            def fake_run(cmd, **_kwargs):
                out_idx = cmd.index("-o") + 1
                Path(cmd[out_idx]).write_bytes(b"\x7fELF")
                return subprocess.CompletedProcess(cmd, 0, "", "")

            with (
                mock.patch.object(mod.shutil, "which", return_value="/usr/bin/qemu-system-tricore"),
                mock.patch.object(mod, "_run", side_effect=fake_run),
                mock.patch.object(mod, "find_symbol", return_value=0x80000004),
                mock.patch.object(mod, "run_qemu_tricore", return_value=42) as mock_qemu,
            ):
                res = mod._gate_qemu_tricore(prefix)
                self.assertEqual(res["id"], "QKIT-QEMU-TRICORE")
                self.assertEqual(res["status"], "PASS")
                mock_qemu.assert_called_once()
                self.assertEqual(mock_qemu.call_args.kwargs.get("qemu_bin"), "/usr/bin/qemu-system-tricore")

            with (
                mock.patch.object(mod.shutil, "which", return_value="/usr/bin/qemu-system-tricore"),
                mock.patch.object(mod, "_run", side_effect=fake_run),
                mock.patch.object(mod, "find_symbol", return_value=0x80000004),
                mock.patch.object(
                    mod,
                    "run_qemu_tricore",
                    side_effect=RuntimeError("QEMU timeout waiting for PC=0x80000004"),
                ),
            ):
                res_fail = mod._gate_qemu_tricore(prefix)
                self.assertEqual(res_fail["id"], "QKIT-QEMU-TRICORE")
                self.assertEqual(res_fail["status"], "FAIL")
                self.assertIn("QEMU timeout", res_fail["detail"])

    def _create_mock_clang_prefix(
        self,
        prefix: Path,
        *,
        target: str = "tricore-tc18-unknown-none-eabi",
        permissive_clang_flag: str | None = None,
    ) -> None:
        _create_mock_prefix(prefix, target=target)
        bin_dir = prefix / "bin"
        elf_hex_by_opt = {
            f"{lang}_{opt}": _make_elf32_with_stack_sizes(
                f"{lang}_opt={opt}".encode("ascii")
            ).hex()
            for lang in ("c", "cpp")
            for opt in ("0", "2", "z")
        }
        clang_script = (
            f"#!{sys.executable}\n"
            "import pathlib, sys\n"
            f"ELFS = {elf_hex_by_opt!r}\n"
            "args = sys.argv[1:]\n"
            "src_path = next(a for a in args if a.endswith(('.c', '.cpp')))\n"
            "src_name = pathlib.Path(src_path).name\n"
            "if src_name in ('bad.c', 'bad.cpp'):\n"
            "    sys.stderr.write('syntax error\\n')\n"
            "    sys.exit(1)\n"
            "out_path = pathlib.Path(args[args.index('-o') + 1])\n"
            "lang = 'cpp' if src_name.endswith('.cpp') else 'c'\n"
            "opt = '2'\n"
            "for a in args:\n"
            "    if a.startswith('-O') and len(a) == 3:\n"
            "        opt = a[2:]\n"
            "out_path.write_bytes(bytes.fromhex(ELFS.get(f'{lang}_{opt}', ELFS['c_2'])))\n"
            "sys.exit(0)\n"
        )
        _write_exec(bin_dir / "clang", clang_script)
        _write_exec(bin_dir / "clang++", clang_script)

        # Override rustauto-safety-check to enforce both rustc and clang/clang++ rules.
        _write_exec(
            bin_dir / "rustauto-safety-check",
            f"#!{sys.executable}\n"
            "import json, os, pathlib, sys\n"
            "args = sys.argv[1:]\n"
            f"PERMISSIVE = {permissive_clang_flag!r}\n"
            "comp = pathlib.Path(args[0]).name if args else ''\n"
            "if 'clang' in comp:\n"
            "    if '-fexceptions' in args and PERMISSIVE != '-fexceptions':\n"
            "        sys.stderr.write(\"error: C++ safety build requires '-fno-exceptions'\\n\")\n"
            "        sys.exit(1)\n"
            "    if '-frtti' in args and PERMISSIVE != '-frtti':\n"
            "        sys.stderr.write(\"error: C++ safety build requires '-fno-rtti'\\n\")\n"
            "        sys.exit(1)\n"
            "    if '-O3' in args and PERMISSIVE != '-O3':\n"
            "        sys.stderr.write(\"error: unqualified optimization level '-O3'\\n\")\n"
            "        sys.exit(1)\n"
            "    if '-fstack-size-section' not in args and PERMISSIVE != 'missing-stack-size':\n"
            "        sys.stderr.write(\"error: release build requires '-fstack-size-section'\\n\")\n"
            "        sys.exit(1)\n"
            "else:\n"
            "    if 'panic=unwind' in args:\n"
            "        sys.stderr.write('rejected: panic=unwind not allowed\\n')\n"
            "        sys.exit(1)\n"
            "    if '-C' in args and 'overflow-checks=yes' not in args:\n"
            "        sys.stderr.write('rejected: overflow-checks required\\n')\n"
            "        sys.exit(1)\n"
            "mp = os.environ.get('RUSTAUTO_AUDIT_MANIFEST')\n"
            "if mp:\n"
            "    pathlib.Path(mp).write_text(json.dumps({'ok': True}), encoding='utf-8')\n"
            "sys.exit(0)\n",
        )

    def _make_manifest(
        self,
        prefix: Path,
        *,
        compiler_kind: str,
        target: str,
        validated_flags: list[str],
        verdict: str = "pass",
        active_opt_outs: list[str] | None = None,
        compiler_sha256: str | None = None,
        tool_sha256: str | None = None,
    ) -> dict:
        tool_sha = tool_sha256 or run_qkit_mod._sha256_file(prefix / "bin" / "rustauto-safety-check")
        comp_sha = compiler_sha256 or run_qkit_mod._sha256_file(prefix / "bin" / compiler_kind)
        return {
            "schema_version": "1",
            "tool": "rustauto-safety-check",
            "tool_version": "0.4.0",
            "tool_sha256": tool_sha,
            "compiler": str(prefix / "bin" / compiler_kind),
            "compiler_kind": compiler_kind,
            "compiler_version": "mock 1.0",
            "compiler_sha256": comp_sha,
            "target": target,
            "safety_profile": "release",
            "effective_profile": "release",
            "validated_flags": validated_flags,
            "active_opt_outs": list(active_opt_outs or []),
            "warnings": [],
            "errors": [] if verdict == "pass" else ["policy violation"],
            "verdict": verdict,
        }

    def test_audit_manifest_and_dir_pass_and_auto_enable_clang(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "toolchain"
            self._create_mock_clang_prefix(prefix)

            rust_manifest = root / "rust_manifest.json"
            rust_manifest.write_text(
                json.dumps(
                    self._make_manifest(
                        prefix,
                        compiler_kind="rustc",
                        target="tricore-tc18-unknown-none-eabi",
                        validated_flags=[
                            "-C panic=abort",
                            "-C opt-level=2",
                            "-C overflow-checks=yes",
                            "--remap-path-prefix=/customer/src=/src",
                            "-Z emit-stack-sizes",
                        ],
                    )
                ),
                encoding="utf-8",
            )

            manifest_dir = root / "manifests"
            manifest_dir.mkdir()
            (manifest_dir / "c_manifest.json").write_text(
                json.dumps(
                    self._make_manifest(
                        prefix,
                        compiler_kind="clang",
                        target="tricore-unknown-none-eabi",
                        validated_flags=[
                            "-O2",
                            "-fstack-size-section",
                            "-ffile-prefix-map=/customer/src=/src",
                        ],
                    )
                ),
                encoding="utf-8",
            )
            (manifest_dir / "cxx_manifest.json").write_text(
                json.dumps(
                    self._make_manifest(
                        prefix,
                        compiler_kind="clang++",
                        target="tricore-unknown-none-eabi",
                        validated_flags=[
                            "-Oz",
                            "-fno-exceptions",
                            "-fno-rtti",
                            "-fstack-size-section",
                            "-ffile-prefix-map=/customer/src=/src",
                        ],
                    )
                ),
                encoding="utf-8",
            )
            # Sidecar audit cache file written by rustauto-safety-check must be ignored
            (manifest_dir / ".c_manifest.json.cache.json").write_text(
                json.dumps({"cache": True}), encoding="utf-8"
            )

            out_dir = root / "qkit_out"
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--prefix",
                    str(prefix),
                    "--out-dir",
                    str(out_dir),
                    "--audit-manifest",
                    str(rust_manifest),
                    "--audit-manifest-dir",
                    str(manifest_dir),
                    "--source-date-epoch",
                    "1735689600",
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
            doc = json.loads((out_dir / "TQR.json").read_text(encoding="utf-8"))
            self.assertEqual(doc["verdict"], "PASS")
            gates = {g["id"]: g for g in doc["gates"]}
            self.assertEqual(gates["QKIT-PROJECT-MANIFEST"]["status"], "PASS")
            self.assertEqual(gates["QKIT-SAFETY-CHECK-CLANG"]["status"], "PASS")
            self.assertEqual(gates["QKIT-REPRO-COMPILE-CLANG"]["status"], "PASS")
            pq = doc["project_qualification"]
            self.assertEqual(len(pq["manifests"]), 3)
            self.assertEqual(len(pq["flag_matrix"]), 3)
            self.assertEqual(pq["active_opt_outs"], [])
            for row in pq["flag_matrix"]:
                self.assertEqual(row["status"], "PASS")
                self.assertEqual(row["safety_check"], "PASS")
                self.assertIsNotNone(row["repro_sha256"])

            md_text = (out_dir / "TQR.md").read_text(encoding="utf-8")
            self.assertIn("Project Audit Manifests & Flag Matrix", md_text)
            self.assertIn("QKIT-PROJECT-MANIFEST", md_text)
            self.assertIn("QKIT-SAFETY-CHECK-CLANG", md_text)
            self.assertIn("QKIT-REPRO-COMPILE-CLANG", md_text)

    def test_audit_manifest_dir_content_addressed_skips_shared_cache_and_replays_unique_tuples(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "toolchain"
            self._create_mock_clang_prefix(prefix)

            manifest_dir = root / "safety-audit"
            manifest_dir.mkdir()

            records = [
                (
                    "rustc-0123456789abcdef.json",
                    self._make_manifest(
                        prefix,
                        compiler_kind="rustc",
                        target="tricore-tc18-unknown-none-eabi",
                        validated_flags=[
                            "-C panic=abort",
                            "-C opt-level=2",
                            "-C overflow-checks=yes",
                            "--remap-path-prefix=/customer/src=/src",
                            "-Z emit-stack-sizes",
                        ],
                    ),
                ),
                (
                    "clang-1122334455667788.json",
                    self._make_manifest(
                        prefix,
                        compiler_kind="clang",
                        target="tricore-unknown-none-eabi",
                        validated_flags=[
                            "-O2",
                            "-fstack-size-section",
                            "-ffile-prefix-map=/customer/src=/src",
                        ],
                    ),
                ),
                (
                    "clang++-8877665544332211.json",
                    self._make_manifest(
                        prefix,
                        compiler_kind="clang++",
                        target="tricore-unknown-none-eabi",
                        validated_flags=[
                            "-Oz",
                            "-fno-exceptions",
                            "-fno-rtti",
                            "-fstack-size-section",
                            "-ffile-prefix-map=/customer/src=/src",
                        ],
                    ),
                ),
            ]
            for name, doc in records:
                (manifest_dir / name).write_text(json.dumps(doc), encoding="utf-8")

            # Shared directory-mode sidecar cache written by rustauto-safety-check must be skipped.
            (manifest_dir / ".audit.cache.json").write_text(
                json.dumps({"schema_version": "1", "entries": {}}),
                encoding="utf-8",
            )

            out_dir = root / "qkit_out"
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--prefix",
                    str(prefix),
                    "--out-dir",
                    str(out_dir),
                    "--audit-manifest-dir",
                    str(manifest_dir),
                    "--source-date-epoch",
                    "1735689600",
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
            doc = json.loads((out_dir / "TQR.json").read_text(encoding="utf-8"))
            self.assertEqual(doc["verdict"], "PASS")
            gates = {g["id"]: g for g in doc["gates"]}
            self.assertEqual(gates["QKIT-PROJECT-MANIFEST"]["status"], "PASS")
            pq = doc["project_qualification"]
            self.assertEqual(len(pq["manifests"]), 3)
            self.assertEqual(len(pq["flag_matrix"]), 3)
            replayed_kinds = {row["compiler_kind"] for row in pq["flag_matrix"]}
            self.assertEqual(replayed_kinds, {"rustc", "clang", "clang++"})
            for row in pq["flag_matrix"]:
                self.assertEqual(row["status"], "PASS")
                self.assertEqual(row["safety_check"], "PASS")
                self.assertIsNotNone(row["repro_sha256"])

    def test_audit_manifest_fails_closed_on_tampered_or_disallowed_inputs(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "toolchain"
            self._create_mock_clang_prefix(prefix)

            cases = [
                (
                    "verdict_fail",
                    self._make_manifest(
                        prefix,
                        compiler_kind="rustc",
                        target="tricore-tc18-unknown-none-eabi",
                        validated_flags=["-C panic=abort", "-C opt-level=2"],
                        verdict="fail",
                    ),
                    "verdict",
                ),
                (
                    "tampered_compiler_sha256",
                    self._make_manifest(
                        prefix,
                        compiler_kind="rustc",
                        target="tricore-tc18-unknown-none-eabi",
                        validated_flags=["-C panic=abort", "-C opt-level=2"],
                        compiler_sha256="a" * 64,
                    ),
                    "compiler_sha256",
                ),
                (
                    "tampered_tool_sha256",
                    self._make_manifest(
                        prefix,
                        compiler_kind="rustc",
                        target="tricore-tc18-unknown-none-eabi",
                        validated_flags=["-C panic=abort", "-C opt-level=2"],
                        tool_sha256="b" * 64,
                    ),
                    "tool_sha256",
                ),
                (
                    "forbidden_rustc_flag",
                    self._make_manifest(
                        prefix,
                        compiler_kind="rustc",
                        target="tricore-tc18-unknown-none-eabi",
                        validated_flags=["-C panic=unwind", "-C opt-level=2"],
                    ),
                    "panic=unwind",
                ),
                (
                    "forbidden_clang_flag",
                    self._make_manifest(
                        prefix,
                        compiler_kind="clang++",
                        target="tricore-unknown-none-eabi",
                        validated_flags=["-O2", "-fexceptions", "-fno-rtti"],
                    ),
                    "-fexceptions",
                ),
                (
                    "unapproved_opt_out",
                    self._make_manifest(
                        prefix,
                        compiler_kind="rustc",
                        target="tricore-tc18-unknown-none-eabi",
                        validated_flags=["-C panic=abort", "-C opt-level=2"],
                        active_opt_outs=["RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS=1"],
                    ),
                    "active_opt_outs",
                ),
                (
                    "excluded_std_target",
                    self._make_manifest(
                        prefix,
                        compiler_kind="rustc",
                        target="tricore-tc18-unknown-rustauto-eabi",
                        validated_flags=["-C panic=abort", "-C opt-level=2"],
                    ),
                    "qualified envelope",
                ),
            ]

            for label, payload, expected_substr in cases:
                with self.subTest(case=label):
                    mf = root / f"{label}.json"
                    mf.write_text(json.dumps(payload), encoding="utf-8")
                    out_dir = root / f"out_{label}"
                    proc = subprocess.run(
                        [
                            sys.executable,
                            str(SCRIPT),
                            "--prefix",
                            str(prefix),
                            "--out-dir",
                            str(out_dir),
                            "--skip-compile",
                            "--audit-manifest",
                            str(mf),
                            "--source-date-epoch",
                            "1735689600",
                        ],
                        cwd=ROOT_DIR,
                        text=True,
                        capture_output=True,
                        check=False,
                    )
                    self.assertEqual(proc.returncode, 1)
                    doc = json.loads((out_dir / "TQR.json").read_text(encoding="utf-8"))
                    self.assertEqual(doc["verdict"], "FAIL")
                    gate = next(
                        g for g in doc["gates"] if g["id"] == "QKIT-PROJECT-MANIFEST"
                    )
                    self.assertEqual(gate["status"], "FAIL")
                    self.assertIn(expected_substr, gate["detail"])

    def test_with_clang_gates_and_fail_closed_behavior(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix_ok = root / "tc_ok"
            self._create_mock_clang_prefix(prefix_ok)
            rc, tqr = run_qkit_mod.run_qkit(
                prefix=prefix_ok,
                out_dir=root / "out_ok",
                target="tricore-tc18-unknown-none-eabi",
                opt_levels=["0", "2", "z"],
                skip_compile=False,
                with_clang=True,
                source_date_epoch=1735689600,
                jobs=2,
            )
            self.assertEqual(rc, 0, msg=tqr)
            gates = {g["id"]: g for g in tqr["gates"]}
            self.assertEqual(gates["QKIT-SAFETY-CHECK-CLANG"]["status"], "PASS")
            self.assertEqual(gates["QKIT-REPRO-COMPILE-CLANG"]["status"], "PASS")
            self.assertEqual(
                gates["QKIT-REPRO-COMPILE-CLANG"]["multilib_profile"], "tricore/tc18"
            )
            self.assertEqual(
                list(gates["QKIT-REPRO-COMPILE-CLANG"]["artifact_sha256"].keys()),
                ["c11_O0", "cxx17_O0", "c11_O2", "cxx17_O2", "c11_Oz", "cxx17_Oz"],
            )

            # Missing clang binary must fail closed
            prefix_no_clang = root / "tc_no_clang"
            _create_mock_prefix(prefix_no_clang)
            rc_missing, tqr_missing = run_qkit_mod.run_qkit(
                prefix=prefix_no_clang,
                out_dir=root / "out_missing",
                target="tricore-tc18-unknown-none-eabi",
                opt_levels=["2"],
                skip_compile=False,
                with_clang=True,
                source_date_epoch=1735689600,
                jobs=1,
            )
            self.assertEqual(rc_missing, 1)
            self.assertEqual(tqr_missing["verdict"], "FAIL")
            g_missing = {g["id"]: g for g in tqr_missing["gates"]}
            self.assertEqual(g_missing["QKIT-SAFETY-CHECK-CLANG"]["status"], "FAIL")
            self.assertEqual(g_missing["QKIT-REPRO-COMPILE-CLANG"]["status"], "FAIL")

            # Permissive safety-check accepting any forbidden Clang flag must fail closed
            for bad_flag in ("-fexceptions", "-frtti", "-O3", "missing-stack-size"):
                with self.subTest(permissive=bad_flag):
                    p_bad = root / f"tc_bad_{bad_flag.strip('-')}"
                    self._create_mock_clang_prefix(p_bad, permissive_clang_flag=bad_flag)
                    res = run_qkit_mod._gate_safety_check_clang(
                        p_bad, "tricore-tc18-unknown-none-eabi", jobs=2
                    )
                    self.assertEqual(res["status"], "FAIL", msg=res)

    def test_qemu_rh850_gate_pass_fail_and_non_silicon_notice(self) -> None:
        mod = _load_run_qkit_module()
        halt_addr = 0x00000200
        elf_hex = _build_elf32_with_symbols([("_halt", halt_addr)]).hex()

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "installed"
            target = "rh850-g4mh-unknown-none-eabi"
            sysroot = prefix / "lib" / "rustlib" / target / "lib"
            sysroot.mkdir(parents=True)
            (sysroot / "libcore.rlib").write_bytes(b"mock-core")
            (sysroot / "libcompiler_builtins.rlib").write_bytes(b"mock-builtins")
            (sysroot / "start.o").write_bytes(b"mock-start-o")
            (sysroot / "default.ld").write_text("/* mock default.ld */\n", encoding="utf-8")

            _write_exec(
                prefix / "bin" / "rustc",
                f"#!{sys.executable}\n"
                "import pathlib, sys\n"
                "args = sys.argv[1:]\n"
                "out = args[args.index('-o') + 1]\n"
                f"pathlib.Path(out).write_bytes(bytes.fromhex({elf_hex!r}))\n"
                "sys.exit(0)\n",
            )

            # 1. Missing qemu-system-rh850 fails closed
            with mock.patch.object(mod, "find_qemu_rh850", return_value=None):
                res_missing = mod._gate_qemu_rh850(prefix, requested_target=target)
                self.assertEqual(res_missing["id"], "QKIT-QEMU-RH850")
                self.assertEqual(res_missing["status"], "FAIL")
                self.assertIs(res_missing["silicon_qualified"], False)

            # 2. Successful execution with r10 == 42 passes and marks silicon_qualified=False
            with (
                mock.patch.object(mod, "find_qemu_rh850", return_value="/usr/bin/qemu-system-rh850"),
                mock.patch.object(mod, "run_qemu_rh850", return_value=42) as mock_rh,
            ):
                res_ok = mod._gate_qemu_rh850(prefix, requested_target=target)
                self.assertEqual(res_ok["id"], "QKIT-QEMU-RH850")
                self.assertEqual(res_ok["status"], "PASS", msg=res_ok)
                self.assertEqual(res_ok["machine"], "rh850-u2b")
                self.assertEqual(res_ok["cpu"], "g4mh2")
                self.assertIs(res_ok["silicon_qualified"], False)
                mock_rh.assert_called_once()
                self.assertEqual(mock_rh.call_args.kwargs.get("qemu_bin"), "/usr/bin/qemu-system-rh850")

            # 3. Wrong r10 register value fails closed
            with (
                mock.patch.object(mod, "find_qemu_rh850", return_value="/usr/bin/qemu-system-rh850"),
                mock.patch.object(mod, "run_qemu_rh850", return_value=7),
            ):
                res_wrong = mod._gate_qemu_rh850(prefix, requested_target=target)
                self.assertEqual(res_wrong["status"], "FAIL")
                self.assertIn("r10=7", res_wrong["detail"])

            # 4. TQR.md never claims RH850 silicon qualification
            tqr_sample = {
                "schema_version": "1.0",
                "standard": "ISO 26262-8:2018 Clause 11",
                "timestamp_utc": "2025-01-01T00:00:00Z",
                "target": target,
                "opt_levels": ["2"],
                "verdict": "PASS",
                "environment": {
                    "os": "Linux",
                    "kernel": "6.0",
                    "arch": "x86_64",
                    "python": "3.12",
                    "prefix": str(prefix),
                },
                "binaries": [],
                "gates": [res_ok],
            }
            md = mod._render_markdown(tqr_sample)
            self.assertIn("No physical RH850 silicon qualification is claimed", md)
            self.assertIn("QKIT-QEMU-RH850", md)

    def test_consecutive_runs_with_manifests_and_clang_are_bit_identical(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "toolchain"
            self._create_mock_clang_prefix(prefix)

            rust_mf = root / "rust.json"
            rust_mf.write_text(
                json.dumps(
                    self._make_manifest(
                        prefix,
                        compiler_kind="rustc",
                        target="tricore-tc18-unknown-none-eabi",
                        validated_flags=[
                            "-C panic=abort",
                            "-C opt-level=2",
                            "-C overflow-checks=yes",
                            "--remap-path-prefix=/src=/src",
                            "-Z emit-stack-sizes",
                        ],
                    )
                ),
                encoding="utf-8",
            )
            clang_mf = root / "clang.json"
            clang_mf.write_text(
                json.dumps(
                    self._make_manifest(
                        prefix,
                        compiler_kind="clang",
                        target="tricore-unknown-none-eabi",
                        validated_flags=[
                            "-O2",
                            "-fstack-size-section",
                            "-ffile-prefix-map=/src=/src",
                        ],
                    )
                ),
                encoding="utf-8",
            )

            out_a = root / "run_a"
            out_b = root / "run_b"
            for jobs, out_dir in ((1, out_a), (4, out_b)):
                proc = subprocess.run(
                    [
                        sys.executable,
                        str(SCRIPT),
                        "--prefix",
                        str(prefix),
                        "--out-dir",
                        str(out_dir),
                        "--audit-manifest",
                        str(rust_mf),
                        "--audit-manifest",
                        str(clang_mf),
                        "--with-clang",
                        "--source-date-epoch",
                        "1735689600",
                        "--jobs",
                        str(jobs),
                    ],
                    cwd=ROOT_DIR,
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertEqual(
                    proc.returncode,
                    0,
                    msg=f"jobs={jobs}\nSTDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}",
                )

            self.assertEqual(
                (out_a / "TQR.json").read_bytes(),
                (out_b / "TQR.json").read_bytes(),
            )
            self.assertEqual(
                (out_a / "TQR.md").read_bytes(),
                (out_b / "TQR.md").read_bytes(),
            )

    def test_project_manifest_rejects_disallowed_profiles_and_injected_flags(self) -> None:
        mod = _load_run_qkit_module()
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "toolchain"
            self._create_mock_clang_prefix(prefix)
            binaries = mod._collect_binaries(prefix, jobs=1)

            cases = [
                ("debug_profile", "rustc", "tricore-tc18-unknown-none-eabi", "debug",
                 ["-C panic=abort", "-C opt-level=2"], "disallowed effective_profile"),
                ("bypassed_profile", "rustc", "tricore-tc18-unknown-none-eabi", "bypassed",
                 ["-C panic=abort", "-C opt-level=2"], "disallowed effective_profile"),
                ("rustc_linker_inject", "rustc", "tricore-tc18-unknown-none-eabi", "release",
                 ["-C panic=abort", "-C linker=/tmp/evil"], "disallowed or forbidden flag"),
                ("rustc_rsp_inject", "rustc", "tricore-tc18-unknown-none-eabi", "release",
                 ["@evil.rsp"], "response-file"),
                ("clang_plugin_inject", "clang", "tricore-unknown-none-eabi", "release",
                 ["-O2", "-fplugin=/tmp/evil.so"], "disallowed or forbidden flag"),
                ("clang_rsp_inject", "clang", "tricore-unknown-none-eabi", "release",
                 ["-O2", "@/tmp/evil.rsp"], "response-file"),
            ]
            for name, kind, tgt, eff_prof, flags, needle in cases:
                with self.subTest(case=name):
                    mf = self._make_manifest(
                        prefix, compiler_kind=kind, target=tgt, validated_flags=flags
                    )
                    mf["effective_profile"] = eff_prof
                    mf_path = root / f"{name}.json"
                    mf_path.write_text(json.dumps(mf), encoding="utf-8")
                    res, _meta = mod._gate_project_manifest(
                        prefix,
                        binaries,
                        [mf_path],
                        [],
                        skip_compile=True,
                        jobs=1,
                    )
                    self.assertEqual(res["status"], "FAIL", msg=res)
                    self.assertIn(needle, res["detail"])

    def test_fail_closed_input_validation_cli_api_and_gates(self) -> None:
        mod = _load_run_qkit_module()
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "toolchain"
            self._create_mock_clang_prefix(prefix)

            # 1. CLI rejections exit 2, list allowed values, and write no TQR files
            cli_cases = [
                ("opt3", ["--opt-levels", "3"], ("3", "0, 2, z")),
                ("opt3_clang", ["--opt-levels", "3", "--with-clang"], ("3", "0, 2, z")),
                (
                    "bad_target",
                    ["--target", "x86_64-unknown-linux-gnu"],
                    ("x86_64-unknown-linux-gnu", "tricore-tc18-unknown-none-eabi"),
                ),
                ("dup_opt", ["--opt-levels", "2,2"], ("duplicate", "2")),
                ("empty_opt", ["--opt-levels", ""], ("at least one level", "0, 2, z")),
                ("empty_entry", ["--opt-levels", "0,,2"], ("empty optimization level", "0, 2, z")),
            ]
            for name, extra_args, needles in cli_cases:
                with self.subTest(cli_case=name):
                    out_dir = root / f"cli_{name}"
                    proc = subprocess.run(
                        [
                            sys.executable,
                            str(SCRIPT),
                            "--prefix",
                            str(prefix),
                            "--out-dir",
                            str(out_dir),
                            *extra_args,
                        ],
                        cwd=ROOT_DIR,
                        text=True,
                        capture_output=True,
                        check=False,
                    )
                    self.assertEqual(proc.returncode, 2, msg=proc.stderr)
                    self.assertNotIn("Traceback", proc.stderr)
                    self.assertNotIn("FileExistsError", proc.stderr)
                    for needle in needles:
                        self.assertIn(needle, proc.stderr)
                    self.assertFalse((out_dir / "TQR.json").exists())
                    self.assertFalse((out_dir / "TQR.md").exists())

            # 2. Direct run_qkit() raises ValueError and writes no TQR files
            api_cases = [
                ("unqualified_target", "x86_64-unknown-linux-gnu", ["2"]),
                ("unqualified_opt", "tricore-tc18-unknown-none-eabi", ["3"]),
                ("duplicate_opt", "tricore-tc18-unknown-none-eabi", ["2", "2"]),
                ("empty_opts", "tricore-tc18-unknown-none-eabi", []),
                ("empty_entry", "tricore-tc18-unknown-none-eabi", ["0", ""]),
            ]
            for name, bad_target, bad_opts in api_cases:
                with self.subTest(api_case=name):
                    out_dir = root / f"api_{name}"
                    with self.assertRaises(ValueError):
                        mod.run_qkit(
                            prefix=prefix,
                            out_dir=out_dir,
                            target=bad_target,
                            opt_levels=bad_opts,
                            skip_compile=True,
                            source_date_epoch=1735689600,
                        )
                    self.assertFalse((out_dir / "TQR.json").exists())
                    self.assertFalse((out_dir / "TQR.md").exists())

            # 3. Direct internal gate calls return FAIL without invoking compilers
            def _forbid_run(*_args, **_kwargs):
                raise AssertionError("_run must not be invoked for invalid gate inputs")

            with mock.patch.object(mod, "_run", side_effect=_forbid_run):
                for bad_opts in (["3"], ["2", "2"], []):
                    with self.subTest(gate_opts=bad_opts):
                        res_rust = mod._gate_repro_compile(
                            prefix,
                            "tricore-tc18-unknown-none-eabi",
                            bad_opts,
                            jobs=1,
                        )
                        res_clang = mod._gate_repro_compile_clang(
                            prefix,
                            "tricore-tc18-unknown-none-eabi",
                            bad_opts,
                            jobs=1,
                        )
                        self.assertEqual(res_rust["status"], "FAIL", msg=res_rust)
                        self.assertEqual(res_clang["status"], "FAIL", msg=res_clang)

                res_rust_tgt = mod._gate_repro_compile(
                    prefix,
                    "x86_64-unknown-linux-gnu",
                    ["2"],
                    jobs=1,
                )
                res_clang_tgt = mod._gate_repro_compile_clang(
                    prefix,
                    "x86_64-unknown-linux-gnu",
                    ["2"],
                    jobs=1,
                )
                self.assertEqual(res_rust_tgt["status"], "FAIL", msg=res_rust_tgt)
                self.assertEqual(res_clang_tgt["status"], "FAIL", msg=res_clang_tgt)

    def test_full_qualification_standalone_prefix_and_deterministic_bundle(self) -> None:
        import hashlib
        import shutil
        import tarfile

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "standalone_prefix"
            self._create_mock_clang_prefix(prefix)

            # Copy run-qkit.py, verify-traceability.py, and support libs into standalone prefix/scripts
            (prefix / "scripts").mkdir(parents=True, exist_ok=True)
            for name in (
                "run-qkit.py",
                "verify-traceability.py",
                "cli_util.py",
                "elf32_util.py",
                "qemu_util.py",
            ):
                dst = prefix / "scripts" / name
                shutil.copy2(ROOT_DIR / "scripts" / name, dst)
                dst.chmod(0o755)

            # Copy qualification and validation assets into standalone prefix/share/rustauto/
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

            # Provide stubbed helper scripts for FLS, Clause 12, and core/alloc in prefix/scripts
            _write_exec(
                prefix / "scripts" / "test-fls-validation.py",
                f"#!{sys.executable}\n"
                "import argparse, json, pathlib, sys\n"
                "p = argparse.ArgumentParser()\n"
                "p.add_argument('--prefix')\n"
                "p.add_argument('--json', required=True)\n"
                "p.add_argument('--jobs', type=int)\n"
                "a, _ = p.parse_known_args()\n"
                "out = pathlib.Path(a.json)\n"
                "out.parent.mkdir(parents=True, exist_ok=True)\n"
                "clauses = [\n"
                "  'FLS-04.02', 'FLS-04.03', 'FLS-05.03', 'FLS-06.05',\n"
                "  'FLS-07.03', 'FLS-15.16', 'FLS-15.14', 'FLS-21.03',\n"
                "]\n"
                "out.write_text(json.dumps({\n"
                "  'schema_version': '1.0', 'verdict': 'PASS', 'total': 1, 'passed': 1, 'failed': 0,\n"
                "  'fls_clauses': [{'id': c} for c in clauses],\n"
                "  'cases': [{'case_id': 'FLS-TC162-O2', 'passed': True}]\n"
                "}, indent=2) + '\\n', encoding='utf-8')\n"
                "sys.exit(0)\n",
            )
            _write_exec(
                prefix / "scripts" / "audit-target-libs.py",
                f"#!{sys.executable}\n"
                "import argparse, json, pathlib, sys\n"
                "p = argparse.ArgumentParser()\n"
                "p.add_argument('--prefix')\n"
                "p.add_argument('--json', required=True)\n"
                "p.add_argument('--md', required=True)\n"
                "p.add_argument('--jobs', type=int)\n"
                "a, _ = p.parse_known_args()\n"
                "for fp, body in (\n"
                "  (pathlib.Path(a.json), json.dumps({'schema_version': '1.0', 'verdict': 'PASS', 'checks': [{'id': 'C12-TC162-O2', 'status': 'PASS'}]}, indent=2) + '\\n'),\n"
                "  (pathlib.Path(a.md), '# Clause 12 Audit\\nVerdict: PASS\\n'),\n"
                "):\n"
                "  fp.parent.mkdir(parents=True, exist_ok=True)\n"
                "  fp.write_text(body, encoding='utf-8')\n"
                "sys.exit(0)\n",
            )
            _write_exec(
                prefix / "scripts" / "test-core-alloc.py",
                f"#!{sys.executable}\n"
                "import argparse, json, pathlib, sys\n"
                "p = argparse.ArgumentParser()\n"
                "p.add_argument('--prefix')\n"
                "p.add_argument('--json', required=True)\n"
                "p.add_argument('--jobs', type=int)\n"
                "a, _ = p.parse_known_args()\n"
                "out = pathlib.Path(a.json)\n"
                "out.parent.mkdir(parents=True, exist_ok=True)\n"
                "out.write_text(json.dumps({'schema_version': '1.0', 'verdict': 'PASS', 'total': 1, 'passed': 1, 'failed': 0, 'cases': []}, indent=2) + '\\n', encoding='utf-8')\n"
                "sys.exit(0)\n",
            )

            out_a = root / "out_a"
            out_b = root / "out_b"
            bundle_a = root / "assessor_a.tar.gz"
            bundle_b = root / "assessor_b.tar.gz"

            for out_dir, bundle_path in ((out_a, bundle_a), (out_b, bundle_b)):
                proc = subprocess.run(
                    [
                        sys.executable,
                        str(prefix / "scripts" / "run-qkit.py"),
                        "--prefix",
                        str(prefix),
                        "--out-dir",
                        str(out_dir),
                        "--full-qualification",
                        "--bundle-out",
                        str(bundle_path),
                        "--source-date-epoch",
                        "1735689600",
                    ],
                    cwd=root,
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertEqual(
                    proc.returncode,
                    0,
                    msg=f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}",
                )

            # Bit-identical assessor bundles across consecutive runs
            self.assertEqual(bundle_a.read_bytes(), bundle_b.read_bytes())

            tqr = json.loads((out_a / "TQR.json").read_text(encoding="utf-8"))
            self.assertEqual(tqr["schema_version"], "1.0")
            self.assertEqual(tqr["verdict"], "PASS")
            gate_ids = {g["id"] for g in tqr["gates"]}
            for req_gate in (
                "QKIT-FLS-VALIDATION",
                "QKIT-CLAUSE12-AUDIT",
                "QKIT-CORE-ALLOC",
                "QKIT-TRACEABILITY",
            ):
                self.assertIn(req_gate, gate_ids)

            # Verify archive contents and SHA256SUMS integrity
            with tarfile.open(bundle_a, "r:gz") as tf:
                names = set(tf.getnames())
                expected_members = {
                    "TQR.json",
                    "TQR.md",
                    "fls_validation_report.json",
                    "clause12_audit.json",
                    "clause12_audit.md",
                    "core_alloc_report.json",
                    "traceability.json",
                    "TRACEABILITY_MATRIX.md",
                    "SHA256SUMS",
                }
                self.assertTrue(expected_members.issubset(names), msg=f"Missing from {names}")
                sums_f = tf.extractfile("SHA256SUMS")
                assert sums_f is not None
                for line in sums_f.read().decode("utf-8").splitlines():
                    digest, rel = line.split("  ", 1)
                    member_f = tf.extractfile(rel)
                    assert member_f is not None
                    actual = hashlib.sha256(member_f.read()).hexdigest()
                    self.assertEqual(digest, actual, msg=f"Digest mismatch for {rel}")

            # Fail closed when a required staged script is missing under --prefix
            (prefix / "scripts" / "test-fls-validation.py").unlink()
            out_fail = root / "out_fail"
            proc_fail = subprocess.run(
                [
                    sys.executable,
                    str(prefix / "scripts" / "run-qkit.py"),
                    "--prefix",
                    str(prefix),
                    "--out-dir",
                    str(out_fail),
                    "--with-fls",
                    "--source-date-epoch",
                    "1735689600",
                ],
                cwd=root,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(proc_fail.returncode, 0)
            tqr_fail = json.loads((out_fail / "TQR.json").read_text(encoding="utf-8"))
            self.assertEqual(tqr_fail["verdict"], "FAIL")
            fls_gate = next(g for g in tqr_fail["gates"] if g["id"] == "QKIT-FLS-VALIDATION")
            self.assertEqual(fls_gate["status"], "FAIL")

    def test_assessor_bundle_excludes_stale_reports_fails_closed_and_writes_atomically(self) -> None:
        import tarfile

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "prefix"
            self._create_mock_clang_prefix(prefix)
            (prefix / "scripts").mkdir(parents=True, exist_ok=True)
            qual_dir = prefix / "share" / "rustauto" / "qualification"
            qual_dir.mkdir(parents=True, exist_ok=True)
            (qual_dir / "traceability.json").write_text(
                json.dumps({"schema_version": "1.0", "requirements": [], "fls_mapping": []}) + "\n",
                encoding="utf-8",
            )

            # 1. Pre-populate out_dir with stale sub-reports from an earlier run.
            #    When extended gates are disabled, none of them may enter the bundle.
            out_disabled = root / "out_disabled"
            out_disabled.mkdir()
            for stale_name in (
                "fls_validation_report.json",
                "clause12_audit.json",
                "clause12_audit.md",
                "core_alloc_report.json",
            ):
                (out_disabled / stale_name).write_text("stale\n", encoding="utf-8")

            bundle_disabled = root / "bundle_disabled.tar.gz"
            rc_dis, tqr_dis = run_qkit_mod.run_qkit(
                prefix=prefix,
                out_dir=out_disabled,
                target="tricore-tc18-unknown-none-eabi",
                opt_levels=["0", "2"],
                skip_compile=False,
                bundle_out=bundle_disabled,
                source_date_epoch=1735689600,
                jobs=1,
            )
            self.assertEqual(rc_dis, 0, msg=tqr_dis)
            with tarfile.open(bundle_disabled, "r:gz") as tf:
                names = set(tf.getnames())
            self.assertEqual(
                names,
                {"TQR.json", "TQR.md", "traceability.json", "SHA256SUMS"},
            )
            self.assertFalse(any(p.name.endswith(".tmp") for p in out_disabled.iterdir()))
            self.assertFalse(any(p.name.endswith(".tmp") for p in bundle_disabled.parent.iterdir()))

            # 2. When an enabled gate fails, any stale sub-report in out_dir is removed
            #    and excluded from the bundle.
            _write_exec(
                prefix / "scripts" / "test-fls-validation.py",
                f"#!{sys.executable}\nimport sys\nsys.stderr.write('boom\\n')\nsys.exit(1)\n",
            )
            out_failed = root / "out_failed"
            out_failed.mkdir()
            (out_failed / "fls_validation_report.json").write_text(
                '{"verdict": "PASS", "stale": true}\n', encoding="utf-8"
            )
            bundle_failed = root / "bundle_failed.tar.gz"
            rc_fail, tqr_fail = run_qkit_mod.run_qkit(
                prefix=prefix,
                out_dir=out_failed,
                target="tricore-tc18-unknown-none-eabi",
                opt_levels=["0", "2"],
                skip_compile=False,
                with_fls=True,
                bundle_out=bundle_failed,
                source_date_epoch=1735689600,
                jobs=1,
            )
            self.assertNotEqual(rc_fail, 0)
            self.assertEqual(tqr_fail["verdict"], "FAIL")
            self.assertFalse((out_failed / "fls_validation_report.json").exists())
            with tarfile.open(bundle_failed, "r:gz") as tf:
                failed_names = set(tf.getnames())
            self.assertNotIn("fls_validation_report.json", failed_names)

            # 3. Missing traceability.json must fail closed (no silent omission, no partial bundle).
            (qual_dir / "traceability.json").unlink()
            existing_bundle = root / "existing_bundle.tar.gz"
            existing_bundle.write_bytes(b"original-bundle-bytes")
            with self.assertRaisesRegex(RuntimeError, "traceability\\.json"):
                run_qkit_mod.run_qkit(
                    prefix=prefix,
                    out_dir=root / "out_missing_trace",
                    target="tricore-tc18-unknown-none-eabi",
                    opt_levels=["0", "2"],
                    skip_compile=False,
                    bundle_out=existing_bundle,
                    source_date_epoch=1735689600,
                    jobs=1,
                )
            self.assertEqual(existing_bundle.read_bytes(), b"original-bundle-bytes")
            self.assertFalse(any(p.name.endswith(".tmp") for p in existing_bundle.parent.iterdir()))

            # CLI must also exit non-zero cleanly without traceback.
            cli_proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--prefix",
                    str(prefix),
                    "--out-dir",
                    str(root / "out_missing_trace_cli"),
                    "--opt-levels",
                    "0,2",
                    "--bundle-out",
                    str(root / "missing_trace_cli.tar.gz"),
                    "--source-date-epoch",
                    "1735689600",
                    "-j",
                    "1",
                ],
                cwd=ROOT_DIR,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(cli_proc.returncode, 0)
            self.assertIn("traceability.json", cli_proc.stderr)
            self.assertNotIn("Traceback", cli_proc.stderr)

    def test_extended_gates_divide_parallel_worker_budget(self) -> None:
        from unittest import mock

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "prefix"
            _create_mock_prefix(prefix)

            recorded_jobs: dict[str, int] = {}

            def _fake_fls(_prefix, _out_dir, _opts, *, jobs=1, sem=None):
                recorded_jobs["fls"] = jobs
                return {"id": "QKIT-FLS-VALIDATION", "name": "fls", "status": "PASS", "detail": "ok"}

            def _fake_c12(_prefix, _out_dir, *, jobs=1, sem=None):
                recorded_jobs["c12"] = jobs
                return {"id": "QKIT-CLAUSE12-AUDIT", "name": "c12", "status": "PASS", "detail": "ok"}

            def _fake_ca(_prefix, _out_dir, _opts, *, jobs=1, sem=None):
                recorded_jobs["ca"] = jobs
                return {"id": "QKIT-CORE-ALLOC", "name": "ca", "status": "PASS", "detail": "ok"}

            with (
                mock.patch.object(run_qkit_mod, "_gate_fls_validation", side_effect=_fake_fls),
                mock.patch.object(run_qkit_mod, "_gate_clause12_audit", side_effect=_fake_c12),
                mock.patch.object(run_qkit_mod, "_gate_core_alloc", side_effect=_fake_ca),
            ):
                rc3, _ = run_qkit_mod.run_qkit(
                    prefix=prefix,
                    out_dir=root / "out_all3",
                    target="tricore-tc18-unknown-none-eabi",
                    opt_levels=["0", "2"],
                    skip_compile=True,
                    with_fls=True,
                    with_clause12=True,
                    with_core_alloc=True,
                    source_date_epoch=1735689600,
                    jobs=6,
                )
                self.assertNotEqual(rc3, 0)  # INCOMPLETE due to skip_compile
                self.assertEqual(recorded_jobs, {"fls": 2, "c12": 2, "ca": 2})

                recorded_jobs.clear()
                run_qkit_mod.run_qkit(
                    prefix=prefix,
                    out_dir=root / "out_one",
                    target="tricore-tc18-unknown-none-eabi",
                    opt_levels=["0", "2"],
                    skip_compile=True,
                    with_fls=True,
                    source_date_epoch=1735689600,
                    jobs=6,
                )
                self.assertEqual(recorded_jobs, {"fls": 6})


if __name__ == "__main__":
    unittest.main()
