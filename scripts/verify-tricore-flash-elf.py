#!/usr/bin/env python3
"""Verify TriCore TC3xx/TC4xx flash ELF layout, copy/clear tables, and _start disassembly."""

import argparse
import re
import struct
import sys
from pathlib import Path

PT_LOAD = 1
SHT_SYMTAB = 2
SHT_RELA = 4
SHT_REL = 9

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
    "__copy_table",
    "__clear_table",
)


def _cstr(blob: bytes, off: int) -> str:
    end = blob.find(b"\0", off)
    if end == -1:
        end = len(blob)
    return blob[off:end].decode("utf-8", errors="replace")


def parse_elf32(data: bytes) -> dict:
    if data[:4] != b"\x7fELF" or data[4] != 1 or data[5] != 1:
        raise AssertionError("Not a 32-bit little-endian ELF file")

    e_phoff, e_shoff = struct.unpack_from("<II", data, 28)
    e_phentsize, e_phnum, e_shentsize, e_shnum, e_shstrndx = struct.unpack_from(
        "<HHHHH", data, 42
    )

    phdrs = []
    for i in range(e_phnum):
        p_type, p_offset, p_vaddr, p_paddr, p_filesz, p_memsz, p_flags, p_align = (
            struct.unpack_from("<IIIIIIII", data, e_phoff + i * e_phentsize)
        )
        phdrs.append(
            {
                "type": p_type,
                "offset": p_offset,
                "vaddr": p_vaddr,
                "paddr": p_paddr,
                "filesz": p_filesz,
                "memsz": p_memsz,
                "flags": p_flags,
                "align": p_align,
            }
        )

    sh_raw = []
    for i in range(e_shnum):
        fields = struct.unpack_from("<IIIIIIIIII", data, e_shoff + i * e_shentsize)
        sh_raw.append(
            {
                "name_off": fields[0],
                "type": fields[1],
                "flags": fields[2],
                "addr": fields[3],
                "offset": fields[4],
                "size": fields[5],
                "link": fields[6],
                "info": fields[7],
                "addralign": fields[8],
                "entsize": fields[9],
            }
        )

    shstr_sec = sh_raw[e_shstrndx]
    shstr = data[shstr_sec["offset"] : shstr_sec["offset"] + shstr_sec["size"]]

    sections = {}
    for sh in sh_raw:
        name = _cstr(shstr, sh["name_off"])
        sh["name"] = name
        if name:
            sections[name] = sh

    symbols = {}
    sym_list = []
    for sh in sh_raw:
        if sh["type"] == SHT_SYMTAB and sh["entsize"] >= 16:
            str_sec = sh_raw[sh["link"]]
            strtab = data[str_sec["offset"] : str_sec["offset"] + str_sec["size"]]
            count = sh["size"] // sh["entsize"]
            for idx in range(count):
                st_name, st_value, st_size, st_info, st_other, st_shndx = (
                    struct.unpack_from(
                        "<IIIBBH", data, sh["offset"] + idx * sh["entsize"]
                    )
                )
                sname = _cstr(strtab, st_name)
                sym_list.append(sname)
                if sname:
                    symbols[sname] = st_value

    reloc_syms = set()
    for sh in sh_raw:
        if sh["type"] in (SHT_REL, SHT_RELA) and sh["entsize"] >= 8:
            count = sh["size"] // sh["entsize"]
            for idx in range(count):
                _, r_info = struct.unpack_from(
                    "<II", data, sh["offset"] + idx * sh["entsize"]
                )
                sym_idx = r_info >> 8
                if 0 <= sym_idx < len(sym_list) and sym_list[sym_idx]:
                    reloc_syms.add(sym_list[sym_idx])

    return {
        "phdrs": phdrs,
        "sections": sections,
        "symbols": symbols,
        "reloc_syms": reloc_syms,
    }


