#!/usr/bin/env python3
"""Shared standard-library ELF32 little-endian parser, RAM-range checker, and CLI.

Consolidates ELF32 header validation, PT_LOAD RAM-only guardrails, section
extraction, SHT_SYMTAB symbol decoding, and Makefile binary verification checks
into a single zero-dependency module.
"""

from __future__ import annotations

import argparse
import binascii
from collections.abc import Callable, Iterable, Mapping, Sequence
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import struct
import sys
import zlib

ELF_MAGIC = b"\x7fELF"
ELFCLASS32 = 1
ELFDATA2LSB = 1

ET_REL = 1
ET_EXEC = 2

PT_LOAD = 1
SHT_NULL = 0
SHT_PROGBITS = 1
SHT_SYMTAB = 2
SHT_STRTAB = 3
SHT_RELA = 4
SHT_NOBITS = 8
SHT_REL = 9

SHF_WRITE = 0x1
SHF_ALLOC = 0x2
SHF_EXECINSTR = 0x4

PF_X = 0x1
PF_W = 0x2
PF_R = 0x4

STB_LOCAL = 0
STB_GLOBAL = 1
STB_WEAK = 2

EM_386 = 3
EM_V800 = 36
EM_TRICORE = 44

ELF32_EHDR_SIZE = 52
ELF32_PHDR_SIZE = 32
ELF32_SHDR_SIZE = 40
ELF32_SYM_SIZE = 16
ELF32_REL_SIZE = 8

ELF32_ADDR_LIMIT = 0x1_0000_0000
MAX_PADDR_RANGE_BYTES = 64 * 1024 * 1024  # 64 MiB

# Explicit target RAM profiles: each maps a profile name to allowed (lo, hi)
# half-open address windows [lo, hi).
TC4D9_PSPR0_RANGE = (0x70100000, 0x70110000)
TC4D9_DSPR0_UPPER_RANGE = (0x70030000, 0x70038000)
TC4D9_DSPR0_STD_RANGE = (0x70010000, 0x70038000)
TC4D9_DSPR0_VENDOR_RANGE = (0x70020000, 0x70038000)

U2B24E_LOCAL_RAM_RANGE = (0xFDE00000, 0xFDE10000)
U2B24E_CLUSTER_RAM_RANGE = (0xFE000000, 0xFE060000)
U2B24E_CLUSTER_RAM_C_RANGE = (0xFE000000, 0xFE040000)

RAM_PROFILES: dict[str, tuple[tuple[int, int], ...]] = {
    "tc4d9": (TC4D9_PSPR0_RANGE, TC4D9_DSPR0_UPPER_RANGE),
    "tc4d9-std": (TC4D9_PSPR0_RANGE, TC4D9_DSPR0_STD_RANGE),
    "tc4d9-vendor": (TC4D9_PSPR0_RANGE, TC4D9_DSPR0_VENDOR_RANGE),
    "u2b24e": (U2B24E_LOCAL_RAM_RANGE, U2B24E_CLUSTER_RAM_RANGE),
    "u2b24e-c": (U2B24E_LOCAL_RAM_RANGE, U2B24E_CLUSTER_RAM_C_RANGE),
}

RH850_SHARED_BSS_SYMBOLS: tuple[str, ...] = (
    "g_free_bins",
    "g_nonempty_mask",
    "g_heap_initialized",
    "g_heap_lock",
    "g_rand_lock",
    "g_rtt_up_buf",
    "g_rtt_down_buf",
    "g_rtt_up_lock",
    "g_rtt_down_lock",
    "_rustauto_rtt_dropped",
    "g_terminate",
    "g_term_lock",
    "g_guard_lock",
    "g_atexit",
    "g_atexit_count",
    "g_atexit_lock",
    "g_profile_lock",
    "g_atomic64_locks",
)

RH850_SHARED_DATA_SYMBOLS: tuple[str, ...] = (
    "g_rand_state",
    "_SEGGER_RTT",
)

_RH850_SHARED_SYMBOL_EXPECTED_SECTION: dict[str, str] = {
    **{sym: ".shared_bss" for sym in RH850_SHARED_BSS_SYMBOLS},
    **{sym: ".shared_data" for sym in RH850_SHARED_DATA_SYMBOLS},
}

_RH850_SHARED_SYMBOL_PATTERNS: tuple[tuple[str, str, re.Pattern[str]], ...] = tuple(
    (
        base,
        expected_sec,
        re.compile(rf"^(?:_?{re.escape(base)}|_?_Z(?:St)?L{len(base)}{re.escape(base)})$"),
    )
    for base, expected_sec in _RH850_SHARED_SYMBOL_EXPECTED_SECTION.items()
)

RamRangesSpec = Sequence[tuple[int, int]] | str


@dataclass(frozen=True)
class ProgramHeader:
    p_type: int
    p_offset: int
    p_vaddr: int
    p_paddr: int
    p_filesz: int
    p_memsz: int
    p_flags: int
    p_align: int


@dataclass(frozen=True)
class SectionHeader:
    name: str
    sh_name: int
    sh_type: int
    sh_flags: int
    sh_addr: int
    sh_offset: int
    sh_size: int
    sh_link: int
    sh_info: int
    sh_addralign: int
    sh_entsize: int


def resolve_ram_ranges(ranges: RamRangesSpec) -> tuple[tuple[int, int], ...]:
    """Resolve a named RAM profile or explicit sequence of (lo, hi) windows."""
    if isinstance(ranges, str):
        if ranges not in RAM_PROFILES:
            valid = ", ".join(sorted(RAM_PROFILES))
            raise ValueError(f"Unknown RAM profile {ranges!r} (expected one of: {valid})")
        return RAM_PROFILES[ranges]
    resolved = tuple((int(lo), int(hi)) for lo, hi in ranges)
    if not resolved:
        raise ValueError("RAM ranges must not be empty")
    return resolved


def in_ram(addr: int, size: int, ranges: RamRangesSpec) -> bool:
    """Return True if [addr, addr + size) lies wholly within an allowed RAM window."""
    if size < 0:
        return False
    end = addr + size
    windows = resolve_ram_ranges(ranges)
    return any(addr >= lo and end <= hi for lo, hi in windows)


