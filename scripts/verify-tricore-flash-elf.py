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

import cli_util  # noqa: E402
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
EF_TRICORE_TC18 = 0x80000
EF_TRICORE_TC162 = 0x100000
SHF_ALLOC = 0x2


class VerificationError(AssertionError):
    """Raised when TriCore flash ELF verification checks fail."""


def _require(condition: bool, message: str) -> None:
    if not condition:
        raise VerificationError(message)


def _parse_elf32_checked(data: bytes, *, path: Path | None = None) -> elf32_util.Elf32:
    try:
        elf = elf32_util.parse_elf32_bytes(data, path=str(path) if path is not None else None)
        elf.program_headers()
        elf.section_headers()
        return elf
    except ValueError as exc:
        raise VerificationError(str(exc)) from exc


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
    raise VerificationError(f"Section {sec.name} (0x{vaddr:08x}) not covered by PT_LOAD")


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
        raise VerificationError(f"Function <{func_name}> not found in disassembly")
    return "\n".join(out)


def parse_imm(token: str) -> int:
    return int(token.strip(), 0)


def verify_bmhd_section(elf: elf32_util.Elf32, bmhd_sec: elf32_util.SectionHeader) -> None:
    """Verify .bmhd_0 placement in UCB space, BMHDID, IEEE 802.3 CRC32, and inverted CRC32."""
    addr = bmhd_sec.sh_addr
    _require(
        not (0x80000000 <= addr < 0x80400000),
        f".bmhd_0 must be placed in UCB memory, not PFLASH: 0x{addr:08x}",
    )
    blob = elf.section_bytes(bmhd_sec.name)
    _require(len(blob) >= 512, f".bmhd_0 too small ({len(blob)} bytes, expected 512)")

    is_tc4xx = elf.e_flags == EF_TRICORE_TC18
    if is_tc4xx:
        _require(
            0xAE404800 <= addr < 0xAE406000,
            f"TC4xx .bmhd_0 out of DMU UCB range (0xAE404800..0xAE406000): 0x{addr:08x}",
        )
        sal, _bmi, bmhdid, _stad, crcbmhd, crcbmhd_n = struct.unpack_from("<IHHIII", blob, 0)
        _require(sal == addr, f"TC4xx BMHD SAL (0x{sal:08x}) != section address (0x{addr:08x})")
        expected_crc = zlib.crc32(blob[:12]) & 0xFFFFFFFF
    else:
        _require(
            0xAF400000 <= addr < 0xAF402000,
            f"TC3xx .bmhd_0 out of UCB range (0xAF400000..0xAF402000): 0x{addr:08x}",
        )
        _bmi, bmhdid, _stad, crcbmhd, crcbmhd_n = struct.unpack_from("<HHIII", blob, 0)
        expected_crc = zlib.crc32(blob[:8]) & 0xFFFFFFFF

    _require(bmhdid == BMHD_ID, f".bmhd_0 invalid BMHDID: 0x{bmhdid:04x} != 0x{BMHD_ID:04x}")
    _require(
        crcbmhd == expected_crc,
        f".bmhd_0 CRC32 mismatch: got 0x{crcbmhd:08x}, expected 0x{expected_crc:08x}",
    )
    expected_inv = (~expected_crc) & 0xFFFFFFFF
    _require(
        crcbmhd_n == expected_inv,
        f".bmhd_0 inverted CRC32 mismatch: got 0x{crcbmhd_n:08x}, expected 0x{expected_inv:08x}",
    )
    (confirmation,) = struct.unpack_from("<I", blob, 0x1F0)
    _require(
        confirmation in BMHD_CONFIRMATION_CODES,
        f".bmhd_0 invalid confirmation code: 0x{confirmation:08x}",
    )


