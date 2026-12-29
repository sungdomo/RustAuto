#!/usr/bin/env python3
"""Verify TriCore TC3xx/TC4xx multi-core flash ELF layout, UCB BMHD CRC32, copy/clear tables, and _start disassembly."""

import argparse
import json
import re
import struct
import sys
import zlib
from pathlib import Path

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

import elf32_util  # noqa: E402

COPY_SECTIONS = (".pspr_code", ".data", ".sdata", ".sdata3", ".sdata4")
CLEAR_SECTIONS = (".bss", ".sbss", ".sbss3", ".sbss4")
SDA_PAIRS = (
    (".sdata", ".sbss", "_SMALL_DATA_"),
    (".sdata3", ".sbss3", "_SMALL_DATA3_"),
    (".sdata4", ".sbss4", "_SMALL_DATA4_"),
)
REQUIRED_START_RELOCS = (
    "__STACK_BEGIN",
    "_SMALL_DATA_",
    "_SMALL_DATA2_",
    "_SMALL_DATA3_",
    "_SMALL_DATA4_",
    "__CSA_BEGIN",
    "__CSA_END",
    "__ISTACK0",
    "__TRAPTAB_CPU0",
    "__INTTAB_CPU0",
    "__init_array_start",
    "__init_array_end",
    "__copy_table",
    "__clear_table",
)
MULTICORE_SYMBOLS = (
    "__CSA1_BEGIN",
    "__CSA1_END",
    "__CSA2_BEGIN",
    "__CSA2_END",
    "__CSA3_BEGIN",
    "__CSA3_END",
    "__CSA4_BEGIN",
    "__CSA4_END",
    "__CSA5_BEGIN",
    "__CSA5_END",
    "__USTACK1",
    "__USTACK2",
    "__USTACK3",
    "__USTACK4",
    "__USTACK5",
    "__ISTACK0",
    "__ISTACK1",
    "__ISTACK2",
    "__ISTACK3",
    "__ISTACK4",
    "__ISTACK5",
    "rust_main_core1",
    "rust_main_core2",
    "rust_main_core3",
    "rust_main_core4",
    "rust_main_core5",
)

BMHD_ID = 0xB359
BMHD_CONFIRMATION_CODES = (0x43211234, 0x57B5327F)
CONFIRMATION_UNLOCKED = 0x43211234
CONFIRMATION_CONFIRMED = 0x57B5327F
SWAP_MARKERS = (0x00000055, 0x000000AA)
EF_TRICORE_TC18 = 0x80000
EF_TRICORE_TC162 = 0x100000
SHF_ALLOC = 0x2

TC3XX_UCB_SECTION_ADDRS = {
    ".ucb_pflash_orig": 0xAF402000,
    ".ucb_dflash_orig": 0xAF402200,
    ".ucb_dbg_orig": 0xAF402400,
    ".ucb_swap_orig": 0xAF402E00,
    ".ucb_pflash_copy": 0xAF403000,
    ".ucb_dflash_copy": 0xAF403200,
    ".ucb_dbg_copy": 0xAF403400,
    ".ucb_swap_copy": 0xAF403E00,
}

TC4XX_UCB_SECTION_ADDRS = {
    ".ucb_swap_orig": 0xAE402000,
    ".ucb_swap_copy": 0xAE402800,
    ".ucb_pflash_orig": 0xAE405800,
    ".ucb_pflash_copy": 0xAE406000,
    ".ucb_dflash_orig": 0xAE406800,
    ".ucb_dflash_copy": 0xAE407000,
    ".ucb_dbg_orig": 0xAE407800,
    ".ucb_dbg_copy": 0xAE408000,
}


def _parse_elf32_checked(data: bytes, *, path: Path | None = None) -> elf32_util.Elf32:
    try:
        elf = elf32_util.parse_elf32_bytes(data, path=str(path) if path is not None else None)
        elf.program_headers()
        elf.section_headers()
        return elf
    except ValueError as exc:
        raise AssertionError(str(exc)) from exc


def section_lma(sec: elf32_util.SectionHeader, phdrs: list[elf32_util.ProgramHeader]) -> int:
    vaddr = sec.sh_addr
    off = sec.sh_offset
    size = sec.sh_size
    for ph in phdrs:
        if ph.p_type != elf32_util.PT_LOAD:
            continue
        if (
            ph.p_vaddr <= vaddr
            and vaddr + size <= ph.p_vaddr + ph.p_filesz
            and ph.p_offset <= off
            and off + size <= ph.p_offset + ph.p_filesz
        ):
            return ph.p_paddr + (vaddr - ph.p_vaddr)
    raise AssertionError(f"Section {sec.name} (0x{vaddr:08x}) not covered by PT_LOAD")


def extract_function_disasm(dis_text: str, func_name: str) -> str:
    lines = dis_text.splitlines()
    collecting = False
    out = []
    start_pat = re.compile(rf"^[0-9a-fA-F]+\s+<{re.escape(func_name)}>:\s*$")
    any_sym_pat = re.compile(r"^[0-9a-fA-F]+\s+<([^>]+)>:\s*$")
    for line in lines:
        if not collecting:
            if start_pat.match(line):
                collecting = True
                out.append(line)
            continue
        if line.startswith("Disassembly of section "):
            break
        m = any_sym_pat.match(line)
        if m and not m.group(1).startswith(".L"):
            break
        out.append(line)
    if not out:
        raise AssertionError(f"Function <{func_name}> not found in disassembly")
    return "\n".join(out)


def parse_imm(token: str) -> int:
    return int(token.strip(), 0)