class Elf32:
    """Parsed ELF32 little-endian binary."""

    def __init__(
        self,
        data: bytes,
        *,
        path: str | None = None,
        expected_machine: int | None = None,
    ) -> None:
        label = path or "<bytes>"
        if len(data) < ELF32_EHDR_SIZE or data[:4] != ELF_MAGIC:
            raise ValueError(f"{label} is not an ELF file")
        if data[4] != ELFCLASS32 or data[5] != ELFDATA2LSB:
            raise ValueError(f"{label} is not ELF32 little-endian")

        (
            self.e_type,
            self.e_machine,
            self.e_version,
            self.e_entry,
            self.e_phoff,
            self.e_shoff,
            self.e_flags,
            self.e_ehsize,
            self.e_phentsize,
            self.e_phnum,
            self.e_shentsize,
            self.e_shnum,
            self.e_shstrndx,
        ) = struct.unpack_from("<HHIIIIIHHHHHH", data, 16)

        if expected_machine is not None and self.e_machine != expected_machine:
            raise ValueError(
                f"{label}: unexpected e_machine={self.e_machine} (expected {expected_machine})"
            )

        self.path = path
        self.data = data
        self._phdrs: list[ProgramHeader] | None = None
        self._shdrs: list[SectionHeader] | None = None

    @property
    def _label(self) -> str:
        return self.path or "<bytes>"

    def program_headers(self) -> list[ProgramHeader]:
        """Return all ELF32 program headers."""
        if self._phdrs is not None:
            return list(self._phdrs)
        phdrs: list[ProgramHeader] = []
        if self.e_phnum > 0:
            if self.e_phentsize < ELF32_PHDR_SIZE:
                raise ValueError(
                    f"{self._label}: invalid e_phentsize={self.e_phentsize}"
                )
            for i in range(self.e_phnum):
                off = self.e_phoff + i * self.e_phentsize
                if off + ELF32_PHDR_SIZE > len(self.data):
                    raise ValueError(
                        f"{self._label}: truncated program header table at index {i}"
                    )
                phdrs.append(
                    ProgramHeader(*struct.unpack_from("<IIIIIIII", self.data, off))
                )
        self._phdrs = phdrs
        return list(phdrs)

    def section_headers(self) -> list[SectionHeader]:
        """Return all ELF32 section headers with decoded section names."""
        if self._shdrs is not None:
            return list(self._shdrs)
        if self.e_shnum == 0 or self.e_shoff == 0:
            self._shdrs = []
            return []
        if self.e_shentsize < ELF32_SHDR_SIZE:
            raise ValueError(f"{self._label}: invalid e_shentsize={self.e_shentsize}")

        raw_shdrs: list[tuple[int, ...]] = []
        for i in range(self.e_shnum):
            off = self.e_shoff + i * self.e_shentsize
            if off + ELF32_SHDR_SIZE > len(self.data):
                raise ValueError(
                    f"{self._label}: truncated section header table at index {i}"
                )
            raw_shdrs.append(struct.unpack_from("<IIIIIIIIII", self.data, off))

        shstrtab = b""
        if 0 < self.e_shstrndx < self.e_shnum:
            shstr = raw_shdrs[self.e_shstrndx]
            sh_off, sh_sz = shstr[4], shstr[5]
            shstrtab = self.data[sh_off : sh_off + sh_sz]

        shdrs: list[SectionHeader] = []
        for fields in raw_shdrs:
            sh_name = fields[0]
            name = ""
            if sh_name < len(shstrtab):
                end = shstrtab.find(b"\x00", sh_name)
                if end != -1:
                    name = shstrtab[sh_name:end].decode("utf-8", errors="ignore")
            shdrs.append(SectionHeader(name, *fields))

        self._shdrs = shdrs
        return list(shdrs)

    @classmethod
    def read_section_headers(
        cls,
        path: str | os.PathLike[str],
        *,
        expected_machine: int | None = None,
    ) -> list[SectionHeader]:
        """Read ELF32 section headers and names from ``path`` without loading section payloads."""
        p = Path(path)
        label = str(p)
        with p.open("rb") as f:
            ehdr = f.read(ELF32_EHDR_SIZE)
            if len(ehdr) < ELF32_EHDR_SIZE or ehdr[:4] != ELF_MAGIC:
                raise ValueError(f"{label} is not an ELF file")
            if ehdr[4] != ELFCLASS32 or ehdr[5] != ELFDATA2LSB:
                raise ValueError(f"{label} is not ELF32 little-endian")

            (
                _e_type,
                e_machine,
                _e_version,
                _e_entry,
                _e_phoff,
                e_shoff,
                _e_flags,
                _e_ehsize,
                _e_phentsize,
                _e_phnum,
                e_shentsize,
                e_shnum,
                e_shstrndx,
            ) = struct.unpack_from("<HHIIIIIHHHHHH", ehdr, 16)

            if expected_machine is not None and e_machine != expected_machine:
                raise ValueError(
                    f"{label}: unexpected e_machine={e_machine} (expected {expected_machine})"
                )
            if e_shnum == 0 or e_shoff == 0:
                return []
            if e_shentsize < ELF32_SHDR_SIZE:
                raise ValueError(f"{label}: invalid e_shentsize={e_shentsize}")

            f.seek(0, os.SEEK_END)
            file_size = f.tell()
            table_span = (e_shnum - 1) * e_shentsize + ELF32_SHDR_SIZE
            if e_shoff + table_span > file_size:
                if e_shoff + ELF32_SHDR_SIZE > file_size:
                    bad_idx = 0
                else:
                    bad_idx = (file_size - ELF32_SHDR_SIZE - e_shoff) // e_shentsize + 1
                raise ValueError(
                    f"{label}: truncated section header table at index {bad_idx}"
                )

            f.seek(e_shoff)
            shdr_buf = f.read(table_span)
            if len(shdr_buf) < table_span:
                if len(shdr_buf) < ELF32_SHDR_SIZE:
                    bad_idx = 0
                else:
                    bad_idx = (len(shdr_buf) - ELF32_SHDR_SIZE) // e_shentsize + 1
                raise ValueError(
                    f"{label}: truncated section header table at index {bad_idx}"
                )

            raw_shdrs: list[tuple[int, ...]] = [
                struct.unpack_from("<IIIIIIIIII", shdr_buf, i * e_shentsize)
                for i in range(e_shnum)
            ]

            shstrtab = b""
            if 0 < e_shstrndx < e_shnum:
                shstr = raw_shdrs[e_shstrndx]
                sh_off, sh_sz = shstr[4], shstr[5]
                if sh_sz > 0 and sh_off < file_size:
                    f.seek(sh_off)
                    shstrtab = f.read(min(sh_sz, file_size - sh_off))

        shdrs: list[SectionHeader] = []
        for fields in raw_shdrs:
            sh_name = fields[0]
            name = ""
            if sh_name < len(shstrtab):
                end = shstrtab.find(b"\x00", sh_name)
                if end != -1:
                    name = shstrtab[sh_name:end].decode("utf-8", errors="ignore")
            shdrs.append(SectionHeader(name, *fields))
        return shdrs

    def _validate_load_segment(
        self,
        ph: ProgramHeader,
        windows: tuple[tuple[int, int], ...] | None,
    ) -> None:
        if ph.p_filesz > ph.p_memsz:
            raise ValueError(
                f"Invalid PT_LOAD segment in {self._label}: "
                f"paddr=0x{ph.p_paddr:08x} filesz=0x{ph.p_filesz:x} > "
                f"memsz=0x{ph.p_memsz:x}"
            )
        if ph.p_offset + ph.p_filesz > len(self.data):
            raise ValueError(
                f"Truncated PT_LOAD segment in {self._label}: "
                f"paddr=0x{ph.p_paddr:08x} offset=0x{ph.p_offset:x} "
                f"filesz=0x{ph.p_filesz:x} exceeds file size 0x{len(self.data):x}"
            )
        if windows is not None and (
            not in_ram(ph.p_paddr, ph.p_memsz, windows)
            or not in_ram(ph.p_paddr, ph.p_filesz, windows)
        ):
            allowed = ", ".join(f"0x{lo:08x}..0x{hi:08x}" for lo, hi in windows)
            raise RuntimeError(
                f"Refusing non-RAM PT_LOAD segment in {self._label}: "
                f"paddr=0x{ph.p_paddr:08x} filesz=0x{ph.p_filesz:x} "
                f"memsz=0x{ph.p_memsz:x} (allowed: {allowed})"
            )

    def load_segments(
        self,
        ram_ranges: RamRangesSpec | None = None,
        *,
        include_empty: bool = False,
    ) -> list[tuple[int, bytes, int]]:
        """Return PT_LOAD segments as (p_paddr, payload_bytes, p_memsz).

        Every PT_LOAD segment is validated for ``p_filesz <= p_memsz`` and
        ``p_offset + p_filesz <= len(self.data)`` (raising ``ValueError`` on
        malformed or truncated segments). If ``ram_ranges`` is provided (either
        a profile name or sequence of ``(lo, hi)`` windows), every PT_LOAD
        segment (including zero-filesz BSS segments) is checked against those
        windows for both ``p_memsz`` and ``p_filesz``, raising ``RuntimeError``
        if out of range.
        """
        windows = resolve_ram_ranges(ram_ranges) if ram_ranges is not None else None
        segs: list[tuple[int, bytes, int]] = []
        for ph in self.program_headers():
            if ph.p_type != PT_LOAD:
                continue
            self._validate_load_segment(ph, windows)
            if ph.p_filesz > 0 or include_empty:
                segs.append(
                    (
                        ph.p_paddr,
                        self.data[ph.p_offset : ph.p_offset + ph.p_filesz],
                        ph.p_memsz,
                    )
                )
        return segs

    def _read_symtab_full(self, sym_sh: SectionHeader) -> list[tuple[str, int, int, int, int]]:
        """Decode all entries in a single SHT_SYMTAB section including st_shndx."""
        shdrs = self.section_headers()
        if (
            sym_sh.sh_type != SHT_SYMTAB
            or sym_sh.sh_entsize < ELF32_SYM_SIZE
            or sym_sh.sh_link >= len(shdrs)
        ):
            return []
        str_sh = shdrs[sym_sh.sh_link]
        strtab = self.data[str_sh.sh_offset : str_sh.sh_offset + str_sh.sh_size]
        entries: list[tuple[str, int, int, int, int]] = []
        sec_end = sym_sh.sh_offset + sym_sh.sh_size
        limit = min(sec_end, len(self.data))
        for pos in range(sym_sh.sh_offset, limit, sym_sh.sh_entsize):
            if pos + sym_sh.sh_entsize > limit:
                break
            st_name, st_value, st_size, st_info, _st_other, st_shndx = (
                struct.unpack_from("<IIIBBH", self.data, pos)
            )
            name = ""
            if st_name < len(strtab):
                end = strtab.find(b"\x00", st_name)
                if end != -1:
                    name = strtab[st_name:end].decode("utf-8", errors="ignore")
            entries.append((name, st_value, st_size, st_info >> 4, st_shndx))
        return entries

    def _read_symtab(self, sym_sh: SectionHeader) -> list[tuple[str, int, int, int]]:
        """Decode all entries in a single SHT_SYMTAB section, preserving positional indices."""
        return [
            (name, st_value, st_size, st_bind)
            for name, st_value, st_size, st_bind, _st_shndx in self._read_symtab_full(sym_sh)
        ]

    def symbol_entries(
        self,
        names: Iterable[str] | None = None,
        *,
        predicate: Callable[[str], bool] | None = None,
    ) -> list[tuple[str, int, int, int, str]]:
        """Return matching SHT_SYMTAB entries as (name, st_value, st_size, st_bind, section_name)."""
        shdrs = self.section_headers()
        wanted = set(names) if names is not None else None
        results: list[tuple[str, int, int, int, str]] = []
        for sh in shdrs:
            if sh.sh_type != SHT_SYMTAB:
                continue
            for name, st_value, st_size, st_bind, st_shndx in self._read_symtab_full(sh):
                if not name:
                    continue
                if wanted is not None and name not in wanted:
                    continue
                if predicate is not None and not predicate(name):
                    continue
                sec_name = shdrs[st_shndx].name if 0 < st_shndx < len(shdrs) else ""
                results.append((name, st_value, st_size, st_bind, sec_name))
        return results

    def _iter_symtab(self) -> Iterable[tuple[str, int, int, int]]:
        for sh in self.section_headers():
            if sh.sh_type != SHT_SYMTAB:
                continue
            for name, st_value, st_size, st_bind in self._read_symtab(sh):
                if name:
                    yield name, st_value, st_size, st_bind

    def relocation_symbols(self) -> set[str]:
        """Return non-empty symbol names referenced by SHT_REL and SHT_RELA sections."""
        shdrs = self.section_headers()
        symtabs: dict[int, list[tuple[str, int, int, int]]] = {}
        reloc_syms: set[str] = set()
        for sh in shdrs:
            if (
                sh.sh_type not in (SHT_REL, SHT_RELA)
                or sh.sh_entsize < ELF32_REL_SIZE
                or sh.sh_link >= len(shdrs)
            ):
                continue
            if sh.sh_link not in symtabs:
                symtabs[sh.sh_link] = self._read_symtab(shdrs[sh.sh_link])
            symtab = symtabs[sh.sh_link]
            if not symtab:
                continue
            sec_end = sh.sh_offset + sh.sh_size
            limit = min(sec_end, len(self.data))
            for pos in range(sh.sh_offset, limit, sh.sh_entsize):
                if pos + sh.sh_entsize > limit:
                    break
                _r_offset, r_info = struct.unpack_from("<II", self.data, pos)
                sym_idx = r_info >> 8
                if sym_idx < len(symtab):
                    sym_name = symtab[sym_idx][0]
                    if sym_name:
                        reloc_syms.add(sym_name)
        return reloc_syms

    def symbols(
        self,
        names: Iterable[str] | None = None,
        *,
        predicate: Callable[[str], bool] | None = None,
    ) -> dict[str, int]:
        """Return a mapping of symbol name -> st_value from SHT_SYMTAB."""
        wanted = set(names) if names is not None else None
        syms: dict[str, int] = {}
        for name, st_value, _st_size, _st_bind in self._iter_symtab():
            if wanted is not None and name not in wanted:
                continue
            if predicate is not None and not predicate(name):
                continue
            syms[name] = st_value
        return syms

    def symbols_with_size(
        self,
        names: Iterable[str] | None = None,
        *,
        predicate: Callable[[str], bool] | None = None,
    ) -> dict[str, tuple[int, int]]:
        """Return a mapping of symbol name -> (st_value, st_size) from SHT_SYMTAB."""
        wanted = set(names) if names is not None else None
        syms: dict[str, tuple[int, int]] = {}
        for name, st_value, st_size, _st_bind in self._iter_symtab():
            if wanted is not None and name not in wanted:
                continue
            if predicate is not None and not predicate(name):
                continue
            syms[name] = (st_value, st_size)
        return syms

    def symbol_bindings(
        self,
        names: Iterable[str] | None = None,
        *,
        predicate: Callable[[str], bool] | None = None,
    ) -> dict[str, int]:
        """Return a mapping of symbol name -> ELF32_ST_BIND(st_info) from SHT_SYMTAB."""
        wanted = set(names) if names is not None else None
        binds: dict[str, int] = {}
        for name, _st_value, _st_size, st_bind in self._iter_symtab():
            if wanted is not None and name not in wanted:
                continue
            if predicate is not None and not predicate(name):
                continue
            binds[name] = st_bind
        return binds

    def find_symbol(self, sym_name: str) -> int:
        """Return st_value for ``sym_name`` or raise ``RuntimeError`` if absent."""
        for name, st_value, _st_size, _st_bind in self._iter_symtab():
            if name == sym_name:
                return st_value
        raise RuntimeError(f"Symbol {sym_name} not found in {self._label}")

    def section_bytes(self, section_name: str) -> bytes:
        """Return raw bytes for the first section named ``section_name``."""
        for sh in self.section_headers():
            if sh.name == section_name:
                return self.data[sh.sh_offset : sh.sh_offset + sh.sh_size]
        raise KeyError(f"Section {section_name!r} not found in {self._label}")

    def section_sizes(self) -> dict[str, int]:
        """Return aggregated section sizes keyed by section name."""
        sizes: dict[str, int] = {}
        for sh in self.section_headers():
            sizes[sh.name] = sizes.get(sh.name, 0) + sh.sh_size
        return sizes

    def read_paddr_range(
        self,
        start: int,
        end: int,
        *,
        fill: int = 0xFF,
        max_length: int = MAX_PADDR_RANGE_BYTES,
    ) -> bytes:
        """Reconstruct contiguous bytes for physical/load address range [start, end).

        Overlays all PT_LOAD file payloads by ``p_paddr``; uncovered gaps are
        filled with ``fill`` (0..255, default 0xFF for erased NOR flash).
        Enforces a 32-bit upper address limit (``0x1_0000_0000``) and a maximum
        span of ``max_length`` bytes (default ``MAX_PADDR_RANGE_BYTES``) before
        allocating memory.
        """
        if isinstance(start, bool) or not isinstance(start, int) or isinstance(end, bool) or not isinstance(end, int):
            raise ValueError(f"Address range bounds must be integers, got start={start!r}, end={end!r}")
        if isinstance(fill, bool) or not isinstance(fill, int):
            raise ValueError(f"Fill byte must be an integer in 0..255, got {fill!r}")
        if isinstance(max_length, bool) or not isinstance(max_length, int) or max_length < 0:
            raise ValueError(f"max_length must be a non-negative integer, got {max_length!r}")
        if start < 0 or end < start:
            raise ValueError(f"Invalid address range: 0x{start:08x}..0x{end:08x}")
        if end > ELF32_ADDR_LIMIT:
            raise ValueError(
                f"Address range 0x{start:08x}..0x{end:08x} exceeds 32-bit address space "
                f"(0x{ELF32_ADDR_LIMIT:08x})"
            )
        if not (0 <= fill <= 0xFF):
            raise ValueError(f"Fill byte must be in 0..255, got {fill}")
        length = end - start
        if length > max_length:
            raise ValueError(
                f"Address range 0x{start:08x}..0x{end:08x} ({length} bytes) exceeds "
                f"maximum allowed span ({max_length} bytes)"
            )
        buf = bytearray([fill]) * length
        for ph in self.program_headers():
            if ph.p_type != PT_LOAD or ph.p_filesz == 0:
                continue
            self._validate_load_segment(ph, None)
            seg_lo = ph.p_paddr
            seg_hi = ph.p_paddr + ph.p_filesz
            ov_lo = max(start, seg_lo)
            ov_hi = min(end, seg_hi)
            if ov_lo < ov_hi:
                file_lo = ph.p_offset + (ov_lo - seg_lo)
                file_hi = file_lo + (ov_hi - ov_lo)
                buf[ov_lo - start : ov_hi - start] = self.data[file_lo:file_hi]
        return bytes(buf)


