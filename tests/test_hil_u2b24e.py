#!/usr/bin/env python3
"""Unit tests for RH850/U2B24E RAM-window validation in scripts/hil-u2b24e.py."""

from __future__ import annotations

import importlib.util
from pathlib import Path
import stat
import struct
import subprocess
import sys
import tempfile
import types
import unittest
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPTS_DIR = REPO_ROOT / "scripts"
HIL_SCRIPT = SCRIPTS_DIR / "hil-u2b24e.py"


def _load_hil_u2b24e():
    spec = importlib.util.spec_from_file_location("hil_u2b24e_under_test", HIL_SCRIPT)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


hil_u2b24e = _load_hil_u2b24e()


def build_u2b24e_elf32(
    *,
    e_entry: int = 0xFE000000,
    load_paddr: int = 0xFDE00000,
    symbols: dict[str, int] | None = None,
) -> bytes:
    """Build a minimal valid EM_V800 ELF32 image with a RAM PT_LOAD segment."""
    if str(SCRIPTS_DIR) not in sys.path:
        sys.path.insert(0, str(SCRIPTS_DIR))
    import elf32_util

    if symbols is None:
        symbols = {
            "_start": 0xFE000000,
            "rust_main": 0xFE000004,
            "_halt": 0xFE000008,
            "HIL_MAILBOX": 0xFDE00000,
        }

    code = b"\x00" * 16
    return elf32_util.build_elf32(
        e_type=elf32_util.ET_EXEC,
        e_machine=elf32_util.EM_V800,
        e_entry=e_entry,
        e_flags=0x301501,
        segments=(
            elf32_util.Elf32SegmentSpec(
                p_vaddr=load_paddr,
                p_paddr=load_paddr,
                data=code,
                p_align=0x100,
            ),
        ),
        sections=(
            elf32_util.Elf32SectionSpec(
                name=".text",
                sh_flags=elf32_util.SHF_ALLOC | elf32_util.SHF_EXECINSTR,
                sh_addr=load_paddr,
                sh_addralign=4,
                segment_index=0,
            ),
        ),
        symbols=[
            elf32_util.Elf32SymbolSpec(name=name, st_value=val, st_size=4)
            for name, val in symbols.items()
        ],
    )


def _make_fake_isystem(mailbox_bytes: bytes):
    ic = types.ModuleType("isystem.connect")

    class FakeIConnectDebug:
        fRealTime = 0x01

    cm = mock.MagicMock(name="ConnectionMgr")
    dc = mock.MagicMock(name="CDebugFacade")
    dc.readMemory.return_value = mailbox_bytes

    ic.IConnectDebug = FakeIConnectDebug
    ic.ConnectionMgr = mock.MagicMock(return_value=cm)
    ic.CDebugFacade = mock.MagicMock(return_value=dc)

    pkg = types.ModuleType("isystem")
    pkg.connect = ic
    return pkg, ic, cm, dc


def _run_cli(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(HIL_SCRIPT), *args],
        cwd=REPO_ROOT,
        text=True,
        capture_output=True,
        check=False,
    )


