"""Host unit tests for scripts/run-qkit.py."""

from __future__ import annotations

import importlib.util
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

ROOT_DIR = Path(__file__).resolve().parent.parent
SCRIPT = ROOT_DIR / "scripts" / "run-qkit.py"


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


if __name__ == "__main__":
    unittest.main()