def _build_crc32_lsb_table(poly: int) -> tuple[int, ...]:
    table: list[int] = []
    for i in range(256):
        crc = i
        for _ in range(8):
            if crc & 1:
                crc = (crc >> 1) ^ poly
            else:
                crc >>= 1
        table.append(crc)
    return tuple(table)


def _build_crc16_lsb_table(poly: int) -> tuple[int, ...]:
    poly &= 0xFFFF
    table: list[int] = []
    for i in range(256):
        crc = i
        for _ in range(8):
            if crc & 1:
                crc = (crc >> 1) ^ poly
            else:
                crc >>= 1
        table.append(crc & 0xFFFF)
    return tuple(table)


_CRC32C_TABLE: tuple[int, ...] = _build_crc32_lsb_table(0x82F63B78)
_CRC16_LSB_TABLES: dict[int, tuple[int, ...]] = {
    0xA001: _build_crc16_lsb_table(0xA001),
}


def _crc32c(data: bytes) -> int:
    """Compute CRC-32C (Castagnoli, poly 0x1EDC6F41 reflected 0x82F63B78)."""
    crc = 0xFFFFFFFF
    table = _CRC32C_TABLE
    for b in data:
        crc = table[(crc ^ b) & 0xFF] ^ (crc >> 8)
    return (~crc) & 0xFFFFFFFF


