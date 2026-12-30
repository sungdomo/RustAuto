#!/usr/bin/env python3
"""Unit tests for scripts/hil_common.py and the twelve refactored TC4D9XP HIL scripts."""

from __future__ import annotations

import argparse
import contextlib
import importlib.util
import io
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import types
import unittest
from unittest import mock
import zlib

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
    e_machine: int = 44,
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
        e_machine,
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


class TestCsaUnwinding(unittest.TestCase):
    def test_decode_csa_addr(self) -> None:
        self.assertEqual(hil_common.decode_csa_addr(0x00070100), 0x70004000)
        self.assertEqual(hil_common.decode_csa_addr(0x00170100), 0x70004000)
        self.assertEqual(hil_common.decode_csa_addr(0x00DDFFFF), 0xD03FFFC0)
        self.assertEqual(hil_common.decode_csa_addr(0x00000000), 0x00000000)

    def test_walk_csa_chain_upper_lower_and_termination(self) -> None:
        # Frame 0 (upper) @ seg=7, off=0x0010 -> 0x70000400, links to Frame 1 (lower)
        pcxi0 = (1 << 20) | (7 << 16) | 0x0010
        pcxi1 = (0 << 20) | (7 << 16) | 0x0011
        pcxi2 = (1 << 20) | (7 << 16) | 0x0012

        f0_words = (pcxi1, 0x00000B80, 0x70037F00, 0x70100044) + tuple(range(4, 16))
        f1_words = (pcxi2, 0x70100088, 0x11111111, 0x22222222) + tuple(range(104, 116))
        f2_words = (0x00100000, 0x00000B80, 0x70037F40, 0x701000CC) + tuple(range(204, 216))

        mem = {
            0x70000400: struct.pack("<16I", *f0_words),
            0x70000440: struct.pack("<16I", *f1_words),
            0x70000480: struct.pack("<16I", *f2_words),
        }
        fake_session = mock.MagicMock()
        fake_session.read_memory.side_effect = lambda addr, size: mem[addr][:size]

        frames = hil_common.walk_csa_chain(fake_session, pcxi0, max_depth=8)
        self.assertEqual(len(frames), 3)

        self.assertEqual(frames[0].addr, 0x70000400)
        self.assertTrue(frames[0].is_upper)
        self.assertEqual(frames[0].kind, "upper")
        self.assertEqual(frames[0].next_pcxi, pcxi1)
        self.assertEqual(frames[0].return_addr, 0x70100044)
        self.assertEqual(frames[0].words, f0_words)

        self.assertEqual(frames[1].addr, 0x70000440)
        self.assertFalse(frames[1].is_upper)
        self.assertEqual(frames[1].kind, "lower")
        self.assertEqual(frames[1].next_pcxi, pcxi2)
        self.assertEqual(frames[1].return_addr, 0x70100088)
        self.assertEqual(frames[1].words, f1_words)

        self.assertEqual(frames[2].addr, 0x70000480)
        self.assertTrue(frames[2].is_upper)
        self.assertEqual(frames[2].return_addr, 0x701000CC)

    def test_walk_csa_chain_respects_max_depth_and_zero_link(self) -> None:
        pcxi_self = (1 << 20) | (7 << 16) | 0x0001
        raw_self = struct.pack("<16I", pcxi_self, *([0] * 15))
        fake_session = mock.MagicMock()
        fake_session.read_memory.return_value = raw_self

        frames = hil_common.walk_csa_chain(fake_session, pcxi_self, max_depth=3)
        self.assertEqual(len(frames), 3)
        self.assertEqual(fake_session.read_memory.call_count, 3)

        fake_session.reset_mock()
        self.assertEqual(hil_common.walk_csa_chain(fake_session, 0x00100000), [])
        fake_session.read_memory.assert_not_called()


class TestMailboxHelpers(unittest.TestCase):
    def test_log_elf_segments_and_read_mailbox_u32(self) -> None:
        elf = hil_common.Elf32Info(
            entry=0x70100000,
            segments=[(0x70100000, b"\x00" * 16, 16)],
            symbols={"_halt": 0x70100020},
            symbol_sizes={},
            section_sizes={},
        )
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            hil_common.log_elf_segments(elf)
        out = buf.getvalue()
        self.assertIn("ELF entry=0x70100000 _halt=0x70100020 segs=1", out)
        self.assertIn("PT_LOAD paddr=0x70100000 filesz=16 memsz=16 (RAM OK)", out)

        fake_session = mock.MagicMock()
        fake_session.read_memory.return_value = struct.pack("<3I", 0x11111111, 42, 0xCAFEBABE)
        got = hil_common.read_mailbox_u32(fake_session, ("a", "b", "c"))
        fake_session.read_memory.assert_called_once_with(hil_common.MAILBOX_ADDR, 12)
        self.assertEqual(got, {"a": 0x11111111, "b": 42, "c": 0xCAFEBABE})
        self.assertEqual(hil_common.read_mailbox_u32(fake_session, ()), {})

    def test_verify_mailbox_pass_fail_info(self) -> None:
        fields = ("magic", "bad", "info_only")
        got = {"magic": 0x52555354, "bad": 0x00000001, "info_only": 7}
        expected = {"magic": 0x52555354, "bad": 0x00000002}
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            mismatches = hil_common.verify_mailbox(fields, got, expected, name_width=12)
        self.assertEqual(mismatches, ["bad"])
        out = buf.getvalue()
        self.assertIn("  PASS magic        = 0x52555354 (expected 0x52555354)", out)
        self.assertIn("  FAIL bad          = 0x00000001 (expected 0x00000002)", out)
        self.assertIn("  INFO info_only    = 0x00000007 (7)", out)