def section_lma(sec: dict, phdrs: list[dict]) -> int:
    vaddr = sec["addr"]
    off = sec["offset"]
    size = sec["size"]
    for ph in phdrs:
        if ph["type"] != PT_LOAD:
            continue
        if (
            ph["vaddr"] <= vaddr
            and vaddr + size <= ph["vaddr"] + ph["filesz"]
            and ph["offset"] <= off
            and off + size <= ph["offset"] + ph["filesz"]
        ):
            return ph["paddr"] + (vaddr - ph["vaddr"])
    raise AssertionError(f"Section {sec['name']} (0x{vaddr:08x}) not covered by PT_LOAD")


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


def verify_flash_elf(elf_path: Path, dis_path: Path, obj_path: Path | None = None) -> None:
    elf_bytes = elf_path.read_bytes()
    elf = parse_elf32(elf_bytes)
    secs = elf["sections"]
    syms = elf["symbols"]
    phdrs = elf["phdrs"]

    # 1. Verify required sections exist, are non-empty, 4-byte aligned, and placed in expected regions.
    for name in COPY_SECTIONS + CLEAR_SECTIONS + (".clear_sec", ".copy_sec", ".csa"):
        if name not in secs:
            raise AssertionError(f"Missing required section: {name}")

    pspr = secs[".pspr_code"]
    assert 0x70100000 <= pspr["addr"] < 0x70110000, f".pspr_code VMA out of PSPR0: 0x{pspr['addr']:08x}"
    assert pspr["size"] > 0 and pspr["addr"] % 4 == 0 and pspr["size"] % 4 == 0, (
        f".pspr_code invalid size/alignment: addr=0x{pspr['addr']:08x} size={pspr['size']}"
    )

    for name in (".data", ".sdata", ".sdata3", ".sdata4", ".bss", ".sbss", ".sbss3", ".sbss4"):
        s = secs[name]
        assert 0x70000000 <= s["addr"] < 0x7003C000, f"{name} VMA out of DSPR0: 0x{s['addr']:08x}"
        assert s["size"] > 0, f"{name} must be non-empty in flash verification test"
        assert s["addr"] % 4 == 0 and s["size"] % 4 == 0, (
            f"{name} must be 4-byte aligned: addr=0x{s['addr']:08x} size={s['size']}"
        )

    csa = secs[".csa"]
    assert 0x70000000 <= csa["addr"] < 0x7003C000, f".csa out of DSPR0: 0x{csa['addr']:08x}"
    assert csa["addr"] % 64 == 0 and csa["size"] % 64 == 0 and csa["size"] >= 128, (
        f".csa invalid alignment/size: addr=0x{csa['addr']:08x} size={csa['size']}"
    )
    csa_begin = syms.get("__CSA_BEGIN")
    csa_end = syms.get("__CSA_END")
    assert csa_begin is not None and csa_end is not None, "Missing __CSA_BEGIN/__CSA_END"
    assert 0x70000000 <= csa_begin < csa_end <= 0x7003C000, (
        f"CSA symbols out of 0x7000_0000 DSPR0 range: 0x{csa_begin:08x}..0x{csa_end:08x}"
    )
    assert (csa_end - csa_begin) % 64 == 0, "CSA size must be a multiple of 64 bytes"

    # 2. Verify paired .sdata* and .sbss* contiguity and 16-bit signed SDA offset range.
    for sdata_name, sbss_name, base_sym in SDA_PAIRS:
        sd = secs[sdata_name]
        sb = secs[sbss_name]
        base = syms.get(base_sym)
        assert base is not None, f"Missing SDA base symbol {base_sym}"
        assert base == sd["addr"], f"{base_sym} (0x{base:08x}) != {sdata_name} (0x{sd['addr']:08x})"
        assert sb["addr"] == sd["addr"] + sd["size"], (
            f"{sbss_name} (0x{sb['addr']:08x}) is not contiguous with {sdata_name} end (0x{sd['addr'] + sd['size']:08x})"
        )
        span = (sb["addr"] + sb["size"]) - base
        assert span < 0x8000, f"SDA group {sdata_name}+{sbss_name} exceeds 16-bit signed range: {span}"

    # 3. Verify __copy_table entries in .copy_sec.
    copy_sec = secs[".copy_sec"]
    assert 0x80000000 <= copy_sec["addr"] < 0x80400000, f".copy_sec not in PFLASH: 0x{copy_sec['addr']:08x}"
    assert syms.get("__copy_table") == copy_sec["addr"], "__copy_table symbol must match .copy_sec address"
    copy_blob = elf_bytes[copy_sec["offset"] : copy_sec["offset"] + copy_sec["size"]]
    copy_entries = []
    terminated = False
    for off in range(0, len(copy_blob), 12):
        src, dst, length = struct.unpack_from("<III", copy_blob, off)
        if src == 0xFFFFFFFF and dst == 0xFFFFFFFF and length == 0xFFFFFFFF:
            terminated = True
            break
        copy_entries.append((src, dst, length))
    assert terminated, "__copy_table missing (-1, -1, -1) terminator"

    copy_by_dst = {dst: (src, length) for src, dst, length in copy_entries}
    for name in COPY_SECTIONS:
        s = secs[name]
        expected_lma = section_lma(s, phdrs)
        assert s["addr"] in copy_by_dst, f"Missing __copy_table entry for {name} (dst=0x{s['addr']:08x})"
        got_src, got_len = copy_by_dst[s["addr"]]
        assert got_src == expected_lma, (
            f"__copy_table src mismatch for {name}: got 0x{got_src:08x}, expected LMA 0x{expected_lma:08x}"
        )
        assert 0x80000000 <= got_src < 0x80400000, f"__copy_table src for {name} not in PFLASH: 0x{got_src:08x}"
        assert got_len == s["size"], f"__copy_table len mismatch for {name}: got {got_len}, expected {s['size']}"

    # 4. Verify __clear_table entries in .clear_sec.
    clear_sec = secs[".clear_sec"]
    assert 0x80000000 <= clear_sec["addr"] < 0x80400000, f".clear_sec not in PFLASH: 0x{clear_sec['addr']:08x}"
    assert syms.get("__clear_table") == clear_sec["addr"], "__clear_table symbol must match .clear_sec address"
    clear_blob = elf_bytes[clear_sec["offset"] : clear_sec["offset"] + clear_sec["size"]]
    clear_entries = []
    terminated = False
    for off in range(0, len(clear_blob), 8):
        dst, length = struct.unpack_from("<II", clear_blob, off)
        if dst == 0xFFFFFFFF and length == 0xFFFFFFFF:
            terminated = True
            break
        clear_entries.append((dst, length))
    assert terminated, "__clear_table missing (-1, -1) terminator"

    clear_by_dst = {dst: length for dst, length in clear_entries}
    for name in CLEAR_SECTIONS:
        s = secs[name]
        assert s["addr"] in clear_by_dst, f"Missing __clear_table entry for {name} (dst=0x{s['addr']:08x})"
        got_len = clear_by_dst[s["addr"]]
        assert got_len == s["size"], f"__clear_table len mismatch for {name}: got {got_len}, expected {s['size']}"

    # 5. Verify _start disassembly instructions and table references.
    start_dis = extract_function_disasm(dis_path.read_text(encoding="utf-8"), "_start")
    required_patterns = [
        ("disable", r"\bdisable\b"),
        ("mov.a a0", r"\bmov\.a\s+a0,"),
        ("mov.a a1", r"\bmov\.a\s+a1,"),
        ("mov.a a8", r"\bmov\.a\s+a8,"),
        ("mov.a a9", r"\bmov\.a\s+a9,"),
        ("mov.a a10", r"\bmov\.a\s+a10,"),
        ("mtcr PCXI (0xFE00)", r"\bmtcr\s+(-512|0xfe00|65024)\b"),
        ("mtcr FCX (0xFE38)", r"\bmtcr\s+(-456|0xfe38|65080)\b"),
        ("mtcr LCX (0xFE3C)", r"\bmtcr\s+(-452|0xfe3c|65084)\b"),
        ("isync", r"\bisync\b"),
    ]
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

    # 6. Optionally verify startup object relocations.
    if obj_path is not None:
        obj = parse_elf32(obj_path.read_bytes())
        missing_relocs = [s for s in REQUIRED_START_RELOCS if s not in obj["reloc_syms"]]
        if missing_relocs:
            raise AssertionError(f"{obj_path} missing startup relocations: {missing_relocs}")