def _crc16_msb(data: bytes, *, poly: int, init: int) -> int:
    if poly == 0x1021:
        return binascii.crc_hqx(data, init & 0xFFFF)
    crc = init & 0xFFFF
    for b in data:
        crc ^= b << 8
        for _ in range(8):
            if crc & 0x8000:
                crc = ((crc << 1) ^ poly) & 0xFFFF
            else:
                crc = (crc << 1) & 0xFFFF
    return crc


def _crc16_lsb(data: bytes, *, poly: int, init: int) -> int:
    poly &= 0xFFFF
    table = _CRC16_LSB_TABLES.get(poly)
    if table is None:
        table = _build_crc16_lsb_table(poly)
        _CRC16_LSB_TABLES[poly] = table
    crc = init & 0xFFFF
    for b in data:
        crc = table[(crc ^ b) & 0xFF] ^ (crc >> 8)
    return crc & 0xFFFF


CRC_ALGORITHMS: dict[str, tuple[str, int, Callable[[bytes], int]]] = {
    "crc32": ("crc32", 4, lambda d: zlib.crc32(d) & 0xFFFFFFFF),
    "crc32_ieee": ("crc32", 4, lambda d: zlib.crc32(d) & 0xFFFFFFFF),
    "crc-32": ("crc32", 4, lambda d: zlib.crc32(d) & 0xFFFFFFFF),
    "ieee802.3": ("crc32", 4, lambda d: zlib.crc32(d) & 0xFFFFFFFF),
    "crc32c": ("crc32c", 4, _crc32c),
    "crc32_castagnoli": ("crc32c", 4, _crc32c),
    "crc16": ("crc16_ccitt", 2, lambda d: _crc16_msb(d, poly=0x1021, init=0xFFFF)),
    "crc16_ccitt": ("crc16_ccitt", 2, lambda d: _crc16_msb(d, poly=0x1021, init=0xFFFF)),
    "crc16_ccitt_false": ("crc16_ccitt", 2, lambda d: _crc16_msb(d, poly=0x1021, init=0xFFFF)),
    "crc-16-ccitt": ("crc16_ccitt", 2, lambda d: _crc16_msb(d, poly=0x1021, init=0xFFFF)),
    "crc16_xmodem": ("crc16_xmodem", 2, lambda d: _crc16_msb(d, poly=0x1021, init=0x0000)),
    "crc16_modbus": ("crc16_modbus", 2, lambda d: _crc16_lsb(d, poly=0xA001, init=0xFFFF)),
    "crc16_ibm": ("crc16_modbus", 2, lambda d: _crc16_lsb(d, poly=0xA001, init=0xFFFF)),
}


def compute_crc(algorithm: str, data: bytes) -> tuple[int, int]:
    """Compute CRC value for ``algorithm`` over ``data``, returning ``(value, width_bytes)``."""
    key = algorithm.strip().lower()
    if key not in CRC_ALGORITHMS:
        supported = ", ".join(sorted(CRC_ALGORITHMS))
        raise ValueError(f"Unsupported CRC algorithm {algorithm!r} (supported: {supported})")
    _canon, width, fn = CRC_ALGORITHMS[key]
    return fn(data), width


def _lookup_cached_symbol(
    sym_map: Mapping[str, int],
    sym_name: str,
    label: str,
) -> int:
    if sym_name in sym_map:
        return sym_map[sym_name]
    raise RuntimeError(f"Symbol {sym_name} not found in {label}")


def _resolve_manifest_addr(
    elf: Elf32,
    spec: int | str,
    field_name: str,
    *,
    sym_map: Mapping[str, int] | None = None,
) -> int:
    if isinstance(spec, int) and not isinstance(spec, bool):
        return spec
    if isinstance(spec, str):
        s = spec.strip()
        try:
            return int(s, 0)
        except ValueError:
            if sym_map is not None:
                return _lookup_cached_symbol(sym_map, s, elf._label)
            return elf.find_symbol(s)
    raise ValueError(f"Invalid manifest {field_name}: {spec!r}")


def _addr_to_file_offset_from_phdrs(
    load_phdrs: Sequence[ProgramHeader],
    addr: int,
    size: int,
    label: str,
) -> int:
    if size <= 0:
        raise ValueError(f"Patch size must be positive, got {size}")
    for ph in load_phdrs:
        if ph.p_vaddr <= addr and addr + size <= ph.p_vaddr + ph.p_filesz:
            return ph.p_offset + (addr - ph.p_vaddr)
    for ph in load_phdrs:
        if ph.p_paddr <= addr and addr + size <= ph.p_paddr + ph.p_filesz:
            return ph.p_offset + (addr - ph.p_paddr)
    raise ValueError(
        f"Address range 0x{addr:08x}..0x{addr + size:08x} is not backed by PT_LOAD file data in {label}"
    )


def _read_paddr_range_from_buf(
    data: bytes | bytearray,
    load_phdrs: Sequence[ProgramHeader],
    start: int,
    end: int,
    *,
    fill: int = 0xFF,
    max_length: int = MAX_PADDR_RANGE_BYTES,
) -> bytes:
    if isinstance(start, bool) or not isinstance(start, int) or isinstance(end, bool) or not isinstance(end, int):
        raise ValueError(f"Address range bounds must be integers, got start={start!r}, end={end!r}")
    if isinstance(fill, bool) or not isinstance(fill, int):
        raise ValueError(f"Fill byte must be an integer in 0..255, got {fill!r}")
    if isinstance(max_length, bool) or not isinstance(max_length, int) or max_length < 0:
        raise ValueError(f"max_length must be a non-negative integer, got {max_length!r}")
    if start < 0 or end < start:
        raise ValueError(f"Invalid address range: 0x{start:08x}..0x{end:08x}")
    if end > ELF32_ADDR_LIMIT:
        raise ValueError(
            f"Address range 0x{start:08x}..0x{end:08x} exceeds 32-bit address space "
            f"(0x{ELF32_ADDR_LIMIT:08x})"
        )
    if not (0 <= fill <= 0xFF):
        raise ValueError(f"Fill byte must be in 0..255, got {fill}")
    length = end - start
    if length > max_length:
        raise ValueError(
            f"Address range 0x{start:08x}..0x{end:08x} ({length} bytes) exceeds "
            f"maximum allowed span ({max_length} bytes)"
        )
    out = bytearray([fill]) * length
    for ph in load_phdrs:
        seg_lo = ph.p_paddr
        seg_hi = ph.p_paddr + ph.p_filesz
        ov_lo = max(start, seg_lo)
        ov_hi = min(end, seg_hi)
        if ov_lo < ov_hi:
            file_lo = ph.p_offset + (ov_lo - seg_lo)
            file_hi = file_lo + (ov_hi - ov_lo)
            out[ov_lo - start : ov_hi - start] = data[file_lo:file_hi]
    return bytes(out)


