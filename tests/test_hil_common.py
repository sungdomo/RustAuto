#!/usr/bin/env python3
"""Unit tests for scripts/hil_common.py and the twelve refactored TC4D9XP HIL scripts."""

from __future__ import annotations

import argparse
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import types
import unittest
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPTS_DIR = REPO_ROOT / "scripts"
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import hil_common  # noqa: E402


def build_elf32(
    *,
    entry: int = 0x70100000,
    segments: list[tuple[int, bytes, int]] | None = None,
    symbols: list[tuple[str, int, int]] | None = None,
    sections: list[tuple[str, int]] | None = None,
    ei_class: int = 1,
    ei_data: int = 1,
) -> bytes:
    """Build a minimal valid ELF32 image with optional PT_LOAD segments, symbols, and sections."""
    segments = segments or []
    symbols = symbols or []
    sections = sections or []

    ehdr_size = 52
    phentsize = 32
    shentsize = 40

    phoff = ehdr_size if segments else 0
    cursor = ehdr_size + len(segments) * phentsize

    phdrs = bytearray()
    payloads = bytearray()
    for paddr, blob, memsz in segments:
        p_offset = cursor + len(payloads)
        payloads.extend(blob)
        phdrs.extend(
            struct.pack(
                "<IIIIIIII",
                1,  # PT_LOAD
                p_offset,
                paddr,
                paddr,
                len(blob),
                memsz,
                5,  # PF_R | PF_X
                4,
            )
        )

    body = bytearray(payloads)

    # Build .strtab and .symtab
    strtab = bytearray(b"\x00")
    symtab = bytearray(b"\x00" * 16)  # STN_UNDEF
    for name, value, size in symbols:
        name_off = len(strtab)
        strtab.extend(name.encode("utf-8") + b"\x00")
        symtab.extend(struct.pack("<IIIBBH", name_off, value, size, 0x12, 0, 1))

    # Build .shstrtab
    shstrtab = bytearray(b"\x00")

    def add_shname(s: str) -> int:
        off = len(shstrtab)
        shstrtab.extend(s.encode("utf-8") + b"\x00")
        return off

    # Section table:
    # 0: SHT_NULL
    # 1..N: user sections (SHT_PROGBITS)
    # N+1: .strtab (SHT_STRTAB)
    # N+2: .symtab (SHT_SYMTAB, sh_link = N+1)
    # N+3: .shstrtab (SHT_STRTAB)
    shdrs: list[bytes] = [b"\x00" * shentsize]

    for sec_name, sec_size in sections:
        sh_name = add_shname(sec_name)
        sh_offset = cursor + len(body)
        body.extend(b"\x00" * sec_size)
        shdrs.append(
            struct.pack(
                "<IIIIIIIIII",
                sh_name,
                1,  # SHT_PROGBITS
                0,
                0,
                sh_offset,
                sec_size,
                0,
                0,
                1,
                0,
            )
        )

    strtab_idx = len(shdrs)
    strtab_name = add_shname(".strtab")
    strtab_off = cursor + len(body)
    body.extend(strtab)
    shdrs.append(
        struct.pack(
            "<IIIIIIIIII",
            strtab_name,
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

    symtab_name = add_shname(".symtab")
    symtab_off = cursor + len(body)
    body.extend(symtab)
    shdrs.append(
        struct.pack(
            "<IIIIIIIIII",
            symtab_name,
            2,  # SHT_SYMTAB
            0,
            0,
            symtab_off,
            len(symtab),
            strtab_idx,
            0,
            4,
            16,
        )
    )

    shstrndx = len(shdrs)
    shstr_name = add_shname(".shstrtab")
    shstr_off = cursor + len(body)
    body.extend(shstrtab)
    shdrs.append(
        struct.pack(
            "<IIIIIIIIII",
            shstr_name,
            3,  # SHT_STRTAB
            0,
            0,
            shstr_off,
            len(shstrtab),
            0,
            0,
            1,
            0,
        )
    )

    shoff = cursor + len(body)
    e_ident = (
        b"\x7fELF"
        + bytes([ei_class, ei_data, 1, 0])
        + b"\x00" * 8
    )
    ehdr = e_ident + struct.pack(
        "<HHIIIIIHHHHHH",
        2,  # ET_EXEC
        44,  # EM_TRICORE
        1,  # EV_CURRENT
        entry,
        phoff,
        shoff,
        0,
        ehdr_size,
        phentsize,
        len(segments),
        shentsize,
        len(shdrs),
        shstrndx,
    )
    return ehdr + bytes(phdrs) + bytes(body) + b"".join(shdrs)


def make_fake_ic(*, has_fclose: bool = True, has_reset_and_run: bool = True):
    """Create a lightweight fake isystem.connect module with mock controllers."""
    ic = types.ModuleType("isystem.connect")

    class FakeIConnectDebug:
        fMonitor = 0x01
        if has_fclose:
            fClose = 0x10

    class FakeValue:
        def __init__(self, val: int) -> None:
            self._val = val

        def getLong(self) -> int:
            return self._val

    ic.IConnectDebug = FakeIConnectDebug
    ic.VectorBYTE = lambda b: bytes(b)
    ic.CValueType = lambda bits, val: (bits, val)

    cmgr = mock.MagicMock(name="ConnectionMgr")
    sess = mock.MagicMock(name="CSessionCtrl")
    ec = mock.MagicMock(name="CExecutionController")
    if not has_reset_and_run:
        del ec.resetAndRun
    dc = mock.MagicMock(name="CDataController")
    dc.readRegister.return_value = FakeValue(0x70100100)
    dc.readMemory.return_value = bytes(range(64))

    ic.ConnectionMgr = mock.MagicMock(return_value=cmgr)
    ic.CSessionCtrl = mock.MagicMock(return_value=sess)
    ic.CExecutionController = mock.MagicMock(return_value=ec)
    ic.CDataController = mock.MagicMock(return_value=dc)

    pkg = types.ModuleType("isystem")
    pkg.connect = ic
    return pkg, ic, cmgr, sess, ec, dc


class TestRamRangesAndElf32(unittest.TestCase):
    def test_dspr0_profiles_and_pspr0_bounds(self) -> None:
        self.assertEqual(hil_common.PSPR0_RANGE, (0x70100000, 0x70110000))
        self.assertEqual(hil_common.DSPR0_RANGE_UPPER, (0x70030000, 0x70038000))
        self.assertEqual(hil_common.DSPR0_RANGE_VENDOR, (0x70020000, 0x70038000))
        self.assertEqual(hil_common.DSPR0_RANGE_STD, (0x70010000, 0x70038000))

        # PSPR0 valid across all profiles
        self.assertTrue(hil_common.in_ram(0x70100000, 0x10000, hil_common.DSPR0_RANGE_UPPER))
        self.assertFalse(hil_common.in_ram(0x70100000, 0x10001, hil_common.DSPR0_RANGE_UPPER))

        # 0x70010000 only valid in STD profile
        self.assertTrue(hil_common.in_ram(0x70010000, 0x1000, hil_common.DSPR0_RANGE_STD))
        self.assertFalse(hil_common.in_ram(0x70010000, 0x1000, hil_common.DSPR0_RANGE_VENDOR))
        self.assertFalse(hil_common.in_ram(0x70010000, 0x1000, hil_common.DSPR0_RANGE_UPPER))

        # 0x70020000 valid in VENDOR and STD profiles, rejected in UPPER
        self.assertTrue(hil_common.in_ram(0x70020000, 0x1000, hil_common.DSPR0_RANGE_STD))
        self.assertTrue(hil_common.in_ram(0x70020000, 0x1000, hil_common.DSPR0_RANGE_VENDOR))
        self.assertFalse(hil_common.in_ram(0x70020000, 0x1000, hil_common.DSPR0_RANGE_UPPER))

        # PFLASH rejected in all profiles
        for prof in (
            hil_common.DSPR0_RANGE_UPPER,
            hil_common.DSPR0_RANGE_VENDOR,
            hil_common.DSPR0_RANGE_STD,
        ):
            self.assertFalse(hil_common.in_ram(0x80000000, 0x100, prof))
            self.assertFalse(hil_common.in_ram(0x70030000, -1, prof))

    def test_parse_elf32_valid_and_profiles(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            elf_path = Path(td) / "test.elf"
            elf_bytes = build_elf32(
                entry=0x70100000,
                segments=[
                    (0x70100000, b"\x01\x02\x03\x04", 4),
                    (0x70020000, b"\xAA\xBB", 16),
                ],
                symbols=[
                    ("_start", 0x70100000, 16),
                    ("_halt", 0x70100020, 4),
                    ("bench_coremark", 0x70100040, 128),
                ],
                sections=[(".text", 256), (".rodata", 32)],
            )
            elf_path.write_bytes(elf_bytes)

            # Rejects 0x70020000 under DSPR0_RANGE_UPPER
            with self.assertRaises(RuntimeError):
                hil_common.parse_elf32(elf_path, dspr0_range=hil_common.DSPR0_RANGE_UPPER)

            # Accepts under DSPR0_RANGE_VENDOR
            info = hil_common.parse_elf32(
                elf_path,
                dspr0_range=hil_common.DSPR0_RANGE_VENDOR,
                include_sections=True,
            )
            self.assertEqual(info.entry, 0x70100000)
            self.assertEqual(len(info.segments), 2)
            self.assertEqual(info.segments[1], (0x70020000, b"\xAA\xBB", 16))
            self.assertEqual(info.symbols["_halt"], 0x70100020)
            self.assertEqual(info.symbol_sizes["bench_coremark"], 128)
            self.assertEqual(info.section_sizes[".text"], 256)
            self.assertEqual(info.section_sizes[".rodata"], 32)

            # Symbol filtering
            filtered = hil_common.parse_elf32(
                elf_path,
                dspr0_range=hil_common.DSPR0_RANGE_VENDOR,
                symbols=("_halt",),
            )
            self.assertEqual(filtered.symbols, {"_halt": 0x70100020})

    def test_parse_elf32_rejects_pflash_and_bad_headers(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            pflash_elf = Path(td) / "pflash.elf"
            pflash_elf.write_bytes(
                build_elf32(entry=0x80000000, segments=[(0x80000000, b"\x00\x00", 2)])
            )
            with self.assertRaises(RuntimeError):
                hil_common.parse_elf32(pflash_elf, check_ram=True)
            info = hil_common.parse_elf32(pflash_elf, check_ram=False)
            self.assertEqual(info.entry, 0x80000000)

            not_elf = Path(td) / "not.elf"
            not_elf.write_bytes(b"NOTELF" * 10)
            with self.assertRaises(ValueError):
                hil_common.parse_elf32(not_elf)

            elf64 = Path(td) / "elf64.elf"
            elf64.write_bytes(build_elf32(ei_class=2))
            with self.assertRaises(ValueError):
                hil_common.parse_elf32(elf64)

            elf_be = Path(td) / "elfbe.elf"
            elf_be.write_bytes(build_elf32(ei_data=2))
            with self.assertRaises(ValueError):
                hil_common.parse_elf32(elf_be)

    def test_to_wine_path_and_add_winidea_args(self) -> None:
        self.assertEqual(hil_common.to_wine_path("/tmp/foo/bar.xjrf"), "Z:\\tmp\\foo\\bar.xjrf")

        parser = argparse.ArgumentParser()
        hil_common.add_winidea_args(
            parser,
            default_timeout_ms=7777,
            include_reset_halt=True,
            reset_halt_default=True,
            include_reboot_flash=True,
        )
        args = parser.parse_args(["--no-launch", "--port", "6000", "--reboot-flash"])
        self.assertFalse(args.launch)
        self.assertEqual(args.port, 6000)
        self.assertEqual(args.timeout_ms, 7777)
        self.assertTrue(args.reset_halt)
        self.assertTrue(args.reboot_flash)


class TestWinIdeaSession(unittest.TestCase):
    def test_lazy_import_missing_isystem(self) -> None:
        with mock.patch.dict(sys.modules, {"isystem": None, "isystem.connect": None}):
            with self.assertRaises(hil_common.WinIdeaConnectionError):
                with hil_common.WinIdeaSession(workspace="/tmp/ws.xjrf"):
                    pass

    def test_teardown_fclose_wait_and_kill_fallback(self) -> None:
        pkg, ic, cmgr, sess, ec, dc = make_fake_ic(has_fclose=True)
        fake_proc = mock.MagicMock()
        fake_proc.wait.side_effect = subprocess.TimeoutExpired(cmd="winidea", timeout=5)

        port_states = iter([False, True])
        with (
            mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
            mock.patch.object(hil_common, "port_open", side_effect=lambda *a, **k: next(port_states)),
            mock.patch.object(hil_common.subprocess, "Popen", return_value=fake_proc) as popen_mock,
            mock.patch.object(hil_common.time, "sleep"),
        ):
            with hil_common.WinIdeaSession(
                workspace="/tmp/RustAuto.xjrf",
                winidea="/snap/bin/winidea",
                host="127.0.0.1",
                port=5315,
                launch=True,
            ) as session:
                self.assertIs(session.cmgr, cmgr)
                self.assertIs(session.sess, sess)
                self.assertIs(session.ec, ec)
                self.assertIs(session.dc, dc)
                sess.begin_attach.assert_called_once()

                # Test write_segments with BSS tail zeroing
                session.write_segments([(0x70020000, b"\x11\x22", 6)], zero_bss=True)
                self.assertEqual(dc.writeMemory.call_count, 2)
                first_call = dc.writeMemory.call_args_list[0].args
                second_call = dc.writeMemory.call_args_list[1].args
                self.assertEqual(first_call[2], 0x70020000)
                self.assertEqual(first_call[3], 2)
                self.assertEqual(second_call[2], 0x70020002)
                self.assertEqual(second_call[3], 4)
                self.assertEqual(second_call[5], bytes(4))

                session.reboot_flash()
                ec.resetAndRun.assert_called_once()

            popen_mock.assert_called_once()
            cmgr.disconnect.assert_called_once_with(ic.IConnectDebug.fClose)
            fake_proc.terminate.assert_called_once()
            fake_proc.wait.assert_called_once_with(timeout=5)
            fake_proc.kill.assert_called_once()

    def test_teardown_disconnect_zero_when_fclose_missing(self) -> None:
        pkg, ic, cmgr, _sess, ec, _dc = make_fake_ic(has_fclose=False, has_reset_and_run=False)
        with (
            mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
            mock.patch.object(hil_common, "port_open", return_value=True),
        ):
            with hil_common.WinIdeaSession(workspace="/tmp/ws.xjrf") as session:
                session.reboot_flash()
                ec.reset.assert_called_once()
                ec.run.assert_called_once()

        cmgr.disconnect.assert_called_once_with(0)

    def test_no_launch_when_port_closed_raises(self) -> None:
        pkg, ic, _cmgr, _sess, _ec, _dc = make_fake_ic()
        with (
            mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
            mock.patch.object(hil_common, "port_open", return_value=False),
        ):
            with self.assertRaises(hil_common.WinIdeaConnectionError):
                with hil_common.WinIdeaSession(workspace="/tmp/ws.xjrf", launch=False):
                    pass

    def test_timeout_waiting_for_port_cleans_up_process(self) -> None:
        pkg, ic, _cmgr, _sess, _ec, _dc = make_fake_ic()
        fake_proc = mock.MagicMock()
        with (
            mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
            mock.patch.object(hil_common, "port_open", return_value=False),
            mock.patch.object(hil_common.subprocess, "Popen", return_value=fake_proc),
            mock.patch.object(hil_common.time, "sleep"),
        ):
            with self.assertRaises(hil_common.WinIdeaConnectionError):
                with hil_common.WinIdeaSession(
                    workspace="/tmp/ws.xjrf",
                    connect_retries=2,
                    retry_interval_s=0.0,
                ):
                    pass
        fake_proc.terminate.assert_called_once()
        fake_proc.wait.assert_called_once_with(timeout=5)

    def test_run_to_halt_fallback_path(self) -> None:
        pkg, ic, _cmgr, _sess, ec, _dc = make_fake_ic()
        ec.runUntilAddress.side_effect = RuntimeError("unsupported")
        ec.waitUntilStopped.side_effect = [False, True]
        with (
            mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
            mock.patch.object(hil_common, "port_open", return_value=True),
            mock.patch.object(hil_common.time, "sleep"),
        ):
            with hil_common.WinIdeaSession(workspace="/tmp/ws.xjrf") as session:
                stopped = session.run_to_halt(0x70100100, 3000, log_note=False)
                self.assertFalse(stopped)
                ec.run.assert_called_once()
                ec.stop.assert_called_once()


class TestRefactoredScriptsHygiene(unittest.TestCase):
    REFACTORED_SCRIPTS = (
        "hil-tc4d9.py",
        "hil-tc4d9-ext.py",
        "hil-tc4d9-hv.py",
        "hil-tc4d9-c.py",
        "hil-tc4d9-smp.py",
        "hil-tc4d9-std.py",
        "hil-tc4d9-std-smp.py",
        "hil-tc4d9-dwarf.py",
        "bench-vendor.py",
        "test-vendor-abi.py",
        "test-illd-interop.py",
        "test-mcdc.py",
    )

    def test_no_duplicated_harness_code_in_twelve_scripts(self) -> None:
        forbidden = (
            "def port_open(",
            "def to_wine_path(",
            "def in_ram(",
            "cmgr.disconnect(",
        )
        for name in self.REFACTORED_SCRIPTS:
            src = (SCRIPTS_DIR / name).read_text(encoding="utf-8")
            self.assertIn("from hil_common import", src, msg=f"{name} must import hil_common")
            for pat in forbidden:
                self.assertNotIn(pat, src, msg=f"{name} still contains duplicated {pat}")

    def test_mcdc_has_no_dynamic_illd_import(self) -> None:
        src = (SCRIPTS_DIR / "test-mcdc.py").read_text(encoding="utf-8")
        self.assertNotIn("test-illd-interop.py", src)
        self.assertNotIn("spec_from_file_location", src)
        self.assertIn("zero_bss=True", src)

    def test_illd_preserves_bss_zeroing(self) -> None:
        src = (SCRIPTS_DIR / "test-illd-interop.py").read_text(encoding="utf-8")
        self.assertIn("zero_bss=True", src)

    def test_dwarf_preserves_download_without_code_before_ram_upload(self) -> None:
        src = (SCRIPTS_DIR / "hil-tc4d9-dwarf.py").read_text(encoding="utf-8")
        dl_idx = src.index("downloadWithoutCode()")
        wr_idx = src.index("write_segments(")
        self.assertLess(dl_idx, wr_idx)


if __name__ == "__main__":
    unittest.main()
