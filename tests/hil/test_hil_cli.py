"""Unit and integration tests for the unified RustAuto HIL CLI and legacy shims."""

from __future__ import annotations

import io
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import types
import unittest
from contextlib import redirect_stderr, redirect_stdout

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPTS_DIR = REPO_ROOT / "scripts"
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

from hil.cli import main as hil_main
from hil.elf import EM_TRICORE, EM_V800, fmt_addr
from hil.suites import tc4d9_base_expected, verify_tc4d9_mailbox


def build_synthetic_elf32(
    *,
    e_machine: int = EM_TRICORE,
    e_entry: int = 0x70100000,
    e_flags: int = 0x80000,
    ei_class: int = 1,
    ei_data: int = 1,
    segments: list[tuple[int, bytes, int]] | None = None,
    symbols: dict[str, int] | None = None,
) -> bytes:
    """Build a minimal valid ELF32 little-endian binary for testing."""
    if segments is None:
        segments = [(e_entry, b"\x00" * 32, 32)]
    if symbols is None:
        symbols = {"_start": e_entry, "_halt": e_entry + 16}

    ehdr_size = 52
    phent_size = 32
    shent_size = 40

    phoff = ehdr_size
    data_off = phoff + len(segments) * phent_size

    seg_blobs = bytearray()
    phdrs = bytearray()
    for paddr, payload, memsz in segments:
        seg_off = data_off + len(seg_blobs)
        seg_blobs.extend(payload)
        phdrs.extend(
            struct.pack(
                "<IIIIIIII",
                1,  # PT_LOAD
                seg_off,
                paddr,
                paddr,
                len(payload),
                memsz,
                5,  # PF_R | PF_X
                4,
            )
        )

    # Build .strtab and .symtab
    strtab = bytearray(b"\x00")
    symtab = bytearray(16)  # STN_UNDEF
    for name, value in symbols.items():
        name_off = len(strtab)
        strtab.extend(name.encode("utf-8") + b"\x00")
        symtab.extend(struct.pack("<IIIBBH", name_off, value, 4, 0x12, 0, 1))

    strtab_off = data_off + len(seg_blobs)
    symtab_off = strtab_off + len(strtab)
    shoff = symtab_off + len(symtab)

    # 3 section headers: NULL (0), .strtab (1), .symtab (2, sh_link=1)
    shdrs = bytearray()
    shdrs.extend(b"\x00" * shent_size)
    shdrs.extend(
        struct.pack(
            "<IIIIIIIIII",
            0,  # sh_name
            3,  # SHT_STRTAB
            0,
            0,
            strtab_off,
            len(strtab),
            0,
            0,
            1,
            0,
        )
    )
    shdrs.extend(
        struct.pack(
            "<IIIIIIIIII",
            0,  # sh_name
            2,  # SHT_SYMTAB
            0,
            0,
            symtab_off,
            len(symtab),
            1,  # sh_link -> .strtab
            0,
            4,
            16,  # sh_entsize
        )
    )

    e_ident = b"\x7fELF" + bytes([ei_class, ei_data, 1]) + b"\x00" * 9
    ehdr = e_ident + struct.pack(
        "<HHIIIIIHHHHHH",
        2,  # ET_EXEC
        e_machine,
        1,  # EV_CURRENT
        e_entry,
        phoff,
        shoff,
        e_flags,
        ehdr_size,
        phent_size,
        len(segments),
        shent_size,
        3,  # e_shnum
        1,  # e_shstrndx
    )

    return bytes(ehdr + phdrs + seg_blobs + strtab + symtab + shdrs)