def patch_elf32_crcs(
    elf_bytes: bytes,
    manifest: Mapping[str, object],
    *,
    path: str | None = None,
    verify_only: bool = False,
    max_range_bytes: int = MAX_PADDR_RANGE_BYTES,
) -> tuple[bytes, list[dict[str, object]]]:
    """Compute and patch (or verify) all checksum entries described by ``manifest``.

    Returns ``(updated_elf_bytes, results)``. In ``verify_only`` mode, raises
    ``ValueError`` if any slot in ``elf_bytes`` does not match the computed CRC.
    """
    entries = manifest.get("checksums")
    if not isinstance(entries, list):
        raise ValueError("CRC manifest missing 'checksums' list")
    if not entries:
        return bytes(elf_bytes), []

    elf = Elf32(elf_bytes, path=path)
    load_phdrs: list[ProgramHeader] = []
    for ph in elf.program_headers():
        if ph.p_type != PT_LOAD or ph.p_filesz == 0:
            continue
        elf._validate_load_segment(ph, None)
        load_phdrs.append(ph)

    sym_map: dict[str, int] = {}
    for sym_name, st_value, _st_size, _st_bind in elf._iter_symtab():
        sym_map.setdefault(sym_name, st_value)

    buf = bytearray(elf_bytes)
    results: list[dict[str, object]] = []

    for entry in entries:
        if not isinstance(entry, Mapping):
            raise ValueError(f"Invalid checksum manifest entry: {entry!r}")
        name = str(entry.get("name", "<unnamed>"))
        symbol = str(entry.get("symbol", "")).strip()
        if not symbol:
            raise ValueError(f"Checksum entry {name!r} missing 'symbol'")
        algorithm = str(entry.get("algorithm", "")).strip()
        if not algorithm:
            raise ValueError(f"Checksum entry {name!r} missing 'algorithm'")
        if "start" not in entry or "end" not in entry:
            raise ValueError(f"Checksum entry {name!r} missing 'start' or 'end'")

        start_addr = _resolve_manifest_addr(elf, entry["start"], "start", sym_map=sym_map)  # type: ignore[arg-type]
        end_addr = _resolve_manifest_addr(elf, entry["end"], "end", sym_map=sym_map)  # type: ignore[arg-type]
        raw_fill = entry.get("fill", 0xFF)
        if isinstance(raw_fill, bool):
            raise ValueError(f"Invalid fill byte {raw_fill!r} for checksum {name!r}")
        if isinstance(raw_fill, int):
            fill = raw_fill
        elif isinstance(raw_fill, str):
            fill = int(raw_fill.strip(), 0)
        else:
            raise ValueError(f"Invalid fill byte {raw_fill!r} for checksum {name!r}")
        byteorder = str(entry.get("byteorder", "little")).strip().lower()
        if byteorder not in ("little", "big"):
            raise ValueError(f"Invalid byteorder {byteorder!r} for checksum {name!r}")
        invert = bool(entry.get("invert", False))
        exclude_self = bool(entry.get("exclude_self", True))

        _probe_val, width = compute_crc(algorithm, b"")
        slot_bytes = width * (2 if invert else 1)
        sym_addr = _lookup_cached_symbol(sym_map, symbol, elf._label)
        file_off = _addr_to_file_offset_from_phdrs(load_phdrs, sym_addr, slot_bytes, elf._label)

        region = _read_paddr_range_from_buf(
            buf,
            load_phdrs,
            start_addr,
            end_addr,
            fill=fill,
            max_length=max_range_bytes,
        )
        if exclude_self:
            ov_lo = max(start_addr, sym_addr)
            ov_hi = min(end_addr, sym_addr + slot_bytes)
            if ov_lo < ov_hi:
                region = region[: ov_lo - start_addr] + region[ov_hi - start_addr :]

        crc_val, width = compute_crc(algorithm, region)
        mask = (1 << (width * 8)) - 1
        packed = crc_val.to_bytes(width, byteorder)
        if invert:
            inv_val = (~crc_val) & mask
            packed += inv_val.to_bytes(width, byteorder)
        else:
            inv_val = None

        existing = bytes(buf[file_off : file_off + slot_bytes])
        if verify_only:
            if existing != packed:
                raise ValueError(
                    f"CRC mismatch for {name!r} ({symbol} @ 0x{sym_addr:08x}): "
                    f"got {existing.hex()}, expected {packed.hex()}"
                )
        else:
            buf[file_off : file_off + slot_bytes] = packed

        results.append(
            {
                "name": name,
                "symbol": symbol,
                "address": sym_addr,
                "file_offset": file_off,
                "algorithm": algorithm,
                "width_bytes": width,
                "start": start_addr,
                "end": end_addr,
                "crc": crc_val,
                "inverted_crc": inv_val,
            }
        )

    return bytes(buf), results


def parse_elf32_bytes(
    data: bytes,
    *,
    path: str | None = None,
    expected_machine: int | None = None,
) -> Elf32:
    """Parse an ELF32 little-endian binary from an in-memory bytes buffer."""
    return Elf32(data, path=path, expected_machine=expected_machine)


def parse_elf32(
    path: str | os.PathLike[str],
    *,
    expected_machine: int | None = None,
) -> Elf32:
    """Read and parse an ELF32 little-endian binary from ``path``."""
    p = Path(path)
    return Elf32(p.read_bytes(), path=str(p), expected_machine=expected_machine)


def read_elf32_section_headers(
    path: str | os.PathLike[str],
    *,
    expected_machine: int | None = None,
) -> list[SectionHeader]:
    """Read ELF32 section headers and names from ``path`` without loading section payloads."""
    return Elf32.read_section_headers(path, expected_machine=expected_machine)


def read_elf32_flags(path: str | os.PathLike[str]) -> int:
    """Return the ELF32 ``e_flags`` field from ``path``."""
    return parse_elf32(path).e_flags


def find_symbol(path: str | os.PathLike[str], sym_name: str) -> int:
    """Return the ``st_value`` of ``sym_name`` in ``path`` or raise ``RuntimeError``."""
    return parse_elf32(path).find_symbol(sym_name)


@dataclass(frozen=True)
class Elf32SegmentSpec:
    """Declarative ELF32 program header and payload specification."""

    p_vaddr: int = 0
    data: bytes = b""
    p_paddr: int | None = None
    p_memsz: int | None = None
    p_type: int = PT_LOAD
    p_flags: int = PF_R | PF_X
    p_align: int = 4


@dataclass(frozen=True)
class Elf32SectionSpec:
    """Declarative ELF32 section header and optional payload specification."""

    name: str
    data: bytes = b""
    sh_type: int = SHT_PROGBITS
    sh_flags: int = 0
    sh_addr: int = 0
    sh_size: int | None = None
    sh_link: int = 0
    sh_info: int = 0
    sh_addralign: int = 1
    sh_entsize: int = 0
    segment_index: int | None = None
    segment_offset: int = 0


@dataclass(frozen=True)
class Elf32SymbolSpec:
    """Declarative ELF32 symbol table entry specification."""

    name: str
    st_value: int = 0
    st_size: int = 0
    st_info: int = (STB_GLOBAL << 4) | 2
    st_other: int = 0
    st_shndx: int = 1


@dataclass(frozen=True)
class Elf32RelocationSectionSpec:
    """Declarative ELF32 SHT_REL / SHT_RELA section linked to ``.symtab``."""

    name: str
    sh_type: int = SHT_REL
    data: bytes = b""
    sh_entsize: int = ELF32_REL_SIZE
    sh_info: int = 0
    sh_addralign: int = 4
    sh_flags: int = 0