def verify_bmhd_section(elf: elf32_util.Elf32, bmhd_sec: elf32_util.SectionHeader) -> None:
    """Verify .bmhd_0 placement in UCB space, BMHDID, IEEE 802.3 CRC32, and inverted CRC32."""
    addr = bmhd_sec.sh_addr
    assert not (0x80000000 <= addr < 0x80400000), (
        f".bmhd_0 must be placed in UCB memory, not PFLASH: 0x{addr:08x}"
    )
    blob = elf.section_bytes(bmhd_sec.name)
    assert len(blob) >= 512, f".bmhd_0 too small ({len(blob)} bytes, expected 512)"

    is_tc4xx = elf.e_flags == EF_TRICORE_TC18
    if is_tc4xx:
        assert 0xAE404800 <= addr < 0xAE406000, (
            f"TC4xx .bmhd_0 out of DMU UCB range (0xAE404800..0xAE406000): 0x{addr:08x}"
        )
        sal, _bmi, bmhdid, _stad, crcbmhd, crcbmhd_n = struct.unpack_from("<IHHIII", blob, 0)
        assert sal == addr, f"TC4xx BMHD SAL (0x{sal:08x}) != section address (0x{addr:08x})"
        expected_crc = zlib.crc32(blob[:12]) & 0xFFFFFFFF
    else:
        assert 0xAF400000 <= addr < 0xAF402000, (
            f"TC3xx .bmhd_0 out of UCB range (0xAF400000..0xAF402000): 0x{addr:08x}"
        )
        _bmi, bmhdid, _stad, crcbmhd, crcbmhd_n = struct.unpack_from("<HHIII", blob, 0)
        expected_crc = zlib.crc32(blob[:8]) & 0xFFFFFFFF

    assert bmhdid == BMHD_ID, f".bmhd_0 invalid BMHDID: 0x{bmhdid:04x} != 0x{BMHD_ID:04x}"
    assert crcbmhd == expected_crc, (
        f".bmhd_0 CRC32 mismatch: got 0x{crcbmhd:08x}, expected 0x{expected_crc:08x}"
    )
    expected_inv = (~expected_crc) & 0xFFFFFFFF
    assert crcbmhd_n == expected_inv, (
        f".bmhd_0 inverted CRC32 mismatch: got 0x{crcbmhd_n:08x}, expected 0x{expected_inv:08x}"
    )
    (confirmation,) = struct.unpack_from("<I", blob, 0x1F0)
    assert confirmation in BMHD_CONFIRMATION_CODES, (
        f".bmhd_0 invalid confirmation code: 0x{confirmation:08x}"
    )


def verify_ucb_block_section(elf: elf32_util.Elf32, sec: elf32_util.SectionHeader) -> None:
    """Verify UCB_SWAP, UCB_PFLASH, UCB_DFLASH, or UCB_DBG section placement, CRC32, and lockout safety."""
    is_tc4xx = elf.e_flags == EF_TRICORE_TC18
    addr_map = TC4XX_UCB_SECTION_ADDRS if is_tc4xx else TC3XX_UCB_SECTION_ADDRS
    expected_addr = addr_map[sec.name]
    assert sec.sh_addr == expected_addr, (
        f"{sec.name} placed at 0x{sec.sh_addr:08x}, expected silicon address 0x{expected_addr:08x}"
    )
    blob = elf.section_bytes(sec.name)
    assert len(blob) == 512, f"{sec.name} must be 512 bytes, got {len(blob)}"

    pw = struct.unpack_from("<8I", blob, 0x100)
    pw_nonzero = any(w != 0 for w in pw)
    sal = struct.unpack_from("<I", blob, 0x120)[0] if is_tc4xx else 0
    if is_tc4xx:
        assert sal == expected_addr, (
            f"TC4xx {sec.name} SAL (0x{sal:08x}) != section address (0x{expected_addr:08x})"
        )

    crc, crc_n, confirmation = struct.unpack_from("<III", blob, 0x1E8)
    assert confirmation in BMHD_CONFIRMATION_CODES, (
        f"{sec.name} invalid confirmation code: 0x{confirmation:08x}"
    )
    if confirmation == CONFIRMATION_CONFIRMED:
        assert pw_nonzero, f"{sec.name} is CONFIRMED with an all-zero password (permanent lockout risk)"

    if sec.name.startswith(".ucb_swap_"):
        entries_raw = struct.unpack_from("<64I", blob, 0x000)
        crc_words = (sal, *entries_raw, *pw)
        markerl, markerh, confl, confh = entries_raw[0:4]
        assert markerl in SWAP_MARKERS, f"{sec.name} invalid entry 0 markerl: 0x{markerl:08x}"
        assert markerh == expected_addr, (
            f"{sec.name} entry 0 markerh (0x{markerh:08x}) != 0x{expected_addr:08x}"
        )
        assert confl in BMHD_CONFIRMATION_CODES, f"{sec.name} entry 0 invalid confirmationl: 0x{confl:08x}"
        assert confh == expected_addr + 8, (
            f"{sec.name} entry 0 confirmationh (0x{confh:08x}) != 0x{expected_addr + 8:08x}"
        )
    elif sec.name.startswith(".ucb_pflash_"):
        procon = struct.unpack_from("<8I", blob, 0x000)
        crc_words = (sal, *procon, *pw)
    elif sec.name.startswith(".ucb_dflash_"):
        procond, proconhsmcfg = struct.unpack_from("<2I", blob, 0x000)
        crc_words = (sal, procond, proconhsmcfg, *pw)
    elif sec.name.startswith(".ucb_dbg_"):
        (procondbg,) = struct.unpack_from("<I", blob, 0x000)
        if (procondbg & 1) != 0:
            assert pw_nonzero, f"{sec.name} enables OCDSDIS debug lock with an all-zero password"
        crc_words = (sal, procondbg, *pw)
    else:
        raise AssertionError(f"Unsupported UCB section: {sec.name}")

    expected_crc = zlib.crc32(struct.pack(f"<{len(crc_words)}I", *crc_words)) & 0xFFFFFFFF
    expected_inv = (~expected_crc) & 0xFFFFFFFF
    assert crc == expected_crc, f"{sec.name} CRC32 mismatch: got 0x{crc:08x}, expected 0x{expected_crc:08x}"
    assert crc_n == expected_inv, (
        f"{sec.name} inverted CRC32 mismatch: got 0x{crc_n:08x}, expected 0x{expected_inv:08x}"
    )


def verify_monotonic_pflash_sections(shdrs: list[elf32_util.SectionHeader]) -> None:
    """Verify allocated PFLASH sections have monotonically non-decreasing addresses and .traptab_tc0 < .inttab_tc0."""
    pflash_secs = [
        sh
        for sh in shdrs
        if sh.name and (sh.sh_flags & SHF_ALLOC) and (0x80000000 <= sh.sh_addr < 0x81000000)
    ]
    prev_name = ""
    prev_addr = -1
    for sh in pflash_secs:
        assert sh.sh_addr >= prev_addr, (
            f"Non-monotonic PFLASH section order: {sh.name} (0x{sh.sh_addr:08x}) "
            f"follows {prev_name} (0x{prev_addr:08x})"
        )
        prev_name = sh.name
        prev_addr = sh.sh_addr

    by_name = {sh.name: sh for sh in pflash_secs}
    if ".traptab_tc0" in by_name and ".inttab_tc0" in by_name:
        trap_sh = by_name[".traptab_tc0"]
        int_sh = by_name[".inttab_tc0"]
        if trap_sh.sh_size > 0:
            assert trap_sh.sh_addr + trap_sh.sh_size <= int_sh.sh_addr, (
                f".traptab_tc0 (0x{trap_sh.sh_addr:08x}, size 0x{trap_sh.sh_size:x}) "
                f"must precede .inttab_tc0 (0x{int_sh.sh_addr:08x})"
            )
        else:
            assert trap_sh.sh_addr <= int_sh.sh_addr, (
                f".traptab_tc0 (0x{trap_sh.sh_addr:08x}) "
                f"must not follow .inttab_tc0 (0x{int_sh.sh_addr:08x})"
            )


