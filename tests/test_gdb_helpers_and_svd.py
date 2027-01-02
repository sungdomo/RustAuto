#!/usr/bin/env python3
"""Unit and schema tests for clean-room CMSIS-SVD files, GDB Python decoders, and BSP debug templates."""

from __future__ import annotations

import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import types
import unittest
from unittest import mock
import xml.etree.ElementTree as ET

REPO_ROOT = Path(__file__).resolve().parent.parent
BSP_COMMON_DIR = REPO_ROOT / "bsp" / "common"
SCRIPTS_DIR = REPO_ROOT / "scripts"
for _dir in (BSP_COMMON_DIR, SCRIPTS_DIR):
    if str(_dir) not in sys.path:
        sys.path.insert(0, str(_dir))

import hil_common  # noqa: E402
import rustauto_gdb  # noqa: E402


def _check_practice_balance(text: str) -> None:
    """Verify Lauterbach TRACE32 PRACTICE script has balanced '(' and ')' block delimiters and ENDDO."""
    depth = 0
    saw_enddo = False
    for raw_line in text.splitlines():
        line = raw_line.split(";", 1)[0].strip()
        if line == "(":
            depth += 1
        elif line == ")":
            depth -= 1
            if depth < 0:
                raise AssertionError("unmatched ')' in PRACTICE script")
        elif line == "ENDDO":
            saw_enddo = True
    if depth != 0:
        raise AssertionError(f"unclosed '(' block in PRACTICE script (depth={depth})")
    if not saw_enddo:
        raise AssertionError("missing ENDDO in PRACTICE script")


class TestBundledSvdFiles(unittest.TestCase):
    """Validate clean-room CMSIS-SVD starter files for TC3xx, TC4xx, and RH850/U2x."""

    SVD_EXPECTATIONS = (
        (
            "bsp/tricore-tc3xx/tricore-tc3xx.svd",
            "TRICORE_TC3XX",
            {"SCU", "WDT", "SRC", "STM0", "P00"},
        ),
        (
            "bsp/tricore-tc4xx/tricore-tc4xx.svd",
            "TRICORE_TC4XX",
            {"SCU", "WDT", "SRC", "CPU0_PROT", "P00"},
        ),
        (
            "bsp/rh850-u2x/rh850-u2x.svd",
            "RH850_U2X",
            {"CKSC", "WDTA0", "INTC1", "OSTM0", "PORT0"},
        ),
    )

    def test_svd_schema_and_peripherals(self) -> None:
        for rel_path, expected_name, expected_periphs in self.SVD_EXPECTATIONS:
            svd_path = REPO_ROOT / rel_path
            self.assertTrue(svd_path.is_file(), f"missing SVD file: {svd_path}")
            tree = ET.parse(svd_path)
            root = tree.getroot()
            self.assertEqual(root.tag, "device")
            self.assertEqual(root.attrib.get("schemaVersion"), "1.3")
            self.assertEqual(root.findtext("name"), expected_name)
            self.assertEqual(root.findtext("addressUnitBits"), "8")
            self.assertEqual(root.findtext("width"), "32")

            periphs = root.findall("./peripherals/peripheral")
            periph_names = {p.findtext("name") for p in periphs}
            self.assertTrue(
                expected_periphs.issubset(periph_names),
                f"{rel_path}: missing peripherals {expected_periphs - periph_names}",
            )

            for periph in periphs:
                pname = periph.findtext("name")
                base_addr = int(periph.findtext("baseAddress") or "0", 0)
                self.assertGreater(base_addr, 0, f"{rel_path}:{pname} invalid baseAddress")
                regs = periph.findall("./registers/register")
                self.assertGreater(len(regs), 0, f"{rel_path}:{pname} has no registers")
                for reg in regs:
                    rname = reg.findtext("name")
                    rsize = int(reg.findtext("size") or "32", 0)
                    int(reg.findtext("addressOffset") or "0", 0)
                    fields = reg.findall("./fields/field")
                    self.assertGreater(
                        len(fields), 0, f"{rel_path}:{pname}.{rname} has no bitfields"
                    )
                    for field in fields:
                        bit_offset = int(field.findtext("bitOffset") or "0", 0)
                        bit_width = int(field.findtext("bitWidth") or "0", 0)
                        self.assertGreater(bit_width, 0)
                        self.assertLessEqual(
                            bit_offset + bit_width,
                            rsize,
                            f"{rel_path}:{pname}.{rname} bitfield exceeds register width",
                        )

    def test_verified_register_addresses(self) -> None:
        def _regs(rel_path: str, periph_name: str) -> tuple[int, dict[str, int]]:
            root = ET.parse(REPO_ROOT / rel_path).getroot()
            for p in root.findall("./peripherals/peripheral"):
                if p.findtext("name") == periph_name:
                    base = int(p.findtext("baseAddress") or "0", 0)
                    offsets = {
                        r.findtext("name"): int(r.findtext("addressOffset") or "0", 0)
                        for r in p.findall("./registers/register")
                    }
                    return base, offsets
            raise AssertionError(f"{periph_name} not found in {rel_path}")

        tc3_base, tc3_regs = _regs("bsp/tricore-tc3xx/tricore-tc3xx.svd", "WDT")
        self.assertEqual(tc3_base, 0xF0036000)
        self.assertEqual(tc3_regs["WDTSCON0"], 0x0F0)
        self.assertEqual(tc3_regs["WDTCPU0CON0"], 0x100)

        tc4_wdt_base, tc4_wdt_regs = _regs("bsp/tricore-tc4xx/tricore-tc4xx.svd", "WDT")
        self.assertEqual(tc4_wdt_base, 0xF0032000)
        self.assertEqual(tc4_wdt_regs["WTU_PROTSE"], 0x000)
        self.assertEqual(tc4_wdt_regs["WTU_WDTSEC_CON0"], 0x010)
        self.assertEqual(tc4_wdt_regs["WTU_WDTCPU0_CON0"], 0x020)

        tc4_prot_base, tc4_prot_regs = _regs("bsp/tricore-tc4xx/tricore-tc4xx.svd", "CPU0_PROT")
        self.assertEqual(tc4_prot_base, 0xF8800000)
        self.assertEqual(tc4_prot_regs["PROTSE"], 0x000)

        rh_cksc_base, rh_cksc_regs = _regs("bsp/rh850-u2x/rh850-u2x.svd", "CKSC")
        self.assertEqual(rh_cksc_base, 0xFF980000)
        self.assertEqual(rh_cksc_regs["PLLE"], 0x000)
        self.assertEqual(rh_cksc_regs["PLLS"], 0x004)
        self.assertEqual(rh_cksc_regs["MOSCE"], 0x8000)
        self.assertEqual(rh_cksc_regs["MOSCS"], 0x8004)