def build_elf32(
    *,
    e_type: int = ET_EXEC,
    e_machine: int = EM_TRICORE,
    e_entry: int = 0,
    e_flags: int = 0,
    ei_class: int = ELFCLASS32,
    ei_data: int = ELFDATA2LSB,
    magic: bytes = ELF_MAGIC,
    segments: Sequence[Elf32SegmentSpec] = (),
    sections: Sequence[Elf32SectionSpec] = (),
    symbols: Sequence[Elf32SymbolSpec] = (),
    relocations: Sequence[Elf32RelocationSectionSpec] = (),
) -> bytes:
    """Build a synthetic little-endian ELF32 binary (or intentionally malformed header)."""
    ehdr_size = ELF32_EHDR_SIZE
    phdr_size = ELF32_PHDR_SIZE
    shdr_size = ELF32_SHDR_SIZE

    e_phoff = ehdr_size if segments else 0
    cursor = ehdr_size + len(segments) * phdr_size

    seg_offsets: list[int] = []
    phdr_bytes = bytearray()
    seg_blobs = bytearray()
    for seg in segments:
        p_offset = cursor
        seg_offsets.append(p_offset)
        seg_blobs.extend(seg.data)
        cursor += len(seg.data)
        p_paddr = seg.p_vaddr if seg.p_paddr is None else seg.p_paddr
        p_filesz = len(seg.data)
        p_memsz = p_filesz if seg.p_memsz is None else seg.p_memsz
        phdr_bytes.extend(
            struct.pack(
                "<IIIIIIII",
                seg.p_type,
                p_offset,
                seg.p_vaddr,
                p_paddr,
                p_filesz,
                p_memsz,
                seg.p_flags,
                seg.p_align,
            )
        )

    shstrtab = bytearray(b"\x00")
    sh_entries: list[tuple[int, int, int, int, int, int, int, int, int, int]] = [
        (0, SHT_NULL, 0, 0, 0, 0, 0, 0, 0, 0)
    ]
    sec_blobs = bytearray()

    def _add_shstr(name: str) -> int:
        if not name:
            return 0
        off = len(shstrtab)
        shstrtab.extend(name.encode("utf-8") + b"\x00")
        return off

    def _align_sec_blobs(align: int) -> None:
        nonlocal cursor
        rem = cursor % align
        if rem:
            pad = align - rem
            sec_blobs.extend(b"\x00" * pad)
            cursor += pad

    for sec in sections:
        sh_name = _add_shstr(sec.name)
        if sec.segment_index is not None:
            if not (0 <= sec.segment_index < len(segments)):
                raise ValueError(
                    f"Section {sec.name!r} references invalid segment_index={sec.segment_index} "
                    f"(have {len(segments)} segments)"
                )
            if sec.segment_offset < 0:
                raise ValueError(
                    f"Section {sec.name!r} has negative segment_offset={sec.segment_offset}"
                )
            sh_offset = seg_offsets[sec.segment_index] + sec.segment_offset
            if sec.sh_size is not None:
                sh_size = sec.sh_size
            else:
                sh_size = max(0, len(segments[sec.segment_index].data) - sec.segment_offset)
        elif sec.sh_type == SHT_NOBITS:
            sh_offset = 0
            sh_size = len(sec.data) if sec.sh_size is None else sec.sh_size
        else:
            sh_offset = cursor
            sec_blobs.extend(sec.data)
            cursor += len(sec.data)
            sh_size = len(sec.data) if sec.sh_size is None else sec.sh_size
        sh_entries.append(
            (
                sh_name,
                sec.sh_type,
                sec.sh_flags,
                sec.sh_addr,
                sh_offset,
                sh_size,
                sec.sh_link,
                sec.sh_info,
                sec.sh_addralign,
                sec.sh_entsize,
            )
        )

    symtab_idx = 0
    if symbols:
        strtab = bytearray(b"\x00")
        symtab = bytearray(ELF32_SYM_SIZE)  # STN_UNDEF
        last_local = 0
        for idx, sym in enumerate(symbols, start=1):
            if sym.name:
                st_name = len(strtab)
                strtab.extend(sym.name.encode("utf-8") + b"\x00")
            else:
                st_name = 0
            if (sym.st_info >> 4) == STB_LOCAL:
                last_local = idx
            symtab.extend(
                struct.pack(
                    "<IIIBBH",
                    st_name,
                    sym.st_value,
                    sym.st_size,
                    sym.st_info,
                    sym.st_other,
                    sym.st_shndx,
                )
            )

        strtab_idx = len(sh_entries)
        strtab_off = cursor
        sec_blobs.extend(strtab)
        cursor += len(strtab)
        sh_entries.append(
            (_add_shstr(".strtab"), SHT_STRTAB, 0, 0, strtab_off, len(strtab), 0, 0, 1, 0)
        )

        _align_sec_blobs(4)
        symtab_idx = len(sh_entries)
        symtab_off = cursor
        sec_blobs.extend(symtab)
        cursor += len(symtab)
        sh_entries.append(
            (
                _add_shstr(".symtab"),
                SHT_SYMTAB,
                0,
                0,
                symtab_off,
                len(symtab),
                strtab_idx,
                last_local + 1,
                4,
                ELF32_SYM_SIZE,
            )
        )

    for rel in relocations:
        _align_sec_blobs(4)
        rel_off = cursor
        sec_blobs.extend(rel.data)
        cursor += len(rel.data)
        sh_entries.append(
            (
                _add_shstr(rel.name),
                rel.sh_type,
                rel.sh_flags,
                0,
                rel_off,
                len(rel.data),
                symtab_idx,
                rel.sh_info,
                rel.sh_addralign,
                rel.sh_entsize,
            )
        )

    if len(sh_entries) > 1:
        e_shstrndx = len(sh_entries)
        shstr_name = _add_shstr(".shstrtab")
        shstr_off = cursor
        sec_blobs.extend(shstrtab)
        cursor += len(shstrtab)
        sh_entries.append(
            (shstr_name, SHT_STRTAB, 0, 0, shstr_off, len(shstrtab), 0, 0, 1, 0)
        )
        _align_sec_blobs(4)
        e_shoff = cursor
        e_shnum = len(sh_entries)
        shdr_bytes = b"".join(struct.pack("<IIIIIIIIII", *entry) for entry in sh_entries)
    else:
        e_shstrndx = 0
        e_shoff = 0
        e_shnum = 0
        shdr_bytes = b""

    e_ident = magic + bytes([ei_class, ei_data, 1]) + b"\x00" * 9
    ehdr = e_ident + struct.pack(
        "<HHIIIIIHHHHHH",
        e_type,
        e_machine,
        1,  # EV_CURRENT
        e_entry,
        e_phoff,
        e_shoff,
        e_flags,
        ehdr_size,
        phdr_size if segments else 0,
        len(segments),
        shdr_size if e_shnum else 0,
        e_shnum,
        e_shstrndx,
    )
    return ehdr + bytes(phdr_bytes) + bytes(seg_blobs) + bytes(sec_blobs) + shdr_bytes


def _parse_int(value: str) -> int:
    return int(value, 0)


def _parse_range_arg(spec: str) -> tuple[int, int]:
    parts = spec.split(":")
    if len(parts) != 2:
        raise ValueError(f"Invalid range {spec!r}; expected LO:HI")
    lo, hi = _parse_int(parts[0]), _parse_int(parts[1])
    if hi < lo:
        raise ValueError(f"Invalid range {spec!r}; HI < LO")
    return lo, hi


def _parse_word_list(spec: str) -> tuple[int, ...]:
    items = [tok.strip() for tok in spec.split(",") if tok.strip()]
    if not items:
        raise ValueError(f"Empty word list: {spec!r}")
    return tuple(_parse_int(tok) for tok in items)


def _parse_expect_at(spec: str) -> tuple[int, tuple[int, ...]]:
    if ":" not in spec:
        raise ValueError(f"Invalid --expect-at {spec!r}; expected OFFSET:V1[,V2,...]")
    off_s, vals_s = spec.split(":", 1)
    return _parse_int(off_s), _parse_word_list(vals_s)


def _parse_contains(spec: str) -> tuple[str | None, tuple[int, ...]]:
    if "=" in spec:
        label, vals_s = spec.split("=", 1)
        return label, _parse_word_list(vals_s)
    return None, _parse_word_list(spec)


def _cmd_check_ram(args: argparse.Namespace) -> int:
    windows: list[tuple[int, int]] = []
    if args.profile:
        windows.extend(resolve_ram_ranges(args.profile))
    for r in args.range or []:
        windows.append(_parse_range_arg(r))
    if not windows:
        raise ValueError("Specify --profile and/or at least one --range LO:HI")

    elf = parse_elf32(args.elf, expected_machine=args.machine)
    elf.load_segments(windows, include_empty=True)
    return 0