def verify_flash_elf(
    elf_path: Path,
    dis_path: Path,
    obj_path: Path | None = None,
    *,
    require_bmhd: bool = False,
    crc_manifest: Path | None = None,
) -> None:
    elf_bytes = elf_path.read_bytes()
    elf = _parse_elf32_checked(elf_bytes, path=elf_path)
    shdrs = elf.section_headers()
    secs = {sh.name: sh for sh in shdrs if sh.name}
    syms = elf.symbols()
    phdrs = elf.program_headers()
    is_tc4xx = elf.e_flags == EF_TRICORE_TC18

    # 1. Verify monotonic PFLASH layout, non-empty 256-byte aligned .traptab_tc0, and UCB BMHD.
    verify_monotonic_pflash_sections(shdrs)
    if ".traptab_tc0" not in secs:
        raise AssertionError("Missing required section: .traptab_tc0")
    traptab = secs[".traptab_tc0"]
    assert traptab.sh_size >= 256 and traptab.sh_addr % 256 == 0, (
        f".traptab_tc0 must be >= 256 bytes and 256-byte aligned: "
        f"addr=0x{traptab.sh_addr:08x} size={traptab.sh_size}"
    )
    traptab_sym = syms.get("__TRAPTAB_CPU0")
    start_sym = syms.get("_start")
    assert traptab_sym == traptab.sh_addr, (
        f"__TRAPTAB_CPU0 (0x{traptab_sym or 0:08x}) != .traptab_tc0 (0x{traptab.sh_addr:08x})"
    )
    if start_sym is not None:
        assert traptab_sym != start_sym, (
            f"__TRAPTAB_CPU0 (0x{traptab_sym:08x}) must not alias _start"
        )
    if ".bmhd_0" in secs and secs[".bmhd_0"].sh_size > 0:
        verify_bmhd_section(elf, secs[".bmhd_0"])
    elif require_bmhd:
        raise AssertionError("Missing required non-empty .bmhd_0 section in UCB memory")

    ucb_map = TC4XX_UCB_SECTION_ADDRS if is_tc4xx else TC3XX_UCB_SECTION_ADDRS
    for ucb_name in ucb_map:
        if ucb_name in secs and secs[ucb_name].sh_size > 0:
            verify_ucb_block_section(elf, secs[ucb_name])

    # 2. Verify required sections exist, are non-empty, 4-byte aligned, and placed in expected regions.
    for name in COPY_SECTIONS + CLEAR_SECTIONS + (".clear_sec", ".copy_sec", ".csa"):
        if name not in secs:
            raise AssertionError(f"Missing required section: {name}")

    pspr = secs[".pspr_code"]
    assert 0x70100000 <= pspr.sh_addr < 0x70110000, f".pspr_code VMA out of PSPR0: 0x{pspr.sh_addr:08x}"
    assert pspr.sh_size > 0 and pspr.sh_addr % 4 == 0 and pspr.sh_size % 4 == 0, (
        f".pspr_code invalid size/alignment: addr=0x{pspr.sh_addr:08x} size={pspr.sh_size}"
    )

    for name in (".data", ".sdata", ".sdata3", ".sdata4", ".bss", ".sbss", ".sbss3", ".sbss4"):
        s = secs[name]
        assert 0x70000000 <= s.sh_addr < 0x7003C000, f"{name} VMA out of DSPR0: 0x{s.sh_addr:08x}"
        assert s.sh_size > 0, f"{name} must be non-empty in flash verification test"
        assert s.sh_addr % 4 == 0 and s.sh_size % 4 == 0, (
            f"{name} must be 4-byte aligned: addr=0x{s.sh_addr:08x} size={s.sh_size}"
        )

    csa = secs[".csa"]
    assert 0x70000000 <= csa.sh_addr < 0x7003C000, f".csa out of DSPR0: 0x{csa.sh_addr:08x}"
    assert csa.sh_addr % 64 == 0 and csa.sh_size % 64 == 0 and csa.sh_size >= 128, (
        f".csa invalid alignment/size: addr=0x{csa.sh_addr:08x} size={csa.sh_size}"
    )
    csa_begin = syms.get("__CSA_BEGIN")
    csa_end = syms.get("__CSA_END")
    assert csa_begin is not None and csa_end is not None, "Missing __CSA_BEGIN/__CSA_END"
    assert 0x70000000 <= csa_begin < csa_end <= 0x7003C000, (
        f"CSA symbols out of 0x7000_0000 DSPR0 range: 0x{csa_begin:08x}..0x{csa_end:08x}"
    )
    assert (csa_end - csa_begin) % 64 == 0, "CSA size must be a multiple of 64 bytes"

    # 3. Verify paired .sdata* and .sbss* contiguity and 16-bit signed SDA offset range.
    for sdata_name, sbss_name, base_sym in SDA_PAIRS:
        sd = secs[sdata_name]
        sb = secs[sbss_name]
        base = syms.get(base_sym)
        assert base is not None, f"Missing SDA base symbol {base_sym}"
        assert base == sd.sh_addr, f"{base_sym} (0x{base:08x}) != {sdata_name} (0x{sd.sh_addr:08x})"
        assert sb.sh_addr == sd.sh_addr + sd.sh_size, (
            f"{sbss_name} (0x{sb.sh_addr:08x}) is not contiguous with {sdata_name} end (0x{sd.sh_addr + sd.sh_size:08x})"
        )
        span = (sb.sh_addr + sb.sh_size) - base
        assert span < 0x8000, f"SDA group {sdata_name}+{sbss_name} exceeds 16-bit signed range: {span}"

    # 4. Verify __copy_table entries in .copy_sec.
    copy_sec = secs[".copy_sec"]
    assert 0x80000000 <= copy_sec.sh_addr < 0x80400000, f".copy_sec not in PFLASH: 0x{copy_sec.sh_addr:08x}"
    assert syms.get("__copy_table") == copy_sec.sh_addr, "__copy_table symbol must match .copy_sec address"
    copy_blob = elf.section_bytes(".copy_sec")
    copy_entries = []
    terminated = False
    for off in range(0, len(copy_blob), 12):
        src, dst, length = struct.unpack_from("<III", copy_blob, off)
        if src == 0xFFFFFFFF and dst == 0xFFFFFFFF and length == 0xFFFFFFFF:
            terminated = True
            break
        copy_entries.append((src, dst, length))
    assert terminated, "__copy_table missing (-1, -1, -1) terminator"

    copy_by_dst: dict[int, tuple[int, int]] = {}
    for src, dst, length in copy_entries:
        if length == 0 and dst in copy_by_dst:
            continue
        copy_by_dst[dst] = (src, length)

    expected_copy = list(COPY_SECTIONS)
    if "__llvm_prf_data" in secs:
        prf_data = secs["__llvm_prf_data"]
        if prf_data.sh_size > 0 and 0x70000000 <= prf_data.sh_addr < 0x7003C000:
            expected_copy.append("__llvm_prf_data")

    for name in expected_copy:
        s = secs[name]
        expected_lma = section_lma(s, phdrs)
        assert s.sh_addr in copy_by_dst, f"Missing __copy_table entry for {name} (dst=0x{s.sh_addr:08x})"
        got_src, got_len = copy_by_dst[s.sh_addr]
        assert got_src == expected_lma, (
            f"__copy_table src mismatch for {name}: got 0x{got_src:08x}, expected LMA 0x{expected_lma:08x}"
        )
        assert 0x80000000 <= got_src < 0x80400000, f"__copy_table src for {name} not in PFLASH: 0x{got_src:08x}"
        assert got_len == s.sh_size, f"__copy_table len mismatch for {name}: got {got_len}, expected {s.sh_size}"

    # 5. Verify __clear_table entries in .clear_sec.
    clear_sec = secs[".clear_sec"]
    assert 0x80000000 <= clear_sec.sh_addr < 0x80400000, f".clear_sec not in PFLASH: 0x{clear_sec.sh_addr:08x}"
    assert syms.get("__clear_table") == clear_sec.sh_addr, "__clear_table symbol must match .clear_sec address"
    clear_blob = elf.section_bytes(".clear_sec")
    clear_entries = []
    terminated = False
    for off in range(0, len(clear_blob), 8):
        dst, length = struct.unpack_from("<II", clear_blob, off)
        if dst == 0xFFFFFFFF and length == 0xFFFFFFFF:
            terminated = True
            break
        clear_entries.append((dst, length))
    assert terminated, "__clear_table missing (-1, -1) terminator"

    clear_by_dst: dict[int, int] = {}
    for dst, length in clear_entries:
        if length == 0 and dst in clear_by_dst:
            continue
        clear_by_dst[dst] = length

    expected_clear = list(CLEAR_SECTIONS)
    for prf_sec_name in ("__llvm_prf_cnts", "__llvm_prf_bits"):
        if prf_sec_name in secs and secs[prf_sec_name].sh_size > 0:
            expected_clear.append(prf_sec_name)

    for name in expected_clear:
        s = secs[name]
        assert s.sh_addr in clear_by_dst, f"Missing __clear_table entry for {name} (dst=0x{s.sh_addr:08x})"
        got_len = clear_by_dst[s.sh_addr]
        assert got_len == s.sh_size, f"__clear_table len mismatch for {name}: got {got_len}, expected {s.sh_size}"

    # 6. Verify multi-core startup symbols.
    missing_mc = [sym for sym in MULTICORE_SYMBOLS if sym not in syms]
    if missing_mc:
        raise AssertionError(f"Missing multi-core startup symbols: {missing_mc}")

    # 7. Verify _start disassembly instructions, vector registers, and table references.
    start_dis = extract_function_disasm(dis_path.read_text(encoding="utf-8"), "_start")
    required_patterns = [
        ("disable", r"\bdisable\b"),
        ("mfcr CORE_ID (0xFE1C)", r"\bmfcr\s+d\d+,\s*(-484|0xfe1c|65052)\b"),
        ("mov.a a0", r"\bmov\.a\s+a0,"),
        ("mov.a a1", r"\bmov\.a\s+a1,"),
        ("mov.a a8", r"\bmov\.a\s+a8,"),
        ("mov.a a9", r"\bmov\.a\s+a9,"),
        ("mov.a a10", r"\bmov\.a\s+a10,"),
        ("mtcr PCXI (0xFE00)", r"\bmtcr\s+(-512|0xfe00|65024)\b"),
        ("mtcr BIV (0xFE20)", r"\bmtcr\s+(-480|0xfe20|65056)\b"),
        ("mtcr BTV (0xFE24)", r"\bmtcr\s+(-476|0xfe24|65060)\b"),
        ("mtcr ISP (0xFE28)", r"\bmtcr\s+(-472|0xfe28|65064)\b"),
        ("mtcr FCX (0xFE38)", r"\bmtcr\s+(-456|0xfe38|65080)\b"),
        ("mtcr LCX (0xFE3C)", r"\bmtcr\s+(-452|0xfe3c|65084)\b"),
        ("calli (.init_array)", r"\bcalli\s+a\d+\b"),
        ("isync", r"\bisync\b"),
    ]
    if is_tc4xx:
        required_patterns.append(("mtcr BHV (0xB010)", r"\bmtcr\s+(-20464|0xb010|45072)\b"))

    for label, pat in required_patterns:
        if not re.search(pat, start_dis, re.IGNORECASE):
            raise AssertionError(f"_start disassembly missing required instruction: {label}")

    # Reconstruct 32-bit addresses formed by movh d<r>, hi + addi d<r>, d<r>, lo in _start.
    loaded_addrs = set()
    pending_hi: dict[str, int] = {}
    movh_re = re.compile(r"\bmovh\s+(d\d+),\s*(-?(?:0x[0-9a-fA-F]+|\d+))\b")
    addi_re = re.compile(r"\baddi\s+(d\d+),\s*(d\d+),\s*(-?(?:0x[0-9a-fA-F]+|\d+))\b")
    for line in start_dis.splitlines():
        m = movh_re.search(line)
        if m:
            pending_hi[m.group(1)] = parse_imm(m.group(2))
            continue
        m = addi_re.search(line)
        if m and m.group(1) == m.group(2) and m.group(1) in pending_hi:
            hi = pending_hi.pop(m.group(1))
            lo = parse_imm(m.group(3))
            loaded_addrs.add((((hi & 0xFFFF) << 16) + lo) & 0xFFFFFFFF)

    for tbl_sym in ("__copy_table", "__clear_table"):
        tbl_addr = syms[tbl_sym]
        if tbl_addr not in loaded_addrs:
            raise AssertionError(
                f"_start disassembly does not load {tbl_sym} (0x{tbl_addr:08x}); loaded={sorted(hex(a) for a in loaded_addrs)}"
            )

    # 8. Optionally verify startup object relocations.
    if obj_path is not None:
        obj = _parse_elf32_checked(obj_path.read_bytes(), path=obj_path)
        reloc_syms = obj.relocation_symbols()
        missing_relocs = [s for s in REQUIRED_START_RELOCS if s not in reloc_syms]
        if missing_relocs:
            raise AssertionError(f"{obj_path} missing startup relocations: {missing_relocs}")

    # 9. Optionally verify LSL-declared post-link CRC checksum slots.
    if crc_manifest is not None:
        manifest_data = json.loads(crc_manifest.read_text(encoding="utf-8"))
        try:
            elf32_util.patch_elf32_crcs(
                elf_bytes,
                manifest_data,
                path=str(elf_path),
                verify_only=True,
            )
        except (ValueError, RuntimeError) as exc:
            raise AssertionError(f"LSL CRC manifest verification failed: {exc}") from exc


