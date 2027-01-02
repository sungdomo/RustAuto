#!/usr/bin/env python3
"""End-to-end verification of multi-core linker layout, copy/clear tables,
rustauto-size region reporting, MTU multi-core ECC, and HAL placement macros."""

from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
SCRIPTS_DIR = str(ROOT / "scripts")
if SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, SCRIPTS_DIR)

import elf32_util  # noqa: E402

SHT_PROGBITS = 1
SHT_NOBITS = 8
SHF_WRITE = 0x1
SHF_ALLOC = 0x2
SHF_EXECINSTR = 0x4


def _find_host_rust_tool(name: str, env_var: str) -> str | None:
    override = os.environ.get(env_var)
    if override:
        return override
    direct = shutil.which(name)
    if direct:
        return direct
    fallback = Path.home() / ".cargo" / "bin" / name
    if fallback.is_file():
        return str(fallback)
    return None


def _find_ld_lld() -> Path | None:
    direct = shutil.which("ld.lld")
    if direct:
        return Path(direct)
    rustc = _find_host_rust_tool("rustc", "RUSTC")
    if rustc:
        proc = subprocess.run(
            [rustc, "--print", "sysroot"],
            text=True,
            capture_output=True,
            check=False,
        )
        if proc.returncode == 0:
            sysroot = Path(proc.stdout.strip())
            for candidate in sysroot.glob("lib/rustlib/*/bin/gcc-ld/ld.lld"):
                if candidate.is_file():
                    return candidate
    return None