def _cmd_check_text(args: argparse.Namespace) -> int:
    elf = parse_elf32(args.elf)
    sec = elf.section_bytes(args.section)
    width = args.width
    elem_size = width // 8
    fmt_char = "H" if width == 16 else "I"
    stride = args.stride if args.stride is not None else elem_size
    if stride <= 0:
        raise ValueError(f"--stride must be positive, got {stride}")

    checks_at: list[tuple[int, tuple[int, ...]]] = []
    if args.expect_prefix:
        checks_at.append((0, _parse_word_list(args.expect_prefix)))
    for spec in args.expect_at or []:
        checks_at.append(_parse_expect_at(spec))

    for offset, expected in checks_at:
        need = offset + len(expected) * elem_size
        if offset < 0 or need > len(sec):
            print(
                f"ERROR: {args.elf} {args.section} too short ({len(sec)}B) "
                f"for {len(expected)}x{width}-bit words at offset {offset}",
                file=sys.stderr,
            )
            return 1
        got = struct.unpack_from(f"<{len(expected)}{fmt_char}", sec, offset)
        if got != expected:
            print(
                f"ERROR: {args.elf} {args.section} mismatch at offset {offset}: "
                f"got {[hex(x) for x in got]}, expected {[hex(x) for x in expected]}",
                file=sys.stderr,
            )
            return 1

    contains_specs = [_parse_contains(s) for s in (args.contains or [])]
    if contains_specs:
        lengths = sorted({len(seq) for _lbl, seq in contains_specs})
        by_len: dict[int, set[tuple[int, ...]]] = {}
        for k in lengths:
            span = k * elem_size
            found: set[tuple[int, ...]] = set()
            for pos in range(0, len(sec) - span + 1, stride):
                found.add(struct.unpack_from(f"<{k}{fmt_char}", sec, pos))
            by_len[k] = found

        missing: list[str] = []
        for label, seq in contains_specs:
            if seq not in by_len[len(seq)]:
                seq_str = ",".join(hex(v) for v in seq)
                missing.append(f"{label}={seq_str}" if label else f"({seq_str})")
        if missing:
            print(
                f"ERROR: {args.elf} {args.section} missing expected encodings: "
                f"{', '.join(missing)}",
                file=sys.stderr,
            )
            return 1

    return 0


def text_size(path: str | os.PathLike[str]) -> int:
    """Return total byte size of .text and .text.* sections in an ELF32 file."""
    elf = parse_elf32(path)
    return sum(
        sz for name, sz in elf.section_sizes().items() if name == ".text" or name.startswith(".text.")
    )


def verify_rh850_shared_runtime_elf(
    elf: Elf32,
    *,
    require_all: bool = False,
    cluster_ram_range: tuple[int, int] = U2B24E_CLUSTER_RAM_RANGE,
    local_ram_range: tuple[int, int] = U2B24E_LOCAL_RAM_RANGE,
) -> dict[str, tuple[str, int, str]]:
    """Verify RH850 shared runtime globals resolve to .shared_bss/.shared_data in CLUSTER_RAM.

    Scans ``elf.symbol_entries()`` (including file-local ``STB_LOCAL`` symbols)
    for every shared C/C++ runtime lock, allocator global, PRNG state, and
    SEGGER RTT symbol. Raises ``ValueError`` if any matching symbol lands in
    ``LOCAL_RAM``, outside ``CLUSTER_RAM``, or in an unexpected ELF section.
    When ``require_all`` is True, also fails if any of the 19 shared runtime
    symbols is missing from the ELF.
    """
    matched: dict[str, tuple[str, int, str]] = {}
    errors: list[str] = []
    cram_lo, cram_hi = cluster_ram_range
    lram_lo, lram_hi = local_ram_range

    for sym_name, addr, size, _bind, sec_name in elf.symbol_entries():
        if not sym_name:
            continue
        for base, expected_sec, pat in _RH850_SHARED_SYMBOL_PATTERNS:
            if pat.match(sym_name) is None:
                continue
            span = max(size, 1)
            end = addr + span
            if sec_name != expected_sec:
                errors.append(
                    f"{sym_name} ({base}) @ 0x{addr:08x} is in section {sec_name!r}, "
                    f"expected {expected_sec!r}"
                )
            if addr < lram_hi and end > lram_lo:
                errors.append(
                    f"{sym_name} ({base}) @ 0x{addr:08x}..0x{end:08x} lies in PE-private "
                    f"LOCAL_RAM [0x{lram_lo:08x}, 0x{lram_hi:08x})"
                )
            elif not (cram_lo <= addr and end <= cram_hi):
                errors.append(
                    f"{sym_name} ({base}) @ 0x{addr:08x}..0x{end:08x} lies outside "
                    f"CLUSTER_RAM [0x{cram_lo:08x}, 0x{cram_hi:08x})"
                )
            matched[base] = (sym_name, addr, sec_name)
            break

    if require_all:
        missing = sorted(
            sym for sym in _RH850_SHARED_SYMBOL_EXPECTED_SECTION if sym not in matched
        )
        if missing:
            errors.append(f"missing expected shared runtime symbol(s): {', '.join(missing)}")

    if errors:
        detail = "\n  - ".join(errors)
        raise ValueError(
            f"{elf.path or '<bytes>'}: RH850 shared runtime Cluster RAM verification failed:\n  - {detail}"
        )

    return matched


def _cmd_check_rh850_shared_ram(args: argparse.Namespace) -> int:
    elf = parse_elf32(args.elf, expected_machine=args.machine)
    matched = verify_rh850_shared_runtime_elf(elf, require_all=args.require_all)
    print(
        f"[check-rh850-shared-ram] OK: verified {len(matched)} shared runtime "
        f"symbol(s) in CLUSTER_RAM ({args.elf})"
    )
    return 0


def _cmd_check_size(args: argparse.Namespace) -> int:
    if args.report:
        for pair in args.report:
            label, small_p, large_p = pair.split(":", 2)
            small_sz = text_size(small_p)
            large_sz = text_size(large_p)
            print(f"[{args.label}] {label}: O2={large_sz}B Oz={small_sz}B")
        return 0
    if not args.small_elf or not args.large_elf:
        raise ValueError("check-size requires <small_elf> <large_elf> or --report")
    small_sz = text_size(args.small_elf)
    large_sz = text_size(args.large_elf)
    prefix = f"[{args.label}] " if args.label else ""
    print(f"{prefix}.text* O2={large_sz}B Oz={small_sz}B")
    if args.max_delta < 0:
        raise ValueError(f"--max-delta must be non-negative, got {args.max_delta}")
    if small_sz > large_sz + args.max_delta:
        if args.max_delta > 0:
            print(
                f"ERROR: {prefix}Oz ({small_sz}B) exceeds O2 ({large_sz}B) "
                f"+ max-delta ({args.max_delta}B)",
                file=sys.stderr,
            )
        else:
            print(
                f"ERROR: {prefix}Oz ({small_sz}B) exceeds O2 ({large_sz}B)",
                file=sys.stderr,
            )
        return 1
    if args.max_small is not None and small_sz > args.max_small:
        print(
            f"ERROR: {prefix}Oz ({small_sz}B) exceeds budget ({args.max_small}B)",
            file=sys.stderr,
        )
        return 1
    return 0