def _build_bmhd_blob(*, is_tc4xx: bool, ucb_addr: int, corrupt: str | None = None) -> bytes:
    buf = bytearray(512)
    if is_tc4xx:
        hdr = struct.pack("<IHHI", ucb_addr, 0x000F, BMHD_ID, 0x80000000)
        crc = zlib.crc32(hdr) & 0xFFFFFFFF
        inv_crc = (~crc) & 0xFFFFFFFF
        if corrupt == "bad_bmhd_crc":
            crc ^= 1
        elif corrupt == "bad_bmhd_inv_crc":
            inv_crc ^= 1
        buf[0:12] = hdr
        struct.pack_into("<II", buf, 12, crc, inv_crc)
    else:
        hdr = struct.pack("<HHI", 0x00FE, BMHD_ID, 0x80000000)
        crc = zlib.crc32(hdr) & 0xFFFFFFFF
        inv_crc = (~crc) & 0xFFFFFFFF
        if corrupt == "bad_bmhd_crc":
            crc ^= 1
        elif corrupt == "bad_bmhd_inv_crc":
            inv_crc ^= 1
        buf[0:8] = hdr
        struct.pack_into("<II", buf, 8, crc, inv_crc)
    struct.pack_into("<I", buf, 0x1F0, 0x43211234)
    return bytes(buf)