def make_tc4d9_mailbox_bytes(suite: str, syms: dict[str, int]) -> bytes:
    """Create a valid passing mailbox payload for the given TC4D9XP suite."""
    if suite == "base":
        exp = tc4d9_base_expected()
        vals = [
            exp["magic"],
            exp["done"],
            exp["fnv1a"],
            exp["u64_lo"],
            exp["u64_hi"],
            exp["div64_fold"],
            exp["fpu_bits"],
            exp["fpu_int"],
            exp["dfpu_lo"],
            exp["dfpu_hi"],
            exp["dsp_fold"],
            exp["fib10"],
            0x00490001,
            0,
        ]
        return struct.pack("<14I", *vals)
    if suite == "ext":
        tt = syms.get("__TRAP_TABLE", 0)
        vals = [
            0x45585431,
            0xCAFEBABE,
            67,
            40,
            57,
            0x80000100,
            tt,
            1,
            3,
            0x0FFF,
            0x3E00,
            0x3FC00000,
            0x12345678,
            709,
            0xDEADBEEF,
            1234,
            0,
            1,
        ]
        return struct.pack("<18I", *vals)
    if suite == "hv":
        hv = syms.get("__HV_TRAP_TABLE", 0)
        vals = [
            0x48563138,
            0xCAFEBABE,
            0,
            1,
            0,
            hv,
            0x70030000,
            0x70038000,
            0x70100000,
            0x70110000,
            2,
            7,
            42,
            0x2337,
            1,
            0x2337 ^ 0x5A5A,
        ]
        return struct.pack("<16I", *vals)
    if suite == "c":
        return struct.pack("<8I", 0xC11C1701, 0, 0x12345678, 0xCAFE, 0xE107 + 820, 42, 483, 17)
    if suite == "smp":
        return struct.pack(
            "<12I", 0x534D5031, 0, 1, 4000, 101, 202, 64, 64, 210, 2100, 0x7B0, 0x2
        )
    if suite == "std":
        return struct.pack("<10I", 0x57D1C4D9, 0, 1489, 1, 176, 1, 0x321, 99, 20, 63)
    if suite == "std-smp":
        return struct.pack(
            "<12I", 0x53545350, 0, 1, 4000, 2000, 0x777, 101, 202, 64, 64, 210, 2100
        )
    raise ValueError(suite)


def make_u2b24e_mailbox_bytes(suite: str) -> bytes:
    """Create a valid passing 64-byte mailbox payload for the given RH850/U2B24E suite."""
    if suite == "base":
        raw = struct.pack("<11I", 0x52483835, 1, 0, 55, 1, 2, 0x41000000, 3, 4, 0x1234, 1)
    elif suite == "ext":
        raw = struct.pack("<14I", 0x52484558, 1, 67, 40, 57, 1, 3, 0x0FFF, 0x1234, 709, 0xABCD, 10, 0, 1)
    elif suite == "hv":
        raw = struct.pack("<9I", 0x52484856, 1, 1, 0x80000000, 0, 2, 21, 0x796D, 1)
    elif suite == "std":
        raw = struct.pack("<11I", 0x52485354, 1, 1489, 1, 176, 1, 0x321, 99, 20, 63, 1)
    else:
        raise ValueError(suite)
    return raw.ljust(64, b"\x00")


class MockVal:
    def __init__(self, value: int) -> None:
        self._value = value

    def getLong(self) -> int:
        return self._value


class MockSourceLoc:
    def __init__(self, filename: str, line: int) -> None:
        self._filename = filename
        self._line = line

    def getFileName(self) -> str:
        return self._filename

    def getLineNumber(self) -> int:
        return self._line


class MockFuncAddr:
    def __init__(self, addr: int) -> None:
        self._addr = addr

    def getAddress(self) -> int:
        return self._addr