def verify_monotonic_pflash_sections(shdrs: list[elf32_util.SectionHeader]) -> None:
    """Verify allocated PFLASH sections have monotonically non-decreasing addresses and .traptab_tc0 < .inttab_tc0."""
    pflash_secs = [
        sh
        for sh in shdrs
        if sh.name and (sh.sh_flags & SHF_ALLOC) and (0x80000000 <= sh.sh_addr < 0x80400000)
    ]
    prev_name = ""
    prev_addr = -1
    for sh in pflash_secs:
        _require(
            sh.sh_addr >= prev_addr,
            f"Non-monotonic PFLASH section order: {sh.name} (0x{sh.sh_addr:08x}) "
            f"follows {prev_name} (0x{prev_addr:08x})",
        )
        prev_name = sh.name
        prev_addr = sh.sh_addr

    by_name = {sh.name: sh for sh in pflash_secs}
    if ".traptab_tc0" in by_name and ".inttab_tc0" in by_name:
        trap_sh = by_name[".traptab_tc0"]
        int_sh = by_name[".inttab_tc0"]
        if trap_sh.sh_size > 0:
            _require(
                trap_sh.sh_addr + trap_sh.sh_size <= int_sh.sh_addr,
                f".traptab_tc0 (0x{trap_sh.sh_addr:08x}, size 0x{trap_sh.sh_size:x}) "
                f"must precede .inttab_tc0 (0x{int_sh.sh_addr:08x})",
            )
        else:
            _require(
                trap_sh.sh_addr <= int_sh.sh_addr,
                f".traptab_tc0 (0x{trap_sh.sh_addr:08x}) "
                f"must not follow .inttab_tc0 (0x{int_sh.sh_addr:08x})",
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
        raise VerificationError("Missing required section: .traptab_tc0")
    traptab = secs[".traptab_tc0"]
    _require(
        traptab.sh_size >= 256 and traptab.sh_addr % 256 == 0,
        f".traptab_tc0 must be >= 256 bytes and 256-byte aligned: "
        f"addr=0x{traptab.sh_addr:08x} size={traptab.sh_size}",
    )
    traptab_sym = syms.get("__TRAPTAB_CPU0")
    start_sym = syms.get("_start")
    _require(
        traptab_sym == traptab.sh_addr,
        f"__TRAPTAB_CPU0 (0x{traptab_sym or 0:08x}) != .traptab_tc0 (0x{traptab.sh_addr:08x})",
    )
    if start_sym is not None:
        _require(
            traptab_sym != start_sym,
            f"__TRAPTAB_CPU0 (0x{traptab_sym:08x}) must not alias _start",
        )
    if ".bmhd_0" in secs and secs[".bmhd_0"].sh_size > 0:
        verify_bmhd_section(elf, secs[".bmhd_0"])
    elif require_bmhd:
        raise VerificationError("Missing required non-empty .bmhd_0 section in UCB memory")

    # 2. Verify required sections exist, are non-empty, 4-byte aligned, and placed in expected regions.
    for name in COPY_SECTIONS + CLEAR_SECTIONS + (".clear_sec", ".copy_sec", ".csa"):
        if name not in secs:
            raise VerificationError(f"Missing required section: {name}")

    pspr = secs[".pspr_code"]
    _require(0x70100000 <= pspr.sh_addr < 0x70110000, f".pspr_code VMA out of PSPR0: 0x{pspr.sh_addr:08x}")
    _require(
        pspr.sh_size > 0 and pspr.sh_addr % 4 == 0 and pspr.sh_size % 4 == 0,
        f".pspr_code invalid size/alignment: addr=0x{pspr.sh_addr:08x} size={pspr.sh_size}",
    )

    for name in (".data", ".sdata", ".sdata3", ".sdata4", ".bss", ".sbss", ".sbss3", ".sbss4"):
        s = secs[name]
        _require(0x70000000 <= s.sh_addr < 0x7003C000, f"{name} VMA out of DSPR0: 0x{s.sh_addr:08x}")
        _require(s.sh_size > 0, f"{name} must be non-empty in flash verification test")
        _require(
            s.sh_addr % 4 == 0 and s.sh_size % 4 == 0,
            f"{name} must be 4-byte aligned: addr=0x{s.sh_addr:08x} size={s.sh_size}",
        )

    csa = secs[".csa"]
    _require(0x70000000 <= csa.sh_addr < 0x7003C000, f".csa out of DSPR0: 0x{csa.sh_addr:08x}")
    _require(
        csa.sh_addr % 64 == 0 and csa.sh_size % 64 == 0 and csa.sh_size >= 128,
        f".csa invalid alignment/size: addr=0x{csa.sh_addr:08x} size={csa.sh_size}",
    )
    csa_begin = syms.get("__CSA_BEGIN")
    csa_end = syms.get("__CSA_END")
    _require(csa_begin is not None and csa_end is not None, "Missing __CSA_BEGIN/__CSA_END")
    _require(
        0x70000000 <= csa_begin < csa_end <= 0x7003C000,
        f"CSA symbols out of 0x7000_0000 DSPR0 range: 0x{csa_begin:08x}..0x{csa_end:08x}",
    )
    _require((csa_end - csa_begin) % 64 == 0, "CSA size must be a multiple of 64 bytes")

    # 3. Verify paired .sdata* and .sbss* contiguity and 16-bit signed SDA offset range.
    for sdata_name, sbss_name, base_sym in SDA_PAIRS:
        sd = secs[sdata_name]
        sb = secs[sbss_name]
        base = syms.get(base_sym)
        _require(base is not None, f"Missing SDA base symbol {base_sym}")
        _require(base == sd.sh_addr, f"{base_sym} (0x{base:08x}) != {sdata_name} (0x{sd.sh_addr:08x})")
        _require(
            sb.sh_addr == sd.sh_addr + sd.sh_size,
            f"{sbss_name} (0x{sb.sh_addr:08x}) is not contiguous with {sdata_name} end (0x{sd.sh_addr + sd.sh_size:08x})",
        )
        span = (sb.sh_addr + sb.sh_size) - base
        _require(span < 0x8000, f"SDA group {sdata_name}+{sbss_name} exceeds 16-bit signed range: {span}")

    # 4. Verify __copy_table entries in .copy_sec.
    copy_sec = secs[".copy_sec"]
    _require(0x80000000 <= copy_sec.sh_addr < 0x80400000, f".copy_sec not in PFLASH: 0x{copy_sec.sh_addr:08x}")
    _require(syms.get("__copy_table") == copy_sec.sh_addr, "__copy_table symbol must match .copy_sec address")
    copy_blob = elf.section_bytes(".copy_sec")
    _require(
        len(copy_blob) % 12 == 0,
        f".copy_sec size ({len(copy_blob)} bytes) must be a multiple of 12",
    )
    copy_entries = []
    terminated = False
    for off in range(0, len(copy_blob), 12):
        src, dst, length = struct.unpack_from("<III", copy_blob, off)
        if src == 0xFFFFFFFF and dst == 0xFFFFFFFF and length == 0xFFFFFFFF:
            terminated = True
            break
        copy_entries.append((src, dst, length))
    _require(terminated, "__copy_table missing (-1, -1, -1) terminator")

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
        _require(s.sh_addr in copy_by_dst, f"Missing __copy_table entry for {name} (dst=0x{s.sh_addr:08x})")
        got_src, got_len = copy_by_dst[s.sh_addr]
        _require(
            got_src == expected_lma,
            f"__copy_table src mismatch for {name}: got 0x{got_src:08x}, expected LMA 0x{expected_lma:08x}",
        )
        _require(0x80000000 <= got_src < 0x80400000, f"__copy_table src for {name} not in PFLASH: 0x{got_src:08x}")
        _require(got_len == s.sh_size, f"__copy_table len mismatch for {name}: got {got_len}, expected {s.sh_size}")

    # 5. Verify __clear_table entries in .clear_sec.
    clear_sec = secs[".clear_sec"]
    _require(0x80000000 <= clear_sec.sh_addr < 0x80400000, f".clear_sec not in PFLASH: 0x{clear_sec.sh_addr:08x}")
    _require(syms.get("__clear_table") == clear_sec.sh_addr, "__clear_table symbol must match .clear_sec address")
    clear_blob = elf.section_bytes(".clear_sec")
    _require(
        len(clear_blob) % 8 == 0,
        f".clear_sec size ({len(clear_blob)} bytes) must be a multiple of 8",
    )
    clear_entries = []
    terminated = False
    for off in range(0, len(clear_blob), 8):
        dst, length = struct.unpack_from("<II", clear_blob, off)
        if dst == 0xFFFFFFFF and length == 0xFFFFFFFF:
            terminated = True
            break
        clear_entries.append((dst, length))
    _require(terminated, "__clear_table missing (-1, -1) terminator")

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
        _require(s.sh_addr in clear_by_dst, f"Missing __clear_table entry for {name} (dst=0x{s.sh_addr:08x})")
        got_len = clear_by_dst[s.sh_addr]
        _require(got_len == s.sh_size, f"__clear_table len mismatch for {name}: got {got_len}, expected {s.sh_size}")

    if ".noinit" in secs:
        noinit = secs[".noinit"]
        _require(noinit.sh_type == 8, f".noinit must be SHT_NOBITS (NOLOAD), got sh_type={noinit.sh_type}")
        _require(
            0x70000000 <= noinit.sh_addr < 0x7003C000,
            f".noinit VMA out of DSPR0: 0x{noinit.sh_addr:08x}",
        )
        noinit_end = noinit.sh_addr + noinit.sh_size
        for dst, length in clear_entries:
            _require(
                not (dst < noinit_end and noinit.sh_addr < dst + length),
                f".noinit (0x{noinit.sh_addr:08x}+{noinit.sh_size}) must not be cleared by "
                f"__clear_table entry (0x{dst:08x}+{length})",
            )

    # 6. Verify multi-core startup symbols.
    missing_mc = [sym for sym in MULTICORE_SYMBOLS if sym not in syms]
    if missing_mc:
        raise VerificationError(f"Missing multi-core startup symbols: {missing_mc}")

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
            raise VerificationError(f"_start disassembly missing required instruction: {label}")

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
            raise VerificationError(
                f"_start disassembly does not load {tbl_sym} (0x{tbl_addr:08x}); loaded={sorted(hex(a) for a in loaded_addrs)}"
            )

    # 8. Optionally verify startup object relocations.
    if obj_path is not None:
        obj = _parse_elf32_checked(obj_path.read_bytes(), path=obj_path)
        reloc_syms = obj.relocation_symbols()
        missing_relocs = [s for s in REQUIRED_START_RELOCS if s not in reloc_syms]
        if missing_relocs:
            raise VerificationError(f"{obj_path} missing startup relocations: {missing_relocs}")

    # 9. Optionally verify LSL-declared post-link CRC checksum slots.
    if crc_manifest is not None:
        manifest_data = json.loads(crc_manifest.read_text(encoding="utf-8"))
        _require(
            isinstance(manifest_data, dict),
            f"LSL CRC manifest must be a JSON object, got {type(manifest_data).__name__}",
        )
        try:
            elf32_util.patch_elf32_crcs(
                elf_bytes,
                manifest_data,
                path=str(elf_path),
                verify_only=True,
            )
        except (ValueError, RuntimeError) as exc:
            raise VerificationError(f"LSL CRC manifest verification failed: {exc}") from exc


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
    noinit_vma = bss_vma + 0x0004
    prf_data_vma = noinit_vma + 0x0004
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
    if corrupt == "noinit_in_clear_table":
        clear_entries.append((noinit_vma, 4))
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
    Seg = elf32_util.Elf32SegmentSpec
    Sec = elf32_util.Elf32SectionSpec
    nobits = elf32_util.SHT_NOBITS

    segments = [
        Seg(ucb_addr, bmhd_bytes, p_flags=4),
        Seg(clear_addr, clear_bytes + copy_bytes, p_memsz=0x100, p_flags=5),
        Seg(pspr, b"\x00" * pspr_size, p_paddr=pspr_lma, p_flags=7),
        Seg(sdata_vma, b"\x44\x33\x22\x11", p_paddr=sdata_lma, p_memsz=8, p_flags=6),
        Seg(sdata3_vma, b"\x88\x77\x66\x55", p_paddr=sdata3_lma, p_memsz=8, p_flags=6),
        Seg(sdata4_vma, b"\xcc\xbb\xaa\x99", p_paddr=sdata4_lma, p_memsz=8, p_flags=6),
        Seg(data_vma, b"\x40\x30\x20\x10", p_paddr=data_lma, p_memsz=8, p_flags=6),
    ]
    if illd:
        segments.append(
            Seg(prf_data_vma, b"\x01\x02\x03\x04\x05\x06\x07\x08", p_paddr=prf_data_lma, p_memsz=8, p_flags=6, p_align=8)
        )

    sym_defs = [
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

    traptab_size = 0 if corrupt == "empty_traptab" else 264
    sections = [
        Sec(".bmhd_0", sh_flags=2, sh_addr=ucb_addr, sh_addralign=4, segment_index=0),
        Sec(".traptab_tc0", b"\x00" * traptab_size, sh_flags=6, sh_addr=traptab_addr, sh_addralign=256),
        Sec(".inttab_tc0", sh_flags=6, sh_addr=inttab_addr, sh_addralign=8192),
        Sec(".clear_sec", sh_flags=2, sh_addr=clear_addr, sh_size=len(clear_bytes), sh_addralign=4, segment_index=1),
        Sec(".copy_sec", sh_flags=2, sh_addr=copy_addr, sh_size=len(copy_bytes), sh_addralign=4, segment_index=1, segment_offset=len(clear_bytes)),
        Sec(".pspr_code", sh_flags=6, sh_addr=pspr, sh_addralign=4, segment_index=2),
        Sec(".sdata", sh_flags=3, sh_addr=sdata_vma, sh_addralign=4, segment_index=3),
        Sec(".sbss", sh_type=nobits, sh_flags=3, sh_addr=sbss_vma, sh_size=4, sh_addralign=4),
        Sec(".sdata3", sh_flags=3, sh_addr=sdata3_vma, sh_addralign=4, segment_index=4),
        Sec(".sbss3", sh_type=nobits, sh_flags=3, sh_addr=sbss3_vma, sh_size=4, sh_addralign=4),
        Sec(".sdata4", sh_flags=3, sh_addr=sdata4_vma, sh_addralign=4, segment_index=5),
        Sec(".sbss4", sh_type=nobits, sh_flags=3, sh_addr=sbss4_vma, sh_size=4, sh_addralign=4),
        Sec(".data", sh_flags=3, sh_addr=data_vma, sh_addralign=4, segment_index=6),
        Sec(".bss", sh_type=nobits, sh_flags=3, sh_addr=bss_vma, sh_size=4, sh_addralign=4),
        Sec(".noinit", sh_type=nobits, sh_flags=3, sh_addr=noinit_vma, sh_size=4, sh_addralign=4),
        Sec(".csa", sh_type=nobits, sh_flags=3, sh_addr=csa_vma, sh_size=csa_size, sh_addralign=64),
    ]
    if illd:
        sections.extend(
            [
                Sec("__llvm_prf_data", sh_flags=3, sh_addr=prf_data_vma, sh_addralign=8, segment_index=7),
                Sec("__llvm_prf_cnts", sh_type=nobits, sh_flags=3, sh_addr=prf_cnts_vma, sh_size=8, sh_addralign=8),
                Sec("__llvm_prf_bits", sh_type=nobits, sh_flags=3, sh_addr=prf_bits_vma, sh_size=8, sh_addralign=8),
            ]
        )

    elf_bytes = elf32_util.build_elf32(
        e_type=elf32_util.ET_EXEC,
        e_machine=elf32_util.EM_TRICORE,
        e_entry=pflash,
        e_flags=EF_TRICORE_TC18 if is_tc4xx else EF_TRICORE_TC162,
        segments=segments,
        sections=sections,
        symbols=[
            elf32_util.Elf32SymbolSpec(name=sname, st_value=sval, st_info=0x10)
            for sname, sval in sym_defs
        ],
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
    return elf_bytes, dis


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
            "noinit_in_clear_table",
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
        _require(len(results) == 1, f"Expected 1 patched CRC result, got {len(results)}")
        elf_p.write_bytes(patched_bytes)
        verify_flash_elf(elf_p, dis_p, require_bmhd=True, crc_manifest=manifest_p)

        # Flipping one byte of the patched CRC must be rejected
        tampered = bytearray(patched_bytes)
        tampered[int(results[0]["file_offset"])] ^= 0x01  # type: ignore[arg-type]
        elf_p.write_bytes(bytes(tampered))
        try:
            verify_flash_elf(elf_p, dis_p, require_bmhd=True, crc_manifest=manifest_p)
        except VerificationError:
            pass
        else:
            raise VerificationError("Self-test failed to reject tampered LSL CRC slot")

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
        try:
            run_self_test()
        except (VerificationError, AssertionError, OSError, json.JSONDecodeError, ValueError) as exc:
            cli_util.die(str(exc))
        return 0
    if not args.elf or not args.dis:
        ap.error("--elf and --dis are required unless --self-test is given")

    try:
        verify_flash_elf(
            args.elf,
            args.dis,
            args.obj,
            require_bmhd=args.require_bmhd,
            crc_manifest=args.crc_manifest,
        )
    except (VerificationError, AssertionError, OSError, json.JSONDecodeError, ValueError) as exc:
        cli_util.die(str(exc))
    print(f"[verify-tricore-flash-elf] PASS: {args.elf}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