def _build_synthetic_elf(
    corrupt: str | None = None,
    *,
    is_tc4xx: bool = True,
    illd: bool = False,
) -> tuple[bytes, str]:
    """Build a minimal valid 32-bit little-endian TriCore multi-core flash ELF + disassembly for --self-test."""
    pflash = 0x80000000
    dspr = 0x70000000
    pspr = 0x70100000
    ucb_addr = pflash if corrupt == "bmhd_in_pflash" else (0xAE404800 if is_tc4xx else 0xAF400000)

    # Layout addresses
    traptab_addr = pflash + (0x2000 if corrupt == "non_monotonic_pflash" else 0x0100)
    inttab_addr = pflash + (0x0100 if corrupt == "non_monotonic_pflash" else 0x2000)
    clear_addr = pflash + 0x2100
    copy_addr = pflash + 0x2180
    pspr_lma = pflash + 0x2200
    sdata_lma = pflash + 0x2210
    sdata3_lma = pflash + 0x2214
    sdata4_lma = pflash + 0x2218
    data_lma = pflash + 0x221C
    prf_data_lma = pflash + 0x2220

    sdata_vma = dspr + 0x0000
    sbss_vma = dspr + (0x0008 if corrupt == "non_contiguous_sbss" else 0x0004)
    sdata3_vma = sbss_vma + 0x0004
    sbss3_vma = sdata3_vma + 0x0004
    sdata4_vma = sbss3_vma + 0x0004
    sbss4_vma = sdata4_vma + 0x0004
    data_vma = sbss4_vma + 0x0004
    bss_vma = data_vma + 0x0004
    prf_data_vma = bss_vma + 0x0004
    prf_cnts_vma = prf_data_vma + 0x0008
    prf_bits_vma = prf_cnts_vma + 0x0008
    csa_vma = dspr + 0x0080
    csa_size = 0x2000

    pspr_size = 14 if corrupt == "unaligned_pspr" else 16

    clear_entries = [
        (bss_vma, 4),
        (sbss_vma, 4),
        (sbss3_vma, 4),
        (sbss4_vma, 4),
    ]
    if illd and corrupt != "missing_prf_clear":
        clear_entries.append((prf_cnts_vma, 8))
        clear_entries.append((prf_bits_vma, 8))
    clear_entries.append((0xFFFFFFFF, 0xFFFFFFFF))
    clear_bytes = b"".join(struct.pack("<II", d, length) for d, length in clear_entries)

    copy_entries = [
        (pspr_lma, pspr, pspr_size),
        (data_lma, data_vma, 4),
        (sdata_lma, sdata_vma, 4),
        (sdata3_lma, sdata3_vma, 4),
    ]
    if corrupt != "missing_sdata4_copy":
        copy_entries.append((sdata4_lma, sdata4_vma, 4))
    if illd and corrupt != "missing_prf_copy":
        copy_entries.append((prf_data_lma, prf_data_vma, 8))
    copy_entries.append((0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF))
    copy_bytes = b"".join(struct.pack("<III", s, d, length) for s, d, length in copy_entries)

    bmhd_bytes = _build_bmhd_blob(is_tc4xx=is_tc4xx, ucb_addr=ucb_addr, corrupt=corrupt)

    ehdr_size = 52
    phdr_size = 32
    phnum = 8 if illd else 7
    cur = ehdr_size + phnum * phdr_size

    def alloc_blob(blob: bytes) -> tuple[int, int]:
        nonlocal cur
        off = cur
        cur += len(blob)
        return off, len(blob)

    payloads = bytearray()

    def push(blob: bytes) -> tuple[int, int]:
        off, sz = alloc_blob(blob)
        payloads.extend(blob)
        return off, sz

    bmhd_off, bmhd_sz = push(bmhd_bytes)
    clear_off, clear_sz = push(clear_bytes)
    copy_off, copy_sz = push(copy_bytes)
    pspr_off, _ = push(b"\x00" * pspr_size)
    sdata_off, _ = push(b"\x44\x33\x22\x11")
    sdata3_off, _ = push(b"\x88\x77\x66\x55")
    sdata4_off, _ = push(b"\xcc\xbb\xaa\x99")
    data_off, _ = push(b"\x40\x30\x20\x10")
    prf_data_off, _ = push(b"\x01\x02\x03\x04\x05\x06\x07\x08")

    # Symbol table + strtab
    sym_defs = [
        ("", 0),
        ("__clear_table", clear_addr),
        ("__copy_table", copy_addr),
        ("_SMALL_DATA_", sdata_vma),
        ("_SMALL_DATA2_", pflash + 0x2080),
        ("_SMALL_DATA3_", sdata3_vma),
        ("_SMALL_DATA4_", sdata4_vma),
        ("__CSA_BEGIN", csa_vma),
        ("__CSA_END", csa_vma + csa_size),
        ("__STACK_BEGIN", dspr + 0x6000),
        ("_start", pflash + 0x2300),
        ("__TRAPTAB_CPU0", traptab_addr),
        ("__INTTAB_CPU0", inttab_addr),
        ("__init_array_start", pflash + 0x2090),
        ("__init_array_end", pflash + 0x2090),
        ("__CHECKSUM_app", ucb_addr + 0x100),
    ]
    for core in range(1, 6):
        base = 0x70000000 - core * 0x10000000
        sym_defs.extend(
            [
                (f"__CSA{core}_BEGIN", base),
                (f"__CSA{core}_END", base + 0x2000),
                (f"__ISTACK{core}", base + 0x3000),
                (f"__USTACK{core}", base + 0x5000),
                (f"rust_main_core{core}", pflash + 0x2400 + core * 4),
            ]
        )
    if corrupt != "missing_multicore_sym":
        sym_defs.append(("__ISTACK0", dspr + 0x5000))

    strtab = bytearray(b"\0")
    symtab = bytearray()
    for sname, sval in sym_defs:
        if sname:
            soff = len(strtab)
            strtab.extend(sname.encode() + b"\0")
        else:
            soff = 0
        symtab.extend(struct.pack("<IIIBBH", soff, sval, 0, 0x10, 0, 1))

    sym_off, sym_sz = push(bytes(symtab))
    str_off, str_sz = push(bytes(strtab))

    traptab_size = 0 if corrupt == "empty_traptab" else 264
    sec_defs = [
        ("", 0, 0, 0, 0, 0, 0, 0, 0, 0),
        (".bmhd_0", 1, 2, ucb_addr, bmhd_off, bmhd_sz, 0, 0, 4, 0),
        (".traptab_tc0", 1, 6, traptab_addr, clear_off, traptab_size, 0, 0, 256, 0),
        (".inttab_tc0", 1, 6, inttab_addr, clear_off, 0, 0, 0, 8192, 0),
        (".clear_sec", 1, 2, clear_addr, clear_off, clear_sz, 0, 0, 4, 0),
        (".copy_sec", 1, 2, copy_addr, copy_off, copy_sz, 0, 0, 4, 0),
        (".pspr_code", 1, 6, pspr, pspr_off, pspr_size, 0, 0, 4, 0),
        (".sdata", 1, 3, sdata_vma, sdata_off, 4, 0, 0, 4, 0),
        (".sbss", 8, 3, sbss_vma, 0, 4, 0, 0, 4, 0),
        (".sdata3", 1, 3, sdata3_vma, sdata3_off, 4, 0, 0, 4, 0),
        (".sbss3", 8, 3, sbss3_vma, 0, 4, 0, 0, 4, 0),
        (".sdata4", 1, 3, sdata4_vma, sdata4_off, 4, 0, 0, 4, 0),
        (".sbss4", 8, 3, sbss4_vma, 0, 4, 0, 0, 4, 0),
        (".data", 1, 3, data_vma, data_off, 4, 0, 0, 4, 0),
        (".bss", 8, 3, bss_vma, 0, 4, 0, 0, 4, 0),
        (".csa", 8, 3, csa_vma, 0, csa_size, 0, 0, 64, 0),
    ]
    if illd:
        sec_defs.extend(
            [
                ("__llvm_prf_data", 1, 3, prf_data_vma, prf_data_off, 8, 0, 0, 8, 0),
                ("__llvm_prf_cnts", 8, 3, prf_cnts_vma, 0, 8, 0, 0, 8, 0),
                ("__llvm_prf_bits", 8, 3, prf_bits_vma, 0, 8, 0, 0, 8, 0),
            ]
        )

    strtab_idx = len(sec_defs) + 1
    sec_defs.extend(
        [
            (".symtab", elf32_util.SHT_SYMTAB, 0, 0, sym_off, sym_sz, strtab_idx, 1, 4, 16),
            (".strtab", 3, 0, 0, str_off, str_sz, 0, 0, 1, 0),
            (".shstrtab", 3, 0, 0, 0, 0, 0, 0, 1, 0),
        ]
    )

    shstrtab = bytearray(b"\0")
    sh_name_offs = []
    for sd in sec_defs:
        if sd[0]:
            sh_name_offs.append(len(shstrtab))
            shstrtab.extend(sd[0].encode() + b"\0")
        else:
            sh_name_offs.append(0)

    shstr_off, shstr_sz = push(bytes(shstrtab))
    sec_defs[-1] = (".shstrtab", 3, 0, 0, shstr_off, shstr_sz, 0, 0, 1, 0)

    shoff = cur
    shdrs = b"".join(
        struct.pack(
            "<IIIIIIIIII",
            sh_name_offs[i],
            sd[1],
            sd[2],
            sd[3],
            sd[4],
            sd[5],
            sd[6],
            sd[7],
            sd[8],
            sd[9],
        )
        for i, sd in enumerate(sec_defs)
    )

    phdr_list = [
        struct.pack("<IIIIIIII", elf32_util.PT_LOAD, bmhd_off, ucb_addr, ucb_addr, bmhd_sz, bmhd_sz, 4, 4),
        struct.pack("<IIIIIIII", elf32_util.PT_LOAD, clear_off, clear_addr, clear_addr, clear_sz + copy_sz, 0x100, 5, 4),
        struct.pack("<IIIIIIII", elf32_util.PT_LOAD, pspr_off, pspr, pspr_lma, pspr_size, pspr_size, 7, 4),
        struct.pack("<IIIIIIII", elf32_util.PT_LOAD, sdata_off, sdata_vma, sdata_lma, 4, 8, 6, 4),
        struct.pack("<IIIIIIII", elf32_util.PT_LOAD, sdata3_off, sdata3_vma, sdata3_lma, 4, 8, 6, 4),
        struct.pack("<IIIIIIII", elf32_util.PT_LOAD, sdata4_off, sdata4_vma, sdata4_lma, 4, 8, 6, 4),
        struct.pack("<IIIIIIII", elf32_util.PT_LOAD, data_off, data_vma, data_lma, 4, 8, 6, 4),
    ]
    if illd:
        phdr_list.append(
            struct.pack("<IIIIIIII", elf32_util.PT_LOAD, prf_data_off, prf_data_vma, prf_data_lma, 8, 8, 6, 8)
        )
    phdrs = b"".join(phdr_list)

    ehdr = struct.pack(
        "<16sHHIIIIIHHHHHH",
        b"\x7fELF\x01\x01\x01" + b"\x00" * 9,
        2,
        44,  # EM_TRICORE
        1,
        pflash,
        ehdr_size,
        shoff,
        EF_TRICORE_TC18 if is_tc4xx else EF_TRICORE_TC162,
        ehdr_size,
        phdr_size,
        phnum,
        40,
        len(sec_defs),
        len(sec_defs) - 1,
    )

    def split_hilo(addr: int) -> tuple[int, int]:
        lo = addr & 0xFFFF
        if lo >= 0x8000:
            lo -= 0x10000
        hi = ((addr - lo) >> 16) & 0xFFFF
        if hi >= 0x8000:
            hi -= 0x10000
        return hi, lo

    copy_hi, copy_lo = split_hilo(copy_addr)
    clear_hi, clear_lo = split_hilo(clear_addr)
    disable_line = "" if corrupt == "missing_disable" else "80000000: 0d 00 40 03   disable\n"
    core_id_line = "" if corrupt == "missing_core_id" else "80000004: 00 00 00 00   mfcr d15, -484\n"
    btv_line = "" if corrupt == "missing_btv" else "80000028: 00 00 00 00   mtcr -476, d1\n"
    bhv_line = "" if (not is_tc4xx or corrupt == "missing_bhv") else "80000034: 00 00 00 00   mtcr -20464, d1\n"
    dis = (
        "Disassembly of section .text:\n\n"
        "80000000 <_start>:\n"
        f"{disable_line}"
        f"{core_id_line}"
        "80000008: 00 00 00 00   mov.a a10, d1\n"
        "8000000c: 00 00 00 00   mov.a a0, d1\n"
        "80000010: 00 00 00 00   mov.a a1, d1\n"
        "80000014: 00 00 00 00   mov.a a8, d1\n"
        "80000018: 00 00 00 00   mov.a a9, d1\n"
        "8000001c: 00 00 00 00   mtcr -512, d0\n"
        "80000020: 00 00 00 00   mtcr -456, d6\n"
        "80000024: 00 00 00 00   mtcr -452, d6\n"
        f"{btv_line}"
        "8000002c: 00 00 00 00   mtcr -480, d1\n"
        "80000030: 00 00 00 00   mtcr -472, d1\n"
        f"{bhv_line}"
        f"80000038: 00 00 00 00   movh d3, {copy_hi}\n"
        f"8000003c: 00 00 00 00   addi d3, d3, {copy_lo}\n"
        f"80000040: 00 00 00 00   movh d3, {clear_hi}\n"
        f"80000044: 00 00 00 00   addi d3, d3, {clear_lo}\n"
        "80000048: 00 00 00 00   calli a2\n"
        "8000004c: 00 00 00 00   isync\n"
        "80000050 <_halt>:\n"
        "80000050: 00 00 00 00   j 0\n"
    )
    return ehdr + phdrs + bytes(payloads) + shdrs, dis