class TestHilU2b24eRamValidation(unittest.TestCase):
    def test_validate_ram_addr_accepts_valid_windows_and_boundaries(self) -> None:
        # Local RAM: 0xFDE00000..0xFDE10000
        self.assertEqual(hil_u2b24e.validate_ram_addr("e_entry", 0xFDE00000, 1), 0xFDE00000)
        self.assertEqual(hil_u2b24e.validate_ram_addr("e_entry", 0xFDE0FFFF, 1), 0xFDE0FFFF)
        self.assertEqual(
            hil_u2b24e.validate_ram_addr("HIL_MAILBOX", 0xFDE0FFC0, hil_u2b24e.MAILBOX_SIZE),
            0xFDE0FFC0,
        )

        # Cluster RAM: 0xFE000000..0xFE060000
        self.assertEqual(hil_u2b24e.validate_ram_addr("e_entry", 0xFE000000, 1), 0xFE000000)
        self.assertEqual(hil_u2b24e.validate_ram_addr("e_entry", 0xFE05FFFF, 1), 0xFE05FFFF)
        self.assertEqual(
            hil_u2b24e.validate_ram_addr("HIL_MAILBOX", 0xFE05FFC0, hil_u2b24e.MAILBOX_SIZE),
            0xFE05FFC0,
        )

    def test_validate_ram_addr_rejects_out_of_ram_and_invalid_types(self) -> None:
        for bad_addr, size in (
            (0x00000000, 1),  # Code Flash
            (0x00000004, 1),  # Code Flash
            (0xFDE10000, 1),  # Past Local RAM end
            (0xFE060000, 1),  # Past Cluster RAM end
            (0xFDEFFFFF, 1),  # Gap between Local and Cluster RAM
            (0xFDE0FFE0, hil_u2b24e.MAILBOX_SIZE),  # Straddles Local RAM end
            (0xFDE0FFC1, hil_u2b24e.MAILBOX_SIZE),  # 1 byte past Local RAM end
            (0xFE05FFC1, hil_u2b24e.MAILBOX_SIZE),  # 1 byte past Cluster RAM end
            (-1, 1),
            (-0x100, hil_u2b24e.MAILBOX_SIZE),
        ):
            with self.subTest(bad_addr=bad_addr, size=size):
                with self.assertRaises(ValueError) as ctx:
                    hil_u2b24e.validate_ram_addr("HIL_MAILBOX", bad_addr, size)
                msg = str(ctx.exception)
                self.assertIn("0xfde00000..0xfde10000", msg)
                self.assertIn("0xfe000000..0xfe060000", msg)

        for non_int in (None, "0xfde00000", True, False, 1.5, []):
            with self.subTest(non_int=non_int):
                with self.assertRaises(ValueError):
                    hil_u2b24e.validate_ram_addr("e_entry", non_int, 1)

    def test_dry_run_accepts_valid_ram_elf_and_boundaries(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            elf_path = Path(td) / "valid_u2b24e.elf"
            elf_path.write_bytes(
                build_u2b24e_elf32(
                    e_entry=0xFE000000,
                    load_paddr=0xFE000000,
                    symbols={
                        "_start": 0xFE000000,
                        "rust_main": 0xFE000004,
                        "_halt": 0xFE05FFFF,
                        "HIL_MAILBOX": 0xFDE0FFC0,
                    },
                )
            )
            proc = _run_cli("--elf", str(elf_path), "--backend", "dry-run")
            self.assertEqual(proc.returncode, 0, msg=proc.stdout + proc.stderr)
            self.assertIn("DRY-RUN PASS", proc.stdout)

    def test_dry_run_and_gdb_cli_reject_crafted_non_ram_symbols_without_invoking_gdb(self) -> None:
        cases = [
            (
                "crafted_flash_entry_mailbox_halt",
                0x00000000,
                {
                    "_start": 0xFDE00000,
                    "rust_main": 0xFDE00004,
                    "_halt": 0x00000004,
                    "HIL_MAILBOX": 0x00000000,
                },
            ),
            (
                "non_ram_entry",
                0x00000000,
                {
                    "_start": 0xFE000000,
                    "rust_main": 0xFE000004,
                    "_halt": 0xFE000008,
                    "HIL_MAILBOX": 0xFDE00000,
                },
            ),
            (
                "non_ram_start",
                0xFE000000,
                {
                    "_start": 0x00000000,
                    "rust_main": 0xFE000004,
                    "_halt": 0xFE000008,
                    "HIL_MAILBOX": 0xFDE00000,
                },
            ),
            (
                "non_ram_rust_main",
                0xFE000000,
                {
                    "_start": 0xFE000000,
                    "rust_main": 0x00000010,
                    "_halt": 0xFE000008,
                    "HIL_MAILBOX": 0xFDE00000,
                },
            ),
            (
                "non_ram_halt",
                0xFE000000,
                {
                    "_start": 0xFE000000,
                    "rust_main": 0xFE000004,
                    "_halt": 0x00000004,
                    "HIL_MAILBOX": 0xFDE00000,
                },
            ),
            (
                "mailbox_straddling_local_ram_end",
                0xFE000000,
                {
                    "_start": 0xFE000000,
                    "rust_main": 0xFE000004,
                    "_halt": 0xFE000008,
                    "HIL_MAILBOX": 0xFDE0FFE0,
                },
            ),
            (
                "mailbox_straddling_cluster_ram_end",
                0xFE000000,
                {
                    "_start": 0xFE000000,
                    "rust_main": 0xFE000004,
                    "_halt": 0xFE000008,
                    "HIL_MAILBOX": 0xFE05FFC1,
                },
            ),
        ]

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            marker = root / "gdb_was_invoked.txt"
            dummy_gdb = root / "dummy_gdb.sh"
            dummy_gdb.write_text(
                f"#!/bin/sh\necho invoked > {marker}\nexit 0\n",
                encoding="utf-8",
            )
            dummy_gdb.chmod(dummy_gdb.stat().st_mode | stat.S_IXUSR)

            for label, e_entry, syms in cases:
                with self.subTest(case=label):
                    elf_path = root / f"{label}.elf"
                    elf_path.write_bytes(
                        build_u2b24e_elf32(
                            e_entry=e_entry,
                            load_paddr=0xFDE00000,
                            symbols=syms,
                        )
                    )

                    dry = _run_cli("--elf", str(elf_path), "--backend", "dry-run")
                    self.assertNotEqual(dry.returncode, 0, msg=f"{label} unexpectedly passed dry-run")
                    self.assertNotIn("DRY-RUN PASS", dry.stdout)
                    self.assertIn("Refusing non-RAM", dry.stderr)

                    gdb_proc = _run_cli(
                        "--elf",
                        str(elf_path),
                        "--backend",
                        "gdb",
                        "--gdb-target",
                        "127.0.0.1:2331",
                        "--gdb-bin",
                        str(dummy_gdb),
                    )
                    self.assertNotEqual(gdb_proc.returncode, 0, msg=f"{label} unexpectedly passed gdb")
                    self.assertIn("Refusing non-RAM", gdb_proc.stderr)
                    self.assertFalse(marker.exists(), msg=f"dummy_gdb was invoked for {label}")

    def test_build_gdb_batch_script_validates_addresses(self) -> None:
        valid_script = hil_u2b24e.build_gdb_batch_script(
            target="127.0.0.1:2331",
            e_entry=0xFE000000,
            mb_addr=0xFDE00000,
            halt_addr=0xFE000008,
            zero_bin_path="/tmp/zero.bin",
            seg_files=[(0xFE000000, "/tmp/seg0.bin")],
            out_bin_path="/tmp/out.bin",
        )
        self.assertIn("set $pc = 0xfe000000", valid_script)
        self.assertIn("break *0xfe000008", valid_script)
        self.assertIn("dump binary memory /tmp/out.bin 0xfde00000 0xfde00040", valid_script)

        invalid_kwargs = [
            {"e_entry": 0x00000000},
            {"mb_addr": 0x00000000},
            {"mb_addr": 0xFDE0FFE0},
            {"halt_addr": 0x00000004},
            {"seg_files": [(0x00000000, "/tmp/seg0.bin")]},
            {"e_entry": -4},
            {"mb_addr": "0xfde00000"},
            {"halt_addr": True},
        ]
        for override in invalid_kwargs:
            with self.subTest(override=override):
                kwargs = {
                    "target": "127.0.0.1:2331",
                    "e_entry": 0xFE000000,
                    "mb_addr": 0xFDE00000,
                    "halt_addr": 0xFE000008,
                    "zero_bin_path": "/tmp/zero.bin",
                    "seg_files": [(0xFE000000, "/tmp/seg0.bin")],
                    "out_bin_path": "/tmp/out.bin",
                }
                kwargs.update(override)
                with self.assertRaises(ValueError):
                    hil_u2b24e.build_gdb_batch_script(**kwargs)

    def test_run_gdb_direct_call_rejects_invalid_ram_before_resolving_gdb(self) -> None:
        valid_segs = [(0xFE000000, b"\x00" * 16, 16)]

        with mock.patch.object(
            hil_u2b24e,
            "resolve_gdb_bin",
            side_effect=AssertionError("resolve_gdb_bin must not be called"),
        ):
            for e_entry, syms, segs in (
                (0x00000000, {"_halt": 0xFE000008, "HIL_MAILBOX": 0xFDE00000}, valid_segs),
                (0xFE000000, {"_halt": 0x00000004, "HIL_MAILBOX": 0xFDE00000}, valid_segs),
                (0xFE000000, {"_halt": 0xFE000008, "HIL_MAILBOX": 0xFDE0FFE0}, valid_segs),
                (0xFE000000, {"_start": 0x00000000, "_halt": 0xFE000008}, valid_segs),
                (0xFE000000, {"_halt": 0xFE000008, "HIL_MAILBOX": None}, valid_segs),
                (0xFE000000, {"_halt": 0xFE000008, "HIL_MAILBOX": 0xFDE00000}, [(0x00000000, b"\x00" * 4, 4)]),
            ):
                with self.subTest(e_entry=e_entry, syms=syms, segs=segs):
                    with self.assertRaises(ValueError):
                        hil_u2b24e.run_gdb(
                            "crafted.elf",
                            "127.0.0.1:2331",
                            "base",
                            e_entry,
                            segs,
                            syms,
                            gdb_bin="/nonexistent/gdb",
                        )

            # Fallback MAILBOX_ADDR must also be validated when HIL_MAILBOX is omitted
            with mock.patch.object(hil_u2b24e, "MAILBOX_ADDR", 0xFDE0FFE0):
                with self.assertRaises(ValueError):
                    hil_u2b24e.run_gdb(
                        "crafted.elf",
                        "127.0.0.1:2331",
                        "base",
                        0xFE000000,
                        valid_segs,
                        {"_halt": 0xFE000008},
                        gdb_bin="/nonexistent/gdb",
                    )

    def test_run_winidea_direct_call_validates_before_touching_isystem(self) -> None:
        valid_segs = [(0xFE000000, b"\x00" * 16, 16)]
        passing_mb = struct.pack(
            "<11I", 0x52483835, 1, 0, 55, 1, 0, 0, 0, 0, 0x1234, 1
        ) + (b"\x00" * 20)

        # Invalid addresses must fail before importing or calling isystem.connect
        with mock.patch.dict(sys.modules, {"isystem": None, "isystem.connect": None}):
            for e_entry, syms, segs in (
                (0x00000000, {"_halt": 0xFE000008, "HIL_MAILBOX": 0xFDE00000}, valid_segs),
                (0xFE000000, {"_halt": 0x00000004, "HIL_MAILBOX": 0xFDE00000}, valid_segs),
                (0xFE000000, {"_halt": 0xFE000008, "HIL_MAILBOX": 0xFDE0FFE0}, valid_segs),
                (0xFE000000, {"rust_main": 0x00000000, "_halt": 0xFE000008}, valid_segs),
                (0xFE000000, {"_halt": 0xFE000008, "HIL_MAILBOX": 0xFDE00000}, [(0x00000000, b"\x00" * 4, 4)]),
            ):
                with self.subTest(e_entry=e_entry, syms=syms, segs=segs):
                    with self.assertRaises(ValueError):
                        hil_u2b24e.run_winidea("ws.xjrf", "base", e_entry, segs, syms)

            # Fallback MAILBOX_ADDR must also be validated when HIL_MAILBOX is omitted
            with mock.patch.object(hil_u2b24e, "MAILBOX_ADDR", 0x00000000):
                with self.assertRaises(ValueError):
                    hil_u2b24e.run_winidea(
                        "ws.xjrf",
                        "base",
                        0xFE000000,
                        valid_segs,
                        {"_halt": 0xFE000008},
                    )

        # Valid RAM addresses (including MAILBOX_ADDR fallback) succeed
        pkg, ic, _cm, dc = _make_fake_isystem(passing_mb)
        with mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}):
            ok = hil_u2b24e.run_winidea(
                "ws.xjrf",
                "base",
                0xFE000000,
                valid_segs,
                {"_halt": 0xFE000008},
            )
        self.assertTrue(ok)
        dc.setBP.assert_called_once_with(0xFE000008)
        dc.writeRegister.assert_called_once_with(
            ic.IConnectDebug.fRealTime, "PC", 0xFE000000
        )
        # All RAM writes (mailbox zero + segment load) and PC setup must happen
        # before arming the _halt breakpoint so writeMemory cannot clobber a
        # RAM software breakpoint.
        self.assertEqual(
            [call[0] for call in dc.mock_calls],
            [
                "resetAndStop",
                "writeMemory",
                "writeMemory",
                "writeRegister",
                "setBP",
                "runUntilFunction",
                "deleteBP",
                "readMemory",
            ],
        )

    def test_run_serial_protocol_happy_path_and_errors(self) -> None:
        import zlib

        passing_mb = struct.pack(
            "<11I", 0x52483835, 1, 0, 55, 1, 0, 0, 0, 0, 0x1234, 1
        ) + (b"\x00" * 20)

        class MockSerial:
            def __init__(self, *, corrupt_result_crc: bool = False, reject_write: bool = False):
                self.corrupt_result_crc = corrupt_result_crc
                self.reject_write = reject_write
                self.mem: dict[int, int] = {}
                self.replies: list[str] = []
                self.cmds: list[str] = []

            def write_line(self, line: str, timeout_s: float = 5.0) -> None:
                self.cmds.append(line)
                parts = line.split()
                op = parts[0]
                if op == "PING":
                    self.replies.append("PONG U2B24E-LOADER v1")
                elif op == "WRITE":
                    if self.reject_write:
                        self.replies.append("ERR RANGE")
                        return
                    addr = int(parts[1], 16)
                    data = bytes.fromhex(parts[3])
                    want = int(parts[4], 16)
                    assert (zlib.crc32(data) & 0xFFFFFFFF) == want
                    for i, b in enumerate(data):
                        self.mem[addr + i] = b
                    self.replies.append("OK")
                elif op == "ZERO":
                    addr = int(parts[1], 16)
                    length = int(parts[2], 16)
                    for i in range(length):
                        self.mem[addr + i] = 0
                    self.replies.append("OK")
                elif op == "RUN":
                    crc = zlib.crc32(passing_mb) & 0xFFFFFFFF
                    if self.corrupt_result_crc:
                        crc ^= 0xFF
                    self.replies.append(f"RESULT {passing_mb.hex()} {crc:08x}")

            def read_line(self, timeout_s: float = 5.0) -> str:
                return self.replies.pop(0)

        payload = b"\xAB" * 300  # forces 2 chunks (256B + 44B)
        segs = [(0xFE000000, payload, 320)]
        syms = {"_halt": 0xFE000008, "HIL_MAILBOX": 0xFDE00000}

        mock_ok = MockSerial()
        self.assertTrue(hil_u2b24e.run_serial_protocol(mock_ok, "base", 0xFE000000, segs, syms))
        self.assertEqual(sum(1 for c in mock_ok.cmds if c.startswith("WRITE ")), 2)
        self.assertEqual(sum(1 for c in mock_ok.cmds if c.startswith("ZERO ")), 1)
        self.assertEqual(mock_ok.cmds[-1], "RUN fe000000 fe000008 fde00000")

        with self.assertRaisesRegex(RuntimeError, "CRC mismatch"):
            hil_u2b24e.run_serial_protocol(
                MockSerial(corrupt_result_crc=True), "base", 0xFE000000, segs, syms
            )
        with self.assertRaisesRegex(RuntimeError, "ERR RANGE"):
            hil_u2b24e.run_serial_protocol(
                MockSerial(reject_write=True), "base", 0xFE000000, segs, syms
            )

    def test_build_rfp_flash_cmd_and_flash_guard(self) -> None:
        cmd = hil_u2b24e.build_rfp_flash_cmd("/opt/rfp-cli", "/tmp/fw.mot")
        self.assertEqual(cmd[0], "/opt/rfp-cli")
        self.assertIn("RH850/U2x", cmd)
        self.assertIn("e2l", cmd)
        self.assertIn("uart", cmd)
        self.assertIn("20", cmd)
        self.assertNotIn("-erase-chip", cmd)
        self.assertEqual(cmd[-2:], ["-a", "/tmp/fw.mot"])

        with tempfile.TemporaryDirectory() as td:
            elf_path = Path(td) / "ram.elf"
            elf_path.write_bytes(build_u2b24e_elf32())
            proc = subprocess.run(
                [sys.executable, str(HIL_SCRIPT), "--elf", str(elf_path), "--backend", "rfp"],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("requires --flash", proc.stderr)


class TestHilU2b24eFlashRunners(unittest.TestCase):
    @staticmethod
    def _base_mailbox(status: int = 1, size: int = 64) -> bytes:
        header = struct.pack(
            "<11I", 0x52483835, 1, 0, 55, 1, 0, 0, 0, 0, 0x1234, status
        )
        return header + (b"\x00" * (size - len(header)))

    def test_run_winidea_flash_happy_path_wine_path_and_mailbox_size(self) -> None:
        if str(SCRIPTS_DIR) not in sys.path:
            sys.path.insert(0, str(SCRIPTS_DIR))
        import hil_common

        passing_mb = self._base_mailbox(status=1, size=hil_u2b24e.MAILBOX_SIZE)
        pkg, ic, cm, dc = _make_fake_isystem(passing_mb)
        loader = mock.MagicMock(name="CLoaderController")
        ic.CLoaderController = mock.MagicMock(return_value=loader)

        elf_path = "/tmp/u2b24e_flash_test.elf"
        with mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}):
            with mock.patch.object(
                hil_common, "to_wine_path", wraps=hil_common.to_wine_path
            ) as mock_wine:
                ok = hil_u2b24e.run_winidea_flash(
                    "ws.xjrf",
                    elf_path,
                    "base",
                    {"_halt": 0x00000100, "HIL_MAILBOX": 0xFDE00000},
                )

        self.assertTrue(ok)
        cm.connectMRU.assert_called_once_with("ws.xjrf")
        self.assertEqual(dc.resetAndStop.call_count, 2)
        mock_wine.assert_called_once_with(elf_path)
        loader.downloadFile.assert_called_once_with(hil_common.to_wine_path(elf_path))
        dc.writeMemory.assert_called_once_with(
            ic.IConnectDebug.fRealTime,
            0,
            0xFDE00000,
            hil_u2b24e.MAILBOX_SIZE,
            [0] * hil_u2b24e.MAILBOX_SIZE,
        )
        dc.setBP.assert_called_once_with(0x00000100)
        dc.runUntilFunction.assert_called_once_with("_halt")
        dc.deleteBP.assert_called_once_with(0x00000100)
        dc.readMemory.assert_called_once_with(
            ic.IConnectDebug.fRealTime, 0, 0xFDE00000, hil_u2b24e.MAILBOX_SIZE
        )

        # Verify MAILBOX_SIZE constant is respected dynamically (not hardcoded 64)
        custom_size = 80
        custom_mb = self._base_mailbox(status=1, size=custom_size)
        pkg2, ic2, _cm2, dc2 = _make_fake_isystem(custom_mb)
        with mock.patch.dict(sys.modules, {"isystem": pkg2, "isystem.connect": ic2}):
            with mock.patch.object(hil_u2b24e, "MAILBOX_SIZE", custom_size):
                ok2 = hil_u2b24e.run_winidea_flash(
                    "ws.xjrf", elf_path, "base", {"_halt": 0x00000100}
                )
        self.assertTrue(ok2)
        dc2.download.assert_called_once_with()
        dc2.writeMemory.assert_called_once_with(
            ic2.IConnectDebug.fRealTime,
            0,
            hil_u2b24e.MAILBOX_ADDR,
            custom_size,
            [0] * custom_size,
        )
        dc2.readMemory.assert_called_once_with(
            ic2.IConnectDebug.fRealTime, 0, hil_u2b24e.MAILBOX_ADDR, custom_size
        )

    def test_run_winidea_flash_without_halt_and_loader_fallback(self) -> None:
        pkg, ic, _cm, dc = _make_fake_isystem(b"")

        class DownloadOnlyLoader:
            def __init__(self) -> None:
                self.download = mock.MagicMock()

        loader = DownloadOnlyLoader()
        ic.CLoaderController = mock.MagicMock(return_value=loader)

        with mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}):
            ok = hil_u2b24e.run_winidea_flash("ws.xjrf", "/tmp/fw.elf", "base", {})

        self.assertTrue(ok)
        loader.download.assert_called_once_with()
        dc.run.assert_called_once_with()
        dc.setBP.assert_not_called()
        dc.readMemory.assert_not_called()

    def test_run_gdb_flash_happy_path_and_no_halt(self) -> None:
        passing_mb = self._base_mailbox(status=1, size=hil_u2b24e.MAILBOX_SIZE)
        failing_mb = self._base_mailbox(status=0, size=hil_u2b24e.MAILBOX_SIZE)
        captured: dict[str, object] = {}

        def make_fake_run(mb_bytes: bytes | None):
            def _fake_run(cmd, **_kwargs):
                captured["cmd"] = list(cmd)
                script_idx = cmd.index("-x") + 1
                script_text = Path(cmd[script_idx]).read_text(encoding="utf-8")
                captured["script"] = script_text
                if mb_bytes is not None:
                    for line in script_text.splitlines():
                        if line.startswith("dump binary memory "):
                            out_path = line.split()[3]
                            Path(out_path).write_bytes(mb_bytes)
                            break
                return subprocess.CompletedProcess(cmd, 0, stdout="ok", stderr="")

            return _fake_run

        with mock.patch.object(hil_u2b24e, "resolve_gdb_bin", return_value="/usr/bin/fake-gdb"):
            with mock.patch.object(
                hil_u2b24e.subprocess, "run", side_effect=make_fake_run(passing_mb)
            ):
                ok = hil_u2b24e.run_gdb_flash(
                    "/tmp/flash.elf",
                    "127.0.0.1:2331",
                    "base",
                    {"_halt": 0x00000100, "HIL_MAILBOX": 0xFDE00000},
                )
            self.assertTrue(ok)
            self.assertEqual(captured["cmd"][0], "/usr/bin/fake-gdb")
            self.assertEqual(captured["cmd"][-1], "/tmp/flash.elf")
            script = str(captured["script"])
            self.assertIn("target remote 127.0.0.1:2331\n", script)
            self.assertIn("\nload\ncompare-sections\n", script)
            self.assertIn("\nbreak *0x00000100\ncontinue\n", script)
            self.assertTrue(script.endswith("\ndetach\nquit\n"))

            with mock.patch.object(
                hil_u2b24e.subprocess, "run", side_effect=make_fake_run(failing_mb)
            ):
                ok_fail = hil_u2b24e.run_gdb_flash(
                    "/tmp/flash.elf",
                    "127.0.0.1:2331",
                    "base",
                    {"_halt": 0x00000100, "HIL_MAILBOX": 0xFDE00000},
                )
            self.assertFalse(ok_fail)

            # Without _halt, no mailbox dump is required and monitor reset is emitted
            with mock.patch.object(
                hil_u2b24e.subprocess, "run", side_effect=make_fake_run(None)
            ):
                ok_no_halt = hil_u2b24e.run_gdb_flash(
                    "/tmp/flash.elf",
                    "127.0.0.1:2331",
                    "base",
                    {},
                )
            self.assertTrue(ok_no_halt)
            self.assertIn("\nmonitor reset\ndetach\nquit\n", str(captured["script"]))

    def test_run_gdb_flash_and_ram_error_messages(self) -> None:
        # Invalid target rejected before resolve_gdb_bin
        with mock.patch.object(
            hil_u2b24e,
            "resolve_gdb_bin",
            side_effect=AssertionError("resolve_gdb_bin must not be called"),
        ):
            with self.assertRaises(SystemExit) as ctx:
                hil_u2b24e.run_gdb_flash("/tmp/flash.elf", "|sh -c id", "base", {})
            self.assertIn("[hil-u2b24e] Invalid --gdb-target:", str(ctx.exception))

        with mock.patch.object(hil_u2b24e, "resolve_gdb_bin", return_value="/usr/bin/fake-gdb"):
            # GDB flash timeout error preserves "GDB flash" label
            with mock.patch.object(
                hil_u2b24e.subprocess,
                "run",
                side_effect=subprocess.TimeoutExpired(cmd=["fake-gdb"], timeout=7),
            ):
                with self.assertRaises(SystemExit) as ctx:
                    hil_u2b24e.run_gdb_flash(
                        "/tmp/flash.elf",
                        "127.0.0.1:2331",
                        "base",
                        {"_halt": 0x00000100},
                        timeout_s=7,
                    )
            self.assertEqual(
                str(ctx.exception),
                "[hil-u2b24e] GDB flash timed out after 7s connecting to 127.0.0.1:2331 "
                "for /tmp/flash.elf",
            )

            # GDB flash non-zero exit error preserves "GDB flash" label
            with mock.patch.object(
                hil_u2b24e.subprocess,
                "run",
                return_value=subprocess.CompletedProcess(
                    ["fake-gdb"], 2, stdout="flash out", stderr="flash err"
                ),
            ):
                with self.assertRaises(SystemExit) as ctx:
                    hil_u2b24e.run_gdb_flash(
                        "/tmp/flash.elf",
                        "127.0.0.1:2331",
                        "base",
                        {"_halt": 0x00000100},
                    )
            self.assertEqual(
                str(ctx.exception),
                "[hil-u2b24e] GDB flash (/usr/bin/fake-gdb) failed with exit code 2 "
                "for /tmp/flash.elf on 127.0.0.1:2331:\n"
                "STDOUT:\nflash out\nSTDERR:\nflash err",
            )

            # Missing mailbox dump preserves verbatim error message
            with mock.patch.object(
                hil_u2b24e.subprocess,
                "run",
                return_value=subprocess.CompletedProcess(
                    ["fake-gdb"], 0, stdout="no dump", stderr=""
                ),
            ):
                with self.assertRaises(SystemExit) as ctx:
                    hil_u2b24e.run_gdb_flash(
                        "/tmp/flash.elf",
                        "127.0.0.1:2331",
                        "base",
                        {"_halt": 0x00000100},
                    )
            self.assertIn("[hil-u2b24e] GDB did not produce mailbox dump ", str(ctx.exception))

            # Truncated mailbox dump preserves verbatim error message
            def _write_short_dump(cmd, **_kwargs):
                script_idx = cmd.index("-x") + 1
                script_text = Path(cmd[script_idx]).read_text(encoding="utf-8")
                for line in script_text.splitlines():
                    if line.startswith("dump binary memory "):
                        Path(line.split()[3]).write_bytes(b"\x00" * 12)
                        break
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            with mock.patch.object(hil_u2b24e.subprocess, "run", side_effect=_write_short_dump):
                with self.assertRaises(SystemExit) as ctx:
                    hil_u2b24e.run_gdb_flash(
                        "/tmp/flash.elf",
                        "127.0.0.1:2331",
                        "base",
                        {"_halt": 0x00000100},
                    )
            self.assertEqual(
                str(ctx.exception),
                f"[hil-u2b24e] Expected {hil_u2b24e.MAILBOX_SIZE}B mailbox dump, got 12B",
            )

            # RAM run_gdb timeout & exit errors preserve "GDB" label
            valid_segs = [(0xFE000000, b"\x00" * 16, 16)]
            valid_syms = {"_halt": 0xFE000008, "HIL_MAILBOX": 0xFDE00000}
            with mock.patch.object(
                hil_u2b24e.subprocess,
                "run",
                side_effect=subprocess.TimeoutExpired(cmd=["fake-gdb"], timeout=5),
            ):
                with self.assertRaises(SystemExit) as ctx:
                    hil_u2b24e.run_gdb(
                        "/tmp/ram.elf",
                        "127.0.0.1:2331",
                        "base",
                        0xFE000000,
                        valid_segs,
                        valid_syms,
                        timeout_s=5,
                    )
            self.assertEqual(
                str(ctx.exception),
                "[hil-u2b24e] GDB timed out after 5s connecting to 127.0.0.1:2331 "
                "for /tmp/ram.elf",
            )

            with mock.patch.object(
                hil_u2b24e.subprocess,
                "run",
                return_value=subprocess.CompletedProcess(
                    ["fake-gdb"], 3, stdout="ram out", stderr="ram err"
                ),
            ):
                with self.assertRaises(SystemExit) as ctx:
                    hil_u2b24e.run_gdb(
                        "/tmp/ram.elf",
                        "127.0.0.1:2331",
                        "base",
                        0xFE000000,
                        valid_segs,
                        valid_syms,
                    )
            self.assertEqual(
                str(ctx.exception),
                "[hil-u2b24e] GDB (/usr/bin/fake-gdb) failed with exit code 3 "
                "for /tmp/ram.elf on 127.0.0.1:2331:\n"
                "STDOUT:\nram out\nSTDERR:\nram err",
            )


if __name__ == "__main__":
    unittest.main()