def _cmd_check_symbol(args: argparse.Namespace) -> int:
    if not args.symbol and not args.pattern:
        raise ValueError("Specify --symbol NAME or --pattern REGEX")
    if args.symbol and args.pattern:
        raise ValueError("Specify only one of --symbol or --pattern")

    windows = [_parse_range_arg(r) for r in (args.range or [])]
    if args.min is None and args.max is None and not windows and not args.section:
        raise ValueError("Specify at least one constraint (--min, --max, --range, or --section)")

    elf = parse_elf32(args.elf, expected_machine=args.machine)
    if args.symbol:
        matches = elf.symbol_entries(names=[args.symbol])
        query = args.symbol
    else:
        regex = re.compile(args.pattern)
        matches = elf.symbol_entries(predicate=lambda n: regex.search(n) is not None)
        query = f"/{args.pattern}/"

    if not matches:
        raise RuntimeError(f"No symbol matching {query} found in {args.elf}")

    for name, addr, size, _bind, sec_name in matches:
        end = addr + size
        if args.section is not None and sec_name != args.section:
            raise RuntimeError(
                f"Symbol {name} @ 0x{addr:08x} in {args.elf} is in section "
                f"{sec_name!r}, expected {args.section!r}"
            )
        if args.min is not None and addr < args.min:
            raise RuntimeError(
                f"Symbol {name} @ 0x{addr:08x} in {args.elf} is below minimum 0x{args.min:08x}"
            )
        if args.max is not None and end > args.max:
            raise RuntimeError(
                f"Symbol {name} [0x{addr:08x}..0x{end:08x}) in {args.elf} exceeds maximum 0x{args.max:08x}"
            )
        if windows and not in_ram(addr, size, windows):
            allowed = ", ".join(f"0x{lo:08x}..0x{hi:08x}" for lo, hi in windows)
            raise RuntimeError(
                f"Symbol {name} [0x{addr:08x}..0x{end:08x}) in {args.elf} is outside allowed ranges: {allowed}"
            )
        print(
            f"[check-symbol] OK: {name} @ 0x{addr:08x} ({size}B, section={sec_name or '<none>'}) in {args.elf}"
        )

    return 0


def _cmd_patch_crc(args: argparse.Namespace) -> int:
    elf_path = Path(args.elf)
    manifest_path = Path(args.manifest)
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    raw = elf_path.read_bytes()
    patched, results = patch_elf32_crcs(
        raw,
        manifest,
        path=str(elf_path),
        verify_only=args.verify,
        max_range_bytes=args.max_range_bytes,
    )
    if not args.verify:
        out_path = Path(args.output) if args.output else elf_path
        out_path.write_bytes(patched)
    action = "Verified" if args.verify else "Patched"
    for r in results:
        width = int(r["width_bytes"])  # type: ignore[arg-type]
        hex_w = width * 2
        print(
            f"[patch-crc] {action} {r['name']} ({r['symbol']} @ 0x{r['address']:08x}): "
            f"{r['algorithm']}=0x{r['crc']:0{hex_w}x} "
            f"[0x{r['start']:08x}..0x{r['end']:08x})"
        )
    return 0


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="ELF32 RAM-range and section instruction verification utility"
    )
    sub = parser.add_subparsers(dest="command", required=True)

    p_ram = sub.add_parser(
        "check-ram",
        help="Verify all PT_LOAD segments lie within allowed RAM ranges",
    )
    p_ram.add_argument("elf", help="Path to ELF32 binary")
    p_ram.add_argument(
        "--profile",
        choices=sorted(RAM_PROFILES),
        help="Named target RAM profile",
    )
    p_ram.add_argument(
        "--range",
        action="append",
        metavar="LO:HI",
        help="Additional allowed RAM window [LO, HI) in hex or decimal",
    )
    p_ram.add_argument(
        "--machine",
        type=_parse_int,
        default=None,
        help="Optional expected ELF e_machine value",
    )
    p_ram.set_defaults(func=_cmd_check_ram)

    p_txt = sub.add_parser(
        "check-text",
        help="Verify instruction words in an ELF32 section (default: .text)",
    )
    p_txt.add_argument("elf", help="Path to ELF32 object or executable")
    p_txt.add_argument("--section", default=".text", help="Section name (default: .text)")
    p_txt.add_argument(
        "--width",
        type=int,
        choices=(16, 32),
        default=32,
        help="Instruction element width in bits (16 or 32)",
    )
    p_txt.add_argument(
        "--stride",
        type=int,
        default=None,
        help="Byte stride when scanning --contains patterns (default: width/8)",
    )
    p_txt.add_argument(
        "--expect-prefix",
        default=None,
        metavar="V1,V2,...",
        help="Assert exact little-endian words starting at offset 0",
    )
    p_txt.add_argument(
        "--expect-at",
        action="append",
        metavar="OFFSET:V1,V2,...",
        help="Assert exact little-endian words at byte OFFSET",
    )
    p_txt.add_argument(
        "--contains",
        action="append",
        metavar="[LABEL=]V1[,V2,...]",
        help="Assert the word sequence appears in the section at --stride alignment",
    )
    p_txt.set_defaults(func=_cmd_check_text)

    p_sz = sub.add_parser(
        "check-size",
        help="Verify -Oz .text* size <= -O2 .text* size (and optional budget)",
    )
    p_sz.add_argument("small_elf", nargs="?", help="Path to smaller (-Oz) ELF32")
    p_sz.add_argument("large_elf", nargs="?", help="Path to baseline (-O2) ELF32")
    p_sz.add_argument(
        "--max-small", type=int, default=None, help="Optional max byte size for small ELF"
    )
    p_sz.add_argument(
        "--max-delta",
        type=int,
        default=0,
        help="Optional max byte overshoot of Oz over O2 (default: 0)",
    )
    p_sz.add_argument("--label", default="opt-size", help="Label prefix for printed summary")
    p_sz.add_argument(
        "--report",
        action="append",
        metavar="LABEL:SMALL:LARGE",
        help="Report one or more LABEL:SMALL:LARGE .text* size pairs without failing",
    )
    p_sz.set_defaults(func=_cmd_check_size)

    p_sym = sub.add_parser(
        "check-symbol",
        help="Verify matching ELF32 symbol(s) lie within an address range and/or section",
    )
    p_sym.add_argument("elf", help="Path to ELF32 binary")
    p_sym.add_argument("--symbol", default=None, help="Exact symbol name to inspect")
    p_sym.add_argument(
        "--pattern",
        default=None,
        help="Regular expression matching one or more symbol names",
    )
    p_sym.add_argument(
        "--min",
        type=_parse_int,
        default=None,
        help="Minimum allowed symbol address (inclusive)",
    )
    p_sym.add_argument(
        "--max",
        type=_parse_int,
        default=None,
        help="Maximum allowed symbol end address (exclusive)",
    )
    p_sym.add_argument(
        "--range",
        action="append",
        metavar="LO:HI",
        help="Allowed address window [LO, HI) in hex or decimal",
    )
    p_sym.add_argument(
        "--section",
        default=None,
        help="Required ELF section name containing the symbol (e.g. .shared_bss)",
    )
    p_sym.add_argument(
        "--machine",
        type=_parse_int,
        default=None,
        help="Optional expected ELF e_machine value",
    )
    p_sym.set_defaults(func=_cmd_check_symbol)

    p_rh_shared = sub.add_parser(
        "check-rh850-shared-ram",
        help="Verify RH850 shared runtime globals reside in .shared_bss/.shared_data within CLUSTER_RAM",
    )
    p_rh_shared.add_argument("elf", help="Path to RH850 ELF32 binary")
    p_rh_shared.add_argument(
        "--require-all",
        action="store_true",
        help="Fail if any of the 19 shared runtime symbols is absent from the ELF",
    )
    p_rh_shared.add_argument(
        "--machine",
        type=_parse_int,
        default=EM_V800,
        help=f"Expected ELF e_machine value (default: {EM_V800} = EM_V800)",
    )
    p_rh_shared.set_defaults(func=_cmd_check_rh850_shared_ram)

    p_crc = sub.add_parser(
        "patch-crc",
        help="Compute and patch (or verify) LSL-declared CRC32/CRC16 checksums in an ELF32 binary",
    )
    p_crc.add_argument("elf", help="Path to linked ELF32 binary")
    p_crc.add_argument(
        "--manifest",
        required=True,
        help="Path to JSON checksum manifest generated by scripts/lsl-to-ld.py",
    )
    p_crc.add_argument(
        "-o",
        "--output",
        default=None,
        help="Optional output ELF path (defaults to patching input ELF in place)",
    )
    p_crc.add_argument(
        "--verify",
        action="store_true",
        help="Verify existing ELF checksum slots match manifest without modifying the file",
    )
    p_crc.add_argument(
        "--max-range-bytes",
        type=_parse_int,
        default=MAX_PADDR_RANGE_BYTES,
        help=(
            f"Maximum physical address span in bytes allowed per checksum range "
            f"(default: {MAX_PADDR_RANGE_BYTES})"
        ),
    )
    p_crc.set_defaults(func=_cmd_patch_crc)

    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_arg_parser()
    args = parser.parse_args(argv)
    try:
        return args.func(args)
    except (OSError, ValueError, KeyError, RuntimeError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
