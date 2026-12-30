"""Host unit tests for scripts/run-qkit.py."""

from __future__ import annotations

import importlib.util
import json
import os
from pathlib import Path
import shutil
import struct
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
    shstrtab = b"\x00.shstrtab\x00.stack_sizes\x00"
    shstrtab_off = 52
    stack_off = shstrtab_off + len(shstrtab)
    stack_data = payload or b"\x00\x00\x00\x00\x10"
    shoff = stack_off + len(stack_data)
    # 52-byte ELF32 header: e_shoff, e_ehsize=52, e_shentsize=40, e_shnum=3, e_shstrndx=1
    ehdr = struct.pack(
        "<16sHHIIIIIHHHHHH",
        b"\x7fELF\x01\x01\x01" + b"\x00" * 9,
        1,  # ET_REL
        44,  # EM_TRICORE
        1,  # EV_CURRENT
        0,
        0,
        shoff,
        0,
        52,
        0,
        0,
        40,
        3,
        1,
    )
    sh_null = struct.pack("<10I", 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
    sh_strtab = struct.pack(
        "<10I",
        1,  # ".shstrtab"
        3,  # SHT_STRTAB
        0,
        0,
        shstrtab_off,
        len(shstrtab),
        0,
        0,
        1,
        0,
    )
    sh_stack = struct.pack(
        "<10I",
        11,  # ".stack_sizes"
        1,  # SHT_PROGBITS
        0,
        0,
        stack_off,
        len(stack_data),
        0,
        0,
        1,
        0,
    )
    return ehdr + shstrtab + stack_data + sh_null + sh_strtab + sh_stack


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
    strtab = bytearray(b"\x00")
    symtab = bytearray(b"\x00" * 16)
    for name, value in symbols:
        name_off = len(strtab)
        strtab.extend(name.encode("ascii") + b"\x00")
        symtab.extend(struct.pack("<IIIBBH", name_off, value, 0, 0x12, 0, 1))

    shstrtab = b"\x00.strtab\x00.symtab\x00.shstrtab\x00"
    strtab_off = 52
    symtab_off = strtab_off + len(strtab)
    shstrtab_off = symtab_off + len(symtab)
    shoff = shstrtab_off + len(shstrtab)

    ehdr = struct.pack(
        "<16sHHIIIIIHHHHHH",
        b"\x7fELF\x01\x01\x01" + b"\x00" * 9,
        2,  # ET_EXEC
        44,  # EM_TRICORE
        1,  # EV_CURRENT
        0x80000000,
        0,
        shoff,
        0,
        52,
        0,
        0,
        40,
        4,
        3,
    )
    sh_null = struct.pack("<10I", 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
    sh_strtab = struct.pack("<10I", 1, 3, 0, 0, strtab_off, len(strtab), 0, 0, 1, 0)
    sh_symtab = struct.pack("<10I", 9, 2, 0, 0, symtab_off, len(symtab), 1, 1, 4, 16)
    sh_shstr = struct.pack("<10I", 17, 3, 0, 0, shstrtab_off, len(shstrtab), 0, 0, 1, 0)
    return ehdr + bytes(strtab) + bytes(symtab) + shstrtab + sh_null + sh_strtab + sh_symtab + sh_shstr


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


if __name__ == "__main__":
    unittest.main()