class TestCheckedInBspDebugFiles(unittest.TestCase):
    """Validate synchronized checked-in BSP launch.json, .gdbinit, and debug.cmm files."""

    BSP_CASES = (
        ("tricore-tc3xx", "tricore-tc3xx.svd", ["_default_trap_handler"]),
        (
            "tricore-tc4xx",
            "tricore-tc4xx.svd",
            ["_default_trap_handler", "_default_hv_trap_handler"],
        ),
        ("rh850-u2x", "rh850-u2x.svd", ["_default_exception_handler"]),
    )

    def test_bsp_launch_json_files(self) -> None:
        for subdir, svd_name, trap_syms in self.BSP_CASES:
            launch_path = REPO_ROOT / "bsp" / subdir / "launch.json"
            data = json.loads(launch_path.read_text(encoding="utf-8"))
            configs = data["configurations"]
            self.assertGreaterEqual(len(configs), 2, f"{subdir}/launch.json needs crash-attach")
            expected_svd = f"${{workspaceFolder}}/bsp/{subdir}/{svd_name}"
            saw_crash_attach = False
            for cfg in configs:
                self.assertEqual(cfg.get("svdFile"), expected_svd)
                setup_texts = [cmd["text"] for cmd in cfg.get("setupCommands", [])]
                self.assertTrue(
                    any("bsp/common/rustauto_gdb.py" in t for t in setup_texts),
                    f"{subdir}/launch.json missing rustauto_gdb.py source",
                )
                for sym in trap_syms:
                    self.assertIn(f"break {sym}", setup_texts)
                if cfg["name"].startswith("Crash Attach (No Reset)"):
                    saw_crash_attach = True
                    self.assertNotIn("preLaunchTask", cfg)
            self.assertTrue(saw_crash_attach, f"{subdir}/launch.json missing Crash Attach")
            compounds = data.get("compounds", [])
            self.assertGreaterEqual(
                len(compounds), 1, f"{subdir}/launch.json missing SMP compounds array"
            )
            config_names = {cfg["name"] for cfg in configs}
            for compound in compounds:
                comp_cfgs = compound.get("configurations", [])
                self.assertGreaterEqual(
                    len(comp_cfgs), 2, f"{subdir}/launch.json compound needs >= 2 cores"
                )
                for ref_name in comp_cfgs:
                    self.assertIn(
                        ref_name,
                        config_names,
                        f"{subdir}/launch.json compound references unknown config {ref_name!r}",
                    )

    def test_bsp_gdbinit_and_debug_cmm(self) -> None:
        for subdir, _svd_name, trap_syms in self.BSP_CASES:
            gdbinit = (REPO_ROOT / "bsp" / subdir / ".gdbinit").read_text(encoding="utf-8")
            regs_pos = gdbinit.index("define rustauto-regs")
            connect_pos = gdbinit.index("define rustauto-connect")
            helper_pos = gdbinit.index("def _rustauto_find_helper():")
            auto_connect_pos = gdbinit.index('gdb.execute("rustauto-connect")')
            self.assertLess(regs_pos, connect_pos)
            self.assertLess(connect_pos, helper_pos)
            self.assertLess(helper_pos, auto_connect_pos)
            self.assertIn("if $argc > 1", gdbinit)
            self.assertIn('set tcp connect-timeout 1', gdbinit)
            # Trusted locations must be checked before CWD/ELF upward walks.
            env_pos = gdbinit.index('("RUSTAUTO_PREFIX", "RUSTAUTO_TOOLCHAIN_DIR")')
            fd_pos = gdbinit.index('"/proc/self/fd"')
            which_pos = gdbinit.index('shutil.which(_tool)')
            cwd_pos = gdbinit.index("_add_walk(os.getcwd())")
            self.assertLess(env_pos, fd_pos)
            self.assertLess(fd_pos, which_pos)
            self.assertLess(which_pos, cwd_pos)
            for sym in trap_syms:
                self.assertIn(f"break {sym}", gdbinit)

            cmm = (REPO_ROOT / "bsp" / subdir / "debug.cmm").read_text(encoding="utf-8")
            _check_practice_balance(cmm)
            self.assertIn("ENTRY &elf &cpu &mode &cores", cmm)
            self.assertIn('&cores="1"', cmm)
            max_cores = 4 if subdir.startswith("rh850") else 6
            self.assertIn(f"IF &cores<1||&cores>{max_cores}", cmm)
            self.assertNotIn("SYStem.CONFIG.CORE", cmm)
            self.assertIn('&core_list="1."', cmm)
            self.assertIn('FORMAT.DECIMAL(0.,&core_idx)+"."', cmm)
            self.assertIn("CORE.ASSIGN", cmm)
            self.assertLess(cmm.index("CORE.ASSIGN"), cmm.index("SYStem.Up"))
            self.assertIn("PER.view", cmm)
            self.assertIn("Trace.List", cmm)
            for sym in trap_syms:
                self.assertIn(f"Break.Set {sym} /Program", cmm)

    def test_rust_gdb_wrapper_exports_rustauto_prefix(self) -> None:
        installer = (REPO_ROOT / "scripts" / "install-toolchain.sh").read_text(encoding="utf-8")
        match = re.search(
            r'cat > "\$\{PREFIX\}/bin/rust-gdb" <<\'EOF\'\n(.*?)\nEOF',
            installer,
            re.S,
        )
        self.assertIsNotNone(match, "missing rust-gdb wrapper heredoc in install-toolchain.sh")
        wrapper_src = match.group(1)
        self.assertIn("export RUSTAUTO_PREFIX", wrapper_src)

        with tempfile.TemporaryDirectory() as td:
            prefix = Path(td) / "rustauto-prefix"
            bin_dir = prefix / "bin"
            (prefix / "share" / "rustauto").mkdir(parents=True)
            bin_dir.mkdir(parents=True)

            wrapper = bin_dir / "rust-gdb"
            wrapper.write_text(wrapper_src + "\n", encoding="utf-8")
            wrapper.chmod(0o755)

            fake_gdb = bin_dir / "fake-gdb"
            fake_gdb.write_text(
                '#!/bin/sh\nprintf "RUSTAUTO_PREFIX=%s\\n" "$RUSTAUTO_PREFIX"\n',
                encoding="utf-8",
            )
            fake_gdb.chmod(0o755)

            env = {
                "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                "RUST_GDB": str(fake_gdb),
            }
            res = subprocess.run(
                [str(wrapper)],
                cwd="/tmp",
                env=env,
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertIn(f"RUSTAUTO_PREFIX={prefix}", res.stdout)


class TestGdbDecoders(unittest.TestCase):
    """Unit tests for TriCore CSA walking, TriCore traps, RH850 exceptions, and watchpoints."""

    def test_csa_addr_matches_hil_common(self) -> None:
        samples = [
            0x00000000,
            0x00470001,
            0x00170123,
            0x0057ABCD,
            0xFF7F0040,
        ]
        for pcxi in samples:
            self.assertEqual(
                rustauto_gdb.decode_csa_addr(pcxi),
                hil_common.decode_csa_addr(pcxi),
                f"mismatch for pcxi=0x{pcxi:08x}",
            )

    def test_walk_csa_chain_tc162_and_tc18(self) -> None:
        # Build a 2-frame chain: Upper @ 0x70000040 -> Lower @ 0x70000080 -> 0
        addr0 = 0x70000040  # PCXS=7, PCXO=1
        addr1 = 0x70000080  # PCXS=7, PCXO=2

        # TC1.6.2: UL is bit 22
        pcxi0_tc162 = (1 << 22) | (7 << 16) | 1
        pcxi1_tc162 = (0 << 22) | (7 << 16) | 2
        mem_tc162 = {
            addr0: struct.pack("<16I", pcxi1_tc162, 0x00000B80, 0x70010000, 0x80001234, *([0] * 12)),
            addr1: struct.pack("<16I", 0, 0x80005678, 0x11223344, 0, 0, 0, 0xDEADBEEF, *([0] * 9)),
        }
        frames_tc162 = rustauto_gdb.walk_csa_chain(
            lambda a, n: mem_tc162[a][:n], pcxi0_tc162, tc18=False
        )
        self.assertEqual(len(frames_tc162), 2)
        self.assertTrue(frames_tc162[0].is_upper)
        self.assertEqual(frames_tc162[0].addr, addr0)
        self.assertEqual(frames_tc162[0].return_addr, 0x80001234)
        self.assertEqual(frames_tc162[0].sp, 0x70010000)
        self.assertFalse(frames_tc162[1].is_upper)
        self.assertEqual(frames_tc162[1].addr, addr1)
        self.assertEqual(frames_tc162[1].return_addr, 0x80005678)

        # TC1.8: UL is bit 20
        pcxi0_tc18 = (1 << 20) | (7 << 16) | 1
        pcxi1_tc18 = (0 << 20) | (7 << 16) | 2
        mem_tc18 = {
            addr0: struct.pack("<16I", pcxi1_tc18, 0x00000B80, 0x70020000, 0x70100100, *([0] * 12)),
            addr1: struct.pack("<16I", 0, 0x70100200, 0, 0, 0, 0, 0, *([0] * 9)),
        }
        frames_tc18 = rustauto_gdb.walk_csa_chain(
            lambda a, n: mem_tc18[a][:n], pcxi0_tc18, tc18=True
        )
        self.assertEqual(len(frames_tc18), 2)
        self.assertTrue(frames_tc18[0].is_upper)
        self.assertFalse(frames_tc18[1].is_upper)
        self.assertEqual(frames_tc18[0].return_addr, 0x70100100)
        self.assertEqual(frames_tc18[1].return_addr, 0x70100200)

        # Cycle protection
        cyclic_mem = {
            addr0: struct.pack("<16I", pcxi0_tc18, *([0] * 15)),
        }
        cyclic_frames = rustauto_gdb.walk_csa_chain(
            lambda a, n: cyclic_mem[a][:n], pcxi0_tc18, tc18=True
        )
        self.assertEqual(len(cyclic_frames), 1)

    def test_decode_all_eight_tricore_trap_classes(self) -> None:
        expected_classes = [
            (0, 1, "MMU", "VAP"),
            (1, 3, "Internal Protection", "MPW"),
            (2, 4, "Instruction Errors", "ALN"),
            (3, 1, "Context Management", "FCD"),
            (4, 2, "System Bus and Peripheral Errors", "DSE"),
            (5, 1, "Assertion", "OVF"),
            (6, 7, "System Call", "SYSCALL (TIN 7)"),
            (7, 0, "Non-Maskable Interrupt", "NMI"),
        ]
        for trap_class, tin, expected_cls, expected_tin in expected_classes:
            cls_name, tin_name = rustauto_gdb.decode_tricore_trap(trap_class, tin)
            self.assertIn(expected_cls, cls_name)
            self.assertIn(expected_tin, tin_name)
            report = rustauto_gdb.format_tricore_trap_report(
                trap_class, tin, 0x80001040, 0x00000B80, 0x00470001
            )
            self.assertIn(expected_cls, report)
            self.assertIn("0x80001040", report)
            self.assertIn("0x00000b80", report)

    def test_decode_rh850_exceptions(self) -> None:
        cases = [
            (0x0010, "SYSERR"),
            (0x0027, "HVTRAP"),
            (0x0032, "FETRAP"),
            (0x0041, "TRAP0"),
            (0x0053, "TRAP1"),
            (0x0060, "RIE"),
            (0x0071, "FPE"),
            (0x0075, "FXE"),
            (0x0080, "UCPOP"),
            (0x0090, "MIP"),
            (0x0091, "MDP"),
            (0x00A0, "PIE"),
            (0x00C0, "MAE"),
            (0x00E0, "FENMI"),
            (0x00F2, "FEINT"),
            (0x1018, "EIINT"),
        ]
        for code, expected in cases:
            desc = rustauto_gdb.decode_rh850_exception(code)
            self.assertIn(expected, desc, f"code=0x{code:04x}: {desc}")
        report = rustauto_gdb.format_rh850_exception_report(
            0x0010, 0x0091, 0x00001200, 0x00002400, 0x00008020, 9
        )
        self.assertIn("SYSERR", report)
        self.assertIn("MDP", report)
        self.assertIn("0x00001200", report)
        self.assertIn("0x00002400", report)

    def test_decode_last_trap_and_exception_records(self) -> None:
        trap_raw = struct.pack(
            "<11I",
            4,            # trap_class (System Bus)
            2,            # tin (DSE)
            0x80001234,   # return_addr (a11)
            0x00470001,   # pcxi
            0x00000B80,   # psw
            0x00000008,   # dstr
            0xF003C000,   # deadd
            0x00000010,   # datr
            0x00000001,   # pstr
            0x80001200,   # piear
            0x00000002,   # core_id
        )
        trap = rustauto_gdb.decode_last_trap_record(trap_raw)
        self.assertEqual(trap["trap_class"], 4)
        self.assertEqual(trap["tin"], 2)
        self.assertEqual(trap["return_addr"], 0x80001234)
        self.assertEqual(trap["dstr"], 0x00000008)
        self.assertEqual(trap["deadd"], 0xF003C000)
        self.assertEqual(trap["datr"], 0x00000010)
        self.assertEqual(trap["pstr"], 0x00000001)
        self.assertEqual(trap["piear"], 0x80001200)
        self.assertEqual(trap["core_id"], 2)

        trap_report = rustauto_gdb.format_tricore_trap_report(
            trap["trap_class"],
            trap["tin"],
            trap["return_addr"],
            trap["psw"],
            trap["pcxi"],
            dstr=trap["dstr"],
            deadd=trap["deadd"],
            datr=trap["datr"],
            pstr=trap["pstr"],
            piear=trap["piear"],
            core_id=trap["core_id"],
        )
        for token in (
            "DSTR",
            "0x00000008",
            "DEADD",
            "0xf003c000",
            "DATR",
            "0x00000010",
            "PSTR",
            "PIEAR",
            "0x80001200",
            "CPU 2",
        ):
            self.assertIn(token, trap_report)

        with self.assertRaises(ValueError):
            rustauto_gdb.decode_last_trap_record(b"\x00" * 16)

        exc_raw = struct.pack(
            "<9I",
            9,            # vector_slot (MIP/MDP)
            0x0091,       # feic (MDP)
            0x0000,       # eiic
            0x00004100,   # fepc
            0x00000000,   # eipc
            0x000080A0,   # psw (NP=1)
            0xFE001234,   # mea
            0x00000005,   # mei
            0x00000001,   # peid
        )
        exc = rustauto_gdb.decode_last_exception_record(exc_raw)
        self.assertEqual(exc["vector_slot"], 9)
        self.assertEqual(exc["feic"], 0x0091)
        self.assertEqual(exc["fepc"], 0x00004100)
        self.assertEqual(exc["mea"], 0xFE001234)
        self.assertEqual(exc["mei"], 0x00000005)
        self.assertEqual(exc["peid"], 1)

        exc_report = rustauto_gdb.format_rh850_exception_report(
            exc["feic"],
            exc["eiic"],
            exc["fepc"],
            exc["eipc"],
            exc["psw"],
            exc["vector_slot"],
            mea=exc["mea"],
            mei=exc["mei"],
            peid=exc["peid"],
        )
        for token in ("MEA", "0xfe001234", "MEI", "0x00000005", "PE 1"):
            self.assertIn(token, exc_report)

        with self.assertRaises(ValueError):
            rustauto_gdb.decode_last_exception_record(b"\x00" * 8)

    def test_build_watchpoint_command(self) -> None:
        self.assertEqual(
            rustauto_gdb.build_watchpoint_command("g_counter", "write"),
            "watch g_counter",
        )
        self.assertEqual(
            rustauto_gdb.build_watchpoint_command("g_counter", "read"),
            "rwatch g_counter",
        )
        self.assertEqual(
            rustauto_gdb.build_watchpoint_command("0x70030000", "access"),
            "awatch *(unsigned int *)0x70030000",
        )
        with self.assertRaises(ValueError):
            rustauto_gdb.build_watchpoint_command("", "write")
        with self.assertRaises(ValueError):
            rustauto_gdb.build_watchpoint_command("g_counter", "invalid")

    def test_mock_gdb_command_registration_and_execution(self) -> None:
        registered: dict[str, object] = {}
        written: list[str] = []
        executed: list[str] = []

        addr0 = 0x70000040
        pcxi0 = (1 << 20) | (7 << 16) | 1
        csa_blob = struct.pack("<16I", 0, 0x00000B80, 0x70010000, 0x70100400, *([0] * 12))

        regs = {
            "$rustauto_tc18": 1,
            "$pcxi": pcxi0,
            "$d14": 4,
            "$d15": 2,
            "$a11": 0x70100400,
            "$psw": 0x00000B80,
            "$feic": 0x0010,
            "$eiic": 0x0091,
            "$fepc": 0xFE000100,
            "$eipc": 0xFE000200,
            "$r10": 9,
        }

        class FakeCommand:
            def __init__(self, name: str, _cmd_class: int) -> None:
                registered[name] = self

        class FakeInferior:
            def read_memory(self, addr: int, size: int) -> memoryview:
                if addr != addr0:
                    raise RuntimeError(f"unexpected read @ 0x{addr:08x}")
                return memoryview(csa_blob[:size])

        fake_gdb = types.ModuleType("gdb")
        fake_gdb.Command = FakeCommand
        fake_gdb.COMMAND_STACK = 1
        fake_gdb.COMMAND_STATUS = 2
        fake_gdb.COMMAND_BREAKPOINTS = 3
        fake_gdb.parse_and_eval = lambda expr: regs[expr]
        fake_gdb.selected_inferior = lambda: FakeInferior()
        fake_gdb.write = lambda msg: written.append(msg)

        def _fake_exec(cmd: str, to_string: bool = False) -> str:
            executed.append(cmd)
            if cmd.startswith("info symbol "):
                return "rust_main + 16 in section .text"
            return ""

        fake_gdb.execute = _fake_exec

        prev_gdb = sys.modules.get("gdb")
        sys.modules["gdb"] = fake_gdb
        try:
            spec = importlib.util.spec_from_file_location(
                "rustauto_gdb_mocked", BSP_COMMON_DIR / "rustauto_gdb.py"
            )
            assert spec is not None and spec.loader is not None
            mod = importlib.util.module_from_spec(spec)
            sys.modules[spec.name] = mod
            try:
                spec.loader.exec_module(mod)
            finally:
                sys.modules.pop(spec.name, None)
        finally:
            if prev_gdb is None:
                sys.modules.pop("gdb", None)
            else:
                sys.modules["gdb"] = prev_gdb

        self.assertEqual(
            set(registered.keys()),
            {"rustauto-csa", "rustauto-trap", "rustauto-exc", "rustauto-watch", "rustauto-svd"},
        )

        written.clear()
        registered["rustauto-csa"].invoke("", False)
        csa_out = "".join(written)
        self.assertIn("TC1.8", csa_out)
        self.assertIn("UPPER @ 0x70000040", csa_out)
        self.assertIn("rust_main + 16", csa_out)

        written.clear()
        registered["rustauto-trap"].invoke("", False)
        trap_out = "".join(written)
        self.assertIn("System Bus and Peripheral Errors", trap_out)
        self.assertIn("DSE", trap_out)

        written.clear()
        registered["rustauto-exc"].invoke("", False)
        exc_out = "".join(written)
        self.assertIn("SYSERR", exc_out)
        self.assertIn("MDP", exc_out)

        executed.clear()
        registered["rustauto-watch"].invoke("0x70030000 access", False)
        self.assertIn("awatch *(unsigned int *)0x70030000", executed)

        # Explicit arguments must NOT leak stale CSFR fields from _rustauto_last_trap/_exception.
        with mock.patch.object(
            mod,
            "_gdb_read_symbol_bytes",
            side_effect=lambda sym, sz: (
                struct.pack("<11I", 4, 2, 0x80001000, 0x00470001, 0, 0xDEAD, 0xBEEF, 1, 2, 3, 5)
                if sym == "_rustauto_last_trap"
                else struct.pack("<9I", 1, 0x10, 0x20, 0x100, 0x200, 0, 0xAAAA, 0xBBBB, 3)
            ),
        ):
            written.clear()
            registered["rustauto-trap"].invoke("1 2", False)
            explicit_trap = "".join(written)
            self.assertNotIn("DSTR", explicit_trap)
            self.assertNotIn("CORE_ID", explicit_trap)

            written.clear()
            registered["rustauto-exc"].invoke("0x0010 0x0020", False)
            explicit_exc = "".join(written)
            self.assertNotIn("MEA", explicit_exc)
            self.assertNotIn("PEID", explicit_exc)

    def test_rust_gdb_etc_discovery_priority_and_fallback(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix_a = root / "prefix_a"
            prefix_b = root / "prefix_b"
            installed_prefix = root / "installed"
            for p in (prefix_a, prefix_b, installed_prefix):
                etc = p / "lib" / "rustlib" / "etc"
                etc.mkdir(parents=True, exist_ok=True)
                (etc / "gdb_lookup.py").write_text("# mock lookup\n", encoding="utf-8")

            installed_script = (
                installed_prefix / "share" / "rustauto" / "bsp" / "common" / "rustauto_gdb.py"
            )
            installed_script.parent.mkdir(parents=True, exist_ok=True)
            installed_script.write_text("# helper\n", encoding="utf-8")

            # Priority 1: RUSTAUTO_PREFIX
            self.assertEqual(
                rustauto_gdb.resolve_rust_gdb_etc_dir(
                    script_path=installed_script,
                    env={
                        "RUSTAUTO_PREFIX": str(prefix_a),
                        "RUSTAUTO_TOOLCHAIN_DIR": str(prefix_b),
                    },
                ),
                str(prefix_a / "lib" / "rustlib" / "etc"),
            )
            # Priority 2: RUSTAUTO_TOOLCHAIN_DIR
            self.assertEqual(
                rustauto_gdb.resolve_rust_gdb_etc_dir(
                    script_path=installed_script,
                    env={"RUSTAUTO_TOOLCHAIN_DIR": str(prefix_b)},
                ),
                str(prefix_b / "lib" / "rustlib" / "etc"),
            )
            # Priority 3: installed script layout
            self.assertEqual(
                rustauto_gdb.resolve_rust_gdb_etc_dir(
                    script_path=installed_script,
                    env={},
                ),
                str(installed_prefix / "lib" / "rustlib" / "etc"),
            )
            # Missing etc directory returns None cleanly
            isolated_script = root / "standalone" / "bsp" / "common" / "rustauto_gdb.py"
            isolated_script.parent.mkdir(parents=True, exist_ok=True)
            isolated_script.write_text("# helper\n", encoding="utf-8")
            self.assertIsNone(
                rustauto_gdb.resolve_rust_gdb_etc_dir(
                    script_path=isolated_script,
                    env={},
                )
            )

    def test_mock_gdb_pretty_printer_registration_fallback_and_idempotency(self) -> None:
        class FakeRegexpCollection:
            def __init__(self, name: str) -> None:
                self.name = name
                self.subprinters: list[tuple[str, re.Pattern[str], object]] = []

            def add_printer(self, name: str, regexp: str, factory: object) -> None:
                self.subprinters.append((name, re.compile(regexp), factory))

            def __call__(self, val: object) -> object | None:
                tag = getattr(getattr(val, "type", None), "tag", "")
                for _, pattern, factory in self.subprinters:
                    if pattern.search(tag):
                        return factory(val)
                return None

        registered_printers: dict[str, object] = {}

        def _fake_register_pp(_objfile: object, printer: object, replace: bool = False) -> None:
            name = getattr(printer, "name", "")
            if name in registered_printers and not replace:
                raise RuntimeError(f"duplicate pretty-printer: {name}")
            registered_printers[name] = printer

        fake_printing = types.ModuleType("gdb.printing")
        fake_printing.RegexpCollectionPrettyPrinter = FakeRegexpCollection
        fake_printing.register_pretty_printer = _fake_register_pp

        class FakeCommand:
            def __init__(self, name: str, _cmd_class: int) -> None:
                registered_cmds[name] = self

        registered_cmds: dict[str, object] = {}
        written: list[str] = []

        fake_gdb = types.ModuleType("gdb")
        fake_gdb.Command = FakeCommand
        fake_gdb.COMMAND_STACK = 1
        fake_gdb.COMMAND_STATUS = 2
        fake_gdb.COMMAND_BREAKPOINTS = 3
        fake_gdb.printing = fake_printing
        fake_gdb.write = lambda msg: written.append(msg)

        def _exec_helper(env_overrides: dict[str, str], with_printing: bool = True) -> types.ModuleType:
            registered_cmds.clear()
            written.clear()
            if with_printing:
                fake_gdb.printing = fake_printing
            elif hasattr(fake_gdb, "printing"):
                delattr(fake_gdb, "printing")

            prev_gdb = sys.modules.get("gdb")
            prev_printing = sys.modules.get("gdb.printing")
            prev_lookup = sys.modules.get("gdb_lookup")
            sys.modules["gdb"] = fake_gdb
            if with_printing:
                sys.modules["gdb.printing"] = fake_printing
            else:
                sys.modules.pop("gdb.printing", None)
            sys.modules.pop("gdb_lookup", None)
            try:
                with mock.patch.dict(os.environ, env_overrides, clear=True):
                    spec = importlib.util.spec_from_file_location(
                        "rustauto_gdb_pp_mocked", BSP_COMMON_DIR / "rustauto_gdb.py"
                    )
                    assert spec is not None and spec.loader is not None
                    mod = importlib.util.module_from_spec(spec)
                    sys.modules[spec.name] = mod
                    try:
                        spec.loader.exec_module(mod)
                    finally:
                        sys.modules.pop(spec.name, None)
                    return mod
            finally:
                if prev_gdb is None:
                    sys.modules.pop("gdb", None)
                else:
                    sys.modules["gdb"] = prev_gdb
                if prev_printing is None:
                    sys.modules.pop("gdb.printing", None)
                else:
                    sys.modules["gdb.printing"] = prev_printing
                if prev_lookup is None:
                    sys.modules.pop("gdb_lookup", None)
                else:
                    sys.modules["gdb_lookup"] = prev_lookup

        with tempfile.TemporaryDirectory() as td:
            prefix = Path(td) / "toolchain"
            etc_dir = prefix / "lib" / "rustlib" / "etc"
            etc_dir.mkdir(parents=True, exist_ok=True)
            (etc_dir / "gdb_lookup.py").write_text(
                "class _RustPrinter:\n"
                "    name = 'rust'\n"
                "printer = _RustPrinter()\n",
                encoding="utf-8",
            )

            # 1. Both Rust and C++17 printers register cleanly when lib/rustlib/etc exists.
            orig_sys_path = list(sys.path)
            try:
                _exec_helper({"RUSTAUTO_PREFIX": str(prefix)}, with_printing=True)
                self.assertEqual(
                    set(registered_cmds.keys()),
                    {
                        "rustauto-csa",
                        "rustauto-trap",
                        "rustauto-exc",
                        "rustauto-watch",
                        "rustauto-svd",
                    },
                )
                self.assertEqual(set(registered_printers.keys()), {"rust", "rustauto-cxx"})
                banner = "".join(written)
                self.assertIn("pretty-printers: rust, rustauto-cxx", banner)
                self.assertNotIn("WARNING:", banner)

                # 2. Duplicate sourcing replaces cleanly without errors or duplicates.
                _exec_helper({"RUSTAUTO_PREFIX": str(prefix)}, with_printing=True)
                self.assertEqual(set(registered_printers.keys()), {"rust", "rustauto-cxx"})
            finally:
                sys.path[:] = orig_sys_path

            # 3. Missing lib/rustlib/etc emits a single warning, keeps rustauto-cxx + commands.
            registered_printers.clear()
            _exec_helper({"RUSTAUTO_PREFIX": str(Path(td) / "missing")}, with_printing=True)
            self.assertEqual(set(registered_printers.keys()), {"rustauto-cxx"})
            self.assertEqual(
                set(registered_cmds.keys()),
                {
                    "rustauto-csa",
                    "rustauto-trap",
                    "rustauto-exc",
                    "rustauto-watch",
                    "rustauto-svd",
                },
            )
            missing_out = "".join(written)
            self.assertEqual(missing_out.count("WARNING:"), 1)
            self.assertIn("pretty-printers: rustauto-cxx", missing_out)

            # 4. Missing gdb.printing emits a single warning and keeps all 5 commands.
            registered_printers.clear()
            _exec_helper({}, with_printing=False)
            self.assertEqual(registered_printers, {})
            self.assertEqual(
                set(registered_cmds.keys()),
                {
                    "rustauto-csa",
                    "rustauto-trap",
                    "rustauto-exc",
                    "rustauto-watch",
                    "rustauto-svd",
                },
            )
            no_pp_out = "".join(written)
            self.assertEqual(no_pp_out.count("WARNING:"), 1)
            self.assertIn("pretty-printers: none", no_pp_out)

    def test_cxx17_pretty_printers_on_mock_gdb_values(self) -> None:
        class MockPtr:
            def __init__(self, addr: int, items: list[object] | None = None, text: str = "") -> None:
                self._addr = addr
                self._items = items or []
                self._text = text

            def __int__(self) -> int:
                return self._addr

            def __getitem__(self, idx: int) -> object:
                return self._items[idx]

            def string(self, length: int | None = None) -> str:
                return self._text if length is None else self._text[:length]

        class MockAddress:
            def __init__(self, addr: int, target_val: object | None = None) -> None:
                self._addr = addr
                self._target_val = target_val

            def __int__(self) -> int:
                return self._addr

            def cast(self, _ptr_type: object) -> MockAddress:
                return self

            def dereference(self) -> object:
                return self._target_val

        class MockField:
            def __init__(self, addr: int, target_val: object | None = None) -> None:
                self.address = MockAddress(addr, target_val)

        class MockType:
            def __init__(self, tag: str, elem_type: object | None = None) -> None:
                self.tag = tag
                self._elem_type = elem_type

            def pointer(self) -> MockType:
                return MockType(f"{self.tag} *")

            def template_argument(self, idx: int) -> object:
                if idx != 0 or self._elem_type is None:
                    raise RuntimeError("no template argument")
                return self._elem_type

        class MockValue:
            def __init__(self, fields: dict[str, object], tag: str = "", elem_type: object | None = None) -> None:
                self._fields = fields
                self.type = MockType(tag, elem_type)

            def __getitem__(self, key: str) -> object:
                return self._fields[key]

        # std::vector: normal, clamped large size, and corrupted/null cases
        vec_val = MockValue(
            {"data_": MockPtr(0x70001000, [10, 20, 30]), "size_": 3, "cap_": 4},
            tag="std::vector<int>",
        )
        vec_pp = rustauto_gdb.RustAutoStdVectorPrinter(vec_val)
        self.assertEqual(vec_pp.display_hint(), "array")
        self.assertEqual(vec_pp.to_string(), "std::vector of length 3, capacity 4")
        self.assertEqual(list(vec_pp.children()), [("[0]", 10), ("[1]", 20), ("[2]", 30)])

        big_items = list(range(100))
        big_vec = MockValue(
            {"data_": MockPtr(0x70002000, big_items), "size_": 100, "cap_": 128},
            tag="std::vector<int>",
        )
        big_children = list(rustauto_gdb.RustAutoStdVectorPrinter(big_vec).children())
        self.assertEqual(len(big_children), rustauto_gdb.MAX_PRETTY_PRINT_ELEMENTS + 1)
        self.assertEqual(big_children[-1][0], "...")
        self.assertIn("36 more elements truncated", big_children[-1][1])

        corrupt_vec = MockValue(
            {"data_": MockPtr(0x0, []), "size_": 500000, "cap_": 4},
            tag="std::vector<int>",
        )
        corrupt_pp = rustauto_gdb.RustAutoStdVectorPrinter(corrupt_vec)
        self.assertIn("invalid/uninitialized", corrupt_pp.to_string())
        self.assertEqual(list(corrupt_pp.children()), [])

        # std::basic_string: SSO, heap, clamped long string, and corrupted heap
        sso_addr = 0x70003010
        sso_str = MockValue(
            {
                "data_": MockPtr(sso_addr, text="tricore"),
                "size_": 7,
                "sso_": MockField(sso_addr),
                "cap_": 0,
            },
            tag="std::basic_string<char>",
        )
        sso_pp = rustauto_gdb.RustAutoStdStringPrinter(sso_str)
        self.assertEqual(sso_pp.display_hint(), "string")
        self.assertEqual(sso_pp.to_string(), "tricore")

        heap_str = MockValue(
            {
                "data_": MockPtr(0x70004000, text="rustauto-long-heap-string"),
                "size_": 25,
                "sso_": MockField(0x70003020),
                "cap_": 32,
            },
            tag="std::basic_string<char>",
        )
        self.assertEqual(
            rustauto_gdb.RustAutoStdStringPrinter(heap_str).to_string(),
            "rustauto-long-heap-string",
        )

        huge_text = "A" * (rustauto_gdb.MAX_PRETTY_PRINT_STRING_LEN + 20)
        long_str = MockValue(
            {
                "data_": MockPtr(0x70005000, text=huge_text),
                "size_": len(huge_text),
                "sso_": MockField(0x70003030),
                "cap_": len(huge_text),
            },
            tag="std::basic_string<char>",
        )
        long_preview = rustauto_gdb.RustAutoStdStringPrinter(long_str).to_string()
        self.assertIn("20 more chars truncated", long_preview)

        corrupt_str = MockValue(
            {
                "data_": MockPtr(0x70006000, text="bad"),
                "size_": 999999,
                "sso_": MockField(0x70003040),
                "cap_": 16,
            },
            tag="std::basic_string<char>",
        )
        self.assertIn(
            "uninitialized std::basic_string",
            rustauto_gdb.RustAutoStdStringPrinter(corrupt_str).to_string(),
        )

        # std::span: normal, null/corrupt, and clamped large length
        span_val = MockValue(
            {"ptr_": MockPtr(0x70007000, [0xAA, 0xBB]), "len_": 2},
            tag="std::span<unsigned char, 18446744073709551615>",
        )
        span_pp = rustauto_gdb.RustAutoStdSpanPrinter(span_val)
        self.assertEqual(span_pp.display_hint(), "array")
        self.assertEqual(span_pp.to_string(), "std::span of length 2")
        self.assertEqual(list(span_pp.children()), [("[0]", 0xAA), ("[1]", 0xBB)])

        null_span = MockValue(
            {"ptr_": MockPtr(0, []), "len_": 12},
            tag="std::span<int>",
        )
        self.assertIn(
            "invalid/uninitialized",
            rustauto_gdb.RustAutoStdSpanPrinter(null_span).to_string(),
        )
        self.assertEqual(list(rustauto_gdb.RustAutoStdSpanPrinter(null_span).children()), [])

        # std::optional: disengaged, engaged, and fallback without template_argument
        opt_none = MockValue(
            {"engaged": False, "storage": MockField(0x70008000, None)},
            tag="std::optional<int>",
            elem_type=MockType("int"),
        )
        self.assertEqual(rustauto_gdb.RustAutoStdOptionalPrinter(opt_none).to_string(), "std::nullopt")

        opt_some = MockValue(
            {"engaged": True, "storage": MockField(0x70008008, 42)},
            tag="std::optional<int>",
            elem_type=MockType("int"),
        )
        self.assertEqual(
            rustauto_gdb.RustAutoStdOptionalPrinter(opt_some).to_string(),
            "std::optional = 42",
        )

        opt_fallback = MockValue(
            {"engaged": True, "storage": MockField(0x70008010, None)},
            tag="std::optional<int>",
            elem_type=None,
        )
        self.assertEqual(
            rustauto_gdb.RustAutoStdOptionalPrinter(opt_fallback).to_string(),
            "std::optional (engaged)",
        )


class TestSvdParserAndViewer(unittest.TestCase):
    """Unit and mock-GDB tests for CMSIS-SVD parsing, bitfield decoding, and rustauto-svd."""

    def test_parse_all_bundled_svd_files(self) -> None:
        expectations = (
            ("bsp/tricore-tc3xx/tricore-tc3xx.svd", "TRICORE_TC3XX", 5, 24, 73),
            ("bsp/tricore-tc4xx/tricore-tc4xx.svd", "TRICORE_TC4XX", 5, 15, 47),
            ("bsp/rh850-u2x/rh850-u2x.svd", "RH850_U2X", 5, 24, 48),
        )
        for rel_path, expected_name, exp_periphs, exp_regs, exp_fields in expectations:
            device = rustauto_gdb.parse_svd_file(REPO_ROOT / rel_path)
            self.assertEqual(device.name, expected_name)
            self.assertEqual(device.endian, "little")
            self.assertEqual(device.width, 32)
            self.assertEqual(len(device.peripherals), exp_periphs)
            total_regs = sum(len(p.registers) for p in device.peripherals)
            total_fields = sum(len(r.fields) for p in device.peripherals for r in p.registers)
            self.assertEqual(total_regs, exp_regs)
            self.assertEqual(total_fields, exp_fields)

        # Verify RH850 non-32-bit register sizes (8-bit and 16-bit) are preserved.
        rh_device = rustauto_gdb.parse_svd_file(REPO_ROOT / "bsp/rh850-u2x/rh850-u2x.svd")
        sizes = {r.size for p in rh_device.peripherals for r in p.registers}
        self.assertEqual(sizes, {8, 16, 32})
        wdta0 = rh_device.find_peripheral("wdta0")
        self.assertIsNotNone(wdta0)
        assert wdta0 is not None
        wdte = wdta0.find_register("WDTE")
        self.assertIsNotNone(wdte)
        assert wdte is not None
        self.assertEqual(wdte.size, 8)
        self.assertEqual(wdte.byte_size, 1)

    def test_bitfield_extraction_unpacking_and_formatting(self) -> None:
        device = rustauto_gdb.parse_svd_file(REPO_ROOT / "bsp/tricore-tc3xx/tricore-tc3xx.svd")
        scu = device.find_peripheral("SCU")
        assert scu is not None
        osccon = scu.find_register("OSCCON")
        assert osccon is not None

        # PLLLV (bit 1) = 1, MODE (bits [6:5]) = 0b10 (2), PLLHV (bit 8) = 1
        raw_val = (1 << 1) | (2 << 5) | (1 << 8)
        unpacked = rustauto_gdb.unpack_svd_register_value(
            struct.pack("<I", raw_val), osccon.size, endian=device.endian
        )
        self.assertEqual(unpacked, raw_val)
        fields_by_name = {f.name: f for f in osccon.fields}
        self.assertEqual(rustauto_gdb.extract_svd_field_value(unpacked, fields_by_name["PLLLV"]), 1)
        self.assertEqual(rustauto_gdb.extract_svd_field_value(unpacked, fields_by_name["MODE"]), 2)
        self.assertEqual(rustauto_gdb.extract_svd_field_value(unpacked, fields_by_name["PLLHV"]), 1)

        formatted = rustauto_gdb.format_svd_register_value(scu, osccon, unpacked)
        self.assertIn("SCU.OSCCON @ 0xf0036010", formatted)
        self.assertIn("0x00000142", formatted)
        self.assertIn("[6:5]", formatted)
        self.assertIn("MODE", formatted)
        self.assertIn("0x2 (2)", formatted)

        # 8-bit and 16-bit unpacking (little and big endian)
        self.assertEqual(rustauto_gdb.unpack_svd_register_value(b"\xac", 8), 0xAC)
        self.assertEqual(
            rustauto_gdb.unpack_svd_register_value(b"\x34\x12", 16, endian="little"), 0x1234
        )
        self.assertEqual(
            rustauto_gdb.unpack_svd_register_value(b"\x12\x34", 16, endian="big"), 0x1234
        )
        with self.assertRaises(ValueError):
            rustauto_gdb.unpack_svd_register_value(b"\x01\x02", 32)

        # Peripheral list and error diagnostic formatting
        plist = rustauto_gdb.format_svd_peripheral_list(device)
        self.assertIn("TRICORE_TC3XX", plist)
        self.assertIn("SCU", plist)
        err_line = rustauto_gdb.format_svd_register_value(
            scu, osccon, None, error="Cannot access memory at address 0xf0036010"
        )
        self.assertIn("<unreadable: Cannot access memory at address 0xf0036010>", err_line)

    def test_svd_path_resolution_and_arch_detection(self) -> None:
        self.assertEqual(
            rustauto_gdb.detect_svd_target_from_arch("tricore:tc162", tc18=False),
            "tricore-tc3xx",
        )
        self.assertEqual(
            rustauto_gdb.detect_svd_target_from_arch("tricore", tc18=True),
            "tricore-tc4xx",
        )
        self.assertEqual(
            rustauto_gdb.detect_svd_target_from_arch("rh850:g4mh", tc18=None),
            "rh850-u2x",
        )
        self.assertEqual(
            rustauto_gdb.detect_svd_target_from_arch("v850e3v5", tc18=None),
            "rh850-u2x",
        )
        self.assertIsNone(rustauto_gdb.detect_svd_target_from_arch("i386:x86-64", tc18=None))

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            custom_svd = root / "custom.svd"
            custom_svd.write_text("<device><name>CUSTOM</name></device>\n", encoding="utf-8")

            prefix_a = root / "prefix_a"
            prefix_b = root / "prefix_b"
            installed_prefix = root / "installed"
            for p in (prefix_a, prefix_b, installed_prefix):
                svd_file = p / "share" / "rustauto" / "bsp" / "tricore-tc4xx" / "tricore-tc4xx.svd"
                svd_file.parent.mkdir(parents=True, exist_ok=True)
                svd_file.write_text("<device><name>TC4</name></device>\n", encoding="utf-8")

            installed_script = (
                installed_prefix / "share" / "rustauto" / "bsp" / "common" / "rustauto_gdb.py"
            )
            installed_script.parent.mkdir(parents=True, exist_ok=True)
            installed_script.write_text("# helper\n", encoding="utf-8")

            # Explicit RUSTAUTO_SVD_FILE when target is None
            self.assertEqual(
                rustauto_gdb.resolve_svd_path(
                    None, env={"RUSTAUTO_SVD_FILE": str(custom_svd)}
                ),
                str(custom_svd),
            )
            # Priority 1: RUSTAUTO_PREFIX
            self.assertEqual(
                rustauto_gdb.resolve_svd_path(
                    "tc4xx",
                    script_path=installed_script,
                    env={
                        "RUSTAUTO_PREFIX": str(prefix_a),
                        "RUSTAUTO_TOOLCHAIN_DIR": str(prefix_b),
                    },
                ),
                str(prefix_a / "share" / "rustauto" / "bsp" / "tricore-tc4xx" / "tricore-tc4xx.svd"),
            )
            # Priority 2: RUSTAUTO_TOOLCHAIN_DIR
            self.assertEqual(
                rustauto_gdb.resolve_svd_path(
                    "tc18",
                    script_path=installed_script,
                    env={"RUSTAUTO_TOOLCHAIN_DIR": str(prefix_b)},
                ),
                str(prefix_b / "share" / "rustauto" / "bsp" / "tricore-tc4xx" / "tricore-tc4xx.svd"),
            )
            # Priority 3: installed script layout
            self.assertEqual(
                rustauto_gdb.resolve_svd_path(
                    "tricore-tc4xx", script_path=installed_script, env={}
                ),
                str(
                    installed_prefix
                    / "share"
                    / "rustauto"
                    / "bsp"
                    / "tricore-tc4xx"
                    / "tricore-tc4xx.svd"
                ),
            )
            # Unknown target returns None
            self.assertIsNone(
                rustauto_gdb.resolve_svd_path("unknown-mcu", script_path=installed_script, env={})
            )

    def test_parse_svd_error_handling_and_extensions(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            with self.assertRaises(FileNotFoundError):
                rustauto_gdb.parse_svd_file(tmp / "does-not-exist.svd")

            bad_xml = tmp / "bad.svd"
            bad_xml.write_text("<device><name>BROKEN", encoding="utf-8")
            with self.assertRaises(ValueError):
                rustauto_gdb.parse_svd_file(bad_xml)

            wrong_root = tmp / "wrong_root.svd"
            wrong_root.write_text("<notdevice><name>X</name></notdevice>", encoding="utf-8")
            with self.assertRaises(ValueError):
                rustauto_gdb.parse_svd_file(wrong_root)

            # Custom SVD with bitRange, lsb/msb, enumeratedValues, and derivedFrom
            custom_svd = tmp / "custom.svd"
            custom_svd.write_text(
                """<?xml version="1.0" encoding="utf-8"?>
<device schemaVersion="1.3">
  <name>CUSTOM_ECU</name>
  <width>32</width>
  <peripherals>
    <peripheral>
      <name>TIM0</name>
      <baseAddress>0x40000000</baseAddress>
      <registers>
        <register>
          <name>CTRL</name>
          <addressOffset>0x0</addressOffset>
          <size>16</size>
          <fields>
            <field>
              <name>EN</name>
              <bitRange>[0:0]</bitRange>
              <enumeratedValues>
                <enumeratedValue><name>DISABLED</name><value>0</value></enumeratedValue>
                <enumeratedValue><name>ENABLED</name><value>1</value></enumeratedValue>
              </enumeratedValues>
            </field>
            <field>
              <name>PRESC</name>
              <lsb>4</lsb>
              <msb>7</msb>
            </field>
          </fields>
        </register>
      </registers>
    </peripheral>
    <peripheral derivedFrom="TIM0">
      <name>TIM1</name>
      <baseAddress>0x40001000</baseAddress>
    </peripheral>
  </peripherals>
</device>
""",
                encoding="utf-8",
            )
            dev = rustauto_gdb.parse_svd_file(custom_svd)
            tim1 = dev.find_peripheral("TIM1")
            self.assertIsNotNone(tim1)
            assert tim1 is not None
            self.assertEqual(tim1.base_address, 0x40001000)
            ctrl = tim1.find_register("CTRL")
            self.assertIsNotNone(ctrl)
            assert ctrl is not None
            self.assertEqual(ctrl.size, 16)
            out = rustauto_gdb.format_svd_register_value(tim1, ctrl, 0x00A1)
            self.assertIn("TIM1.CTRL @ 0x40001000 = 0x00a1", out)
            self.assertIn("ENABLED", out)
            self.assertIn("PRESC", out)
            self.assertIn("0xa (10)", out)

    def test_mock_gdb_rustauto_svd_command_execution(self) -> None:
        def _load_with_mock_gdb(
            *,
            regs: dict[str, int],
            mem: dict[int, bytes],
            arch_name: str,
            env_overrides: dict[str, str],
        ) -> tuple[dict[str, object], list[str], list[tuple[int, int]]]:
            registered: dict[str, object] = {}
            written: list[str] = []
            read_log: list[tuple[int, int]] = []

            class FakeCommand:
                def __init__(self, name: str, _cmd_class: int) -> None:
                    registered[name] = self

            class FakeArch:
                def name(self) -> str:
                    return arch_name

            class FakeInferior:
                def architecture(self) -> FakeArch:
                    return FakeArch()

                def read_memory(self, addr: int, size: int) -> memoryview:
                    read_log.append((addr, size))
                    if addr not in mem:
                        raise RuntimeError(f"Cannot access memory at 0x{addr:08x}")
                    return memoryview(mem[addr][:size])

            fake_gdb = types.ModuleType("gdb")
            fake_gdb.Command = FakeCommand
            fake_gdb.COMMAND_STACK = 1
            fake_gdb.COMMAND_STATUS = 2
            fake_gdb.COMMAND_BREAKPOINTS = 3
            fake_gdb.COMMAND_DATA = 4
            fake_gdb.parse_and_eval = lambda expr: regs[expr]
            fake_gdb.selected_inferior = lambda: FakeInferior()
            fake_gdb.write = lambda msg: written.append(msg)
            fake_gdb.execute = lambda cmd, to_string=False: ""

            prev_gdb = sys.modules.get("gdb")
            sys.modules["gdb"] = fake_gdb
            try:
                with mock.patch.dict(os.environ, env_overrides, clear=True):
                    spec = importlib.util.spec_from_file_location(
                        "rustauto_gdb_svd_mocked", BSP_COMMON_DIR / "rustauto_gdb.py"
                    )
                    assert spec is not None and spec.loader is not None
                    mod = importlib.util.module_from_spec(spec)
                    sys.modules[spec.name] = mod
                    try:
                        spec.loader.exec_module(mod)
                    finally:
                        sys.modules.pop(spec.name, None)
            finally:
                if prev_gdb is None:
                    sys.modules.pop("gdb", None)
                else:
                    sys.modules["gdb"] = prev_gdb
            return registered, written, read_log

        # 1. Auto-select TC4xx via $rustauto_tc18 = 1, read peripheral with partial unreadable MMIO
        tc4_mem = {
            0xF0032000: struct.pack("<I", 0x00000001),  # WDT.WTU_PROTSE
            0xF0032020: struct.pack("<I", 0x00000008),  # WDT.WTU_WDTCPU0_CON0
        }
        registered, written, read_log = _load_with_mock_gdb(
            regs={"$rustauto_tc18": 1},
            mem=tc4_mem,
            arch_name="tricore",
            env_overrides={},
        )
        svd_cmd = registered["rustauto-svd"]

        with mock.patch.dict(os.environ, {}, clear=True):
            written.clear()
            svd_cmd.invoke("", False)
            list_out = "".join(written)
            self.assertIn("TRICORE_TC4XX", list_out)
            self.assertIn("CPU0_PROT", list_out)

            written.clear()
            svd_cmd.invoke("info", False)
            self.assertIn("Device      : TRICORE_TC4XX", "".join(written))

            # Full peripheral dump: WTU_PROTSE and WTU_WDTCPU0_CON0 succeed, others fail gracefully
            written.clear()
            svd_cmd.invoke("WDT", False)
            wdt_out = "".join(written)
            self.assertIn("WDT.WTU_PROTSE @ 0xf0032000 = 0x00000001", wdt_out)
            self.assertIn("WDT.WTU_WDTCPU0_CON0 @ 0xf0032020 = 0x00000008", wdt_out)
            self.assertIn("<unreadable: Cannot access memory", wdt_out)

            # Single register via PERIPH.REG (case-insensitive)
            written.clear()
            svd_cmd.invoke("wdt.wtu_wdtcpu0_con0", False)
            reg_out = "".join(written)
            self.assertIn("WDT.WTU_WDTCPU0_CON0 @ 0xf0032020 = 0x00000008", reg_out)

            # Unknown peripheral and unknown register diagnostics
            written.clear()
            svd_cmd.invoke("NO_SUCH_PERIPH", False)
            self.assertIn("ERROR: unknown peripheral 'NO_SUCH_PERIPH'", "".join(written))

            written.clear()
            svd_cmd.invoke("WDT.NO_SUCH_REG", False)
            self.assertIn("ERROR: unknown register 'NO_SUCH_REG'", "".join(written))

            # Invalid custom SVD load reports error without dropping active device
            written.clear()
            svd_cmd.invoke("load /nonexistent/path/bad.svd", False)
            self.assertIn("ERROR: failed to load SVD", "".join(written))

            # Load RH850 SVD explicitly and verify 8-bit and 16-bit MMIO read sizes
            rh_svd_path = REPO_ROOT / "bsp" / "rh850-u2x" / "rh850-u2x.svd"
            written.clear()
            svd_cmd.invoke(f"load {rh_svd_path}", False)
            self.assertIn("Loaded RH850_U2X", "".join(written))

        # 2. Auto-select RH850 via architecture metadata and verify 8-bit / 16-bit read_memory sizes
        rh_dev = rustauto_gdb.parse_svd_file(REPO_ROOT / "bsp/rh850-u2x/rh850-u2x.svd")
        wdta0 = rh_dev.find_peripheral("WDTA0")
        assert wdta0 is not None
        wdte = wdta0.find_register("WDTE")
        assert wdte is not None
        wdte_addr = wdta0.base_address + wdte.address_offset

        port0 = rh_dev.find_peripheral("PORT0")
        assert port0 is not None
        reg16 = next(r for r in port0.registers if r.size == 16)
        reg16_addr = port0.base_address + reg16.address_offset

        rh_registered, rh_written, rh_read_log = _load_with_mock_gdb(
            regs={},
            mem={wdte_addr: b"\xac", reg16_addr: struct.pack("<H", 0xA55A)},
            arch_name="rh850:g4mh",
            env_overrides={},
        )
        rh_svd_cmd = rh_registered["rustauto-svd"]
        with mock.patch.dict(os.environ, {}, clear=True):
            rh_written.clear()
            rh_read_log.clear()
            rh_svd_cmd.invoke("WDTA0 WDTE", False)
            out8 = "".join(rh_written)
            self.assertIn("0xac (8-bit", out8)
            self.assertEqual(rh_read_log, [(wdte_addr, 1)])

            rh_written.clear()
            rh_read_log.clear()
            rh_svd_cmd.invoke(f"PORT0.{reg16.name}", False)
            out16 = "".join(rh_written)
            self.assertIn("0xa55a (16-bit", out16)
            self.assertEqual(rh_read_log, [(reg16_addr, 2)])

        # 3. Auto-select via RUSTAUTO_SVD_FILE env var
        tc3_svd_path = str(REPO_ROOT / "bsp" / "tricore-tc3xx" / "tricore-tc3xx.svd")
        env_registered, env_written, _ = _load_with_mock_gdb(
            regs={},
            mem={},
            arch_name="unknown",
            env_overrides={"RUSTAUTO_SVD_FILE": tc3_svd_path},
        )
        with mock.patch.dict(os.environ, {"RUSTAUTO_SVD_FILE": tc3_svd_path}, clear=True):
            env_written.clear()
            env_registered["rustauto-svd"].invoke("list", False)
            self.assertIn("TRICORE_TC3XX", "".join(env_written))


def _find_gdb_binary() -> str | None:
    for candidate in ("gdb-multiarch", "gdb"):
        found = shutil.which(candidate)
        if found:
            return found
    return None


def _rsp_packet(payload: str) -> bytes:
    cksum = sum(payload.encode("ascii")) & 0xFF
    return f"${payload}#{cksum:02x}".encode("ascii")


class _MockGdbRspServer:
    """Minimal single-client TCP GDB RSP stub for testing rustauto-connect."""

    def __init__(self) -> None:
        self._sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self._sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self._sock.bind(("127.0.0.1", 0))
        self.port = self._sock.getsockname()[1]
        self._sock.listen(2)
        self._sock.settimeout(5.0)
        self.connected = False
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._serve, daemon=True)

    def start(self) -> None:
        self._thread.start()

    def stop(self) -> None:
        self._stop.set()
        try:
            self._sock.close()
        except OSError:
            pass
        self._thread.join(timeout=2.0)

    def _serve(self) -> None:
        try:
            conn, _ = self._sock.accept()
        except OSError:
            return
        self.connected = True
        with conn:
            conn.settimeout(2.0)
            buf = b""
            while not self._stop.is_set():
                try:
                    chunk = conn.recv(4096)
                except OSError:
                    break
                if not chunk:
                    break
                buf += chunk
                while b"$" in buf:
                    start = buf.index(b"$")
                    end = buf.find(b"#", start)
                    if end == -1 or end + 2 >= len(buf):
                        break
                    cmd = buf[start + 1 : end].decode("ascii", errors="replace")
                    buf = buf[end + 3 :]
                    conn.sendall(b"+")
                    if cmd == "?":
                        conn.sendall(_rsp_packet("S05"))
                    elif cmd.startswith("Hg") or cmd.startswith("Hc") or cmd == "D":
                        conn.sendall(_rsp_packet("OK"))
                        if cmd == "D":
                            return
                    elif cmd == "qAttached":
                        conn.sendall(_rsp_packet("1"))
                    elif cmd == "g":
                        conn.sendall(_rsp_packet("00" * 560))
                    elif cmd.startswith("m") and "," in cmd:
                        try:
                            length = int(cmd.split(",", 1)[1], 16)
                        except ValueError:
                            length = 4
                        conn.sendall(_rsp_packet("00" * min(max(length, 1), 256)))
                    elif cmd.startswith("qSupported"):
                        conn.sendall(_rsp_packet("PacketSize=2000"))
                    else:
                        conn.sendall(_rsp_packet(""))


class TestOfflineGdbInitExecution(unittest.TestCase):
    """Empirical GDB batch tests for offline startup, portable discovery, and reconnect."""

    @staticmethod
    def _clean_env(extra: dict[str, str] | None = None) -> dict[str, str]:
        env = {
            k: v
            for k, v in os.environ.items()
            if k not in ("RUSTAUTO_PREFIX", "RUSTAUTO_TOOLCHAIN_DIR")
        }
        if extra:
            env.update(extra)
        return env

    def test_bsp_gdbinit_offline_batch_from_tmp(self) -> None:
        gdb_bin = _find_gdb_binary()
        if gdb_bin is None:
            self.skipTest("gdb / gdb-multiarch not available")

        for bsp_subdir, expected_port in (
            ("tricore-tc4xx", 2331),
            ("rh850-u2x", 2331),
            ("tricore-tc3xx", 1234),
        ):
            gdbinit_path = REPO_ROOT / "bsp" / bsp_subdir / ".gdbinit"
            res = subprocess.run(
                [
                    gdb_bin,
                    "-nx",
                    "-batch",
                    "-ex",
                    "set tcp connect-timeout 1",
                    "-x",
                    str(gdbinit_path),
                    "-ex",
                    "help rustauto-regs",
                    "-ex",
                    "help rustauto-connect",
                    "-ex",
                    "help rustauto-csa",
                    "-ex",
                    "help rustauto-trap",
                    "-ex",
                    "help rustauto-exc",
                    "-ex",
                    "help rustauto-watch",
                    "-ex",
                    "help rustauto-svd",
                    "-ex",
                    "info pretty-printer",
                ],
                cwd="/tmp",
                env=self._clean_env(),
                capture_output=True,
                text=True,
            )
            combined = res.stdout + "\n" + res.stderr
            self.assertEqual(res.returncode, 0, f"{bsp_subdir} failed:\n{combined}")
            self.assertIn(f"localhost:{expected_port}", combined)
            self.assertIn("rustauto-connect", combined)
            self.assertIn(
                "Loaded decoders: rustauto-csa, rustauto-trap, rustauto-exc, rustauto-watch, rustauto-svd",
                combined,
            )
            self.assertIn("rustauto-cxx", combined)
            self.assertNotIn("Undefined command", combined)

    def test_portable_helper_discovery_modes(self) -> None:
        gdb_bin = _find_gdb_binary()
        if gdb_bin is None:
            self.skipTest("gdb / gdb-multiarch not available")

        src_gdbinit = (REPO_ROOT / "bsp" / "tricore-tc4xx" / ".gdbinit").read_text(
            encoding="utf-8"
        )
        src_helper = (REPO_ROOT / "bsp" / "common" / "rustauto_gdb.py").read_text(
            encoding="utf-8"
        )

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            isolated_init = tmp / "isolated" / ".gdbinit"
            isolated_init.parent.mkdir(parents=True)
            isolated_init.write_text(src_gdbinit, encoding="utf-8")

            # 1. Discovery via RUSTAUTO_PREFIX (also loads Rust + C++17 pretty-printers)
            prefix = tmp / "tc_prefix"
            (prefix / "share" / "rustauto" / "bsp" / "common").mkdir(parents=True)
            (prefix / "share" / "rustauto" / "bsp" / "common" / "rustauto_gdb.py").write_text(
                src_helper, encoding="utf-8"
            )
            etc_dir = prefix / "lib" / "rustlib" / "etc"
            etc_dir.mkdir(parents=True)
            (etc_dir / "gdb_lookup.py").write_text(
                "import gdb.printing\n"
                "printer = gdb.printing.RegexpCollectionPrettyPrinter('rust')\n",
                encoding="utf-8",
            )
            res_prefix = subprocess.run(
                [
                    gdb_bin,
                    "-nx",
                    "-batch",
                    "-ex",
                    "set tcp connect-timeout 1",
                    "-x",
                    str(isolated_init),
                    "-ex",
                    "info pretty-printer",
                ],
                cwd="/tmp",
                env=self._clean_env({"RUSTAUTO_PREFIX": str(prefix)}),
                capture_output=True,
                text=True,
            )
            out_prefix = res_prefix.stdout + "\n" + res_prefix.stderr
            self.assertEqual(res_prefix.returncode, 0, out_prefix)
            self.assertIn("pretty-printers: rust, rustauto-cxx", out_prefix)

            # 2. Discovery via rust-gdb on PATH
            path_prefix = tmp / "path_prefix"
            (path_prefix / "bin").mkdir(parents=True)
            (path_prefix / "share" / "rustauto" / "bsp" / "common").mkdir(parents=True)
            (
                path_prefix / "share" / "rustauto" / "bsp" / "common" / "rustauto_gdb.py"
            ).write_text(src_helper, encoding="utf-8")
            fake_rust_gdb = path_prefix / "bin" / "rust-gdb"
            fake_rust_gdb.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            fake_rust_gdb.chmod(0o755)
            res_path = subprocess.run(
                [
                    gdb_bin,
                    "-nx",
                    "-batch",
                    "-ex",
                    "set tcp connect-timeout 1",
                    "-x",
                    str(isolated_init),
                    "-ex",
                    "help rustauto-csa",
                ],
                cwd="/tmp",
                env=self._clean_env(
                    {"PATH": f"{path_prefix / 'bin'}:{os.environ.get('PATH', '/usr/bin:/bin')}"}
                ),
                capture_output=True,
                text=True,
            )
            out_path = res_path.stdout + "\n" + res_path.stderr
            self.assertEqual(res_path.returncode, 0, out_path)
            self.assertIn("Loaded decoders: rustauto-csa", out_path)
            self.assertNotIn("Undefined command", out_path)

            # 3. Discovery via loaded ELF path upward walk
            elf_repo = tmp / "elf_repo"
            (elf_repo / "bsp" / "common").mkdir(parents=True)
            (elf_repo / "bsp" / "common" / "rustauto_gdb.py").write_text(
                src_helper, encoding="utf-8"
            )
            elf_dir = elf_repo / "target" / "debug"
            elf_dir.mkdir(parents=True)
            dummy_elf = elf_dir / "firmware.elf"
            cc_bin = shutil.which("cc") or shutil.which("gcc")
            if cc_bin is not None:
                stub_c = tmp / "stub.c"
                stub_c.write_text("int main(void) { return 0; }\n", encoding="utf-8")
                subprocess.run([cc_bin, "-o", str(dummy_elf), str(stub_c)], check=True)
            else:
                shutil.copy2(sys.executable, dummy_elf)
            res_elf = subprocess.run(
                [
                    gdb_bin,
                    "-nx",
                    "-batch",
                    "-x",
                    str(isolated_init),
                    "-ex",
                    "help rustauto-csa",
                    str(dummy_elf),
                ],
                cwd="/tmp",
                env=self._clean_env(),
                capture_output=True,
                text=True,
            )
            out_elf = res_elf.stdout + "\n" + res_elf.stderr
            self.assertEqual(res_elf.returncode, 0, out_elf)
            self.assertIn("Loaded decoders: rustauto-csa", out_elf)
            self.assertNotIn("Undefined command", out_elf)

            # 4. Trusted toolchain/script locations take precedence over a CWD decoy helper
            decoy_cwd = tmp / "untrusted_cwd"
            (decoy_cwd / "bsp" / "common").mkdir(parents=True)
            (decoy_cwd / "bsp" / "common" / "rustauto_gdb.py").write_text(
                'print("HIJACKED_FROM_CWD")\n', encoding="utf-8"
            )
            # 4a. RUSTAUTO_PREFIX beats CWD decoy
            res_prec_env = subprocess.run(
                [
                    gdb_bin,
                    "-nx",
                    "-batch",
                    "-x",
                    str(isolated_init),
                    "-ex",
                    "help rustauto-csa",
                ],
                cwd=str(decoy_cwd),
                env=self._clean_env({"RUSTAUTO_PREFIX": str(prefix)}),
                capture_output=True,
                text=True,
            )
            out_prec_env = res_prec_env.stdout + "\n" + res_prec_env.stderr
            self.assertEqual(res_prec_env.returncode, 0, out_prec_env)
            self.assertNotIn("HIJACKED_FROM_CWD", out_prec_env)
            self.assertIn("Loaded decoders: rustauto-csa", out_prec_env)

            # 4b. Sourced .gdbinit directory beats CWD decoy
            res_prec_init = subprocess.run(
                [
                    gdb_bin,
                    "-nx",
                    "-batch",
                    "-x",
                    str(REPO_ROOT / "bsp" / "tricore-tc4xx" / ".gdbinit"),
                    "-ex",
                    "help rustauto-csa",
                ],
                cwd=str(decoy_cwd),
                env=self._clean_env(),
                capture_output=True,
                text=True,
            )
            out_prec_init = res_prec_init.stdout + "\n" + res_prec_init.stderr
            self.assertEqual(res_prec_init.returncode, 0, out_prec_init)
            self.assertNotIn("HIJACKED_FROM_CWD", out_prec_init)
            self.assertIn("Loaded decoders: rustauto-csa", out_prec_init)

    def test_rustauto_connect_extra_args_prints_usage_and_restores_timeout(self) -> None:
        gdb_bin = _find_gdb_binary()
        if gdb_bin is None:
            self.skipTest("gdb / gdb-multiarch not available")

        res = subprocess.run(
            [
                gdb_bin,
                "-nx",
                "-batch",
                "-ex",
                "set tcp connect-timeout 7",
                "-x",
                str(REPO_ROOT / "bsp" / "tricore-tc4xx" / ".gdbinit"),
                "-ex",
                (
                    "python import gdb; "
                    'print("RESTORED_TIMEOUT=" + str(gdb.parameter("tcp connect-timeout")))'
                ),
                "-ex",
                "rustauto-connect 127.0.0.1:2331 extra_arg",
            ],
            cwd="/tmp",
            env=self._clean_env(),
            capture_output=True,
            text=True,
        )
        combined = res.stdout + "\n" + res.stderr
        self.assertEqual(res.returncode, 0, combined)
        self.assertIn("RESTORED_TIMEOUT=7", combined)
        self.assertIn("Usage: rustauto-connect [host:port]", combined)

    def test_rustauto_connect_attaches_and_sets_breakpoints(self) -> None:
        gdb_bin = _find_gdb_binary()
        cc_bin = shutil.which("cc") or shutil.which("gcc")
        if gdb_bin is None or cc_bin is None:
            self.skipTest("gdb or host C compiler not available")

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            c_src = tmp / "fw.c"
            c_src.write_text(
                "void _halt(void) {}\n"
                "void _default_trap_handler(void) {}\n"
                "void _default_hv_trap_handler(void) {}\n"
                "int rust_main(void) { _halt(); return 0; }\n"
                "int main(void) { return rust_main(); }\n",
                encoding="utf-8",
            )
            elf = tmp / "fw.elf"
            subprocess.run(
                [
                    cc_bin,
                    "-g",
                    "-nostdlib",
                    "-static",
                    "-e",
                    "rust_main",
                    "-o",
                    str(elf),
                    str(c_src),
                ],
                check=True,
            )

            server = _MockGdbRspServer()
            server.start()
            try:
                res = subprocess.run(
                    [
                        gdb_bin,
                        "-nx",
                        "-batch",
                        "-ex",
                        "set tcp connect-timeout 1",
                        "-x",
                        str(REPO_ROOT / "bsp" / "tricore-tc4xx" / ".gdbinit"),
                        "-ex",
                        f"rustauto-connect 127.0.0.1:{server.port}",
                        "-ex",
                        "info breakpoints",
                        "-ex",
                        "detach",
                        str(elf),
                    ],
                    cwd="/tmp",
                    env=self._clean_env(),
                    capture_output=True,
                    text=True,
                )
            finally:
                server.stop()

            combined = res.stdout + "\n" + res.stderr
            self.assertEqual(res.returncode, 0, combined)
            self.assertTrue(server.connected, f"GDB did not connect to mock server:\n{combined}")
            for sym in ("rust_main", "_halt", "_default_trap_handler", "_default_hv_trap_handler"):
                self.assertIn(sym, combined, f"missing breakpoint for {sym}:\n{combined}")


if __name__ == "__main__":
    unittest.main()