def build_mock_isystem(
    *,
    tc4d9_mailbox: bytes = b"",
    u2b24e_mailbox: bytes = b"",
    halt_addr: int = 0x70100010,
    dwarf_d4_seq: list[int] | None = None,
) -> tuple[types.SimpleNamespace, dict[str, list]]:
    """Build a mock isystem.connect module and call-log dictionary."""
    calls: dict[str, list] = {
        "reset": [],
        "stop": [],
        "resetAndStop": [],
        "resetAndRun": [],
        "runUntilAddress": [],
        "writeMemory": [],
        "downloadWithoutCode": [],
    }
    mem: dict[int, int] = {}
    regs: dict[str, int] = {
        "PC": halt_addr,
        "PSW": 0x00000B80,
        "A10": 0x70037F00,
        "A11": 0x70100004,
        "D2": 0,
        "D4": 10,
        "D15": 0,
        "PCXI": 0,
    }
    d4_iter = iter(dwarf_d4_seq or [10, 9, 8, 7])

    def _put_mem(addr: int, blob: bytes) -> None:
        for i, b in enumerate(blob):
            mem[addr + i] = b

    def _get_mem(addr: int, size: int) -> bytes:
        return bytes(mem.get(addr + i, 0) for i in range(size))

    class ConnectionMgr:
        def connect(self, host: str, port: int) -> None:
            pass

        def connectMRU(self, workspace: str) -> None:
            pass

        def disconnect(self, flags: int) -> None:
            pass

    class CIDEController:
        def __init__(self, cmgr) -> None:
            pass

        def getWinIDEAVersion(self):
            return types.SimpleNamespace(toString=lambda: "9.21.mock")

        def getOptionStr(self, opt: str) -> str:
            return "iC7mini-mock"

    class CSessionCtrl:
        def __init__(self, cmgr) -> None:
            pass

        def begin_attach(self) -> None:
            pass

    class CExecutionController:
        def __init__(self, cmgr) -> None:
            pass

        def reset(self) -> None:
            calls["reset"].append(True)

        def stop(self) -> None:
            calls["stop"].append(True)

        def run(self) -> None:
            try:
                regs["D4"] = next(d4_iter)
            except StopIteration:
                pass

        def runUntilAddress(self, area: int, addr: int) -> None:
            calls["runUntilAddress"].append((area, addr))
            regs["PC"] = addr
            if tc4d9_mailbox:
                _put_mem(0x70030000, tc4d9_mailbox)

        def waitUntilStopped(self, timeout_ms: int) -> bool:
            return True

        def resetAndRun(self) -> None:
            calls["resetAndRun"].append(True)

    class CDataController:
        def __init__(self, cmgr) -> None:
            pass

        def writeMemory(self, flags, area, addr, size, bytes_per_ma, data) -> None:
            blob = bytes(data)
            calls["writeMemory"].append((addr, len(blob)))
            _put_mem(addr, blob)

        def readMemory(self, flags, area, addr, size, bytes_per_ma) -> bytes:
            return _get_mem(addr, size)

        def writeRegister(self, flags, name, val) -> None:
            regs[name] = val.value

        def readRegister(self, flags, name) -> MockVal:
            return MockVal(regs.get(name, 0))

        def getStackFrames(self, a, b, sf) -> None:
            pass

    class CLoaderController:
        DLIST_PRIMARY = 0

        def __init__(self, cmgr) -> None:
            pass

        def getDownloadList(self, dlist, primary):
            return []

        def clearDownloadList(self, dlist) -> None:
            pass

        def addToDownloadList(self, dlist, path, sym_only, opts) -> None:
            pass

        def downloadWithoutCode(self) -> int:
            calls["downloadWithoutCode"].append(True)
            return 0

    class CAddressController:
        def __init__(self, cmgr) -> None:
            pass

        def getFunctionAddress(self, name: str) -> MockFuncAddr:
            return MockFuncAddr(0x70100020)

        def getSourceLineAtAddress(self, addr: int) -> MockSourceLoc:
            return MockSourceLoc("tests/rustc/tricore_tc4d9_hil.rs", 42)

        def getSymbolAtAddress(self, scope, area, addr) -> str:
            return "rust_main"

    class CBreakpointController:
        def __init__(self, cmgr) -> None:
            pass

        def deleteAll(self) -> None:
            pass

        def setBP(self, area: int, addr: int) -> None:
            pass

    class CDebugFacade:
        def __init__(self, cmgr) -> None:
            pass

        def resetAndStop(self) -> None:
            calls["resetAndStop"].append(True)

        def stop(self) -> None:
            calls["stop"].append(True)

        def writeMemory(self, flags, area, addr, size, data) -> None:
            blob = bytes(data)
            calls["writeMemory"].append((addr, len(blob)))
            _put_mem(addr, blob)

        def readMemory(self, flags, area, addr, size) -> bytes:
            return _get_mem(addr, size)

        def setBP(self, addr: int) -> None:
            pass

        def deleteBP(self, addr: int) -> None:
            pass

        def writeRegister(self, flags, name, val) -> None:
            regs[name] = val

        def runUntilFunction(self, name: str) -> None:
            if u2b24e_mailbox:
                _put_mem(0xFDE00000, u2b24e_mailbox)

        def resetAndRun(self) -> None:
            calls["resetAndRun"].append(True)

    class CValueType:
        def __init__(self, bits: int, value: int) -> None:
            self.bits = bits
            self.value = value

    class StackFrameVector:
        def size(self) -> int:
            return 0

    mock_ic = types.SimpleNamespace(
        _skip_socket_check=True,
        IConnectDebug=types.SimpleNamespace(fMonitor=0, fRealTime=1, sFunctions=0),
        ConnectionMgr=ConnectionMgr,
        CIDEController=CIDEController,
        CSessionCtrl=CSessionCtrl,
        CExecutionController=CExecutionController,
        CDataController=CDataController,
        CLoaderController=CLoaderController,
        CAddressController=CAddressController,
        CBreakpointController=CBreakpointController,
        CDebugFacade=CDebugFacade,
        CValueType=CValueType,
        VectorBYTE=bytes,
        StackFrameVector=StackFrameVector,
    )
    return mock_ic, calls