class TestRunTc4d9MailboxTest(unittest.TestCase):
    def _write_test_elf(
        self,
        td: str,
        *,
        data_addr: int = 0x70030100,
        extra_symbols: list[tuple[str, int, int]] | None = None,
    ) -> Path:
        elf_path = Path(td) / "suite.elf"
        symbols = [("_start", 0x70100000, 16), ("_halt", 0x70100020, 4)]
        if extra_symbols:
            symbols.extend(extra_symbols)
        elf_path.write_bytes(
            build_elf32(
                entry=0x70100000,
                segments=[
                    (0x70100000, b"\x01\x02\x03\x04" * 4, 16),
                    (data_addr, b"\xAA\xBB\xCC\xDD", 4),
                ],
                symbols=symbols,
            )
        )
        return elf_path

    def test_pass_flow_callbacks_and_reboot_flash(self) -> None:
        pkg, ic, _cmgr, _sess, ec, dc = make_fake_ic()
        dc.readMemory.return_value = struct.pack("<3I", 0x52555354, 55, 0x1234)
        events: list[str] = []

        with tempfile.TemporaryDirectory() as td:
            elf_path = self._write_test_elf(td)
            args = hil_common.parse_tc4d9_args(
                "test",
                str(elf_path),
                include_reboot_flash=True,
                argv=["--reboot-flash", "--timeout-ms", "4000"],
            )
            stdout_buf = io.StringIO()
            with (
                mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
                mock.patch.object(hil_common, "port_open", return_value=True),
                contextlib.redirect_stdout(stdout_buf),
            ):
                rc = hil_common.run_tc4d9_mailbox_test(
                    args,
                    fields=("magic", "fib10", "cpu_id"),
                    expected={"magic": 0x52555354, "fib10": 55},
                    suite_label="TEST HIL",
                    name_width=12,
                    reboot_flash_message="Rebooting flash...",
                    before_halt=lambda _s, _e: events.append("before_halt"),
                    after_halt=lambda _s, _e: events.append("after_halt"),
                    after_upload=lambda _s, _e: events.append("after_upload"),
                    on_post_run=lambda _s, _e, _h: events.append("on_post_run"),
                    after_verify=lambda _s, _e, _g, m: events.append(f"after_verify:{m}"),
                )

        self.assertEqual(rc, 0)
        self.assertEqual(
            events,
            ["before_halt", "after_halt", "after_upload", "on_post_run", "after_verify:[]"],
        )
        ec.resetAndRun.assert_called_once()
        out = stdout_buf.getvalue()
        self.assertIn("PASS magic", out)
        self.assertIn("INFO cpu_id", out)
        self.assertIn("Rebooting flash...", out)
        self.assertIn("TEST HIL PASSED: 2/2 assertions verified", out)

    def test_std_range_hv_overrides_and_dynamic_expected(self) -> None:
        pkg, ic, _cmgr, _sess, ec, dc = make_fake_ic()
        dc.readMemory.return_value = struct.pack("<2I", 0x48563138, 0x70100100)

        with tempfile.TemporaryDirectory() as td:
            elf_path = self._write_test_elf(
                td,
                data_addr=0x70010000,
                extra_symbols=[("__HV_TRAP_TABLE", 0x70100100, 32)],
            )
            args = hil_common.parse_tc4d9_args("hv", str(elf_path), argv=[])
            stdout_buf = io.StringIO()
            with (
                mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
                mock.patch.object(hil_common, "port_open", return_value=True),
                contextlib.redirect_stdout(stdout_buf),
            ):
                rc = hil_common.run_tc4d9_mailbox_test(
                    args,
                    fields=("magic", "bhv_after"),
                    expected=lambda elf, _got: {
                        "magic": 0x48563138,
                        "bhv_after": elf.symbols["__HV_TRAP_TABLE"],
                    },
                    suite_label="HV HIL",
                    dspr0_range=hil_common.DSPR0_RANGE_STD,
                    symbols=("_start", "_halt", "__HV_TRAP_TABLE"),
                    mailbox_zero_size=128,
                    reset_halt=True,
                    fallback_run=False,
                )

        self.assertEqual(rc, 0)
        ec.reset.assert_called_once()
        # Last writeMemory call before run is zero_mailbox(128)
        zero_call = dc.writeMemory.call_args_list[-1].args
        self.assertEqual(zero_call[2], hil_common.MAILBOX_ADDR)
        self.assertEqual(zero_call[3], 128)

    def test_mismatch_and_stderr_routing(self) -> None:
        pkg, ic, _cmgr, _sess, _ec, dc = make_fake_ic()
        dc.readMemory.return_value = struct.pack("<2I", 0xDEAD, 1)

        with tempfile.TemporaryDirectory() as td:
            elf_path = self._write_test_elf(td)
            args = hil_common.parse_tc4d9_args("fail", str(elf_path), argv=[])
            out_buf, err_buf = io.StringIO(), io.StringIO()
            with (
                mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
                mock.patch.object(hil_common, "port_open", return_value=True),
                contextlib.redirect_stdout(out_buf),
                contextlib.redirect_stderr(err_buf),
            ):
                rc = hil_common.run_tc4d9_mailbox_test(
                    args,
                    expected={"magic": 0x1234, "ok": 1},
                    suite_label="EXT HIL",
                    fail_to_stderr=True,
                    fail_message=lambda m: f"EXT FAILED: {m}",
                )

        self.assertEqual(rc, 1)
        self.assertIn("FAIL magic", out_buf.getvalue())
        self.assertIn("EXT FAILED: ['magic']", err_buf.getvalue())

    def test_connection_error_returns_2_and_pflash_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            elf_path = self._write_test_elf(td)
            args = hil_common.parse_tc4d9_args("conn", str(elf_path), argv=[])
            err_buf = io.StringIO()
            with (
                mock.patch.dict(sys.modules, {"isystem": None, "isystem.connect": None}),
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.redirect_stderr(err_buf),
            ):
                rc = hil_common.run_tc4d9_mailbox_test(
                    args,
                    expected={"magic": 1},
                    suite_label="CONN HIL",
                )
            self.assertEqual(rc, 2)
            self.assertIn("ERROR:", err_buf.getvalue())

            pflash_elf = Path(td) / "pflash.elf"
            pflash_elf.write_bytes(
                build_elf32(entry=0x80000000, segments=[(0x80000000, b"\x00\x00", 2)])
            )
            bad_args = hil_common.parse_tc4d9_args("pflash", str(pflash_elf), argv=[])
            with self.assertRaises(RuntimeError):
                hil_common.run_tc4d9_mailbox_test(
                    bad_args,
                    expected={"magic": 1},
                    suite_label="PFLASH",
                )