def run_self_test() -> None:
    import tempfile

    with tempfile.TemporaryDirectory() as tmp:
        td = Path(tmp)
        elf_p = td / "good.elf"
        dis_p = td / "good.dis"

        # 1. Valid TC4xx memory.x-style and TC3xx iLLD-style ELFs with UCB BMHD
        for is_tc4xx, illd in ((True, False), (True, True), (False, False), (False, True)):
            elf_bytes, dis_text = _build_synthetic_elf(is_tc4xx=is_tc4xx, illd=illd)
            elf_p.write_bytes(elf_bytes)
            dis_p.write_text(dis_text, encoding="utf-8")
            verify_flash_elf(elf_p, dis_p, require_bmhd=True)

        # 2. Negative corruption modes
        tc4_modes = (
            "unaligned_pspr",
            "non_contiguous_sbss",
            "missing_sdata4_copy",
            "missing_disable",
            "bad_bmhd_crc",
            "bad_bmhd_inv_crc",
            "bmhd_in_pflash",
            "non_monotonic_pflash",
            "missing_core_id",
            "missing_btv",
            "missing_bhv",
            "missing_multicore_sym",
            "empty_traptab",
        )
        for mode in tc4_modes:
            bad_elf, bad_dis = _build_synthetic_elf(corrupt=mode, is_tc4xx=True, illd=False)
            elf_p.write_bytes(bad_elf)
            dis_p.write_text(bad_dis, encoding="utf-8")
            try:
                verify_flash_elf(elf_p, dis_p, require_bmhd=True)
            except AssertionError:
                pass
            else:
                raise AssertionError(f"Self-test failed to reject TC4xx corruption mode: {mode}")

        for mode in ("bad_bmhd_crc", "missing_prf_copy", "missing_prf_clear"):
            bad_elf, bad_dis = _build_synthetic_elf(corrupt=mode, is_tc4xx=False, illd=True)
            elf_p.write_bytes(bad_elf)
            dis_p.write_text(bad_dis, encoding="utf-8")
            try:
                verify_flash_elf(elf_p, dis_p, require_bmhd=True)
            except AssertionError:
                pass
            else:
                raise AssertionError(f"Self-test failed to reject TC3xx iLLD corruption mode: {mode}")

        # 3. Post-link LSL CRC manifest patching + verification (pass & tamper detection)
        elf_bytes, dis_text = _build_synthetic_elf(is_tc4xx=True, illd=False)
        manifest_p = td / "crc_manifest.json"
        manifest_data = {
            "version": 1,
            "source": "self_test.lsl",
            "checksums": [
                {
                    "name": "pflash_tables_crc32",
                    "symbol": "__CHECKSUM_app",
                    "algorithm": "crc32",
                    "width_bytes": 4,
                    "byteorder": "little",
                    "start": "0x80002100",
                    "end": "0x80002220",
                    "fill": 255,
                    "exclude_self": True,
                    "invert": False,
                }
            ],
        }
        manifest_p.write_text(json.dumps(manifest_data), encoding="utf-8")
        elf_p.write_bytes(elf_bytes)
        dis_p.write_text(dis_text, encoding="utf-8")
        # Unpatched ELF must fail CRC verification
        try:
            verify_flash_elf(elf_p, dis_p, require_bmhd=True, crc_manifest=manifest_p)
        except AssertionError:
            pass
        else:
            raise AssertionError("Self-test failed to reject unpatched LSL CRC slot")

        # Patched ELF must pass full verify_flash_elf (including BMHD, tables, and LSL CRC)
        patched_bytes, results = elf32_util.patch_elf32_crcs(elf_bytes, manifest_data, path=str(elf_p))
        assert len(results) == 1
        elf_p.write_bytes(patched_bytes)
        verify_flash_elf(elf_p, dis_p, require_bmhd=True, crc_manifest=manifest_p)

        # Flipping one byte of the patched CRC must be rejected
        tampered = bytearray(patched_bytes)
        tampered[int(results[0]["file_offset"])] ^= 0x01  # type: ignore[arg-type]
        elf_p.write_bytes(bytes(tampered))
        try:
            verify_flash_elf(elf_p, dis_p, require_bmhd=True, crc_manifest=manifest_p)
        except AssertionError:
            pass
        else:
            raise AssertionError("Self-test failed to reject tampered LSL CRC slot")

        # 4. Extended UCB_SWAP / UCB_PFLASH / UCB_DFLASH / UCB_DBG verification
        for is_tc4xx in (False, True):
            addr_map = TC4XX_UCB_SECTION_ADDRS if is_tc4xx else TC3XX_UCB_SECTION_ADDRS
            for sec_name, ucb_addr in addr_map.items():
                blob = bytearray(512)
                sal = ucb_addr if is_tc4xx else 0
                pw = (1, 2, 3, 4, 5, 6, 7, 8)
                struct.pack_into("<8I", blob, 0x100, *pw)
                if is_tc4xx:
                    struct.pack_into("<I", blob, 0x120, sal)
                if sec_name.startswith(".ucb_swap_"):
                    struct.pack_into("<4I", blob, 0x000, 0x55, ucb_addr, CONFIRMATION_UNLOCKED, ucb_addr + 8)
                    crc_words = (sal, *struct.unpack_from("<64I", blob, 0x000), *pw)
                elif sec_name.startswith(".ucb_pflash_"):
                    crc_words = (sal, *struct.unpack_from("<8I", blob, 0x000), *pw)
                elif sec_name.startswith(".ucb_dflash_"):
                    crc_words = (sal, *struct.unpack_from("<2I", blob, 0x000), *pw)
                else:
                    crc_words = (sal, *struct.unpack_from("<1I", blob, 0x000), *pw)
                crc = zlib.crc32(struct.pack(f"<{len(crc_words)}I", *crc_words)) & 0xFFFFFFFF
                struct.pack_into("<III", blob, 0x1E8, crc, (~crc) & 0xFFFFFFFF, CONFIRMATION_UNLOCKED)

                # Build minimal single-section ELF to test verify_ucb_block_section directly
                shstrtab = b"\0" + sec_name.encode() + b"\0.shstrtab\0"
                off_blob = 52
                off_str = off_blob + 512
                off_shdr = off_str + len(shstrtab)
                ehdr = struct.pack(
                    "<16sHHIIIIIHHHHHH",
                    b"\x7fELF\x01\x01\x01" + b"\x00" * 9,
                    2,
                    44,
                    1,
                    0x80000000,
                    0,
                    off_shdr,
                    EF_TRICORE_TC18 if is_tc4xx else EF_TRICORE_TC162,
                    52,
                    32,
                    0,
                    40,
                    3,
                    2,
                )
                shdrs = b"".join(
                    [
                        struct.pack("<IIIIIIIIII", 0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
                        struct.pack("<IIIIIIIIII", 1, 1, SHF_ALLOC, ucb_addr, off_blob, 512, 0, 0, 4, 0),
                        struct.pack("<IIIIIIIIII", 1 + len(sec_name) + 1, 3, 0, 0, off_str, len(shstrtab), 0, 0, 1, 0),
                    ]
                )
                ucb_elf = _parse_elf32_checked(ehdr + bytes(blob) + shstrtab + shdrs)
                sec_hdr = ucb_elf.section_headers()[1]
                verify_ucb_block_section(ucb_elf, sec_hdr)

                # Corrupt CRC and ensure rejection
                bad_blob = bytearray(blob)
                bad_blob[0x1E8] ^= 1
                bad_elf = _parse_elf32_checked(ehdr + bytes(bad_blob) + shstrtab + shdrs)
                try:
                    verify_ucb_block_section(bad_elf, bad_elf.section_headers()[1])
                except AssertionError:
                    pass
                else:
                    raise AssertionError(f"Self-test failed to reject corrupted CRC for {sec_name}")

    print("verify-tricore-flash-elf.py --self-test PASS")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--elf", type=Path, help="Linked TriCore flash ELF")
    ap.add_argument("--dis", type=Path, help="llvm-objdump -d disassembly file")
    ap.add_argument("--obj", type=Path, default=None, help="Optional startup .o file for relocation check")
    ap.add_argument("--require-bmhd", action="store_true", help="Fail if .bmhd_0 section is missing or empty")
    ap.add_argument(
        "--crc-manifest",
        type=Path,
        default=None,
        help="Optional JSON checksum manifest (from scripts/lsl-to-ld.py) to verify post-link CRCs",
    )
    ap.add_argument("--self-test", action="store_true", help="Run built-in verifier self-test")
    args = ap.parse_args()

    if args.self_test:
        run_self_test()
        return 0
    if not args.elf or not args.dis:
        ap.error("--elf and --dis are required unless --self-test is given")

    verify_flash_elf(
        args.elf,
        args.dis,
        args.obj,
        require_bmhd=args.require_bmhd,
        crc_manifest=args.crc_manifest,
    )
    print(f"[verify-tricore-flash-elf] PASS: {args.elf}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