def _build_elf32_relocatable(
    sections: list[tuple[str, int, int, bytes, int]],
    *,
    entry_sec_index: int = 1,
) -> bytes:
    """Build a minimal 32-bit little-endian ELF relocatable object with custom sections."""
    strtab = bytearray(b"\0")

    def add_str(buf: bytearray, text: str) -> int:
        off = len(buf)
        buf.extend(text.encode("ascii") + b"\0")
        return off

    start_name = add_str(strtab, "_start")
    symtab = bytearray()
    symtab.extend(struct.pack("<IIIBBH", 0, 0, 0, 0, 0, 0))
    symtab.extend(struct.pack("<IIIBBH", start_name, 0, 16, 0x12, 0, entry_sec_index))

    shstrtab = bytearray(b"\0")
    ehdr_size = 52
    cur = ehdr_size
    payloads = bytearray()
    sh_entries: list[tuple[int, int, int, int, int, int, int, int, int, int]] = [
        (0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
    ]

    for name, sh_type, sh_flags, data, align in sections:
        name_off = add_str(shstrtab, name)
        if sh_type == SHT_NOBITS:
            sh_entries.append((name_off, sh_type, sh_flags, 0, cur, len(data), 0, 0, align, 0))
        else:
            off = cur
            payloads.extend(data)
            cur += len(data)
            sh_entries.append((name_off, sh_type, sh_flags, 0, off, len(data), 0, 0, align, 0))

    symtab_idx = len(sh_entries)
    strtab_idx = symtab_idx + 1
    shstrtab_idx = symtab_idx + 2

    symtab_name = add_str(shstrtab, ".symtab")
    strtab_name = add_str(shstrtab, ".strtab")
    shstrtab_name = add_str(shstrtab, ".shstrtab")

    sym_off = cur
    payloads.extend(symtab)
    cur += len(symtab)
    sh_entries.append((symtab_name, 2, 0, 0, sym_off, len(symtab), strtab_idx, 1, 4, 16))

    str_off = cur
    payloads.extend(strtab)
    cur += len(strtab)
    sh_entries.append((strtab_name, 3, 0, 0, str_off, len(strtab), 0, 0, 1, 0))

    shstr_off = cur
    payloads.extend(shstrtab)
    cur += len(shstrtab)
    sh_entries.append((shstrtab_name, 3, 0, 0, shstr_off, len(shstrtab), 0, 0, 1, 0))

    shoff = cur
    shdrs = b"".join(struct.pack("<IIIIIIIIII", *entry) for entry in sh_entries)
    ehdr = struct.pack(
        "<16sHHIIIIIHHHHHH",
        b"\x7fELF\x01\x01\x01" + b"\x00" * 9,
        1,  # ET_REL
        3,  # EM_386 (host-independent 32-bit probe accepted by ld.lld)
        1,
        0,
        0,
        shoff,
        0,
        ehdr_size,
        0,
        0,
        40,
        len(sh_entries),
        shstrtab_idx,
    )
    return ehdr + bytes(payloads) + shdrs


def _get_section(elf: elf32_util.Elf32, name: str) -> elf32_util.SectionHeader | None:
    for sec in elf.section_headers():
        if sec.name == name:
            return sec
    return None


def _section_lma(elf: elf32_util.Elf32, sec: elf32_util.SectionHeader) -> int:
    for ph in elf.program_headers():
        if ph.p_type == 1 and ph.p_vaddr <= sec.sh_addr < ph.p_vaddr + ph.p_memsz:
            return ph.p_paddr + (sec.sh_addr - ph.p_vaddr)
    raise AssertionError(f"Section {sec.name} (0x{sec.sh_addr:08x}) not covered by any PT_LOAD")


def _parse_clear_table(elf: elf32_util.Elf32) -> list[tuple[int, int]]:
    raw = elf.section_bytes(".clear_sec")
    assert raw is not None, "missing .clear_sec"
    entries: list[tuple[int, int]] = []
    for off in range(0, len(raw), 8):
        dst, size = struct.unpack_from("<II", raw, off)
        if dst == 0xFFFFFFFF and size == 0xFFFFFFFF:
            return entries
        entries.append((dst, size))
    raise AssertionError(".clear_sec missing (-1, -1) terminator")


def _parse_copy_table(elf: elf32_util.Elf32) -> list[tuple[int, int, int]]:
    raw = elf.section_bytes(".copy_sec")
    assert raw is not None, "missing .copy_sec"
    entries: list[tuple[int, int, int]] = []
    for off in range(0, len(raw), 12):
        src, dst, size = struct.unpack_from("<III", raw, off)
        if src == 0xFFFFFFFF and dst == 0xFFFFFFFF and size == 0xFFFFFFFF:
            return entries
        entries.append((src, dst, size))
    raise AssertionError(".copy_sec missing (-1, -1, -1) terminator")


def _run_rustauto_size(elf_path: Path, script_path: Path, *, e_machine: int) -> dict[str, dict[str, int]]:
    # Patch e_machine (offset 18 in ELF32 header) from EM_386 to EM_TRICORE (44) or EM_V800 (36)
    # so rustauto-size inspects the linked ELF as a native automotive target binary.
    raw = bytearray(elf_path.read_bytes())
    struct.pack_into("<H", raw, 18, e_machine)
    patched = elf_path.with_suffix(".target.elf")
    patched.write_bytes(raw)
    cargo = _find_host_rust_tool("cargo", "CARGO") or "cargo"
    env = os.environ.copy()
    cargo_bin = str(Path.home() / ".cargo" / "bin")
    if Path(cargo_bin).is_dir():
        env["PATH"] = f"{cargo_bin}{os.pathsep}{env.get('PATH', '')}"
    proc = subprocess.run(
        [
            cargo,
            "run",
            "--quiet",
            "--manifest-path",
            str(ROOT / "crates/rustauto-size/Cargo.toml"),
            "--",
            "--script",
            str(script_path),
            "--json",
            str(patched),
        ],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )
    assert proc.returncode == 0, f"rustauto-size failed:\n{proc.stderr}\n{proc.stdout}"
    data = json.loads(proc.stdout)
    return {r["name"]: r for r in data["regions"]}


class TestMulticoreLinkerLayout(unittest.TestCase):
    def test_tricore_multicore_sections_tables_and_size_reporting(self) -> None:
        ld_lld = _find_ld_lld()
        if ld_lld is None:
            self.skipTest("ld.lld not available on host")

        scripts = (
            ("bsp/tricore-tc3xx/memory.x", 0x10000000, 0x10100000, 0xB0110000, 0xB0120000, False),
            ("bsp/tricore-tc4xx/memory.x", 0x20000000, 0x20100000, 0xB0280000, 0xB0300000, True),
            ("bsp/tricore-tc3xx/aurix-tc3xx-illd.ld", 0x10000000, 0x10100000, 0xB0110000, 0xB0120000, False),
            ("bsp/tricore-tc4xx/aurix-tc4dx-illd.ld", 0x20000000, 0x20100000, 0xB0280000, 0xB0300000, True),
        )

        # Build a relocatable object populating every secondary DSPR, PSPR, DLMU, and overlay section.
        sections: list[tuple[str, int, int, bytes, int]] = [
            (".text._start", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x90" * 32, 4),
            (".traptab_tc0", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x90" * 64, 256),
            (".inttab_tc0", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x90" * 64, 8192),
            (".data", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, b"\x11" * 16, 4),
            (".bss", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 16, 4),
            (".shared_data", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, b"\x22" * 24, 4),
            (".shared_bss", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 32, 4),
            (".shared_noinit", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 20, 4),
            (".cal_overlay", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, b"\x55" * 48, 4),
            (".dlmu_data_tc0", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, b"\x33" * 16, 4),
            (".dlmu_bss_tc0", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 24, 4),
            (".dlmu_noinit_tc0", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 12, 4),
        ]
        for core in range(1, 6):
            sections.extend(
                [
                    (f".data_tc{core}", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, bytes([core]) * (16 + 4 * core), 4),
                    (f".bss_tc{core}", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * (20 + 4 * core), 4),
                    (f".noinit_tc{core}", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 12, 4),
                    (f".pspr_code_tc{core}", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x90" * (32 + 4 * core), 4),
                    (f".dlmu_data_tc{core}", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, bytes([0xA0 + core]) * 16, 4),
                    (f".dlmu_bss_tc{core}", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 24, 4),
                    (f".dlmu_noinit_tc{core}", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 12, 4),
                ]
            )

        for rel, dspr5_base, pspr5_base, dlmu5_base, dlmu_end, has_hvtab in scripts:
            script_path = ROOT / rel
            with tempfile.TemporaryDirectory(prefix="rustauto-mc-tricore-") as td:
                td_path = Path(td)
                obj_path = td_path / "mc.o"
                elf_path = td_path / "mc.elf"
                sec_list = list(sections)
                if has_hvtab:
                    sec_list.insert(3, (".hvtab_tc0", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x90" * 64, 256))
                obj_path.write_bytes(_build_elf32_relocatable(sec_list))

                link_script = script_path
                raw_script = script_path.read_text(encoding="utf-8")
                if 'OUTPUT_FORMAT("elf32-tricore")' in raw_script:
                    probe_script = td_path / script_path.name
                    probe_script.write_text(
                        raw_script.replace('OUTPUT_FORMAT("elf32-tricore")\n', "").replace(
                            "OUTPUT_ARCH(tricore)\n", ""
                        ),
                        encoding="utf-8",
                    )
                    link_script = probe_script

                proc = subprocess.run(
                    [str(ld_lld), "-T", str(link_script), "-o", str(elf_path), str(obj_path)],
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertEqual(proc.returncode, 0, msg=f"{rel}: ld.lld failed: {proc.stderr}")

                elf = elf32_util.parse_elf32_bytes(elf_path.read_bytes(), path=str(elf_path))
                clear_entries = set(_parse_clear_table(elf))
                copy_entries = set(_parse_copy_table(elf))

                # Verify DSPR5, PSPR5, DLMU5 addresses & Flash LMAs
                dspr5_sec = _get_section(elf, ".data_tc5")
                pspr5_sec = _get_section(elf, ".pspr_code_tc5")
                dlmu5_sec = _get_section(elf, ".dlmu_data_tc5")
                cal_sec = _get_section(elf, ".cal_overlay")
                assert dspr5_sec and pspr5_sec and dlmu5_sec and cal_sec

                self.assertGreaterEqual(dspr5_sec.sh_addr, dspr5_base)
                self.assertGreaterEqual(pspr5_sec.sh_addr, pspr5_base)
                self.assertGreaterEqual(dlmu5_sec.sh_addr, dlmu5_base)
                self.assertLess(dlmu5_sec.sh_addr, dlmu_end)
                self.assertGreaterEqual(cal_sec.sh_addr, 0xB0000000)
                self.assertLess(cal_sec.sh_addr, dlmu_end)

                # Every .shared_*, .dlmu_*, and .cal_overlay section must reside in non-cached Segment B
                dlmu_sections = [
                    ".shared_data",
                    ".shared_bss",
                    ".shared_noinit",
                    ".cal_overlay",
                ]
                for core in range(6):
                    dlmu_sections.extend(
                        [
                            f".dlmu_data_tc{core}",
                            f".dlmu_bss_tc{core}",
                            f".dlmu_noinit_tc{core}",
                        ]
                    )
                for dlmu_name in dlmu_sections:
                    sec = _get_section(elf, dlmu_name)
                    self.assertIsNotNone(sec, msg=f"{rel}: missing {dlmu_name}")
                    assert sec is not None
                    self.assertGreaterEqual(
                        sec.sh_addr,
                        0xB0000000,
                        msg=f"{rel}: {dlmu_name} VMA (0x{sec.sh_addr:08x}) not in Segment B",
                    )
                    self.assertLess(
                        sec.sh_addr,
                        dlmu_end,
                        msg=f"{rel}: {dlmu_name} VMA (0x{sec.sh_addr:08x}) out of Segment B DLMU range (< 0x{dlmu_end:08x})",
                    )

                # Every initialized section must be in __copy_table with Flash LMA (0x8000_0000..)
                for init_name in (
                    ".data_tc1",
                    ".data_tc2",
                    ".data_tc3",
                    ".data_tc4",
                    ".data_tc5",
                    ".pspr_code_tc1",
                    ".pspr_code_tc2",
                    ".pspr_code_tc3",
                    ".pspr_code_tc4",
                    ".pspr_code_tc5",
                    ".shared_data",
                    ".dlmu_data_tc0",
                    ".dlmu_data_tc1",
                    ".dlmu_data_tc2",
                    ".dlmu_data_tc3",
                    ".dlmu_data_tc4",
                    ".dlmu_data_tc5",
                    ".cal_overlay",
                ):
                    sec = _get_section(elf, init_name)
                    self.assertIsNotNone(sec, msg=f"{rel}: missing {init_name}")
                    assert sec is not None
                    lma = _section_lma(elf, sec)
                    self.assertGreaterEqual(lma, 0x80000000, msg=f"{rel}: {init_name} LMA not in Flash")
                    self.assertLess(lma, 0x80400000, msg=f"{rel}: {init_name} LMA out of Flash")
                    self.assertIn(
                        (lma, sec.sh_addr, sec.sh_size),
                        copy_entries,
                        msg=f"{rel}: __copy_table missing {init_name}",
                    )

                # Every zeroed section must be in __clear_table; noinit sections must NOT be cleared
                for bss_name in (
                    ".bss_tc1",
                    ".bss_tc2",
                    ".bss_tc3",
                    ".bss_tc4",
                    ".bss_tc5",
                    ".shared_bss",
                    ".dlmu_bss_tc0",
                    ".dlmu_bss_tc1",
                    ".dlmu_bss_tc2",
                    ".dlmu_bss_tc3",
                    ".dlmu_bss_tc4",
                    ".dlmu_bss_tc5",
                ):
                    sec = _get_section(elf, bss_name)
                    self.assertIsNotNone(sec, msg=f"{rel}: missing {bss_name}")
                    assert sec is not None
                    self.assertIn(
                        (sec.sh_addr, sec.sh_size),
                        clear_entries,
                        msg=f"{rel}: __clear_table missing {bss_name}",
                    )

                for noinit_name in (
                    ".noinit_tc1",
                    ".noinit_tc5",
                    ".shared_noinit",
                    ".dlmu_noinit_tc0",
                    ".dlmu_noinit_tc5",
                ):
                    sec = _get_section(elf, noinit_name)
                    assert sec is not None
                    self.assertNotIn(
                        (sec.sh_addr, sec.sh_size),
                        clear_entries,
                        msg=f"{rel}: __clear_table must not clear {noinit_name}",
                    )

                # Verify rustauto-size reports non-zero utilization across all secondary regions
                regions = _run_rustauto_size(elf_path, script_path, e_machine=44)
                for reg_name in (
                    "DSPR1",
                    "DSPR2",
                    "DSPR3",
                    "DSPR4",
                    "DSPR5",
                    "PSPR1",
                    "PSPR2",
                    "PSPR3",
                    "PSPR4",
                    "PSPR5",
                    "DLMU0",
                    "DLMU1",
                    "DLMU2",
                    "DLMU3",
                    "DLMU4",
                    "DLMU5",
                ):
                    self.assertIn(reg_name, regions, msg=f"{rel}: rustauto-size missing {reg_name}")
                    self.assertGreater(
                        regions[reg_name]["used_bytes"],
                        0,
                        msg=f"{rel}: rustauto-size reported 0 bytes in {reg_name}",
                    )

    def test_tricore_empty_secondary_sections_consume_zero_bytes(self) -> None:
        ld_lld = _find_ld_lld()
        if ld_lld is None:
            self.skipTest("ld.lld not available on host")

        single_core_secs = [
            (".text._start", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x90" * 32, 4),
            (".traptab_tc0", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x90" * 64, 256),
            (".inttab_tc0", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x90" * 64, 8192),
            (".text", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x90" * 16, 4),
        ]
        script_path = ROOT / "bsp/tricore-tc3xx/memory.x"
        with tempfile.TemporaryDirectory(prefix="rustauto-sc-tricore-") as td:
            td_path = Path(td)
            obj_path = td_path / "sc.o"
            elf_path = td_path / "sc.elf"
            obj_path.write_bytes(_build_elf32_relocatable(single_core_secs))
            proc = subprocess.run(
                [str(ld_lld), "-T", str(script_path), "-o", str(elf_path), str(obj_path)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            regions = _run_rustauto_size(elf_path, script_path, e_machine=44)
            for reg_name in (
                "PSPR1",
                "PSPR2",
                "PSPR3",
                "PSPR4",
                "PSPR5",
                "DLMU0",
                "DLMU1",
                "DLMU2",
                "DLMU3",
                "DLMU4",
                "DLMU5",
            ):
                self.assertEqual(
                    regions[reg_name]["used_bytes"],
                    0,
                    msg=f"Single-core ELF should use 0 bytes in {reg_name}",
                )

    def test_rh850_multicore_sections_and_size_reporting(self) -> None:
        ld_lld = _find_ld_lld()
        if ld_lld is None:
            self.skipTest("ld.lld not available on host")

        script_path = ROOT / "bsp/rh850-u2x/memory.x"
        sections: list[tuple[str, int, int, bytes, int]] = [
            (".vectortable", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x00" * 64, 512),
            (".text._start", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x90" * 32, 4),
            (".shared_data", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, b"\x44" * 24, 4),
            (".shared_bss", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 32, 4),
            (".noinit", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 16, 4),
            (".shared_noinit", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 20, 4),
            (".autosar_data_qm", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, b"\x55" * 16, 4),
            (".autosar_bss_asil_a", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 24, 4),
            (".autosar_noinit_qm", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 12, 4),
            (".autosar_noinit_asil_d", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 16, 4),
            (".cluster1_data", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, b"\x77" * 32, 4),
            (".cluster1_bss", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 48, 4),
            (".cluster1_noinit", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 16, 4),
        ]
        for pe in range(4):
            sections.extend(
                [
                    (f".data_pe{pe}", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, bytes([pe + 1]) * (16 + 4 * pe), 4),
                    (f".bss_pe{pe}", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * (24 + 4 * pe), 4),
                ]
            )

        with tempfile.TemporaryDirectory(prefix="rustauto-mc-rh850-") as td:
            td_path = Path(td)
            obj_path = td_path / "rh850_mc.o"
            elf_path = td_path / "rh850_mc.elf"
            obj_path.write_bytes(_build_elf32_relocatable(sections, entry_sec_index=2))
            proc = subprocess.run(
                [str(ld_lld), "-T", str(script_path), "-o", str(elf_path), str(obj_path)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=f"RH850 ld.lld failed: {proc.stderr}")

            elf = elf32_util.parse_elf32_bytes(elf_path.read_bytes(), path=str(elf_path))
            syms = elf.symbols()
            self.assertEqual(syms["__CRAM_BEGIN"], 0xFE000000)
            self.assertEqual(syms["__CRAM_END"], 0xFE060000)
            self.assertEqual(syms["__CRAM_NOINIT_BEGIN"], syms["__NOINIT_BEGIN"])
            self.assertEqual(syms["__CRAM_NOINIT_END"], syms["__AUTOSAR_NOINIT_ASIL_D_END"])
            self.assertLess(syms["__CRAM_BEGIN"], syms["__CRAM_NOINIT_BEGIN"])
            self.assertLess(syms["__AUTOSAR_DATA_QM_BEGIN"], syms["__AUTOSAR_DATA_QM_END"])
            self.assertLessEqual(syms["__AUTOSAR_DATA_QM_END"], syms["__CRAM_NOINIT_BEGIN"])
            self.assertLess(syms["__AUTOSAR_BSS_ASIL_A_BEGIN"], syms["__AUTOSAR_BSS_ASIL_A_END"])
            self.assertLessEqual(syms["__AUTOSAR_BSS_ASIL_A_END"], syms["__CRAM_NOINIT_BEGIN"])
            self.assertLess(syms["__NOINIT_BEGIN"], syms["__NOINIT_END"])
            self.assertEqual(syms["__NOINIT_END"], syms["__SHARED_NOINIT_BEGIN"])
            self.assertLessEqual(syms["__SHARED_NOINIT_END"], syms["__AUTOSAR_NOINIT_QM_BEGIN"])
            self.assertLess(syms["__AUTOSAR_NOINIT_QM_BEGIN"], syms["__AUTOSAR_NOINIT_QM_END"])
            self.assertLess(syms["__AUTOSAR_NOINIT_ASIL_D_BEGIN"], syms["__CRAM_NOINIT_END"])
            self.assertLess(syms["__CRAM_NOINIT_END"], syms["__CRAM_END"])
            qm_data = _get_section(elf, ".autosar_data_qm")
            assert qm_data is not None
            self.assertLess(_section_lma(elf, qm_data), 0x00600000)
            self.assertEqual(syms["__AUTOSAR_DATA_QM_LMA"], _section_lma(elf, qm_data))
            self.assertEqual(syms["__CRAM1_BEGIN"], 0xFE100000)
            self.assertEqual(syms["__CRAM1_END"], 0xFE160000)
            self.assertLess(syms["__CRAM1_BEGIN"], syms["__CLUSTER1_NOINIT_BEGIN"])
            self.assertLess(syms["__CLUSTER1_NOINIT_BEGIN"], syms["__CLUSTER1_NOINIT_END"])
            self.assertLess(syms["__CLUSTER1_NOINIT_END"], syms["__CRAM1_END"])

            expected_pe_bases = (0xFDC00000, 0xFDA00000, 0xFD800000, 0xFD600000)
            local_ram_used = syms["__LOCAL_RAM_USED"]
            self.assertGreaterEqual(
                local_ram_used,
                16384,
                msg=f"__LOCAL_RAM_USED ({local_ram_used:#x}) must cover .stack",
            )
            for pe, base in enumerate(expected_pe_bases):
                dsec = _get_section(elf, f".data_pe{pe}")
                bsec = _get_section(elf, f".bss_pe{pe}")
                assert dsec and bsec
                self.assertEqual(dsec.sh_addr, base + local_ram_used)
                self.assertGreaterEqual(bsec.sh_addr, dsec.sh_addr + dsec.sh_size)
                self.assertLess(_section_lma(elf, dsec), 0x00600000)
                self.assertEqual(syms[f"__DATA_PE{pe}_LMA"], _section_lma(elf, dsec))

            c1_data = _get_section(elf, ".cluster1_data")
            c1_bss = _get_section(elf, ".cluster1_bss")
            c1_noinit = _get_section(elf, ".cluster1_noinit")
            assert c1_data and c1_bss and c1_noinit
            self.assertEqual(c1_data.sh_addr, 0xFE100000)
            self.assertLess(_section_lma(elf, c1_data), 0x00600000)
            self.assertGreater(c1_bss.sh_addr, c1_data.sh_addr)
            self.assertGreater(c1_noinit.sh_addr, c1_bss.sh_addr)

            regions = _run_rustauto_size(elf_path, script_path, e_machine=36)
            for reg_name in ("PE0_LRAM", "PE1_LRAM", "PE2_LRAM", "PE3_LRAM", "CLUSTER1_RAM"):
                self.assertIn(reg_name, regions)
                self.assertGreater(
                    regions[reg_name]["used_bytes"],
                    0,
                    msg=f"rustauto-size reported 0 bytes in {reg_name}",
                )

            # Also verify RH850 RAM-HIL layout preserves .autosar_data_* before __CRAM_BEGIN
            # and places all .autosar_noinit_* inside [__CRAM_NOINIT_BEGIN, __CRAM_NOINIT_END).
            ram_hil_script = ROOT / "bsp/rh850-u2x/ram-hil-u2b.x"
            ram_hil_sections: list[tuple[str, int, int, bytes, int]] = [
                (".vectortable", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x00" * 64, 512),
                (".text._start", SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR, b"\x90" * 32, 4),
                (".shared_data", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, b"\x44" * 16, 4),
                (".autosar_data_qm", SHT_PROGBITS, SHF_ALLOC | SHF_WRITE, b"\x55" * 16, 4),
                (".shared_bss", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 16, 4),
                (".autosar_bss_asil_b", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 16, 4),
                (".noinit", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 16, 4),
                (".shared_noinit", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 16, 4),
                (".autosar_noinit_qm", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 16, 4),
                (".autosar_noinit_asil_d", SHT_NOBITS, SHF_ALLOC | SHF_WRITE, b"\x00" * 16, 4),
            ]
            ram_obj = td_path / "rh850_ram_hil.o"
            ram_elf_path = td_path / "rh850_ram_hil.elf"
            ram_obj.write_bytes(_build_elf32_relocatable(ram_hil_sections, entry_sec_index=2))
            ram_proc = subprocess.run(
                [str(ld_lld), "-T", str(ram_hil_script), "-o", str(ram_elf_path), str(ram_obj)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(ram_proc.returncode, 0, msg=f"RH850 RAM-HIL ld.lld failed: {ram_proc.stderr}")
            ram_elf = elf32_util.parse_elf32_bytes(ram_elf_path.read_bytes(), path=str(ram_elf_path))
            ram_syms = ram_elf.symbols()
            self.assertLessEqual(ram_syms["__AUTOSAR_DATA_QM_END"], ram_syms["__CRAM_BEGIN"])
            self.assertGreaterEqual(ram_syms["__AUTOSAR_BSS_ASIL_B_BEGIN"], ram_syms["__CRAM_BEGIN"])
            self.assertLessEqual(ram_syms["__AUTOSAR_BSS_ASIL_B_END"], ram_syms["__CRAM_NOINIT_BEGIN"])
            self.assertEqual(ram_syms["__CRAM_NOINIT_BEGIN"], ram_syms["__NOINIT_BEGIN"])
            self.assertEqual(ram_syms["__CRAM_NOINIT_END"], ram_syms["__AUTOSAR_NOINIT_ASIL_D_END"])
            self.assertLess(ram_syms["__AUTOSAR_NOINIT_QM_BEGIN"], ram_syms["__AUTOSAR_NOINIT_QM_END"])
            self.assertLess(ram_syms["__AUTOSAR_NOINIT_ASIL_D_BEGIN"], ram_syms["__CRAM_NOINIT_END"])
            self.assertLessEqual(ram_syms["__CRAM_NOINIT_END"], ram_syms["__CRAM_END"])

    def test_rh850_startup_initializes_cluster1_ecc_and_multicore_ram_before_release(self) -> None:
        inc = (ROOT / "bsp/common/rh850_startup.inc").read_text(encoding="utf-8")
        start = (ROOT / "bsp/rh850-u2x/start.s").read_text(encoding="utf-8")

        for sym in (
            ".macro rh850_zero_cluster1_ram_ecc",
            "__CRAM1_BEGIN",
            "__CRAM1_END",
            ".macro rh850_init_pe_ram",
            ".macro rh850_init_multicore_ram",
            "__DATA_PE0_LMA",
            "__CLUSTER1_DATA_LMA",
            "__CLUSTER1_BSS_END",
        ):
            self.assertIn(sym, inc, msg=f"bsp/common/rh850_startup.inc missing {sym}")

        init_mc = inc[inc.index(".macro rh850_init_multicore_ram") : inc.index(".macro rh850_run_init_array")]
        for secondary in ("__DATA_PE1_LMA", "__DATA_PE2_LMA", "__DATA_PE3_LMA"):
            self.assertNotIn(
                secondary,
                init_mc,
                msg=f"PE0 must not initialize {secondary} before secondary PE ECC zeroing",
            )

        pe0 = start[start.index(".Lpe0:") : start.index(".Lpe1:")]
        self.assertLess(
            pe0.index("rh850_zero_cluster1_ram_ecc"),
            pe0.index("rh850_init_multicore_ram"),
        )
        self.assertLess(
            pe0.index("rh850_init_multicore_ram"),
            pe0.index("jarl _rustauto_release_secondary_cores, r31"),
        )
        for pe, next_lbl in ((1, ".Lpe2:"), (2, ".Lpe3:"), (3, ".globl _halt")):
            blk = start[start.index(f".Lpe{pe}:") : start.index(next_lbl)]
            init_call = f"rh850_init_pe_ram __DATA_PE{pe}_LMA, __DATA_PE{pe}_BEGIN, __DATA_PE{pe}_END, __BSS_PE{pe}_BEGIN, __BSS_PE{pe}_END"
            self.assertIn(init_call, blk, msg=f".Lpe{pe} missing {init_call}")
            self.assertLess(blk.index("rh850_copy_data"), blk.index(init_call))

    def test_rh850_warm_reset_noinit_preservation_and_placement_docs(self) -> None:
        inc = (ROOT / "bsp/common/rh850_startup.inc").read_text(encoding="utf-8")
        cram_macro = inc[
            inc.index(".macro rh850_zero_cluster_ram_ecc") : inc.index(".macro rh850_zero_cluster1_ram_ecc")
        ]
        cram1_macro = inc[
            inc.index(".macro rh850_zero_cluster1_ram_ecc") : inc.index(".macro rh850_init_base_regs")
        ]

        for name, body, noinit_begin, noinit_end, ram_begin, ram_end in (
            (
                "rh850_zero_cluster_ram_ecc",
                cram_macro,
                "__CRAM_NOINIT_BEGIN",
                "__CRAM_NOINIT_END",
                "__CRAM_BEGIN",
                "__CRAM_END",
            ),
            (
                "rh850_zero_cluster1_ram_ecc",
                cram1_macro,
                "__CLUSTER1_NOINIT_BEGIN",
                "__CLUSTER1_NOINIT_END",
                "__CRAM1_BEGIN",
                "__CRAM1_END",
            ),
        ):
            for req in (
                "mov 0xFF980800, r6",
                "ld.w 0[r6], r6",
                "cmp 0, r6",
                "mov 0xFFFFFFFC, r7",
                "and r7, r6",
                f"rh850_zero_range {ram_begin}, {noinit_begin}",
                f"rh850_zero_range {noinit_end}, {ram_end}",
                f"rh850_zero_range {ram_begin}, {ram_end}",
                "syncm",
            ):
                self.assertIn(req, body, msg=f"{name} missing `{req}`")
        self.assertIn("RESFC.PORFC", cram_macro, msg="rh850_zero_cluster_ram_ecc missing sticky PORF caveat")

        # Verify pe_lram_data! and pe_lram_bss! docs accurately reflect secondary-PE self-init.
        placement = (ROOT / "crates/rustauto-rh850/src/placement.rs").read_text(encoding="utf-8")
        data_doc = placement[placement.index("/// Place one or more initialized") : placement.index("macro_rules! pe_lram_data")]
        bss_doc = placement[placement.index("/// Place one or more zero-initialized") : placement.index("macro_rules! pe_lram_bss")]
        for label, doc in (("pe_lram_data!", data_doc), ("pe_lram_bss!", bss_doc)):
            self.assertNotIn("PE0 copies `.data_pe0..3`", doc, msg=f"{label} doc still claims PE0 copies .data_pe0..3")
            self.assertNotIn("PE0 zeroes `.bss_pe0..3`", doc, msg=f"{label} doc still claims PE0 zeroes .bss_pe0..3")
            for expected in (
                "PE0 initializes only `PE0_LRAM`",
                "`CLUSTER1_RAM`",
                "rh850_zero_local_ram_ecc",
                "rh850_init_pe_ram",
                "`CLUSTER_RAM`",
            ):
                self.assertIn(expected, doc, msg=f"{label} doc missing `{expected}`")

    def test_hal_placement_macros_compile_clean_and_emit_expected_sections(self) -> None:
        rustc = _find_host_rust_tool("rustc", "RUSTC")
        if rustc is None:
            self.skipTest("rustc not available on host")

        tricore_placement = (ROOT / "crates/rustauto-tricore/src/placement.rs").read_text(encoding="utf-8")
        rh850_placement = (ROOT / "crates/rustauto-rh850/src/placement.rs").read_text(encoding="utf-8")

        with tempfile.TemporaryDirectory(prefix="rustauto-macro-test-") as td:
            td_path = Path(td)
            # Compile TriCore placement macros under #![deny(missing_docs)] and emit an object file.
            tc_src = (
                "#![no_std]\n#![deny(missing_docs)]\n//! TriCore placement macro probe.\n"
                + tricore_placement
                + """
dspr_data!(tc1, /// probe
    #[unsafe(no_mangle)] pub static TC1_DATA: u32 = 1;);
dspr_bss!(tc2, /// probe
    #[unsafe(no_mangle)] pub static TC2_BSS: u32 = 0;);
dspr_noinit!(tc3, /// probe
    #[unsafe(no_mangle)] pub static TC3_NOINIT: u32 = 0;);
pspr_code!(tc4, /// probe
    #[unsafe(no_mangle)] pub extern "C" fn tc4_fast() -> u32 { 4 });
dlmu_data!(tc5, /// probe
    #[unsafe(no_mangle)] pub static TC5_DLMU_DATA: u32 = 5;);
dlmu_bss!(/// probe
    #[unsafe(no_mangle)] pub static TC0_DLMU_BSS: u32 = 0;);
dlmu_noinit!(tc1, /// probe
    #[unsafe(no_mangle)] pub static TC1_DLMU_NOINIT: u32 = 0;);
shared_data!(/// probe
    #[unsafe(no_mangle)] pub static SHARED_D: u32 = 7;);
shared_bss!(/// probe
    #[unsafe(no_mangle)] pub static SHARED_B: u32 = 0;);
shared_noinit!(/// probe
    #[unsafe(no_mangle)] pub static SHARED_N: u32 = 0;);
cal_overlay!(/// probe
    #[unsafe(no_mangle)] pub static CAL_TABLE: [u32; 4] = [1, 2, 3, 4];);
sda_a0_data!(/// probe
    #[unsafe(no_mangle)] pub static SDA_A0_D: u32 = 10;);
sda_a0_bss!(/// probe
    #[unsafe(no_mangle)] pub static SDA_A0_B: u32 = 0;);
sda_a1_rodata!(/// probe
    #[unsafe(no_mangle)] pub static SDA_A1_R: u32 = 11;);
sda_a8_data!(/// probe
    #[unsafe(no_mangle)] pub static SDA_A8_D: u32 = 12;);
sda_a8_bss!(/// probe
    #[unsafe(no_mangle)] pub static SDA_A8_B: u32 = 0;);
sda_a9_data!(/// probe
    #[unsafe(no_mangle)] pub static SDA_A9_D: u32 = 13;);
sda_a9_bss!(/// probe
    #[unsafe(no_mangle)] pub static SDA_A9_B: u32 = 0;);
autosar_code!(/// probe
    #[unsafe(no_mangle)] pub extern "C" fn ar_code() -> u32 { 1 });
autosar_code!(qm, /// probe
    #[unsafe(no_mangle)] pub extern "C" fn ar_code_qm() -> u32 { 2 });
autosar_code!(asil_a, /// probe
    #[unsafe(no_mangle)] pub extern "C" fn ar_code_a() -> u32 { 3 });
autosar_code!(asil_b, /// probe
    #[unsafe(no_mangle)] pub extern "C" fn ar_code_b() -> u32 { 4 });
autosar_code!(asil_c, /// probe
    #[unsafe(no_mangle)] pub extern "C" fn ar_code_c() -> u32 { 5 });
autosar_code!(asil_d, /// probe
    #[unsafe(no_mangle)] pub extern "C" fn ar_code_d() -> u32 { 6 });
autosar_code_fast!(/// probe
    #[unsafe(no_mangle)] pub extern "C" fn ar_code_fast() -> u32 { 7 });
autosar_const!(/// probe
    #[unsafe(no_mangle)] pub static AR_CONST: u32 = 20;);
autosar_const!(asil_d, /// probe
    #[unsafe(no_mangle)] pub static AR_CONST_D: u32 = 21;);
autosar_const_fast!(/// probe
    #[unsafe(no_mangle)] pub static AR_CONST_FAST: u32 = 22;);
autosar_calib!(/// probe
    #[unsafe(no_mangle)] pub static AR_CALIB: u32 = 23;);
autosar_var_init!(/// probe
    #[unsafe(no_mangle)] pub static AR_INIT: u32 = 24;);
autosar_var_init!(qm, /// probe
    #[unsafe(no_mangle)] pub static AR_INIT_QM: u32 = 25;);
autosar_var_init!(asil_d, /// probe
    #[unsafe(no_mangle)] pub static AR_INIT_D: u32 = 26;);
autosar_var_cleared!(/// probe
    #[unsafe(no_mangle)] pub static AR_BSS: u32 = 0;);
autosar_var_cleared!(asil_b, /// probe
    #[unsafe(no_mangle)] pub static AR_BSS_B: u32 = 0;);
autosar_var_no_init!(/// probe
    #[unsafe(no_mangle)] pub static AR_NOINIT: u32 = 0;);
autosar_var_no_init!(asil_c, /// probe
    #[unsafe(no_mangle)] pub static AR_NOINIT_C: u32 = 0;);
autosar_var_fast_init!(/// probe
    #[unsafe(no_mangle)] pub static AR_FAST_INIT: u32 = 27;);
autosar_var_fast_cleared!(/// probe
    #[unsafe(no_mangle)] pub static AR_FAST_BSS: u32 = 0;);
autosar_var_fast_no_init!(/// probe
    #[unsafe(no_mangle)] pub static AR_FAST_NOINIT: u32 = 0;);
"""
            )
            tc_rs = td_path / "tc_probe.rs"
            tc_obj = td_path / "tc_probe.o"
            tc_rs.write_text(tc_src, encoding="utf-8")
            proc = subprocess.run(
                [rustc, "--edition", "2024", "--crate-type", "lib", "--emit=obj", "-D", "warnings", str(tc_rs), "-o", str(tc_obj)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=f"TriCore placement macros failed:\n{proc.stderr}")
            obj_bytes = tc_obj.read_bytes()
            for expected_sec in (
                b".data_tc1\x00",
                b".bss_tc2\x00",
                b".noinit_tc3\x00",
                b".pspr_code_tc4\x00",
                b".dlmu_data_tc5\x00",
                b".dlmu_bss_tc0\x00",
                b".dlmu_noinit_tc1\x00",
                b".shared_data\x00",
                b".shared_bss\x00",
                b".shared_noinit\x00",
                b".cal_overlay\x00",
                b".sdata\x00",
                b".sbss\x00",
                b".sdata2\x00",
                b".sdata3\x00",
                b".sbss3\x00",
                b".sdata4\x00",
                b".sbss4\x00",
                b".text.autosar_code\x00",
                b".autosar_code_qm\x00",
                b".autosar_code_asil_a\x00",
                b".autosar_code_asil_b\x00",
                b".autosar_code_asil_c\x00",
                b".autosar_code_asil_d\x00",
                b".text_fast.autosar_code_fast\x00",
                b".rodata.autosar_const\x00",
                b".autosar_const_asil_d\x00",
                b".srodata.autosar_const_fast\x00",
                b".data.autosar_data\x00",
                b".autosar_data_qm\x00",
                b".autosar_data_asil_d\x00",
                b".bss.autosar_bss\x00",
                b".autosar_bss_asil_b\x00",
                b".noinit.autosar_noinit\x00",
                b".autosar_noinit_asil_c\x00",
                b".sdata.autosar_var_fast\x00",
                b".sbss.autosar_var_fast\x00",
                b".noinit.autosar_var_fast\x00",
            ):
                self.assertIn(expected_sec, obj_bytes, msg=f"Missing section {expected_sec!r} in TriCore object")

            # Compile RH850 placement macros under #![deny(missing_docs)] and emit an object file.
            rh_src = (
                "#![no_std]\n#![deny(missing_docs)]\n//! RH850 placement macro probe.\n"
                + rh850_placement
                + """
pe_lram_data!(pe0, /// probe
    #[unsafe(no_mangle)] pub static PE0_D: u32 = 1;);
pe_lram_bss!(pe3, /// probe
    #[unsafe(no_mangle)] pub static PE3_B: u32 = 0;);
shared_data!(/// probe
    #[unsafe(no_mangle)] pub static SH_D: u32 = 2;);
shared_bss!(/// probe
    #[unsafe(no_mangle)] pub static SH_B: u32 = 0;);
shared_noinit!(/// probe
    #[unsafe(no_mangle)] pub static SH_N: u32 = 0;);
cluster1_data!(/// probe
    #[unsafe(no_mangle)] pub static C1_D: u32 = 3;);
cluster1_bss!(/// probe
    #[unsafe(no_mangle)] pub static C1_B: u32 = 0;);
cluster1_noinit!(/// probe
    #[unsafe(no_mangle)] pub static C1_N: u32 = 0;);
gp_sdata!(/// probe
    #[unsafe(no_mangle)] pub static GP_D: u32 = 4;);
gp_sbss!(/// probe
    #[unsafe(no_mangle)] pub static GP_B: u32 = 0;);
ep_tdata!(/// probe
    #[unsafe(no_mangle)] pub static EP_T: u32 = 5;);
autosar_code!(/// probe
    #[unsafe(no_mangle)] pub extern "C" fn rh_ar_code() -> u32 { 1 });
autosar_code!(qm, /// probe
    #[unsafe(no_mangle)] pub extern "C" fn rh_ar_code_qm() -> u32 { 2 });
autosar_code!(asil_d, /// probe
    #[unsafe(no_mangle)] pub extern "C" fn rh_ar_code_d() -> u32 { 3 });
autosar_code_fast!(/// probe
    #[unsafe(no_mangle)] pub extern "C" fn rh_ar_code_fast() -> u32 { 4 });
autosar_const!(/// probe
    #[unsafe(no_mangle)] pub static RH_AR_CONST: u32 = 10;);
autosar_const!(asil_a, /// probe
    #[unsafe(no_mangle)] pub static RH_AR_CONST_A: u32 = 11;);
autosar_const_fast!(/// probe
    #[unsafe(no_mangle)] pub static RH_AR_CONST_FAST: u32 = 12;);
autosar_calib!(/// probe
    #[unsafe(no_mangle)] pub static RH_AR_CALIB: u32 = 13;);
autosar_var_init!(/// probe
    #[unsafe(no_mangle)] pub static RH_AR_INIT: u32 = 14;);
autosar_var_init!(asil_d, /// probe
    #[unsafe(no_mangle)] pub static RH_AR_INIT_D: u32 = 15;);
autosar_var_cleared!(/// probe
    #[unsafe(no_mangle)] pub static RH_AR_BSS: u32 = 0;);
autosar_var_cleared!(asil_c, /// probe
    #[unsafe(no_mangle)] pub static RH_AR_BSS_C: u32 = 0;);
autosar_var_no_init!(/// probe
    #[unsafe(no_mangle)] pub static RH_AR_NOINIT: u32 = 0;);
autosar_var_no_init!(asil_b, /// probe
    #[unsafe(no_mangle)] pub static RH_AR_NOINIT_B: u32 = 0;);
autosar_var_fast_init!(/// probe
    #[unsafe(no_mangle)] pub static RH_AR_FAST_INIT: u32 = 16;);
autosar_var_fast_cleared!(/// probe
    #[unsafe(no_mangle)] pub static RH_AR_FAST_BSS: u32 = 0;);
autosar_var_fast_no_init!(/// probe
    #[unsafe(no_mangle)] pub static RH_AR_FAST_NOINIT: u32 = 0;);
"""
            )
            rh_rs = td_path / "rh_probe.rs"
            rh_obj = td_path / "rh_probe.o"
            rh_rs.write_text(rh_src, encoding="utf-8")
            proc = subprocess.run(
                [rustc, "--edition", "2024", "--crate-type", "lib", "--emit=obj", "-D", "warnings", str(rh_rs), "-o", str(rh_obj)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=f"RH850 placement macros failed:\n{proc.stderr}")
            rh_bytes = rh_obj.read_bytes()
            for expected_sec in (
                b".data_pe0\x00",
                b".bss_pe3\x00",
                b".shared_data\x00",
                b".shared_bss\x00",
                b".shared_noinit\x00",
                b".cluster1_data\x00",
                b".cluster1_bss\x00",
                b".cluster1_noinit\x00",
                b".sdata\x00",
                b".sbss\x00",
                b".tdata\x00",
                b".text.autosar_code\x00",
                b".autosar_code_qm\x00",
                b".autosar_code_asil_d\x00",
                b".text_fast.autosar_code_fast\x00",
                b".rodata.autosar_const\x00",
                b".autosar_const_asil_a\x00",
                b".srodata.autosar_const_fast\x00",
                b".cal_overlay\x00",
                b".data.autosar_data\x00",
                b".autosar_data_asil_d\x00",
                b".bss.autosar_bss\x00",
                b".autosar_bss_asil_c\x00",
                b".noinit.autosar_noinit\x00",
                b".autosar_noinit_asil_b\x00",
                b".sdata.autosar_var_fast\x00",
                b".sbss.autosar_var_fast\x00",
                b".noinit.autosar_var_fast\x00",
            ):
                self.assertIn(expected_sec, rh_bytes, msg=f"Missing section {expected_sec!r} in RH850 object")

    def test_bsp_linker_scripts_define_mpu_partitions_and_rh850_calibration(self) -> None:
        tricore_scripts = (
            "bsp/tricore-tc3xx/memory.x",
            "bsp/tricore-tc4xx/memory.x",
            "bsp/tricore-tc3xx/aurix-tc3xx-illd.ld",
            "bsp/tricore-tc4xx/aurix-tc4dx-illd.ld",
            "bsp/tricore-tc3xx/qemu-testboard.x",
            "runtime/c/ld/tricore_default.ld",
            "bsp/tricore-tc4xx/ram-hil.x",
            "bsp/tricore-tc4xx/ram-hil-std.x",
        )
        rh850_scripts = (
            "bsp/rh850-u2x/memory.x",
            "runtime/c/ld/rh850_default.ld",
            "bsp/rh850-u2x/ram-hil-u2b.x",
            "bsp/rh850-u2x/ram-hil-u2b-std.x",
        )
        partitions = (("QM", "qm"), ("ASIL_A", "asil_a"), ("ASIL_B", "asil_b"), ("ASIL_C", "asil_c"), ("ASIL_D", "asil_d"))

        for rel in tricore_scripts:
            text = (ROOT / rel).read_text(encoding="utf-8")
            self.assertIn(".text_fast .text_fast.*", text, msg=f"{rel} missing .text_fast mapping")
            self.assertIn("__CAL_OVERLAY_BEGIN = .;", text, msg=f"{rel} missing __CAL_OVERLAY_BEGIN")
            self.assertIn("__CAL_OVERLAY_END = .;", text, msg=f"{rel} missing __CAL_OVERLAY_END")
            for p_u, p_l in partitions:
                for kind_l, kind_u in (
                    ("code", "CODE"),
                    ("const", "CONST"),
                    ("data", "DATA"),
                    ("bss", "BSS"),
                    ("noinit", "NOINIT"),
                ):
                    noload = " (NOLOAD)" if kind_l in ("bss", "noinit") else ""
                    self.assertIn(
                        f".autosar_{kind_l}_{p_l}{noload} : ALIGN(8)",
                        text,
                        msg=f"{rel} missing 8-byte aligned .autosar_{kind_l}_{p_l}",
                    )
                    self.assertIn(f"__AUTOSAR_{kind_u}_{p_u}_BEGIN = .;", text, msg=f"{rel} missing BEGIN")
                    self.assertIn(f"__AUTOSAR_{kind_u}_{p_u}_END = .;", text, msg=f"{rel} missing END")
                self.assertIn(f"__AUTOSAR_DATA_{p_u}_LMA = LOADADDR(.autosar_data_{p_l});", text)
                self.assertIn(f"ADDR(.autosar_bss_{p_l})", text, msg=f"{rel} missing clear table entry for .autosar_bss_{p_l}")
                self.assertNotIn(f"ADDR(.autosar_noinit_{p_l})", text, msg=f"{rel} must not clear .autosar_noinit_{p_l}")

        for rel in rh850_scripts:
            text = (ROOT / rel).read_text(encoding="utf-8")
            self.assertIn(".text_fast .text_fast.*", text, msg=f"{rel} missing .text_fast mapping")
            self.assertIn(".srodata .srodata.*", text, msg=f"{rel} missing .srodata mapping")
            self.assertIn(".cal_overlay : ALIGN(4)", text, msg=f"{rel} missing .cal_overlay")
            self.assertIn("__CAL_OVERLAY_BEGIN = .;", text, msg=f"{rel} missing __CAL_OVERLAY_BEGIN")
            self.assertIn("__CAL_OVERLAY_END = .;", text, msg=f"{rel} missing __CAL_OVERLAY_END")
            self.assertIn("__CAL_OVERLAY_LMA = LOADADDR(.cal_overlay);", text, msg=f"{rel} missing __CAL_OVERLAY_LMA")
            for p_u, p_l in partitions:
                for kind_l, kind_u in (
                    ("code", "CODE"),
                    ("const", "CONST"),
                    ("data", "DATA"),
                    ("bss", "BSS"),
                    ("noinit", "NOINIT"),
                ):
                    noload = " (NOLOAD)" if kind_l in ("bss", "noinit") else ""
                    self.assertIn(
                        f".autosar_{kind_l}_{p_l}{noload} : ALIGN(4)",
                        text,
                        msg=f"{rel} missing 4-byte aligned .autosar_{kind_l}_{p_l}",
                    )
                    self.assertIn(f"__AUTOSAR_{kind_u}_{p_u}_BEGIN = .;", text, msg=f"{rel} missing BEGIN")
                    self.assertIn(f"__AUTOSAR_{kind_u}_{p_u}_END = .;", text, msg=f"{rel} missing END")
                self.assertIn(f"__AUTOSAR_DATA_{p_u}_LMA = LOADADDR(.autosar_data_{p_l});", text)

    def test_multicore_demo_uses_hal_macros_without_manual_link_section(self) -> None:
        demo = (ROOT / "examples/cargo-multicore-demo/src/main.rs").read_text(encoding="utf-8")
        self.assertNotIn("link_section", demo, msg="multicore demo must not hand-write link_section")
        self.assertIn("rustauto_tricore::dlmu_bss!", demo)
        self.assertIn("rustauto_rh850::shared_bss!", demo)


if __name__ == "__main__":
    unittest.main()