def _build_synthetic_elf(corrupt: str | None = None) -> tuple[bytes, str]:
    """Build a minimal valid 32-bit little-endian TriCore flash ELF + disassembly for --self-test."""
    pflash = 0x80000000
    dspr = 0x70000000
    pspr = 0x70100000

    # Layout addresses
    clear_addr = pflash + 0x0100
    copy_addr = pflash + 0x0140
    pspr_lma = pflash + 0x0200
    sdata_lma = pflash + 0x0210
    sdata3_lma = pflash + 0x0214
    sdata4_lma = pflash + 0x0218
    data_lma = pflash + 0x021C

    sdata_vma = dspr + 0x0000
    sbss_vma = dspr + (0x0008 if corrupt == "non_contiguous_sbss" else 0x0004)
    sdata3_vma = sbss_vma + 0x0004
    sbss3_vma = sdata3_vma + 0x0004
    sdata4_vma = sbss3_vma + 0x0004
    sbss4_vma = sdata4_vma + 0x0004
    data_vma = sbss4_vma + 0x0004
    bss_vma = data_vma + 0x0004
    csa_vma = dspr + 0x0040
    csa_size = 0x2000

    pspr_size = 14 if corrupt == "unaligned_pspr" else 16

    clear_entries = [
        (bss_vma, 4),
        (sbss_vma, 4),
        (sbss3_vma, 4),
        (sbss4_vma, 4),
        (0xFFFFFFFF, 0xFFFFFFFF),
    ]
    clear_bytes = b"".join(struct.pack("<II", d, length) for d, length in clear_entries)

    copy_entries = [
        (pspr_lma, pspr, pspr_size),
        (data_lma, data_vma, 4),
        (sdata_lma, sdata_vma, 4),
        (sdata3_lma, sdata3_vma, 4),
    ]
    if corrupt != "missing_sdata4_copy":
        copy_entries.append((sdata4_lma, sdata4_vma, 4))
    copy_entries.append((0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF))
    copy_bytes = b"".join(struct.pack("<III", s, d, length) for s, d, length in copy_entries)

    # Assemble ELF binary: EHDR (52) + 6 PHDRs (192) + section payloads + symtab + strtab + shstrtab + SHDRs
    ehdr_size = 52
    phdr_size = 32
    phnum = 6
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

    clear_off, clear_sz = push(clear_bytes)
    copy_off, copy_sz = push(copy_bytes)
    pspr_off, _ = push(b"\x00" * pspr_size)
    sdata_off, _ = push(b"\x44\x33\x22\x11")
    sdata3_off, _ = push(b"\x88\x77\x66\x55")
    sdata4_off, _ = push(b"\xcc\xbb\xaa\x99")
    data_off, _ = push(b"\x40\x30\x20\x10")

    # Symbol table + strtab
    sym_defs = [
        ("", 0),
        ("__clear_table", clear_addr),
        ("__copy_table", copy_addr),
        ("_SMALL_DATA_", sdata_vma),
        ("_SMALL_DATA2_", pflash + 0x0080),
        ("_SMALL_DATA3_", sdata3_vma),
        ("_SMALL_DATA4_", sdata4_vma),
        ("__CSA_BEGIN", csa_vma),
        ("__CSA_END", csa_vma + csa_size),
        ("__STACK_BEGIN", dspr + 0x6000),
    ]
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

    sec_defs = [
        ("", 0, 0, 0, 0, 0, 0, 0, 0, 0),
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
        (".symtab", SHT_SYMTAB, 0, 0, sym_off, sym_sz, 14, 1, 4, 16),
        (".strtab", 3, 0, 0, str_off, str_sz, 0, 0, 1, 0),
        (".shstrtab", 3, 0, 0, 0, 0, 0, 0, 1, 0),
    ]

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

    phdrs = b"".join(
        [
            struct.pack("<IIIIIIII", PT_LOAD, clear_off, clear_addr, clear_addr, clear_sz + copy_sz, 0x100, 5, 4),
            struct.pack("<IIIIIIII", PT_LOAD, pspr_off, pspr, pspr_lma, pspr_size, pspr_size, 7, 4),
            struct.pack("<IIIIIIII", PT_LOAD, sdata_off, sdata_vma, sdata_lma, 4, 8, 6, 4),
            struct.pack("<IIIIIIII", PT_LOAD, sdata3_off, sdata3_vma, sdata3_lma, 4, 8, 6, 4),
            struct.pack("<IIIIIIII", PT_LOAD, sdata4_off, sdata4_vma, sdata4_lma, 4, 8, 6, 4),
            struct.pack("<IIIIIIII", PT_LOAD, data_off, data_vma, data_lma, 4, 8, 6, 4),
        ]
    )

    ehdr = struct.pack(
        "<16sHHIIIIIHHHHHH",
        b"\x7fELF\x01\x01\x01" + b"\x00" * 9,
        2,
        44,  # EM_TRICORE
        1,
        pflash,
        ehdr_size,
        shoff,
        0x80000,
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
    dis = (
        "Disassembly of section .text:\n\n"
        "80000000 <_start>:\n"
        f"{disable_line}"
        "80000004: 00 00 00 00   mov.a a10, d1\n"
        "80000008: 00 00 00 00   mov.a a0, d1\n"
        "8000000c: 00 00 00 00   mov.a a1, d1\n"
        "80000010: 00 00 00 00   mov.a a8, d1\n"
        "80000014: 00 00 00 00   mov.a a9, d1\n"
        "80000018: 00 00 00 00   mtcr -512, d0\n"
        "8000001c: 00 00 00 00   mtcr -456, d6\n"
        "80000020: 00 00 00 00   mtcr -452, d6\n"
        f"80000024: 00 00 00 00   movh d3, {copy_hi}\n"
        f"80000028: 00 00 00 00   addi d3, d3, {copy_lo}\n"
        f"8000002c: 00 00 00 00   movh d3, {clear_hi}\n"
        f"80000030: 00 00 00 00   addi d3, d3, {clear_lo}\n"
        "80000034: 00 00 00 00   isync\n"
        "80000038 <_halt>:\n"
        "80000038: 00 00 00 00   j 0\n"
    )
    return ehdr + phdrs + bytes(payloads) + shdrs, dis


def run_self_test() -> None:
    import tempfile

    with tempfile.TemporaryDirectory() as tmp:
        td = Path(tmp)
        elf_bytes, dis_text = _build_synthetic_elf()
        elf_p = td / "good.elf"
        dis_p = td / "good.dis"
        elf_p.write_bytes(elf_bytes)
        dis_p.write_text(dis_text, encoding="utf-8")
        verify_flash_elf(elf_p, dis_p)

        for mode in ("unaligned_pspr", "non_contiguous_sbss", "missing_sdata4_copy", "missing_disable"):
            bad_elf, bad_dis = _build_synthetic_elf(corrupt=mode)
            elf_p.write_bytes(bad_elf)
            dis_p.write_text(bad_dis, encoding="utf-8")
            try:
                verify_flash_elf(elf_p, dis_p)
            except AssertionError:
                pass
            else:
                raise AssertionError(f"Self-test failed to reject corruption mode: {mode}")

    print("verify-tricore-flash-elf.py --self-test PASS")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--elf", type=Path, help="Linked TriCore flash ELF")
    ap.add_argument("--dis", type=Path, help="llvm-objdump -d disassembly file")
    ap.add_argument("--obj", type=Path, default=None, help="Optional startup .o file for relocation check")
    ap.add_argument("--self-test", action="store_true", help="Run built-in verifier self-test")
    args = ap.parse_args()

    if args.self_test:
        run_self_test()
        return 0
    if not args.elf or not args.dis:
        ap.error("--elf and --dis are required unless --self-test is given")

    verify_flash_elf(args.elf, args.dis, args.obj)
    print(f"[verify-tricore-flash-elf] PASS: {args.elf}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
