#!/usr/bin/env python3
"""Unit and schema tests for clean-room CMSIS-SVD files, GDB Python decoders, and BSP debug templates."""

from __future__ import annotations

import importlib.util
import json
from pathlib import Path
import struct
import sys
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
            self.assertLess(
                gdbinit.index("define rustauto-regs"),
                gdbinit.index("bsp/common/rustauto_gdb.py"),
            )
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
            {"rustauto-csa", "rustauto-trap", "rustauto-exc", "rustauto-watch"},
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


if __name__ == "__main__":
    unittest.main()