class TestHilUnifiedCli(unittest.TestCase):
    def setUp(self) -> None:
        self._tmpdir = tempfile.TemporaryDirectory()
        self.tmp = Path(self._tmpdir.name)

    def tearDown(self) -> None:
        self._tmpdir.cleanup()

    def _write_elf(self, filename: str, **kwargs) -> str:
        path = self.tmp / filename
        path.write_bytes(build_synthetic_elf32(**kwargs))
        return str(path)

    def _run_cli(self, argv: list[str], ic=None) -> tuple[int, str, str]:
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            try:
                rc = hil_main(argv, ic=ic)
            except SystemExit as exc:
                rc = exc.code if isinstance(exc.code, int) else 1
        return rc, out.getvalue(), err.getvalue()

    def test_help_documents_unified_flags_and_no_gdb(self) -> None:
        proc = subprocess.run(
            [sys.executable, str(SCRIPTS_DIR / "hil.py"), "--help"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0)
        for flag in (
            "--target",
            "--suite",
            "--elf",
            "--backend",
            "--workspace",
            "--winidea",
            "--host",
            "--port",
            "--launch",
            "--no-launch",
            "--reset-halt",
            "--no-reset-halt",
            "--reboot-flash",
            "--timeout-ms",
        ):
            self.assertIn(flag, proc.stdout)
        self.assertNotIn("gdb", proc.stdout.lower())

    def test_backend_gdb_rejected_cleanly(self) -> None:
        elf = self._write_elf(
            "u2b.elf",
            e_machine=EM_V800,
            e_entry=0xFE000000,
            symbols={
                "_start": 0xFE000000,
                "_halt": 0xFE000010,
                "rust_main": 0xFE000020,
                "HIL_MAILBOX": 0xFDE00000,
            },
        )
        rc, _out, err = self._run_cli(
            ["--target", "u2b24e", "--suite", "base", "--backend", "gdb", "--elf", elf]
        )
        self.assertEqual(rc, 2)
        self.assertIn("gdb", err.lower())
        self.assertIn("not supported", err.lower())
        self.assertNotIn("Traceback", err)

    def test_dry_run_all_tc4d9_suites(self) -> None:
        for suite in ("base", "ext", "hv", "dwarf", "c", "smp", "std", "std-smp"):
            syms = {
                "_start": 0x70100000,
                "_halt": 0x70100010,
                "rust_main": 0x70100020,
                "_RNvCs123_3fib": 0x70100030,
                "__TRAP_TABLE": 0x70100100,
                "__HV_TRAP_TABLE": 0x70100200,
            }
            dspr_addr = 0x70010000 if suite in ("std", "std-smp") else 0x70030000
            elf = self._write_elf(
                f"tc4d9_{suite}.elf",
                e_machine=EM_TRICORE,
                e_entry=0x70100000,
                segments=[(0x70100000, b"\x00" * 64, 64), (dspr_addr, b"\x00" * 64, 64)],
                symbols=syms,
            )
            rc, out, err = self._run_cli(
                ["--target", "tc4d9", "--suite", suite, "--backend", "dry-run", "--elf", elf]
            )
            self.assertEqual(rc, 0, f"suite={suite} stderr={err}")
            self.assertIn("DRY-RUN PASS", out)
            self.assertEqual(err, "")

    def test_dry_run_all_u2b24e_suites(self) -> None:
        for suite in ("base", "ext", "hv", "std"):
            elf = self._write_elf(
                f"u2b_{suite}.elf",
                e_machine=EM_V800,
                e_entry=0xFE000000,
                segments=[(0xFE000000, b"\x00" * 64, 64), (0xFDE00000, b"\x00" * 64, 64)],
                symbols={
                    "_start": 0xFE000000,
                    "_halt": 0xFE000010,
                    "rust_main": 0xFE000020,
                    "HIL_MAILBOX": 0xFDE00000,
                },
            )
            rc, out, err = self._run_cli(
                ["--target", "u2b24e", "--suite", suite, "--backend", "dry-run", "--elf", elf]
            )
            self.assertEqual(rc, 0, f"suite={suite} stderr={err}")
            self.assertIn("DRY-RUN PASS", out)

    def test_tc4d9_dspr0_bounds_enforced_per_suite(self) -> None:
        low_dspr_elf = self._write_elf(
            "low_dspr.elf",
            e_machine=EM_TRICORE,
            e_entry=0x70100000,
            segments=[(0x70100000, b"\x00" * 32, 32), (0x70010000, b"\x00" * 64, 64)],
            symbols={"_start": 0x70100000, "_halt": 0x70100010},
        )
        for suite in ("std", "std-smp"):
            rc, _out, err = self._run_cli(
                ["--target", "tc4d9", "--suite", suite, "--backend", "dry-run", "--elf", low_dspr_elf]
            )
            self.assertEqual(rc, 0, f"{suite} should accept 0x70010000: {err}")

        for suite in ("base", "c", "smp"):
            rc, _out, err = self._run_cli(
                ["--target", "tc4d9", "--suite", suite, "--backend", "dry-run", "--elf", low_dspr_elf]
            )
            self.assertNotEqual(rc, 0, f"{suite} must reject 0x70010000")
            self.assertIn("Refusing non-RAM PT_LOAD", err)
            self.assertNotIn("Traceback", err)

    def test_structured_errors_for_bad_elf_non_ram_and_missing_symbols(self) -> None:
        # Non-ELF file
        non_elf = self.tmp / "not_an_elf.bin"
        non_elf.write_bytes(b"NOT_AN_ELF" * 10)
        rc, _out, err = self._run_cli(
            ["--target", "tc4d9", "--suite", "base", "--backend", "dry-run", "--elf", str(non_elf)]
        )
        self.assertEqual(rc, 1)
        self.assertIn("not an ELF file", err)
        self.assertNotIn("Traceback", err)

        # Non-RAM PT_LOAD (PFLASH 0x80000000)
        pflash_elf = self._write_elf(
            "pflash.elf",
            e_machine=EM_TRICORE,
            e_entry=0x80000000,
            segments=[(0x80000000, b"\x00" * 32, 32)],
            symbols={"_start": 0x80000000, "_halt": 0x80000010},
        )
        rc, _out, err = self._run_cli(
            ["--target", "tc4d9", "--suite", "base", "--backend", "dry-run", "--elf", pflash_elf]
        )
        self.assertEqual(rc, 1)
        self.assertIn("Refusing non-RAM PT_LOAD", err)
        self.assertNotIn("Traceback", err)

        # Missing _halt
        no_halt = self._write_elf(
            "no_halt.elf",
            e_machine=EM_TRICORE,
            e_entry=0x70100000,
            symbols={"_start": 0x70100000, "rust_main": 0x70100020},
        )
        rc, _out, err = self._run_cli(
            ["--target", "tc4d9", "--suite", "dwarf", "--backend", "dry-run", "--elf", no_halt]
        )
        self.assertEqual(rc, 1)
        self.assertIn("_halt", err)
        self.assertNotIn("Traceback", err)

        # Missing __TRAP_TABLE on ext
        no_trap = self._write_elf(
            "no_trap.elf",
            e_machine=EM_TRICORE,
            e_entry=0x70100000,
            symbols={"_start": 0x70100000, "_halt": 0x70100010},
        )
        rc, _out, err = self._run_cli(
            ["--target", "tc4d9", "--suite", "ext", "--backend", "dry-run", "--elf", no_trap]
        )
        self.assertEqual(rc, 1)
        self.assertIn("__TRAP_TABLE", err)
        self.assertNotIn("Traceback", err)

    def test_optional_symbol_formatting_no_typeerror(self) -> None:
        self.assertEqual(fmt_addr(None), "None")
        self.assertEqual(fmt_addr(0x70100000), "0x70100000")

        # Verify ext & hv mailbox verifiers do not raise TypeError when trap symbols are absent
        out = io.StringIO()
        with redirect_stdout(out):
            passed_ext, _ = verify_tc4d9_mailbox("ext", make_tc4d9_mailbox_bytes("ext", {}), {})
            passed_hv, _ = verify_tc4d9_mailbox("hv", make_tc4d9_mailbox_bytes("hv", {}), {})
        self.assertTrue(passed_ext)
        self.assertTrue(passed_hv)
        self.assertIn("NOTE __TRAP_TABLE symbol absent", out.getvalue())

    def test_missing_isystem_exits_with_code_2_and_venv_hint(self) -> None:
        elf = self._write_elf(
            "tc4d9_base.elf",
            e_machine=EM_TRICORE,
            e_entry=0x70100000,
            symbols={"_start": 0x70100000, "_halt": 0x70100010},
        )
        proc = subprocess.run(
            [
                sys.executable,
                str(SCRIPTS_DIR / "hil.py"),
                "--target",
                "tc4d9",
                "--suite",
                "base",
                "--backend",
                "winidea",
                "--elf",
                elf,
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 2)
        self.assertIn("build/venv-hil/bin/python", proc.stderr)
        self.assertNotIn("Traceback", proc.stderr)

    def test_tc4d9_hv_reset_halt_and_no_reset_halt(self) -> None:
        syms = {
            "_start": 0x70100000,
            "_halt": 0x70100010,
            "__HV_TRAP_TABLE": 0x70100200,
        }
        elf = self._write_elf(
            "tc4d9_hv.elf",
            e_machine=EM_TRICORE,
            e_entry=0x70100000,
            symbols=syms,
        )
        mb = make_tc4d9_mailbox_bytes("hv", syms)

        # --no-reset-halt must call ec.stop() and NOT ec.reset()
        mock_ic, calls = build_mock_isystem(tc4d9_mailbox=mb)
        rc, out, err = self._run_cli(
            [
                "--target",
                "tc4d9",
                "--suite",
                "hv",
                "--backend",
                "winidea",
                "--elf",
                elf,
                "--no-reset-halt",
            ],
            ic=mock_ic,
        )
        self.assertEqual(rc, 0, err)
        self.assertIn("HV HIL PASSED", out)
        self.assertEqual(len(calls["stop"]), 1)
        self.assertEqual(len(calls["reset"]), 0)

        # --reset-halt must call ec.reset() and NOT ec.stop()
        mock_ic, calls = build_mock_isystem(tc4d9_mailbox=mb)
        rc, out, err = self._run_cli(
            [
                "--target",
                "tc4d9",
                "--suite",
                "hv",
                "--backend",
                "winidea",
                "--elf",
                elf,
                "--reset-halt",
                "--reboot-flash",
            ],
            ic=mock_ic,
        )
        self.assertEqual(rc, 0, err)
        self.assertIn("HV HIL PASSED", out)
        self.assertEqual(len(calls["reset"]), 1)
        self.assertEqual(len(calls["stop"]), 0)
        self.assertEqual(len(calls["resetAndRun"]), 1)

    def test_mocked_winidea_all_tc4d9_and_u2b24e_suites(self) -> None:
        # TC4D9XP mailbox suites
        for suite in ("base", "ext", "hv", "c", "smp", "std", "std-smp"):
            syms = {
                "_start": 0x70100000,
                "_halt": 0x70100010,
                "__TRAP_TABLE": 0x70100100,
                "__HV_TRAP_TABLE": 0x70100200,
            }
            elf = self._write_elf(
                f"live_tc4d9_{suite}.elf",
                e_machine=EM_TRICORE,
                e_entry=0x70100000,
                symbols=syms,
            )
            mb = make_tc4d9_mailbox_bytes(suite, syms)
            mock_ic, _calls = build_mock_isystem(tc4d9_mailbox=mb)
            rc, _out, err = self._run_cli(
                ["--target", "tc4d9", "--suite", suite, "--backend", "winidea", "--elf", elf],
                ic=mock_ic,
            )
            self.assertEqual(rc, 0, f"tc4d9/{suite} failed: {err}")

        # TC4D9XP dwarf suite
        dwarf_elf = self._write_elf(
            "live_tc4d9_dwarf.elf",
            e_machine=EM_TRICORE,
            e_entry=0x70100000,
            symbols={
                "_start": 0x70100000,
                "_halt": 0x70100010,
                "rust_main": 0x70100020,
                "_RNvCs123_3fib": 0x70100030,
            },
        )
        dwarf_mb = b"\x00" * 44 + struct.pack("<I", 55)
        mock_ic, calls = build_mock_isystem(tc4d9_mailbox=dwarf_mb, dwarf_d4_seq=[10, 9, 8, 7])
        rc, out, err = self._run_cli(
            ["--target", "tc4d9", "--suite", "dwarf", "--backend", "winidea", "--elf", dwarf_elf],
            ic=mock_ic,
        )
        self.assertEqual(rc, 0, err)
        self.assertIn("DWARF + CSA UNWINDING PASSED", out)
        self.assertEqual(len(calls["downloadWithoutCode"]), 1)

        # RH850/U2B24E suites
        for suite in ("base", "ext", "hv", "std"):
            elf = self._write_elf(
                f"live_u2b_{suite}.elf",
                e_machine=EM_V800,
                e_entry=0xFE000000,
                symbols={
                    "_start": 0xFE000000,
                    "_halt": 0xFE000010,
                    "rust_main": 0xFE000020,
                    "HIL_MAILBOX": 0xFDE00000,
                },
            )
            mock_ic, calls = build_mock_isystem(u2b24e_mailbox=make_u2b24e_mailbox_bytes(suite))
            rc, out, err = self._run_cli(
                [
                    "--target",
                    "u2b24e",
                    "--suite",
                    suite,
                    "--backend",
                    "winidea",
                    "--workspace",
                    "RH850.xjrf",
                    "--elf",
                    elf,
                ],
                ic=mock_ic,
            )
            self.assertEqual(rc, 0, f"u2b24e/{suite} failed: {err}")
            self.assertIn("[hil-u2b24e] PASS", out)
            self.assertEqual(len(calls["resetAndStop"]), 1)

    def test_all_nine_legacy_shims_forward_cleanly(self) -> None:
        tc4d9_elf = self._write_elf(
            "shim_tc4d9.elf",
            e_machine=EM_TRICORE,
            e_entry=0x70100000,
            segments=[(0x70100000, b"\x00" * 32, 32), (0x70030000, b"\x00" * 32, 32)],
            symbols={
                "_start": 0x70100000,
                "_halt": 0x70100010,
                "rust_main": 0x70100020,
                "__TRAP_TABLE": 0x70100100,
                "__HV_TRAP_TABLE": 0x70100200,
            },
        )
        tc4d9_shims = (
            "hil-tc4d9.py",
            "hil-tc4d9-ext.py",
            "hil-tc4d9-hv.py",
            "hil-tc4d9-dwarf.py",
            "hil-tc4d9-c.py",
            "hil-tc4d9-smp.py",
            "hil-tc4d9-std.py",
            "hil-tc4d9-std-smp.py",
        )
        for shim in tc4d9_shims:
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / shim),
                    "--elf",
                    tc4d9_elf,
                    "--backend",
                    "dry-run",
                    "--no-reset-halt",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, f"{shim} failed: {proc.stderr}")
            self.assertIn("DRY-RUN PASS", proc.stdout)

        u2b_elf = self._write_elf(
            "shim_u2b.elf",
            e_machine=EM_V800,
            e_entry=0xFE000000,
            symbols={
                "_start": 0xFE000000,
                "_halt": 0xFE000010,
                "rust_main": 0xFE000020,
                "HIL_MAILBOX": 0xFDE00000,
            },
        )
        for mode in ("base", "ext", "hv", "std"):
            proc = subprocess.run(
                [sys.executable, str(SCRIPTS_DIR / "hil-u2b24e.py"), "--elf", u2b_elf, "--mode", mode],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, f"hil-u2b24e.py --mode {mode} failed: {proc.stderr}")
            self.assertIn("DRY-RUN PASS", proc.stdout)

        # Legacy --backend gdb through hil-u2b24e.py must fail cleanly with code 2
        proc = subprocess.run(
            [
                sys.executable,
                str(SCRIPTS_DIR / "hil-u2b24e.py"),
                "--elf",
                u2b_elf,
                "--mode",
                "base",
                "--backend",
                "gdb",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 2)
        self.assertIn("gdb", proc.stderr.lower())


if __name__ == "__main__":
    unittest.main()