class TestRunTc4d9VendorMailbox(unittest.TestCase):
    def _write_vendor_elf(
        self,
        td: str,
        name: str = "vendor.elf",
        *,
        entry: int = 0x70100000,
        halt_addr: int | None = 0x70100020,
        data_addr: int = 0x70020000,
        data_blob: bytes = b"\xAA\xBB",
        data_memsz: int = 8,
    ) -> Path:
        elf_path = Path(td) / name
        symbols = [("_start", entry, 16)]
        if halt_addr is not None:
            symbols.append(("_halt", halt_addr, 4))
        elf_path.write_bytes(
            build_elf32(
                entry=entry,
                segments=[
                    (entry, b"\x01\x02\x03\x04", 4),
                    (data_addr, data_blob, data_memsz),
                ],
                symbols=symbols,
            )
        )
        return elf_path

    def test_strict_halt_success_and_reboot_flash(self) -> None:
        pkg, ic, _cmgr, _sess, ec, dc = make_fake_ic()
        ec.waitUntilStopped.return_value = True
        dc.readRegister.return_value.getLong = lambda: 0x70100020
        expected_raw = struct.pack("<16I", 0xAB104D90, 0x3FF, 0, *range(13))
        dc.readMemory.return_value = expected_raw

        with tempfile.TemporaryDirectory() as td:
            elf_path = self._write_vendor_elf(td)
            with (
                mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
                mock.patch.object(hil_common, "port_open", return_value=True),
            ):
                raw = hil_common.run_tc4d9_vendor_mailbox(
                    elf_path,
                    workspace="/tmp/ws.xjrf",
                    reboot_flash=True,
                    timeout_ms=10000,
                    strict_halt=True,
                )

        self.assertEqual(raw, expected_raw)
        ec.reset.assert_called_once()
        ec.runUntilAddress.assert_called_once_with(0, 0x70100020)
        ec.resetAndRun.assert_called_once()
        # 2 segments (no BSS zeroing since zero_bss=False) + 1 zero_mailbox(64)
        self.assertEqual(dc.writeMemory.call_count, 3)
        self.assertEqual(dc.writeMemory.call_args_list[-1].args[2], hil_common.MAILBOX_ADDR)
        self.assertEqual(dc.writeMemory.call_args_list[-1].args[3], 64)

    def test_strict_halt_failure_pc_mismatch_not_stopped_and_missing_halt(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            elf_path = self._write_vendor_elf(td)

            # Case 1: PC does not match _halt (with label)
            pkg, ic, _cmgr, _sess, ec, dc = make_fake_ic()
            ec.waitUntilStopped.return_value = True
            dc.readRegister.return_value.getLong = lambda: 0x70100099
            with (
                mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
                mock.patch.object(hil_common, "port_open", return_value=True),
            ):
                with self.assertRaisesRegex(
                    RuntimeError,
                    r"AURIX GCC -O2: failed to stop at _halt=0x70100020 \(stopped=True, PC=0x70100099\)",
                ):
                    hil_common.run_tc4d9_vendor_mailbox(
                        elf_path,
                        workspace="/tmp/ws.xjrf",
                        strict_halt=True,
                        label="AURIX GCC -O2",
                    )

            # Case 2: waitUntilStopped returns False (without label)
            pkg, ic, _cmgr, _sess, ec, dc = make_fake_ic()
            ec.waitUntilStopped.side_effect = [True, False]
            dc.readRegister.return_value.getLong = lambda: 0x70100020
            with (
                mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
                mock.patch.object(hil_common, "port_open", return_value=True),
            ):
                with self.assertRaisesRegex(
                    RuntimeError,
                    r"Failed to stop at _halt=0x70100020 \(stopped=False, PC=0x70100020\)",
                ):
                    hil_common.run_tc4d9_vendor_mailbox(
                        elf_path,
                        workspace="/tmp/ws.xjrf",
                        strict_halt=True,
                    )

            # Case 3: Missing _halt in strict mode fails before opening WinIdeaSession
            no_halt_elf = self._write_vendor_elf(td, name="no_halt.elf", halt_addr=None)
            with mock.patch.object(hil_common, "WinIdeaSession") as sess_cls:
                with self.assertRaisesRegex(RuntimeError, r"missing _halt symbol"):
                    hil_common.run_tc4d9_vendor_mailbox(
                        no_halt_elf,
                        workspace="/tmp/ws.xjrf",
                        strict_halt=True,
                    )
                sess_cls.assert_not_called()

    def test_zero_bss_propagation_and_fallback_halt_options(self) -> None:
        pkg, ic, _cmgr, _sess, ec, dc = make_fake_ic()
        ec.runUntilAddress.side_effect = RuntimeError("unsupported")
        ec.waitUntilStopped.side_effect = [True, False, True]
        dc.readMemory.return_value = struct.pack("<IIII", 0x111D4D90, 0x3FF, 0x3FF, 1)

        with tempfile.TemporaryDirectory() as td:
            elf_path = self._write_vendor_elf(
                td,
                name="illd.elf",
                halt_addr=None,
                data_addr=0x70020000,
                data_blob=b"\x11\x22",
                data_memsz=10,
            )
            fallback_mock = mock.MagicMock(return_value=0x70100030)
            with (
                mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
                mock.patch.object(hil_common, "port_open", return_value=True),
                mock.patch.object(hil_common.time, "sleep") as sleep_mock,
            ):
                raw = hil_common.run_tc4d9_vendor_mailbox(
                    elf_path,
                    workspace="/tmp/ws.xjrf",
                    reboot_flash=False,
                    timeout_ms=5000,
                    mailbox_zero_size=32,
                    mailbox_read_size=16,
                    zero_bss=True,
                    strict_halt=False,
                    halt_addr_fallback=fallback_mock,
                    fallback_wait_ms=500,
                    fallback_sleep_s=0.5,
                    log_note=False,
                )

        fallback_mock.assert_called_once_with(elf_path)
        self.assertEqual(struct.unpack("<IIII", raw), (0x111D4D90, 0x3FF, 0x3FF, 1))
        # Writes: seg0, seg1 payload, seg1 BSS tail (8 zero bytes at 0x70020002), mailbox zero (32B)
        self.assertEqual(dc.writeMemory.call_count, 4)
        bss_call = dc.writeMemory.call_args_list[2].args
        self.assertEqual(bss_call[2], 0x70020002)
        self.assertEqual(bss_call[3], 8)
        self.assertEqual(bss_call[5], bytes(8))
        mb_zero_call = dc.writeMemory.call_args_list[3].args
        self.assertEqual(mb_zero_call[2], hil_common.MAILBOX_ADDR)
        self.assertEqual(mb_zero_call[3], 32)
        ec.runUntilAddress.assert_called_once_with(0, 0x70100030)
        ec.run.assert_called_once()
        sleep_mock.assert_called_once_with(0.5)
        ec.stop.assert_called_once()
        ec.resetAndRun.assert_not_called()

    def test_multi_elf_session_reuse_and_single_reboot_flash(self) -> None:
        pkg, ic, cmgr, _sess, ec, dc = make_fake_ic()
        ec.waitUntilStopped.return_value = True
        dc.readRegister.return_value.getLong = lambda: 0x70100020
        raw1 = struct.pack("<16I", 0xBE4C04D9, *range(1, 16))
        raw2 = struct.pack("<16I", 0xBE4C04D9, *range(101, 116))
        dc.readMemory.side_effect = [raw1, raw2]

        with tempfile.TemporaryDirectory() as td:
            elf1 = self._write_vendor_elf(td, name="b1.elf")
            elf2 = self._write_vendor_elf(td, name="b2.elf")
            with (
                mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
                mock.patch.object(hil_common, "port_open", return_value=True),
            ):
                with hil_common.WinIdeaSession(workspace="/tmp/ws.xjrf") as session:
                    got1 = session.run_vendor_mailbox_elf(elf1, strict_halt=True, label="build1")
                    got2 = session.run_vendor_mailbox_elf(elf2, strict_halt=True, label="build2")
                    session.reboot_flash()

        self.assertEqual(got1, raw1)
        self.assertEqual(got2, raw2)
        # Single connection, two resets/runs, one reboot_flash, one disconnect
        cmgr.connect.assert_called_once()
        self.assertEqual(ec.reset.call_count, 2)
        self.assertEqual(ec.runUntilAddress.call_count, 2)
        ec.resetAndRun.assert_called_once()
        cmgr.disconnect.assert_called_once()

    def test_pflash_elf_rejected_before_connecting(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            pflash_elf = Path(td) / "pflash.elf"
            pflash_elf.write_bytes(
                build_elf32(
                    entry=0x80000000,
                    segments=[(0x80000000, b"\x00\x00", 2)],
                    symbols=[("_halt", 0x80000002, 2)],
                )
            )
            with mock.patch.object(hil_common, "WinIdeaSession") as sess_cls:
                with self.assertRaises(RuntimeError):
                    hil_common.run_tc4d9_vendor_mailbox(
                        pflash_elf,
                        workspace="/tmp/ws.xjrf",
                    )
                sess_cls.assert_not_called()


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

    def test_mailbox_runners_delegate_to_shared_runner(self) -> None:
        mailbox_runners = (
            "hil-tc4d9.py",
            "hil-tc4d9-c.py",
            "hil-tc4d9-ext.py",
            "hil-tc4d9-hv.py",
            "hil-tc4d9-smp.py",
            "hil-tc4d9-std.py",
            "hil-tc4d9-std-smp.py",
        )
        forbidden = (
            "WinIdeaSession",
            "except WinIdeaConnectionError",
            "read_memory(MAILBOX_ADDR",
        )
        for name in mailbox_runners:
            src = (SCRIPTS_DIR / name).read_text(encoding="utf-8")
            self.assertIn("run_tc4d9_mailbox_test(", src, msg=f"{name} must delegate to run_tc4d9_mailbox_test")
            for pat in forbidden:
                self.assertNotIn(pat, src, msg=f"{name} still contains inline {pat}")

    def test_csa_scripts_delegate_to_shared_walker(self) -> None:
        forbidden = (
            "def decode_csa_addr(",
            "def walk_csa_chain(",
            ">> 20",
            "<< 6",
            "read_memory(csa_addr, 64)",
            "read_memory(addr, 64)",
        )
        for name in ("hil-tc4d9-dwarf.py", "hil-tc4d9-std-smp.py"):
            src = (SCRIPTS_DIR / name).read_text(encoding="utf-8")
            self.assertIn("walk_csa_chain(", src, msg=f"{name} must call shared walk_csa_chain")
            for pat in forbidden:
                self.assertNotIn(pat, src, msg=f"{name} still contains local CSA logic {pat}")

    def test_vendor_scripts_delegate_to_shared_cli_and_hil_helpers(self) -> None:
        vendor_scripts = (
            ("bench-vendor.py", "run_vendor_mailbox_elf("),
            ("test-vendor-abi.py", "run_tc4d9_vendor_mailbox("),
            ("test-illd-interop.py", "run_tc4d9_vendor_mailbox("),
        )
        forbidden = (
            "def find_tool(",
            "def run(",
            "read_memory(MAILBOX_ADDR",
            "session.run_to_halt(",
            "session.zero_mailbox(",
        )
        for name, expected_hil_call in vendor_scripts:
            src = (SCRIPTS_DIR / name).read_text(encoding="utf-8")
            self.assertIn("from cli_util import", src, msg=f"{name} must import cli_util")
            self.assertIn("run_checked", src, msg=f"{name} must use cli_util.run_checked")
            self.assertIn("find_tool", src, msg=f"{name} must use cli_util.find_tool")
            self.assertIn(expected_hil_call, src, msg=f"{name} must call {expected_hil_call}")
            for pat in forbidden:
                self.assertNotIn(pat, src, msg=f"{name} still contains duplicated {pat}")


def _make_bmhd_blob(
    *,
    sal: int = hil_common.TC4D9_UCB_BMHD0_ORIG,
    bmi: int = 0x000F,
    bmhdid: int = hil_common.BMHD_MAGIC,
    stad: int = 0x80000000,
    corrupt_crc: bool = False,
    confirmation: int = hil_common.CONFIRMATION_UNLOCKED,
) -> bytes:
    buf = bytearray(hil_common.BMHD_SIZE)
    struct.pack_into("<IHHI", buf, 0, sal, bmi, bmhdid, stad)
    crc = zlib.crc32(bytes(buf[:12])) & 0xFFFFFFFF
    if corrupt_crc:
        crc ^= 0x1
    struct.pack_into("<II", buf, 12, crc, (~crc) & 0xFFFFFFFF)
    struct.pack_into("<I", buf, 0x1F0, confirmation)
    return bytes(buf)


def _make_tc3xx_bmhd_blob(
    *,
    size: int = 512,
    bmhdid: int = hil_common.BMHD_MAGIC,
    stad: int = 0x80000000,
    confirmation: int = hil_common.CONFIRMATION_UNLOCKED,
) -> bytes:
    buf = bytearray(size)
    struct.pack_into("<HHI", buf, 0, 0x000F, bmhdid, stad)
    crc = zlib.crc32(bytes(buf[:8])) & 0xFFFFFFFF
    struct.pack_into("<II", buf, 8, crc, (~crc) & 0xFFFFFFFF)
    if size >= 0x1F4:
        struct.pack_into("<I", buf, 0x1F0, confirmation)
    return bytes(buf)


def _load_hil_u2b24e():
    spec = importlib.util.spec_from_file_location(
        "hil_u2b24e_mod", SCRIPTS_DIR / "hil-u2b24e.py"
    )
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class TestHardwareFlashOptIn(unittest.TestCase):
    def test_tc4d9_flash_defaults_off_and_validates_bmhd_and_ucb_lock(self) -> None:
        args = hil_common.parse_tc4d9_args("flash-default", "/tmp/fw.elf", argv=[])
        self.assertFalse(args.flash)
        self.assertFalse(args.allow_confirmed_ucb)

        flash_args = hil_common.parse_tc4d9_args(
            "flash-optin", "/tmp/fw.elf", argv=["--flash", "--allow-confirmed-ucb"]
        )
        self.assertTrue(flash_args.flash)
        self.assertTrue(flash_args.allow_confirmed_ucb)

        with tempfile.TemporaryDirectory() as td:
            # Valid PFLASH + unlocked TC4xx BMHD0_ORIG + BMHD0_COPY passes
            good_elf = Path(td) / "good_flash.elf"
            good_elf.write_bytes(
                build_elf32(
                    entry=0x80000000,
                    segments=[
                        (0x80000000, b"\x00\x00\x00\x00" * 4, 16),
                        (
                            hil_common.TC4D9_UCB_BMHD0_ORIG,
                            _make_bmhd_blob(sal=hil_common.TC4D9_UCB_BMHD0_ORIG),
                            512,
                        ),
                        (
                            hil_common.TC4D9_UCB_BMHD0_COPY,
                            _make_bmhd_blob(sal=hil_common.TC4D9_UCB_BMHD0_COPY, stad=0x80000000),
                            512,
                        ),
                    ],
                    symbols=[("_start", 0x80000000, 16), ("_halt", 0x80000010, 4)],
                )
            )
            info = hil_common.parse_elf32(good_elf, check_ram=False)
            hil_common.validate_tc4d9_flash_elf(info)

            # RAM-only ELF rejected in Flash mode
            ram_elf = Path(td) / "ram_only.elf"
            ram_elf.write_bytes(
                build_elf32(entry=0x70100000, segments=[(0x70100000, b"\x01\x02\x03\x04", 4)])
            )
            with self.assertRaises(RuntimeError):
                hil_common.validate_tc4d9_flash_elf(
                    hil_common.parse_elf32(ram_elf, check_ram=False)
                )

            # Corrupt BMHD CRC rejected
            bad_crc = Path(td) / "bad_crc.elf"
            bad_crc.write_bytes(
                build_elf32(
                    entry=0x80000000,
                    segments=[
                        (0x80000000, b"\x00" * 16, 16),
                        (
                            hil_common.TC4D9_UCB_BMHD0_ORIG,
                            _make_bmhd_blob(corrupt_crc=True),
                            512,
                        ),
                    ],
                )
            )
            with self.assertRaises(RuntimeError):
                hil_common.validate_tc4d9_flash_elf(
                    hil_common.parse_elf32(bad_crc, check_ram=False)
                )

            # Confirmed UCB rejected unless allow_confirmed_ucb=True
            confirmed = Path(td) / "confirmed_ucb.elf"
            confirmed.write_bytes(
                build_elf32(
                    entry=0x80000000,
                    segments=[
                        (0x80000000, b"\x00" * 16, 16),
                        (
                            hil_common.TC4D9_UCB_BMHD0_ORIG,
                            _make_bmhd_blob(confirmation=hil_common.CONFIRMATION_CONFIRMED),
                            512,
                        ),
                    ],
                )
            )
            conf_info = hil_common.parse_elf32(confirmed, check_ram=False)
            with self.assertRaises(RuntimeError):
                hil_common.validate_tc4d9_flash_elf(conf_info, allow_confirmed_ucb=False)
            hil_common.validate_tc4d9_flash_elf(conf_info, allow_confirmed_ucb=True)

    def test_tc4d9_flash_rejects_short_tc3xx_wrong_sal_bad_stad_and_non_bmhd_ucb(self) -> None:
        cases = [
            (
                "short_32b_tc3xx_at_bmhd0_orig",
                [(hil_common.TC4D9_UCB_BMHD0_ORIG, _make_tc3xx_bmhd_blob(size=32), 32)],
            ),
            (
                "short_32b_tc4xx_at_bmhd0_orig",
                [(hil_common.TC4D9_UCB_BMHD0_ORIG, _make_bmhd_blob()[:32], 32)],
            ),
            (
                "oversized_1024b_at_bmhd0_orig",
                [(hil_common.TC4D9_UCB_BMHD0_ORIG, _make_bmhd_blob() + b"\x00" * 512, 1024)],
            ),
            (
                "tc3xx_512b_header_at_bmhd0_orig",
                [(hil_common.TC4D9_UCB_BMHD0_ORIG, _make_tc3xx_bmhd_blob(size=512), 512)],
            ),
            (
                "non_bmhd_ucb_0xae400000",
                [(0xAE400000, _make_bmhd_blob(sal=0xAE400000), 512)],
            ),
            (
                "unaligned_bmhd_addr",
                [(0xAE404804, _make_bmhd_blob(sal=0xAE404804), 512)],
            ),
            (
                "partial_overlap_ucb_window",
                [(0xAE404700, b"\x00" * 512, 512)],
            ),
            (
                "wrong_sal",
                [
                    (
                        hil_common.TC4D9_UCB_BMHD0_ORIG,
                        _make_bmhd_blob(sal=hil_common.TC4D9_UCB_BMHD0_COPY),
                        512,
                    )
                ],
            ),
            (
                "stad_in_ram",
                [(hil_common.TC4D9_UCB_BMHD0_ORIG, _make_bmhd_blob(stad=0x70100000), 512)],
            ),
            (
                "stad_at_pflash_end",
                [(hil_common.TC4D9_UCB_BMHD0_ORIG, _make_bmhd_blob(stad=0x81400000), 512)],
            ),
            (
                "stad_pflash_alias_mismatch",
                [(hil_common.TC4D9_UCB_BMHD0_ORIG, _make_bmhd_blob(stad=0xA0000000), 512)],
            ),
            (
                "stad_entry_offset_mismatch",
                [(hil_common.TC4D9_UCB_BMHD0_ORIG, _make_bmhd_blob(stad=0x80000100), 512)],
            ),
            (
                "unknown_confirmation",
                [(hil_common.TC4D9_UCB_BMHD0_ORIG, _make_bmhd_blob(confirmation=0xDEADBEEF), 512)],
            ),
            (
                "second_bmhd_confirmed_rejected",
                [
                    (
                        hil_common.TC4D9_UCB_BMHD0_ORIG,
                        _make_bmhd_blob(sal=hil_common.TC4D9_UCB_BMHD0_ORIG),
                        512,
                    ),
                    (
                        hil_common.TC4D9_UCB_BMHD0_COPY,
                        _make_bmhd_blob(
                            sal=hil_common.TC4D9_UCB_BMHD0_COPY,
                            confirmation=hil_common.CONFIRMATION_CONFIRMED,
                        ),
                        512,
                    ),
                ],
            ),
        ]

        with tempfile.TemporaryDirectory() as td:
            for name, ucb_segments in cases:
                with self.subTest(case=name):
                    elf_path = Path(td) / f"{name}.elf"
                    elf_path.write_bytes(
                        build_elf32(
                            entry=0x80000000,
                            segments=[(0x80000000, b"\x00" * 16, 16), *ucb_segments],
                        )
                    )
                    info = hil_common.parse_elf32(elf_path, check_ram=False)
                    with self.assertRaises(RuntimeError):
                        hil_common.validate_tc4d9_flash_elf(info, allow_confirmed_ucb=False)

    def test_run_tc4d9_mailbox_test_flash_mode_uses_loader_not_ram_upload(self) -> None:
        pkg, ic, _cmgr, _sess, ec, dc = make_fake_ic()
        loader = mock.MagicMock(name="CLoaderController")
        ic.CLoaderController = mock.MagicMock(return_value=loader)
        dc.readMemory.return_value = struct.pack("<2I", 0x52555354, 1)

        with tempfile.TemporaryDirectory() as td:
            flash_elf = Path(td) / "flash.elf"
            flash_elf.write_bytes(
                build_elf32(
                    entry=0x80000000,
                    segments=[
                        (0x80000000, b"\x00" * 16, 16),
                        (hil_common.TC4D9_UCB_BMHD0_ORIG, _make_bmhd_blob(), 512),
                    ],
                    symbols=[("_start", 0x80000000, 16), ("_halt", 0x80000010, 4)],
                )
            )
            args = hil_common.parse_tc4d9_args("flash", str(flash_elf), argv=["--flash"])
            with (
                mock.patch.dict(sys.modules, {"isystem": pkg, "isystem.connect": ic}),
                mock.patch.object(hil_common, "port_open", return_value=True),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                rc = hil_common.run_tc4d9_mailbox_test(
                    args,
                    expected={"magic": 0x52555354, "ok": 1},
                    suite_label="FLASH HIL",
                )

        self.assertEqual(rc, 0)
        loader.downloadFile.assert_called_once_with(hil_common.to_wine_path(flash_elf))
        ec.reset.assert_called()
        # Only zero_mailbox wrote memory; no RAM write_segments occurred
        self.assertEqual(dc.writeMemory.call_count, 1)
        self.assertEqual(dc.writeMemory.call_args.args[2], hil_common.MAILBOX_ADDR)

    def test_hil_u2b24e_flash_validation_and_gdb_script(self) -> None:
        mod = _load_hil_u2b24e()
        with tempfile.TemporaryDirectory() as td:
            # Valid CFLASH + valid OPBT (OCD enabled)
            opbt_ok = struct.pack("<8I", 0xFFFFFFFF, *([0xFFFFFFFF] * 7))
            good_elf = Path(td) / "u2b24e_flash.elf"
            good_elf.write_bytes(
                build_elf32(
                    entry=0x00000000,
                    e_machine=36,
                    segments=[
                        (0x00000000, b"\x00" * 32, 32),
                        (0xFF320080, opbt_ok, 32),
                    ],
                    symbols=[("_start", 0x00000000, 16)],
                )
            )
            entry, _flags, segs, _syms = mod.parse_flash_elf(str(good_elf))
            self.assertEqual(entry, 0x00000000)
            self.assertEqual(len(segs), 2)

            # RAM-only ELF rejected in flash mode
            ram_elf = Path(td) / "u2b24e_ram.elf"
            ram_elf.write_bytes(
                build_elf32(
                    entry=0xFDE00000,
                    e_machine=36,
                    segments=[(0xFDE00000, b"\x01\x02\x03\x04", 4)],
                )
            )
            with self.assertRaises(RuntimeError):
                mod.parse_flash_elf(str(ram_elf))

            # OCD-disabled OPBT rejected
            opbt_locked = struct.pack("<8I", 0x7FFFFFFF, *([0xFFFFFFFF] * 7))
            locked_elf = Path(td) / "u2b24e_locked.elf"
            locked_elf.write_bytes(
                build_elf32(
                    entry=0x00000000,
                    e_machine=36,
                    segments=[
                        (0x00000000, b"\x00" * 32, 32),
                        (0xFF320080, opbt_locked, 32),
                    ],
                )
            )
            with self.assertRaises(RuntimeError):
                mod.parse_flash_elf(str(locked_elf))

        # GDB Flash script uses load + compare-sections and never restore
        script = mod.build_gdb_flash_batch_script("localhost:2331", 0xFDE00000, None)
        self.assertIn("monitor reset halt", script)
        self.assertIn("\nload\n", script)
        self.assertIn("\ncompare-sections\n", script)
        self.assertIn("\nmonitor reset\n", script)
        self.assertNotIn("restore ", script)

    def test_bsp_trace32_scripts_default_ram_and_support_opt_in_flash(self) -> None:
        for rel in (
            "bsp/tricore-tc3xx/debug.cmm",
            "bsp/tricore-tc4xx/debug.cmm",
            "bsp/rh850-u2x/debug.cmm",
        ):
            src = (REPO_ROOT / rel).read_text(encoding="utf-8")
            self.assertIn('&mode="ram"', src, msg=f"{rel} must default to RAM-only mode")
            self.assertIn('&mode_lc=STRing.LoWeR("&mode")', src, msg=f"{rel} must normalize mode")
            self.assertIn('IF "&mode_lc"=="flash"', src, msg=f"{rel} must gate flash")
            self.assertIn("DIALOG.YESNO", src, msg=f"{rel} must confirm flash erase")
            self.assertIn("FLASH.ReProgram ALL /Erase", src, msg=f"{rel} must reprogram flash")
            self.assertIn("FLASH.ReProgram off", src, msg=f"{rel} must finalize flash")
            self.assertIn("SYStem.RESetTarget", src, msg=f"{rel} must reset target after flash")


if __name__ == "__main__":
    unittest.main()
