#!/usr/bin/env python3
"""Translate Renesas CC-RH rlink .sub command files and options into
LLD-compatible GNU linker scripts (.ld) for Renesas RH850/U2x.

Supported CC-RH rlink constructs:
  - .sub command files (';' and '#' line comments, quoted arguments, '\\' continuations)
  - -start=<sec1>,<sec2>,.../<hex_addr>[,...]  (section placement by address)
  - -rom=<rom_sec>=<ram_sec>[,...]             (ROM-to-RAM copy section mapping)
  - -entry=<symbol>                            (ELF entry symbol, default: _start)
  - -cpu=<preset | REGION=LO-HI,...>           (RH850 derivative or memory range spec)
  - -output=<path>                             (recorded as metadata comment / manifest)
  - -define=<sym>=<val>[,...]                  (emitted as PROVIDE(<sym> = <val>);)
  - -vect=<addr> / -vectn=<num>=<addr>[,...]   (vector anchors & KEEP rules)
  - -padding[=<byte>]                          (section alignment padding & FILL)
  - -fsymbol=<sec>[,...]                       (CC-RH __s.<sec> / __e.<sec> symbols)
  - -crc=<addr>=<lo>-<hi>[/<algo>][:<endian>]  (post-link CRC-32 manifest entry)
  - -space=<byte>[=<lo>-<hi>,...]              (gap-fill byte & ranges manifest entry)
  - -form=<stype|hex|binary|absolute|...>      (output image format manifest entry)
  - -s9[=<s19|s28|s37>]                        (S-Record variant manifest entry)
  - -input / -library / -binary / -list / -show (LLD flag recommendations & comments)

Emits LLD-compatible .ld scripts matching bsp/rh850-u2x/memory.x conventions:
  - MEMORY regions: CFLASH, OPBT_AREA, LOCAL_RAM, PE0_LRAM..PE3_LRAM,
    CLUSTER_RAM, CLUSTER1_RAM
  - Symbols: __STACK_SIZE, __HEAP_SIZE, __LRAM_BEGIN/__LRAM_END,
    __CRAM_BEGIN/__CRAM_END, __gp, __tp, __ep
  - Sections: .opbt, .vectortable, .eiint_table, .text, .rodata,
    .init_array/.fini_array/.gcc_except_table/.eh_frame*, .tdata, .data,
    .bss, .stack, .shared_data, .shared_bss, .heap, and custom -start sections.

Unsupported rlink directives emit structured file:line diagnostics and fail with
a non-zero exit code unless --allow-unsupported is specified.
"""

from __future__ import annotations

import argparse
import heapq
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Sequence
from pathlib import Path
from typing import Any

_SCRIPT_DIR = str(Path(__file__).resolve().parent)
if _SCRIPT_DIR not in sys.path:
    sys.path.insert(0, _SCRIPT_DIR)
import elf32_util  # noqa: E402

_HEX_RE = re.compile(r"^(?:0[xX])?([0-9A-Fa-f]+)$")
_DEFINE_HEX_RE = re.compile(r"^0[xX][0-9A-Fa-f]+$")
_CCRH_HEX_SUFFIX_RE = re.compile(r"^([0-9][0-9A-Fa-f]*)[hH]$")
_DEC_RE = re.compile(r"^[0-9]+$")
_IDENT_RE = re.compile(r"^[A-Za-z_.$][A-Za-z0-9_.$*?-]*$")
_SYM_RE = re.compile(r"^[A-Za-z_.$][A-Za-z0-9_.$]*$")
_SEC_ALIGN_RE = re.compile(r"^([A-Za-z0-9_.$*?-]+)(?:\(([0-9]+)\))?$")
_BINARY_SPEC_RE = re.compile(r"^([^(]+?)(?:\(([^,)]+)(?:,([0-9]+))?\))?$")
_SHOW_ITEM_RE = re.compile(r"^[A-Za-z0-9_.-]+$")

# Supported CC-RH CRC-32 algorithms mapped to rustauto-image Crc32Profile names
CCRH_CRC_ALGO_MAP: dict[str, str] = {
    "ieee": "ieee",
    "ieee802.3": "ieee",
    "ieee802_3": "ieee",
    "crc32": "ieee",
    "ethernet": "ieee",
    "32-ethernet": "ieee",
    "32-ieee": "ieee",
    "crc32-ieee": "ieee",
    "crc32-ethernet": "ieee",
    "autosar-p4": "autosar-p4",
    "autosar_p4": "autosar-p4",
    "crc32p4": "autosar-p4",
    "p4": "autosar-p4",
    "32-autosar-p4": "autosar-p4",
    "castagnoli": "castagnoli",
    "crc32c": "castagnoli",
    "iscsi": "castagnoli",
    "32-castagnoli": "castagnoli",
    "32-crc32c": "castagnoli",
    "mpeg2": "mpeg2",
    "mpeg-2": "mpeg2",
    "crc32-mpeg2": "mpeg2",
    "32-mpeg2": "mpeg2",
    "32-mpeg-2": "mpeg2",
    "32-mpeg": "mpeg2",
    "bzip2": "bzip2",
    "crc32-bzip2": "bzip2",
    "32-bzip2": "bzip2",
}

CCRH_CRC_ENDIAN_MAP: dict[str, str] = {
    "little": "little",
    "le": "little",
    "big": "big",
    "be": "big",
}

CCRH_FORM_IMAGE_MAP: dict[str, str | None] = {
    "stype": "srec",
    "srec": "srec",
    "srecord": "srec",
    "mot": "srec",
    "hex": "hex",
    "hexadecimal": "hex",
    "ihex": "hex",
    "binary": "bin",
    "bin": "bin",
    "absolute": None,
    "abs": None,
    "relocate": None,
    "rel": None,
    "object": None,
    "library": None,
    "lib": None,
}

CCRH_SREC_VARIANT_MAP: dict[str, str] = {
    "s19": "s19",
    "16": "s19",
    "s28": "s28",
    "24": "s28",
    "s37": "s37",
    "32": "s37",
}

_VALUE_OPTIONS: frozenset[str] = frozenset(
    {
        "-start",
        "-rom",
        "-entry",
        "-cpu",
        "-output",
        "-input",
        "-library",
        "-binary",
        "-define",
        "-vect",
        "-vectn",
        "-crc",
        "-space",
        "-form",
        "-show",
        "-fsymbol",
    }
)

_SUPPORTED_DIRECTIVES_HINT = (
    "Supported directives: -start, -rom, -entry, -cpu, -output, -input, -library, "
    "-binary, -define, -vect, -vectn, -crc, -space, -padding, -form, -s9, -list, "
    "-show, -fsymbol (or pass --allow-unsupported)."
)

# Default RH850/U2B memory regions matching bsp/rh850-u2x/memory.x
DEFAULT_U2B_REGIONS: tuple[tuple[str, str, int, int], ...] = (
    ("CFLASH", "rx", 0x00000000, 6 * 1024 * 1024),
    ("OPBT_AREA", "rx", 0xFF320080, 32),
    ("LOCAL_RAM", "rwx", 0xFDE00000, 64 * 1024),
    ("PE0_LRAM", "rwx", 0xFDC00000, 64 * 1024),
    ("PE1_LRAM", "rwx", 0xFDA00000, 64 * 1024),
    ("PE2_LRAM", "rwx", 0xFD800000, 64 * 1024),
    ("PE3_LRAM", "rwx", 0xFD600000, 64 * 1024),
    ("CLUSTER_RAM", "rwx", 0xFE000000, 384 * 1024),
    ("CLUSTER1_RAM", "rwx", 0xFE100000, 384 * 1024),
)

# Default RH850/F1x (G3M/G3KH) memory regions
DEFAULT_F1X_REGIONS: tuple[tuple[str, str, int, int], ...] = (
    ("CFLASH", "rx", 0x00000000, 4 * 1024 * 1024),
    ("LOCAL_RAM", "rwx", 0xFEDD8000, 160 * 1024),
    ("CLUSTER_RAM", "rwx", 0xFEE00000, 256 * 1024),
)

_PRESET_REGION_NAMES: frozenset[str] = frozenset(
    name for name, _, _, _ in (*DEFAULT_U2B_REGIONS, *DEFAULT_F1X_REGIONS)
)

# Preset overrides for RH850 derivatives (base region table, CFLASH size, CLUSTER_RAM size)
CPU_PRESETS: dict[str, tuple[tuple[tuple[str, str, int, int], ...], int, int]] = {
    "u2b6": (DEFAULT_U2B_REGIONS, 6 * 1024 * 1024, 384 * 1024),
    "u2b10": (DEFAULT_U2B_REGIONS, 10 * 1024 * 1024, 512 * 1024),
    "u2b24": (DEFAULT_U2B_REGIONS, 24 * 1024 * 1024, 512 * 1024),
    "r7f702544": (DEFAULT_U2B_REGIONS, 24 * 1024 * 1024, 512 * 1024),
    "r7f701587": (DEFAULT_F1X_REGIONS, 4 * 1024 * 1024, 256 * 1024),
    "g4mh": (DEFAULT_U2B_REGIONS, 6 * 1024 * 1024, 384 * 1024),
    "g3m": (DEFAULT_F1X_REGIONS, 4 * 1024 * 1024, 256 * 1024),
    "rh850": (DEFAULT_U2B_REGIONS, 6 * 1024 * 1024, 384 * 1024),
}

# Canonical mapping from CC-RH section names (lowercased) to RustAuto LLD section roles
CCRH_SECTION_ROLE: dict[str, str] = {
    "reset": "vectortable",
    ".vectortable": "vectortable",
    "eiinttbl": "eiint_table",
    "eiinttbl*": "eiint_table",
    ".eiint_table": "eiint_table",
    ".opbt": "opbt",
    "opbt": "opbt",
    ".option_bytes": "opbt",
    ".text": "text",
    ".text.*": "text",
    ".textf": "text",
    ".const": "rodata",
    ".constf": "rodata",
    ".rodata": "rodata",
    ".rodata.*": "rodata",
    ".data": "data",
    ".data.r": "data",
    ".sdata": "data",
    ".sdata.r": "data",
    ".bss": "bss",
    ".sbss": "bss",
    ".tdata": "tdata",
    ".stack": "stack",
    ".shared_data": "shared_data",
    ".shared_data.r": "shared_data",
    ".shared_bss": "shared_bss",
    ".heap": "heap",
}


# Canonical RAM roles in default emission order and their default writable regions
RAM_ROLES: tuple[str, ...] = (
    "tdata",
    "data",
    "bss",
    "stack",
    "shared_data",
    "shared_bss",
    "heap",
)

RAM_ROLE_DEFAULT_REGION: dict[str, str] = {
    "tdata": "LOCAL_RAM",
    "data": "LOCAL_RAM",
    "bss": "LOCAL_RAM",
    "stack": "LOCAL_RAM",
    "shared_data": "CLUSTER_RAM",
    "shared_bss": "CLUSTER_RAM",
    "heap": "CLUSTER_RAM",
}

RAM_ROLE_ORDER: dict[str, int] = {role: idx for idx, role in enumerate(RAM_ROLES)}


class Diagnostic:
    """Structured file:line diagnostic matching scripts/lsl-to-ld.py."""

    __slots__ = ("severity", "file", "line", "code", "message", "hint")

    def __init__(
        self,
        severity: str,
        file: str,
        line: int,
        code: str,
        message: str,
        hint: str | None = None,
    ) -> None:
        self.severity = severity
        self.file = file
        self.line = line
        self.code = code
        self.message = message
        self.hint = hint

    def format(self) -> str:
        out = f"{self.file}:{self.line}: {self.severity}: [{self.code}] {self.message}"
        if self.hint:
            out += f"\n  hint: {self.hint}"
        return out


class RlinkParseError(ValueError):
    """Raised when rlink input contains errors or unsupported directives."""

    def __init__(self, diagnostics: list[Diagnostic]) -> None:
        self.diagnostics = list(diagnostics)
        msg = "\n".join(d.format() for d in self.diagnostics)
        super().__init__(msg)


class MemoryRegion:
    """LD MEMORY region descriptor."""

    __slots__ = ("name", "flags", "origin", "length")

    def __init__(self, name: str, flags: str, origin: int, length: int) -> None:
        self.name = name
        self.flags = flags
        self.origin = origin
        self.length = length

    def contains(self, addr: int) -> bool:
        return self.origin <= addr < (self.origin + self.length)


class StartPlacement:
    """Parsed section entry from a -start=... directive."""

    __slots__ = ("section", "address", "align", "file", "line", "group_id", "group_index")

    def __init__(
        self,
        section: str,
        address: int,
        align: int | None,
        file: str,
        line: int,
        group_id: int = 0,
        group_index: int = 0,
    ) -> None:
        self.section = section
        self.address = address
        self.align = align
        self.file = file
        self.line = line
        self.group_id = group_id
        self.group_index = group_index


class RomMapping:
    """Parsed -rom=<rom_sec>=<ram_sec> mapping."""

    __slots__ = ("rom_section", "ram_section", "file", "line")

    def __init__(self, rom_section: str, ram_section: str, file: str, line: int) -> None:
        self.rom_section = rom_section
        self.ram_section = ram_section
        self.file = file
        self.line = line


class CrcSpec:
    """Parsed -crc=<addr>=<lo>-<hi>[/<algo>][:<endian>] directive."""

    __slots__ = ("addr", "range_start", "range_end", "algo", "endian", "file", "line")

    def __init__(
        self,
        addr: int,
        range_start: int,
        range_end: int,
        algo: str,
        endian: str,
        file: str,
        line: int,
    ) -> None:
        self.addr = addr
        self.range_start = range_start
        self.range_end = range_end
        self.algo = algo
        self.endian = endian
        self.file = file
        self.line = line


class BinarySpec:
    """Parsed -binary=<file>[(<section>[,<align>])] directive."""

    __slots__ = ("file_path", "section", "align", "source", "line")

    def __init__(
        self,
        file_path: str,
        section: str | None,
        align: int | None,
        source: str,
        line: int,
    ) -> None:
        self.file_path = file_path
        self.section = section
        self.align = align
        self.source = source
        self.line = line


class RlinkModel:
    """Intermediate representation of parsed CC-RH rlink directives."""

    __slots__ = (
        "regions",
        "placements",
        "rom_mappings",
        "entry",
        "cpu_spec",
        "output_hint",
        "defines",
        "vect_addr",
        "vectn_entries",
        "padding",
        "padding_fill",
        "fsymbols",
        "crc_specs",
        "space_fill",
        "space_ranges",
        "form_raw",
        "image_format",
        "srec_variant",
        "inputs",
        "libraries",
        "binaries",
        "list_map",
        "list_enabled",
        "show_items",
        "diagnostics",
        "_next_group_id",
        "_explicit_regions",
    )

    def __init__(self) -> None:
        self.regions: list[MemoryRegion] = [
            MemoryRegion(name, flags, origin, length)
            for name, flags, origin, length in DEFAULT_U2B_REGIONS
        ]
        self._explicit_regions: set[str] = set()
        self.placements: list[StartPlacement] = []
        self.rom_mappings: list[RomMapping] = []
        self.entry: str = "_start"
        self.cpu_spec: str | None = None
        self.output_hint: str | None = None
        self.defines: list[tuple[str, str, str, int]] = []
        self.vect_addr: int | None = None
        self.vectn_entries: list[tuple[int, int, str, int]] = []
        self.padding: bool = False
        self.padding_fill: int | None = None
        self.fsymbols: list[tuple[str, str, int]] = []
        self.crc_specs: list[CrcSpec] = []
        self.space_fill: int | None = None
        self.space_ranges: list[tuple[int, int]] = []
        self.form_raw: str | None = None
        self.image_format: str | None = None
        self.srec_variant: str | None = None
        self.inputs: list[str] = []
        self.libraries: list[str] = []
        self.binaries: list[BinarySpec] = []
        self.list_map: str | None = None
        self.list_enabled: bool = False
        self.show_items: list[str] = []
        self.diagnostics: list[Diagnostic] = []
        self._next_group_id: int = 0

    def alloc_group_id(self) -> int:
        gid = self._next_group_id
        self._next_group_id += 1
        return gid

    def region_by_name(self, name: str) -> MemoryRegion | None:
        for reg in self.regions:
            if reg.name == name:
                return reg
        return None

    def region_for_address(self, addr: int) -> MemoryRegion | None:
        for reg in self.regions:
            if reg.contains(addr):
                return reg
        return None


def _has_control_chars(text: str) -> bool:
    return any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in text)


def _sanitize_comment_text(text: str, default: str = "") -> str:
    cleaned = re.sub(r"[\x00-\x1f\x7f]+", " ", text)
    while "*/" in cleaned or "/*" in cleaned:
        cleaned = cleaned.replace("*/", "").replace("/*", "")
    return cleaned.strip() or default


def _strip_comment(line: str) -> str:
    """Strip ';' or '#' comments outside single/double quotes."""
    in_single = False
    in_double = False
    out: list[str] = []
    for ch in line:
        if ch == "'" and not in_double:
            in_single = not in_single
            out.append(ch)
        elif ch == '"' and not in_single:
            in_double = not in_double
            out.append(ch)
        elif ch in (";", "#") and not in_single and not in_double:
            break
        else:
            out.append(ch)
    return "".join(out)


def _parse_hex_addr(raw: str) -> int | None:
    m = _HEX_RE.fullmatch(raw.strip())
    if not m:
        return None
    val = int(m.group(1), 16)
    if val < 0 or val >= elf32_util.ELF32_ADDR_LIMIT:
        return None
    return val


def _format_size(size: int) -> str:
    if size >= 1024 * 1024 and size % (1024 * 1024) == 0:
        return f"{size // (1024 * 1024)}M"
    if size >= 1024 and size % 1024 == 0:
        return f"{size // 1024}K"
    return str(size)


def _apply_start_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    if not spec.strip():
        errors.append(
            Diagnostic("error", source, line, "RLINK_EMPTY_START", "-start option requires a section/address list")
        )
        return

    pending_sections: list[tuple[str, int | None]] = []
    for raw_item in spec.split(","):
        item = raw_item.strip()
        if not item:
            errors.append(
                Diagnostic("error", source, line, "RLINK_BAD_START", f"empty entry in -start={spec!r}")
            )
            return
        if "/" in item:
            sec_part, addr_part = item.rsplit("/", 1)
            sec_part = sec_part.strip()
            addr = _parse_hex_addr(addr_part)
            if addr is None:
                errors.append(
                    Diagnostic(
                        "error",
                        source,
                        line,
                        "RLINK_BAD_ADDRESS",
                        f"invalid hex address {addr_part!r} in -start item {item!r}",
                        hint="Use a 32-bit hexadecimal address such as 00000000 or 0xFDE00000.",
                    )
                )
                return
            if sec_part:
                parsed = _parse_section_token(sec_part, source, line, errors)
                if parsed is None:
                    return
                pending_sections.append(parsed)
            if not pending_sections:
                errors.append(
                    Diagnostic(
                        "error",
                        source,
                        line,
                        "RLINK_BAD_START",
                        f"address {addr_part!r} has no preceding section name in -start",
                    )
                )
                return
            group_id = model.alloc_group_id()
            for group_index, (sec_name, align) in enumerate(pending_sections):
                model.placements.append(
                    StartPlacement(
                        sec_name,
                        addr,
                        align,
                        source,
                        line,
                        group_id=group_id,
                        group_index=group_index,
                    )
                )
            pending_sections.clear()
        else:
            parsed = _parse_section_token(item, source, line, errors)
            if parsed is None:
                return
            pending_sections.append(parsed)

    if pending_sections:
        names = ", ".join(name for name, _ in pending_sections)
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_MISSING_ADDRESS",
                f"section(s) {names} in -start missing '/<hex_address>' suffix",
                hint="Terminate each -start group with '/<hex_address>', e.g. RESET,EIINTTBL/00000000.",
            )
        )


def _parse_section_token(
    raw: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> tuple[str, int | None] | None:
    if _has_control_chars(raw):
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_CONTROL_CHAR",
                f"section name {raw!r} contains ASCII control characters",
            )
        )
        return None
    m = _SEC_ALIGN_RE.fullmatch(raw)
    if not m:
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_SECTION",
                f"invalid section name {raw!r} in -start",
            )
        )
        return None
    sec_name = m.group(1)
    align = int(m.group(2)) if m.group(2) is not None else None
    if align is not None and (align == 0 or (align & (align - 1)) != 0):
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_ALIGN",
                f"section alignment {align} for {sec_name!r} must be a power of two",
            )
        )
        return None
    return (sec_name, align)


def _apply_rom_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    if not spec.strip():
        errors.append(
            Diagnostic("error", source, line, "RLINK_EMPTY_ROM", "-rom option requires '<rom_sec>=<ram_sec>'")
        )
        return
    for raw_pair in spec.split(","):
        pair = raw_pair.strip()
        if "=" not in pair:
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_ROM",
                    f"invalid -rom mapping {pair!r} (expected '<rom_section>=<ram_section>')",
                )
            )
            return
        rom_sec, ram_sec = (p.strip() for p in pair.split("=", 1))
        if not rom_sec or not ram_sec or not _IDENT_RE.fullmatch(rom_sec) or not _IDENT_RE.fullmatch(ram_sec):
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_ROM",
                    f"invalid section names in -rom={pair!r}",
                )
            )
            return
        model.rom_mappings.append(RomMapping(rom_sec, ram_sec, source, line))


def _apply_entry_spec(
    model: RlinkModel,
    sym: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    sym = sym.strip()
    if not sym or _has_control_chars(sym) or not _SYM_RE.fullmatch(sym):
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_ENTRY",
                f"invalid entry symbol {sym!r} in -entry",
            )
        )
        return
    model.entry = sym


def _apply_cpu_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    spec = spec.strip()
    if not spec or _has_control_chars(spec):
        errors.append(
            Diagnostic("error", source, line, "RLINK_BAD_CPU", f"invalid -cpu specification {spec!r}")
        )
        return

    model.cpu_spec = spec
    key = spec.lower()
    if key in CPU_PRESETS:
        base_regions, cflash_len, cram_len = CPU_PRESETS[key]
        base_names = {name for name, _, _, _ in base_regions}
        preserved_regions = [
            reg
            for reg in model.regions
            if reg.name not in base_names
            and (reg.name not in _PRESET_REGION_NAMES or reg.name in model._explicit_regions)
        ]
        model.regions = [
            MemoryRegion(name, flags, origin, length)
            for name, flags, origin, length in base_regions
        ]
        for reg in model.regions:
            if reg.name == "CFLASH":
                reg.length = cflash_len
            elif reg.name in ("CLUSTER_RAM", "CLUSTER1_RAM"):
                reg.length = cram_len
        model.regions.extend(preserved_regions)
        return

    # Support CC-RH memory range syntax: -cpu=ROM=00000000-005FFFFF,RAM=FDE00000-FDE0FFFF
    if "=" in spec and "-" in spec:
        for raw_entry in spec.split(","):
            entry = raw_entry.strip()
            if "=" not in entry:
                errors.append(
                    Diagnostic(
                        "error",
                        source,
                        line,
                        "RLINK_BAD_CPU",
                        f"invalid -cpu memory entry {entry!r} (expected '<KIND>=<LO>-<HI>')",
                    )
                )
                return
            kind, span = (p.strip() for p in entry.split("=", 1))
            if "-" not in span:
                errors.append(
                    Diagnostic(
                        "error",
                        source,
                        line,
                        "RLINK_BAD_CPU",
                        f"invalid -cpu memory range {span!r} (expected '<LO>-<HI>')",
                    )
                )
                return
            lo_s, hi_s = (p.strip() for p in span.split("-", 1))
            lo = _parse_hex_addr(lo_s)
            hi = _parse_hex_addr(hi_s)
            if lo is None or hi is None or hi < lo:
                errors.append(
                    Diagnostic(
                        "error",
                        source,
                        line,
                        "RLINK_BAD_CPU",
                        f"invalid address bounds in -cpu range {entry!r}",
                    )
                )
                return
            length = (hi - lo) + 1
            kind_upper = kind.upper()
            if kind_upper in ("ROM", "CFLASH", "PFLASH"):
                reg = model.region_by_name("CFLASH")
                if reg is not None:
                    reg.origin = lo
                    reg.length = length
            elif kind_upper in ("LOCAL_RAM", "LRAM"):
                reg = model.region_by_name("LOCAL_RAM")
                if reg is not None:
                    reg.origin = lo
                    reg.length = length
            elif kind_upper in ("CRAM", "CLUSTER_RAM") or (
                kind_upper == "RAM" and lo in (0xFE000000, 0xFEE00000)
            ):
                reg = model.region_by_name("CLUSTER_RAM")
                if reg is not None:
                    reg.origin = lo
                    reg.length = length
            elif kind_upper == "RAM":
                reg = model.region_by_name("LOCAL_RAM")
                if reg is not None:
                    reg.origin = lo
                    reg.length = length
            elif re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", kind_upper):
                existing = model.region_by_name(kind_upper)
                if existing is not None:
                    existing.origin = lo
                    existing.length = length
                else:
                    model.regions.append(MemoryRegion(kind_upper, "rwx", lo, length))
                model._explicit_regions.add(kind_upper)
            else:
                errors.append(
                    Diagnostic("error", source, line, "RLINK_BAD_CPU", f"invalid region name {kind!r} in -cpu")
                )
                return
        return

    errors.append(
        Diagnostic(
            "error",
            source,
            line,
            "RLINK_UNSUPPORTED_CPU",
            f"unrecognized -cpu specification {spec!r}",
            hint=f"Use a preset ({', '.join(sorted(CPU_PRESETS))}) or memory ranges like ROM=00000000-005FFFFF,RAM=FDE00000-FDE0FFFF.",
        )
    )


def _apply_output_spec(
    model: RlinkModel,
    val: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    val = val.strip()
    if not val or _has_control_chars(val) or "*/" in val or "/*" in val:
        errors.append(
            Diagnostic("error", source, line, "RLINK_BAD_OUTPUT", f"invalid -output path {val!r}")
        )
        return
    model.output_hint = val


def _parse_hex_byte(raw: str) -> int | None:
    val = _parse_hex_addr(raw)
    if val is None or val > 0xFF:
        return None
    return val


def _parse_hex_range(raw: str) -> tuple[int, int] | None:
    """Parse an inclusive CC-RH hex range '<LO>-<HI>' into half-open (lo, hi + 1)."""
    if "-" not in raw:
        return None
    lo_s, hi_s = (p.strip() for p in raw.split("-", 1))
    lo = _parse_hex_addr(lo_s)
    hi = _parse_hex_addr(hi_s)
    if lo is None or hi is None or hi < lo:
        return None
    return (lo, hi + 1)


def _format_range(start: int, end: int) -> str:
    return f"0x{start:08X}..0x{end:08X}"


def _apply_define_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    if not spec.strip():
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_DEFINE",
                "-define requires '<symbol>=<value>'",
                hint="Example: -define=APP_VERSION=0x0100",
            )
        )
        return
    for raw_item in spec.split(","):
        item = raw_item.strip()
        if "=" not in item:
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_DEFINE",
                    f"invalid -define entry {item!r} (expected '<symbol>=<value>')",
                    hint="Example: -define=APP_VERSION=0x0100",
                )
            )
            return
        sym, val = (p.strip() for p in item.split("=", 1))
        if not sym or _has_control_chars(sym) or not _SYM_RE.fullmatch(sym):
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_DEFINE",
                    f"invalid symbol name {sym!r} in -define",
                )
            )
            return
        if not val or _has_control_chars(val) or any(ch in val for ch in (";", "{", "}", "\n", "\r")):
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_DEFINE",
                    f"invalid value {val!r} for -define symbol {sym!r}",
                )
            )
            return
        h_match = _CCRH_HEX_SUFFIX_RE.fullmatch(val)
        if h_match:
            val = f"0x{h_match.group(1)}"
        elif not (
            _DEFINE_HEX_RE.fullmatch(val) or _DEC_RE.fullmatch(val) or _SYM_RE.fullmatch(val)
        ):
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_DEFINE",
                    f"invalid value {val!r} for -define symbol {sym!r}",
                    hint="Use a hex literal (0x1000 / 1000H), decimal integer, or valid symbol name.",
                )
            )
            return
        model.defines.append((sym, val, source, line))


def _apply_vect_spec(
    model: RlinkModel,
    val: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    addr = _parse_hex_addr(val)
    if addr is None:
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_VECT",
                f"invalid hex address {val!r} in -vect",
                hint="Use a 32-bit hexadecimal address such as -vect=00000000 or -vect=0x00000000.",
            )
        )
        return
    model.vect_addr = addr


def _apply_vectn_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    if not spec.strip():
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_VECTN",
                "-vectn requires '<vector_num>=<hex_addr>'",
                hint="Example: -vectn=10=00000200",
            )
        )
        return
    for raw_item in spec.split(","):
        item = raw_item.strip()
        if "=" not in item:
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_VECTN",
                    f"invalid -vectn entry {item!r} (expected '<num>=<hex_addr>')",
                    hint="Example: -vectn=10=00000200",
                )
            )
            return
        num_s, addr_s = (p.strip() for p in item.split("=", 1))
        try:
            num = int(num_s, 16) if num_s.lower().startswith("0x") else int(num_s, 10)
        except ValueError:
            num = -1
        if num < 0 or num > 0xFFFF:
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_VECTN",
                    f"invalid vector number {num_s!r} in -vectn",
                    hint="Use a non-negative integer vector index (e.g. 0..511).",
                )
            )
            return
        addr = _parse_hex_addr(addr_s)
        if addr is None:
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_VECTN",
                    f"invalid hex address {addr_s!r} in -vectn={item!r}",
                    hint="Use a 32-bit hexadecimal address such as 00000200 or 0x00000200.",
                )
            )
            return
        model.vectn_entries.append((num, addr, source, line))


def _apply_padding_spec(
    model: RlinkModel,
    val: str | None,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    model.padding = True
    if val is not None:
        byte_val = _parse_hex_byte(val)
        if byte_val is None:
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_PADDING",
                    f"invalid -padding fill byte {val!r}",
                    hint="Use bare -padding or a single hex byte such as -padding=FF.",
                )
            )
            return
        model.padding_fill = byte_val


def _apply_fsymbol_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    if not spec.strip():
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_FSYMBOL",
                "-fsymbol requires one or more section names",
                hint="Example: -fsymbol=.text,.const",
            )
        )
        return
    for raw_sec in spec.split(","):
        sec = raw_sec.strip()
        if not sec or _has_control_chars(sec) or not _SYM_RE.fullmatch(sec):
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_FSYMBOL",
                    f"invalid section name {sec!r} in -fsymbol",
                )
            )
            return
        model.fsymbols.append((sec, source, line))


def _apply_crc_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    raw = spec.strip()
    if "=" not in raw:
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_CRC",
                f"invalid -crc specification {spec!r} (expected '<addr>=<lo>-<hi>[/<algo>][:<endian>]')",
                hint="Example: -crc=0000FFFC=00000000-0000FFFB/32-MPEG-2:little",
            )
        )
        return
    addr_s, rest = (p.strip() for p in raw.split("=", 1))
    addr = _parse_hex_addr(addr_s)
    if addr is None:
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_CRC",
                f"invalid CRC target address {addr_s!r} in -crc",
                hint="Use a 32-bit hexadecimal address such as 0000FFFC or 0x0000FFFC.",
            )
        )
        return

    algo = "mpeg2"
    endian = "little"
    range_part = rest
    if "/" in rest:
        range_part, opt_part = (p.strip() for p in rest.split("/", 1))
        algo_token = opt_part
        endian_token: str | None = None
        if ":" in opt_part:
            algo_token, endian_token = (p.strip() for p in opt_part.split(":", 1))
        elif "," in opt_part:
            algo_token, endian_token = (p.strip() for p in opt_part.split(",", 1))

        if algo_token:
            mapped_algo = CCRH_CRC_ALGO_MAP.get(algo_token.lower())
            if mapped_algo is None:
                errors.append(
                    Diagnostic(
                        "error",
                        source,
                        line,
                        "RLINK_UNSUPPORTED_CRC_ALGO",
                        f"unsupported CRC algorithm {algo_token!r} in -crc",
                        hint="Supported CRC-32 algorithms: ieee (32-ethernet), autosar-p4, castagnoli (crc32c), mpeg2 (32-mpeg-2), bzip2.",
                    )
                )
                return
            algo = mapped_algo
        if endian_token is not None:
            mapped_endian = CCRH_CRC_ENDIAN_MAP.get(endian_token.lower())
            if mapped_endian is None:
                errors.append(
                    Diagnostic(
                        "error",
                        source,
                        line,
                        "RLINK_BAD_CRC",
                        f"invalid CRC endianness {endian_token!r} in -crc",
                        hint="Use 'little' (le) or 'big' (be).",
                    )
                )
                return
            endian = mapped_endian
    elif ":" in rest:
        range_part, endian_token = (p.strip() for p in rest.split(":", 1))
        mapped_endian = CCRH_CRC_ENDIAN_MAP.get(endian_token.lower())
        if mapped_endian is None:
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_CRC",
                    f"invalid CRC endianness {endian_token!r} in -crc",
                    hint="Use 'little' (le) or 'big' (be).",
                )
            )
            return
        endian = mapped_endian

    parsed_range = _parse_hex_range(range_part)
    if parsed_range is None:
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_CRC",
                f"invalid CRC address range {range_part!r} in -crc",
                hint="Use an inclusive 32-bit hex range '<LO>-<HI>' with LO <= HI, e.g. 00000000-0000FFFB.",
            )
        )
        return

    range_start, range_end = parsed_range
    if addr + 4 > elf32_util.ELF32_ADDR_LIMIT:
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_CRC",
                f"CRC target address 0x{addr:08X} overflows 32-bit address space",
            )
        )
        return
    if addr < range_end and (addr + 4) > range_start:
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_CRC",
                f"CRC target 0x{addr:08X}..0x{addr + 4:08X} overlaps CRC range {_format_range(range_start, range_end)}",
                hint="Place the 4-byte CRC checksum outside the covered CRC address range.",
            )
        )
        return

    for prev in model.crc_specs:
        if addr < (prev.addr + 4) and (addr + 4) > prev.addr:
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_OVERLAPPING_CRC_TARGET",
                    (
                        f"CRC target 0x{addr:08X}..0x{addr + 4:08X} overlaps earlier CRC target "
                        f"0x{prev.addr:08X}..0x{prev.addr + 4:08X} ({prev.file}:{prev.line})"
                    ),
                    hint="Assign distinct non-overlapping 4-byte target addresses for each -crc directive.",
                )
            )
            return
        if addr < prev.range_end and (addr + 4) > prev.range_start:
            model.diagnostics.append(
                Diagnostic(
                    "warning",
                    source,
                    line,
                    "RLINK_CRC_ORDER_HAZARD",
                    (
                        f"CRC target 0x{addr:08X}..0x{addr + 4:08X} lies inside earlier CRC range "
                        f"{_format_range(prev.range_start, prev.range_end)} ({prev.file}:{prev.line}); "
                        "patching this CRC will modify bytes covered by the earlier CRC"
                    ),
                    hint=(
                        "Place this -crc directive before the outer -crc so the outer CRC hashes "
                        "the final patched checksum, or adjust the covered ranges."
                    ),
                )
            )

    model.crc_specs.append(CrcSpec(addr, range_start, range_end, algo, endian, source, line))


def _apply_space_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    raw = spec.strip()
    if not raw:
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_SPACE",
                "-space requires a hex fill byte",
                hint="Example: -space=FF or -space=FF=00000000-0000FFFF",
            )
        )
        return
    if "=" in raw:
        byte_s, ranges_s = (p.strip() for p in raw.split("=", 1))
    else:
        byte_s, ranges_s = raw, None

    if byte_s.lower() == "random":
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_SPACE",
                "non-deterministic -space=RANDOM is not supported",
                hint="Specify a deterministic hex fill byte such as -space=FF.",
            )
        )
        return

    fill_byte = _parse_hex_byte(byte_s)
    if fill_byte is None:
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_SPACE",
                f"invalid fill byte {byte_s!r} in -space",
                hint="Use a single hex byte 00..FF (or 0x00..0xFF), e.g. -space=FF=00000000-0000FFFF.",
            )
        )
        return

    parsed_ranges: list[tuple[int, int]] = []
    if ranges_s is not None:
        if not ranges_s:
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_SPACE",
                    f"empty address range in -space={spec!r}",
                    hint="Example: -space=FF=00000000-0000FFFF",
                )
            )
            return
        for raw_rng in ranges_s.split(","):
            rng_s = raw_rng.strip()
            parsed = _parse_hex_range(rng_s)
            if parsed is None:
                errors.append(
                    Diagnostic(
                        "error",
                        source,
                        line,
                        "RLINK_BAD_SPACE",
                        f"invalid hex range {rng_s!r} in -space",
                        hint="Use an inclusive 32-bit hex range '<LO>-<HI>' with LO <= HI, e.g. 00000000-0000FFFF.",
                    )
                )
                return
            parsed_ranges.append(parsed)

    model.space_fill = fill_byte
    model.space_ranges.extend(parsed_ranges)


def _apply_form_spec(
    model: RlinkModel,
    val: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    raw = val.strip()
    if not raw or _has_control_chars(raw):
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_FORM",
                f"invalid -form specification {val!r}",
                hint="Supported forms: stype (srec), hex (ihex), binary (bin), absolute, relocate, object, library.",
            )
        )
        return
    parts = [p.strip() for p in raw.split(",") if p.strip()]
    primary = parts[0].lower()
    if primary not in CCRH_FORM_IMAGE_MAP:
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_FORM",
                f"unsupported -form value {raw!r}",
                hint="Supported forms: stype (srec), hex (ihex), binary (bin), absolute, relocate, object, library.",
            )
        )
        return
    model.form_raw = raw
    model.image_format = CCRH_FORM_IMAGE_MAP[primary]
    if len(parts) > 1:
        sub = parts[1].lower()
        if sub in CCRH_SREC_VARIANT_MAP:
            model.srec_variant = CCRH_SREC_VARIANT_MAP[sub]
        else:
            errors.append(
                Diagnostic(
                    "error",
                    source,
                    line,
                    "RLINK_BAD_FORM",
                    f"unsupported -form sub-option {parts[1]!r}",
                    hint="Use s19, s28, or s37 for S-Record variants.",
                )
            )


def _apply_s9_spec(
    model: RlinkModel,
    val: str | None,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    if val is None:
        model.srec_variant = "s19"
        return
    mapped = CCRH_SREC_VARIANT_MAP.get(val.strip().lower())
    if mapped is None:
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_S9",
                f"invalid -s9 variant {val!r}",
                hint="Use bare -s9 (for s19) or specify s19, s28, or s37.",
            )
        )
        return
    model.srec_variant = mapped


def _apply_input_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    if not spec.strip():
        errors.append(
            Diagnostic("error", source, line, "RLINK_BAD_INPUT", "-input requires one or more file paths")
        )
        return
    for raw_item in spec.split(","):
        item = raw_item.strip()
        if not item or _has_control_chars(item) or "*/" in item or "/*" in item:
            errors.append(
                Diagnostic("error", source, line, "RLINK_BAD_INPUT", f"invalid -input path {item!r}")
            )
            return
        model.inputs.append(item)


def _apply_library_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    if not spec.strip():
        errors.append(
            Diagnostic("error", source, line, "RLINK_BAD_LIBRARY", "-library requires one or more library paths")
        )
        return
    for raw_item in spec.split(","):
        item = raw_item.strip()
        if not item or _has_control_chars(item) or "*/" in item or "/*" in item:
            errors.append(
                Diagnostic("error", source, line, "RLINK_BAD_LIBRARY", f"invalid -library path {item!r}")
            )
            return
        model.libraries.append(item)


def _apply_binary_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    if not spec.strip():
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_BINARY",
                "-binary requires a file path (and optional section)",
                hint="Example: -binary=cal.bin(.cal_data,4)",
            )
        )
        return
    if _has_control_chars(spec):
        errors.append(
            Diagnostic("error", source, line, "RLINK_BAD_BINARY", f"invalid -binary specification {spec!r}")
        )
        return
    m = _BINARY_SPEC_RE.fullmatch(spec.strip())
    if not m or not m.group(1).strip():
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_BINARY",
                f"invalid -binary specification {spec!r}",
                hint="Example: -binary=cal.bin(.cal_data,4) or -binary=cal.bin",
            )
        )
        return
    file_path = m.group(1).strip()
    if "*/" in file_path or "/*" in file_path:
        errors.append(
            Diagnostic("error", source, line, "RLINK_BAD_BINARY", f"invalid -binary path {file_path!r}")
        )
        return
    section = m.group(2).strip() if m.group(2) is not None else None
    align = int(m.group(3)) if m.group(3) is not None else None
    if section is not None and not _IDENT_RE.fullmatch(section):
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_BINARY",
                f"invalid section name {section!r} in -binary",
            )
        )
        return
    if align is not None and (align == 0 or (align & (align - 1)) != 0):
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_BINARY",
                f"invalid alignment {align} in -binary (must be a power of two)",
            )
        )
        return
    model.binaries.append(BinarySpec(file_path, section, align, source, line))


def _apply_list_spec(
    model: RlinkModel,
    val: str | None,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    model.list_enabled = True
    if val is not None:
        cleaned = val.strip()
        if not cleaned or _has_control_chars(cleaned) or "*/" in cleaned or "/*" in cleaned:
            errors.append(
                Diagnostic("error", source, line, "RLINK_BAD_LIST", f"invalid -list path {val!r}")
            )
            return
        model.list_map = cleaned


def _apply_show_spec(
    model: RlinkModel,
    spec: str,
    source: str,
    line: int,
    errors: list[Diagnostic],
) -> None:
    if not spec.strip():
        errors.append(
            Diagnostic(
                "error",
                source,
                line,
                "RLINK_BAD_SHOW",
                "-show requires one or more report items",
                hint="Example: -show=symbol,reference,total_size",
            )
        )
        return
    for raw_item in spec.split(","):
        item = raw_item.strip()
        if not item or _has_control_chars(item) or not _SHOW_ITEM_RE.fullmatch(item):
            errors.append(
                Diagnostic("error", source, line, "RLINK_BAD_SHOW", f"invalid -show item {item!r}")
            )
            return
        model.show_items.append(item)


def _handle_option_token(
    model: RlinkModel,
    opt_name: str,
    opt_val: str | None,
    source: str,
    line: int,
    allow_unsupported: bool,
    errors: list[Diagnostic],
) -> None:
    key = opt_name.lower()
    if key == "-start":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-start requires a value"))
            return
        _apply_start_spec(model, opt_val, source, line, errors)
    elif key == "-rom":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-rom requires a value"))
            return
        _apply_rom_spec(model, opt_val, source, line, errors)
    elif key == "-entry":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-entry requires a symbol"))
            return
        _apply_entry_spec(model, opt_val, source, line, errors)
    elif key == "-cpu":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-cpu requires a value"))
            return
        _apply_cpu_spec(model, opt_val, source, line, errors)
    elif key == "-output":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-output requires a path"))
            return
        _apply_output_spec(model, opt_val, source, line, errors)
    elif key == "-define":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-define requires '<sym>=<val>'"))
            return
        _apply_define_spec(model, opt_val, source, line, errors)
    elif key == "-vect":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-vect requires a hex address"))
            return
        _apply_vect_spec(model, opt_val, source, line, errors)
    elif key == "-vectn":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-vectn requires '<num>=<addr>'"))
            return
        _apply_vectn_spec(model, opt_val, source, line, errors)
    elif key == "-padding":
        _apply_padding_spec(model, opt_val, source, line, errors)
    elif key == "-fsymbol":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-fsymbol requires a section name"))
            return
        _apply_fsymbol_spec(model, opt_val, source, line, errors)
    elif key == "-crc":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-crc requires a CRC specification"))
            return
        _apply_crc_spec(model, opt_val, source, line, errors)
    elif key == "-space":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-space requires a fill byte"))
            return
        _apply_space_spec(model, opt_val, source, line, errors)
    elif key == "-form":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-form requires an output format"))
            return
        _apply_form_spec(model, opt_val, source, line, errors)
    elif key == "-s9":
        _apply_s9_spec(model, opt_val, source, line, errors)
    elif key == "-input":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-input requires a file path"))
            return
        _apply_input_spec(model, opt_val, source, line, errors)
    elif key == "-library":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-library requires a library path"))
            return
        _apply_library_spec(model, opt_val, source, line, errors)
    elif key == "-binary":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-binary requires a file path"))
            return
        _apply_binary_spec(model, opt_val, source, line, errors)
    elif key == "-list":
        _apply_list_spec(model, opt_val, source, line, errors)
    elif key == "-show":
        if opt_val is None:
            errors.append(Diagnostic("error", source, line, "RLINK_MISSING_VALUE", "-show requires report item(s)"))
            return
        _apply_show_spec(model, opt_val, source, line, errors)
    else:
        severity = "warning" if allow_unsupported else "error"
        diag = Diagnostic(
            severity,
            source,
            line,
            "RLINK_UNSUPPORTED_DIRECTIVE",
            f"unsupported rlink directive {opt_name!r}",
            hint=_SUPPORTED_DIRECTIVES_HINT,
        )
        if allow_unsupported:
            model.diagnostics.append(diag)
        else:
            errors.append(diag)


def parse_rlink_sub(
    text: str,
    *,
    source_name: str = "<input>",
    allow_unsupported: bool = False,
    model: RlinkModel | None = None,
) -> RlinkModel:
    """Parse a Renesas CC-RH rlink .sub command file into an RlinkModel."""
    if model is None:
        model = RlinkModel()
    errors: list[Diagnostic] = []

    raw_lines = text.splitlines()
    logical_lines: list[tuple[int, str]] = []
    idx = 0
    while idx < len(raw_lines):
        start_line = idx + 1
        chunk = _strip_comment(raw_lines[idx]).strip()
        while chunk.endswith("\\") and (idx + 1) < len(raw_lines):
            idx += 1
            chunk = chunk[:-1].rstrip() + " " + _strip_comment(raw_lines[idx]).strip()
        if chunk:
            logical_lines.append((start_line, chunk))
        idx += 1

    for line_no, line_text in logical_lines:
        try:
            tokens = shlex.split(line_text)
        except ValueError as exc:
            errors.append(
                Diagnostic("error", source_name, line_no, "RLINK_SYNTAX", f"malformed quoting: {exc}")
            )
            continue

        t_idx = 0
        while t_idx < len(tokens):
            tok = tokens[t_idx]
            if not tok.startswith("-"):
                severity = "warning" if allow_unsupported else "error"
                diag = Diagnostic(
                    severity,
                    source_name,
                    line_no,
                    "RLINK_UNSUPPORTED_DIRECTIVE",
                    f"unsupported positional token {tok!r} in rlink subcommand file",
                    hint=_SUPPORTED_DIRECTIVES_HINT,
                )
                if allow_unsupported:
                    model.diagnostics.append(diag)
                else:
                    errors.append(diag)
                t_idx += 1
                continue

            if "=" in tok:
                opt_name, opt_val = tok.split("=", 1)
                _handle_option_token(
                    model, opt_name, opt_val, source_name, line_no, allow_unsupported, errors
                )
                t_idx += 1
            else:
                opt_name = tok
                key = opt_name.lower()
                if key in _VALUE_OPTIONS and (t_idx + 1) < len(tokens):
                    opt_val = tokens[t_idx + 1]
                    _handle_option_token(
                        model, opt_name, opt_val, source_name, line_no, allow_unsupported, errors
                    )
                    t_idx += 2
                elif key == "-list" and (t_idx + 1) < len(tokens) and not tokens[t_idx + 1].startswith("-"):
                    opt_val = tokens[t_idx + 1]
                    _handle_option_token(
                        model, opt_name, opt_val, source_name, line_no, allow_unsupported, errors
                    )
                    t_idx += 2
                else:
                    _handle_option_token(
                        model, opt_name, None, source_name, line_no, allow_unsupported, errors
                    )
                    t_idx += 1

    if errors:
        raise RlinkParseError(errors)
    return model


def _role_for_section(sec_name: str) -> str | None:
    return CCRH_SECTION_ROLE.get(sec_name.lower())


class _RomItem:
    """Single ROM output section entry (standard ROM role or custom ROM section)."""

    __slots__ = ("kind", "name", "placement")

    def __init__(self, kind: str, name: str, placement: StartPlacement | None) -> None:
        self.kind = kind  # "role" or "custom"
        self.name = name  # canonical ROM role name or custom section key
        self.placement = placement


class _RomGroup:
    """Anchored -start group targeting a read-only MEMORY region."""

    __slots__ = ("group_id", "address", "region_name", "items", "head_placement")

    def __init__(
        self,
        group_id: int,
        address: int,
        region_name: str,
        head_placement: StartPlacement,
    ) -> None:
        self.group_id = group_id
        self.address = address
        self.region_name = region_name
        self.items: list[_RomItem] = []
        self.head_placement = head_placement


class _RamItem:
    """Single output section entry (standard RAM role or custom RAM section)."""

    __slots__ = ("kind", "name", "placement")

    def __init__(self, kind: str, name: str, placement: StartPlacement | None) -> None:
        self.kind = kind  # "role" or "custom"
        self.name = name  # canonical RAM role name or custom section key
        self.placement = placement


class _RamGroup:
    """Anchored -start group targeting a writable MEMORY region."""

    __slots__ = ("group_id", "address", "region_name", "items", "head_placement")

    def __init__(
        self,
        group_id: int,
        address: int,
        region_name: str,
        head_placement: StartPlacement,
    ) -> None:
        self.group_id = group_id
        self.address = address
        self.region_name = region_name
        self.items: list[_RamItem] = []
        self.head_placement = head_placement


def _validate_writable_region(
    model: RlinkModel,
    pl: StartPlacement,
    errors: list[Diagnostic],
) -> MemoryRegion | None:
    """Validate that a RAM placement address lies inside a writable MEMORY region."""
    reg = model.region_for_address(pl.address)
    writable_names = ", ".join(r.name for r in model.regions if "w" in r.flags)
    if reg is None:
        errors.append(
            Diagnostic(
                "error",
                pl.file,
                pl.line,
                "RLINK_UNMAPPED_RAM_ADDRESS",
                f"RAM section {pl.section!r} address 0x{pl.address:08X} does not fall within any MEMORY region",
                hint=(
                    f"Place {pl.section!r} inside a writable MEMORY region ({writable_names}) "
                    "or declare the region via -cpu=<NAME>=<LO>-<HI>."
                ),
            )
        )
        return None
    if "w" not in reg.flags:
        errors.append(
            Diagnostic(
                "error",
                pl.file,
                pl.line,
                "RLINK_READONLY_RAM_REGION",
                f"RAM section {pl.section!r} address 0x{pl.address:08X} targets read-only region {reg.name!r} ({reg.flags})",
                hint=(
                    f"Move {pl.section!r} to a writable MEMORY region ({writable_names}), "
                    f"or map a ROM copy source with -rom={pl.section}=<ram_section>."
                ),
            )
        )
        return None
    return reg


def _validate_rom_source_region(
    model: RlinkModel,
    pl: StartPlacement,
    errors: list[Diagnostic],
) -> MemoryRegion | None:
    """Validate that a -rom source placement address lies inside a read-only MEMORY region."""
    reg = model.region_for_address(pl.address)
    ro_names = ", ".join(r.name for r in model.regions if "w" not in r.flags)
    if reg is None:
        errors.append(
            Diagnostic(
                "error",
                pl.file,
                pl.line,
                "RLINK_INVALID_ROM_SOURCE_REGION",
                f"-rom source section {pl.section!r} address 0x{pl.address:08X} does not fall within any MEMORY region",
                hint=(
                    f"Place {pl.section!r} inside a read-only MEMORY region ({ro_names}) "
                    "or declare the region via -cpu=<NAME>=<LO>-<HI>."
                ),
            )
        )
        return None
    if "w" in reg.flags:
        errors.append(
            Diagnostic(
                "error",
                pl.file,
                pl.line,
                "RLINK_INVALID_ROM_SOURCE_REGION",
                f"-rom source section {pl.section!r} address 0x{pl.address:08X} targets writable region {reg.name!r} ({reg.flags})",
                hint=f"Move -rom source {pl.section!r} to a read-only MEMORY region ({ro_names}).",
            )
        )
        return None
    return reg


def _emit_ram_role_section(
    role: str,
    region_name: str,
    vma_addr: int | str | None,
    align: int,
    fsym_starts: list[str] | None = None,
    fsym_ends: list[str] | None = None,
    lma_expr: str | None = None,
    reset_lma_region: bool = False,
) -> list[str]:
    starts = fsym_starts or []
    ends = fsym_ends or []
    addr_expr = (
        f" 0x{vma_addr:08X}"
        if isinstance(vma_addr, int)
        else (f" {vma_addr}" if isinstance(vma_addr, str) else "")
    )
    at_clause = f" AT({lma_expr})" if lma_expr is not None else ""
    noload_tail = f"> {region_name} AT > {region_name}" if reset_lma_region else f"> {region_name}"
    if role == "tdata":
        return [
            f"  .tdata{addr_expr} (NOLOAD) : ALIGN({align})",
            "  {",
            *starts,
            "    __TDATA_BEGIN = .;",
            "    *(.tdata .tdata.*)",
            "    . = ALIGN(4);",
            "    __TDATA_END = .;",
            *ends,
            f"  }} {noload_tail}",
            "",
        ]
    if role == "data":
        region_tail = f"> {region_name}" if lma_expr is not None else f"> {region_name} AT > CFLASH"
        return [
            f"  .data{addr_expr} :{at_clause} ALIGN({align})",
            "  {",
            *starts,
            "    __DATA_BEGIN = .;",
            "    *(.data .data.* .data.R)",
            "    *(.sdata .sdata.* .sdata.R)",
            "    . = ALIGN(4);",
            "    __DATA_END = .;",
            *ends,
            f"  }} {region_tail}",
            "  __DATA_LMA = LOADADDR(.data);",
            "",
        ]
    if role == "bss":
        return [
            f"  .bss{addr_expr} (NOLOAD) : ALIGN({align})",
            "  {",
            *starts,
            "    __BSS_BEGIN = .;",
            "    *(.bss .bss.*)",
            "    *(.sbss .sbss.*)",
            "    *(COMMON)",
            "    . = ALIGN(4);",
            "    __BSS_END = .;",
            *ends,
            f"  }} {noload_tail}",
            "",
        ]
    if role == "stack":
        return [
            f"  .stack{addr_expr} (NOLOAD) : ALIGN({align})",
            "  {",
            *starts,
            "    __STACK_END = .;",
            "    PROVIDE(___STACK_END = .);",
            "    . += __STACK_SIZE;",
            "    . = ALIGN(8);",
            "    __STACK_BEGIN = .;",
            "    PROVIDE(___STACK_BEGIN = .);",
            *ends,
            f"  }} {noload_tail}",
            "",
        ]
    if role == "shared_data":
        region_tail = f"> {region_name}" if lma_expr is not None else f"> {region_name} AT > CFLASH"
        return [
            f"  .shared_data{addr_expr} :{at_clause} ALIGN({align})",
            "  {",
            *starts,
            "    __SHARED_DATA_BEGIN = .;",
            "    *(.shared_data .shared_data.*)",
            "    . = ALIGN(4);",
            "    __SHARED_DATA_END = .;",
            *ends,
            f"  }} {region_tail}",
            "  __SHARED_DATA_LMA = LOADADDR(.shared_data);",
            "",
        ]
    if role == "shared_bss":
        return [
            f"  .shared_bss{addr_expr} (NOLOAD) : ALIGN({align})",
            "  {",
            *starts,
            "    __SHARED_BSS_BEGIN = .;",
            "    *(.shared_bss .shared_bss.*)",
            "    . = ALIGN(4);",
            "    __SHARED_BSS_END = .;",
            *ends,
            f"  }} {noload_tail}",
            "",
        ]
    if role == "heap":
        return [
            f"  .heap{addr_expr} (NOLOAD) : ALIGN({align})",
            "  {",
            *starts,
            "    __HEAP_BEGIN = .;",
            "    PROVIDE(___HEAP_BEGIN = .);",
            "    . += __HEAP_SIZE;",
            "    . = ALIGN(8);",
            "    __HEAP_END = .;",
            "    PROVIDE(___HEAP_END = .);",
            *ends,
            f"  }} {noload_tail}",
            "",
        ]
    raise ValueError(f"unknown RAM role: {role!r}")


def _custom_output_section_name(section: str) -> str:
    out_name = section.rstrip("*")
    if not out_name.startswith("."):
        out_name = f".{out_name}"
    return out_name


def _emit_custom_section(
    pl: StartPlacement,
    region: MemoryRegion | None,
    vma_addr: int | None,
    rom_ram_targets: dict[str, str],
    rom_sources: dict[str, str],
    custom_fsymbols: dict[str, list[str]] | None = None,
    pad_fill_lines: list[str] | None = None,
    pad_align_lines: list[str] | None = None,
    lma_expr: str | None = None,
    reset_lma_region: bool = False,
) -> list[str]:
    sec_key = pl.section.lower()
    out_name = _custom_output_section_name(pl.section)
    align = pl.align if pl.align is not None else 4
    addr_expr = f" 0x{vma_addr:08X}" if vma_addr is not None else ""
    is_rom_mapped = sec_key in rom_ram_targets
    if is_rom_mapped:
        keep_lines = [
            f"    KEEP(*({rom_ram_targets[sec_key]}))",
            f"    KEEP(*({pl.section}))",
        ]
    elif sec_key in rom_sources:
        keep_lines = [
            f"    KEEP(*({pl.section}))",
            f"    KEEP(*({rom_sources[sec_key]}))",
        ]
    else:
        keep_lines = [f"    KEEP(*({pl.section}))"]

    fsym_names = (custom_fsymbols or {}).get(sec_key, [])
    start_syms = [f"    PROVIDE(__s.{_fsymbol_stem(s)} = .);" for s in fsym_names]
    end_syms = [f"    PROVIDE(__e.{_fsymbol_stem(s)} = .);" for s in fsym_names]
    is_flash = region is not None and "w" not in region.flags
    fill_lines = (pad_fill_lines or []) if is_flash else []
    align_lines = (pad_align_lines or []) if is_flash else []

    if region is not None and is_rom_mapped:
        if lma_expr is not None:
            return [
                f"  {out_name}{addr_expr} : AT({lma_expr}) ALIGN({align})",
                "  {",
                *start_syms,
                *keep_lines,
                *end_syms,
                f"  }} > {region.name}",
                "",
            ]
        return [
            f"  {out_name}{addr_expr} : ALIGN({align})",
            "  {",
            *start_syms,
            *keep_lines,
            *end_syms,
            f"  }} > {region.name} AT > CFLASH",
            "",
        ]
    if region is not None:
        plain_tail = f"> {region.name} AT > {region.name}" if reset_lma_region else f"> {region.name}"
        return [
            f"  {out_name}{addr_expr} : ALIGN({align})",
            "  {",
            *fill_lines,
            *start_syms,
            *keep_lines,
            *align_lines,
            *end_syms,
            f"  }} {plain_tail}",
            "",
        ]
    return [
        f"  {out_name}{addr_expr} : ALIGN({align})",
        "  {",
        *start_syms,
        *keep_lines,
        *end_syms,
        "  }",
        "",
    ]


def _is_golden_default_ram_layout(
    region: MemoryRegion,
    anchored_groups: list[_RamGroup],
) -> bool:
    """Return True when a region uses the legacy single-origin standard RAM layout."""
    if not anchored_groups:
        return True
    if len(anchored_groups) != 1:
        return False
    grp = anchored_groups[0]
    if grp.address != region.origin or len(grp.items) <= 1:
        return False
    prev_order = -1
    for item in grp.items:
        if item.kind != "role" or RAM_ROLE_DEFAULT_REGION.get(item.name) != region.name:
            return False
        order = RAM_ROLE_ORDER[item.name]
        if order < prev_order:
            return False
        prev_order = order
    return True
def _library_to_lld_flag(lib: str) -> str:
    if "/" not in lib and "\\" not in lib and lib.startswith("lib") and lib.endswith(".a") and len(lib) > 5:
        return f"-l{lib[3:-2]}"
    return f"-l:{lib}"


def _resolved_map_file(model: RlinkModel) -> str | None:
    if model.list_map:
        return model.list_map
    if model.list_enabled:
        if model.output_hint:
            stem = os.path.splitext(model.output_hint)[0]
            return f"{stem}.map"
        return "output.map"
    return None


def _lld_recommended_flags(model: RlinkModel) -> list[str]:
    flags: list[str] = []
    for inp in model.inputs:
        flags.append(inp)
    for lib in model.libraries:
        flags.append(_library_to_lld_flag(lib))
    for bspec in model.binaries:
        flags.extend(["--format=binary", bspec.file_path, "--format=default"])
    map_file = _resolved_map_file(model)
    if map_file is not None:
        flags.append(f"-Map={map_file}")
    cref_triggers = {"reference", "xreference", "symbol", "all"}
    if any(item.lower() in cref_triggers for item in model.show_items):
        flags.append("--cref")
    return flags


def emit_manifest(model: RlinkModel, source_name: str = "<rlink>") -> dict[str, object]:
    """Emit a structured JSON-serializable manifest for rustauto-image and LLD."""
    srec_variant = model.srec_variant
    if srec_variant is None and model.image_format == "srec":
        srec_variant = "s37"

    crc_obj: dict[str, str] | None = None
    crcs_list: list[dict[str, str]] | None = None
    if len(model.crc_specs) == 1:
        c = model.crc_specs[0]
        crc_obj = {
            "range": _format_range(c.range_start, c.range_end),
            "addr": f"0x{c.addr:08X}",
            "algo": c.algo,
            "endian": c.endian,
        }
    elif len(model.crc_specs) >= 2:
        crcs_list = [
            {
                "range": _format_range(c.range_start, c.range_end),
                "addr": f"0x{c.addr:08X}",
                "algo": c.algo,
                "endian": c.endian,
            }
            for c in model.crc_specs
        ]

    image_section: dict[str, object] = {
        "format": model.image_format,
        "form_raw": model.form_raw,
        "srec_variant": srec_variant,
        "fill_byte": f"0x{model.space_fill:02X}" if model.space_fill is not None else None,
        "gap_fills": [_format_range(lo, hi) for lo, hi in model.space_ranges],
        "crc": crc_obj,
    }
    if crcs_list is not None:
        image_section["crcs"] = crcs_list

    return {
        "schema_version": 1,
        "source": source_name,
        "output": model.output_hint,
        "image": image_section,
        "lld": {
            "inputs": list(model.inputs),
            "libraries": list(model.libraries),
            "binaries": [
                {
                    "file": b.file_path,
                    "section": b.section,
                    "align": b.align,
                }
                for b in model.binaries
            ],
            "map_file": _resolved_map_file(model),
            "show": list(model.show_items),
            "flags": _lld_recommended_flags(model),
        },
    }


def _fsymbol_stem(sec_name: str) -> str:
    stem = sec_name.lstrip(".")
    return stem if stem else sec_name


ROM_CFLASH_ROLES: tuple[str, ...] = ("vectortable", "eiint_table", "text", "rodata")


def _parse_size_define(
    defines: list[tuple[str, str, str, int]],
    sym: str,
    default: int,
) -> int:
    """Resolve a numeric size define (e.g. __STACK_SIZE) if present, else default."""
    for name, val, _, _ in reversed(defines):
        if name != sym:
            continue
        raw = val.strip()
        mult = 1
        if raw.endswith(("K", "k")):
            mult = 1024
            raw = raw[:-1]
        elif raw.endswith(("M", "m")):
            mult = 1024 * 1024
            raw = raw[:-1]
        try:
            parsed = int(raw, 0) * mult
        except ValueError:
            return default
        return parsed if parsed >= 0 else default
    return default


def _select_ram_floating_slot(
    reg: MemoryRegion,
    reg_groups: list[_RamGroup],
    min_floating_size: int,
) -> int:
    """Choose the best gap slot (0..len(reg_groups)) for floating RAM roles."""
    reg_end = reg.origin + reg.length
    gaps: list[tuple[int, int]] = []  # (slot_idx, gap_bytes)
    gaps.append((0, max(0, reg_groups[0].address - reg.origin)))
    for idx in range(1, len(reg_groups)):
        gaps.append((idx, max(0, reg_groups[idx].address - reg_groups[idx - 1].address)))
    gaps.append((len(reg_groups), max(0, reg_end - reg_groups[-1].address)))

    fitting = [(slot, size) for slot, size in gaps if size >= min_floating_size and size > 0]
    candidates = fitting if fitting else gaps
    # Prefer the largest gap; on exact ties prefer slot 0 (no leading anchor consuming space),
    # otherwise prefer the later slot.
    best_slot, _ = max(candidates, key=lambda item: (item[1], 1 if item[0] == 0 else 0, item[0]))
    return best_slot


def _emit_rom_role_section(
    role: str,
    vma_addr: int | str | None,
    align: int,
    model: RlinkModel,
    fsym_starts: list[str],
    fsym_ends: list[str],
    pad_fill_lines: list[str],
    pad_align_lines: list[str],
    region_name: str = "CFLASH",
    reset_lma_region: bool = False,
) -> list[str]:
    addr_expr = (
        f" 0x{vma_addr:08X}"
        if isinstance(vma_addr, int)
        else (f" {vma_addr}" if isinstance(vma_addr, str) else "")
    )
    region_tail = f"> {region_name} AT > {region_name}" if reset_lma_region else f"> {region_name}"
    if role == "vectortable":
        vt_extra: list[str] = []
        if model.vect_addr is not None:
            vt_extra.append(f"    PROVIDE(__VECT_ADDR = 0x{model.vect_addr:08X});")
            vt_extra.append("    KEEP(*(.vect .vect.*))")
        return [
            f"  .vectortable{addr_expr} : ALIGN({align})",
            "  {",
            *pad_fill_lines,
            *fsym_starts,
            "    KEEP(*(.vectortable RESET RESET.*))",
            *vt_extra,
            *pad_align_lines,
            *fsym_ends,
            f"  }} {region_tail}",
            "",
        ]
    if role == "eiint_table":
        vectn_lines: list[str] = []
        for vec_num, vec_addr, _, _ in model.vectn_entries:
            vectn_lines.append(f"    PROVIDE(__VECT_{vec_num} = 0x{vec_addr:08X});")
            vectn_lines.append(f"    KEEP(*(.vect.{vec_num} .eiint_table.{vec_num}))")
        return [
            f"  .eiint_table{addr_expr} : ALIGN({align})",
            "  {",
            *pad_fill_lines,
            *fsym_starts,
            "    __EIINT_TABLE = .;",
            "    KEEP(*(.eiint_table .eiint_table.* EIINTTBL EIINTTBL.*))",
            *vectn_lines,
            *pad_align_lines,
            *fsym_ends,
            f"  }} {region_tail}",
            "",
        ]
    if role == "text":
        return [
            f"  .text{addr_expr} : ALIGN({align})",
            "  {",
            *pad_fill_lines,
            *fsym_starts,
            "    KEEP(*(.text._start))",
            "    *(.text .text.* .textf .textf.*)",
            *pad_align_lines,
            *fsym_ends,
            f"  }} {region_tail}",
            "",
        ]
    if role == "rodata":
        return [
            f"  .rodata{addr_expr} : ALIGN({align})",
            "  {",
            *pad_fill_lines,
            *fsym_starts,
            "    *(.rodata .rodata.* .const .const.* .constf .constf.*)",
            *pad_align_lines,
            *fsym_ends,
            f"  }} {region_tail}",
            "",
        ]
    raise ValueError(f"unknown ROM role: {role!r}")


def emit_gnu_ld(model: RlinkModel, source_name: str = "<rlink>") -> str:
    """Emit an LLD-compatible GNU linker script (.ld) from an RlinkModel."""
    # Determine explicit alignments by canonical role and plan ROM/RAM placements
    role_align: dict[str, int] = {}

    rom_ram_targets: dict[str, str] = {}
    rom_sources: dict[str, str] = {}
    for mapping in model.rom_mappings:
        rom_ram_targets[mapping.ram_section.lower()] = mapping.rom_section
        rom_sources[mapping.rom_section.lower()] = mapping.ram_section

    custom_ram_target_keys = {
        pl.section.lower()
        for pl in model.placements
        if _role_for_section(pl.section) is None and pl.section.lower() in rom_ram_targets
    }

    errors: list[Diagnostic] = []
    rom_groups_by_id: dict[int, _RomGroup] = {}
    placed_rom_roles: dict[str, tuple[int, StartPlacement]] = {}
    placed_custom_rom: dict[str, tuple[int, StartPlacement]] = {}
    rom_source_placements: dict[str, StartPlacement] = {}
    placements_by_group: dict[int, list[StartPlacement]] = {}

    ram_groups_by_id: dict[int, _RamGroup] = {}
    placed_ram_roles: dict[str, tuple[int, StartPlacement]] = {}
    placed_custom_ram: dict[str, tuple[int, StartPlacement]] = {}

    for pl in model.placements:
        placements_by_group.setdefault(pl.group_id, []).append(pl)
        role = _role_for_section(pl.section)
        sec_key = pl.section.lower()
        if role is not None:
            if pl.align is not None and role not in role_align:
                role_align[role] = pl.align
            if role in RAM_ROLE_DEFAULT_REGION:
                # A section on the LHS of -rom=<rom>=<ram> is a ROM LMA source, not a RAM VMA.
                if sec_key in rom_sources:
                    if _validate_rom_source_region(model, pl, errors) is not None:
                        rom_source_placements.setdefault(sec_key, pl)
                    continue
                reg = _validate_writable_region(model, pl, errors)
                if reg is None:
                    continue
                if role in placed_ram_roles:
                    prev_gid, prev_pl = placed_ram_roles[role]
                    if prev_gid == pl.group_id:
                        continue
                    if prev_pl.address != pl.address:
                        errors.append(
                            Diagnostic(
                                "error",
                                pl.file,
                                pl.line,
                                "RLINK_CONFLICTING_RAM_ROLE",
                                (
                                    f"RAM section {pl.section!r} (role '.{role}') placed at 0x{pl.address:08X} "
                                    f"conflicts with earlier placement {prev_pl.section!r} at 0x{prev_pl.address:08X}"
                                ),
                                hint=f"Place all sections for role '.{role}' in the same -start group.",
                            )
                        )
                    continue
                placed_ram_roles[role] = (pl.group_id, pl)
                grp = ram_groups_by_id.get(pl.group_id)
                if grp is None:
                    grp = _RamGroup(pl.group_id, pl.address, reg.name, pl)
                    ram_groups_by_id[pl.group_id] = grp
                grp.items.append(_RamItem("role", role, pl))
            elif role in ROM_CFLASH_ROLES:
                if role in placed_rom_roles:
                    continue
                placed_rom_roles[role] = (pl.group_id, pl)
                reg = model.region_for_address(pl.address)
                reg_name = reg.name if (reg is not None and "w" not in reg.flags) else "CFLASH"
                rgrp = rom_groups_by_id.get(pl.group_id)
                if rgrp is None:
                    rgrp = _RomGroup(pl.group_id, pl.address, reg_name, pl)
                    rom_groups_by_id[pl.group_id] = rgrp
                rgrp.items.append(_RomItem("role", role, pl))
        else:
            if sec_key in rom_sources and rom_sources[sec_key].lower() in custom_ram_target_keys:
                if _validate_rom_source_region(model, pl, errors) is not None:
                    rom_source_placements.setdefault(sec_key, pl)
                continue
            if sec_key in rom_ram_targets:
                reg = _validate_writable_region(model, pl, errors)
                if reg is None:
                    continue
            else:
                reg = model.region_for_address(pl.address)
                if reg is None:
                    _validate_writable_region(model, pl, errors)
                    continue
                if "w" not in reg.flags:
                    if sec_key not in placed_custom_rom:
                        placed_custom_rom[sec_key] = (pl.group_id, pl)
                        rgrp = rom_groups_by_id.get(pl.group_id)
                        if rgrp is None:
                            rgrp = _RomGroup(pl.group_id, pl.address, reg.name, pl)
                            rom_groups_by_id[pl.group_id] = rgrp
                        rgrp.items.append(_RomItem("custom", sec_key, pl))
                    continue

            if sec_key in placed_custom_ram:
                prev_gid, prev_pl = placed_custom_ram[sec_key]
                if prev_gid == pl.group_id:
                    continue
                if prev_pl.address != pl.address:
                    errors.append(
                        Diagnostic(
                            "error",
                            pl.file,
                            pl.line,
                            "RLINK_CONFLICTING_RAM_SECTION",
                            (
                                f"custom RAM section {pl.section!r} placed at 0x{pl.address:08X} "
                                f"conflicts with earlier placement at 0x{prev_pl.address:08X}"
                            ),
                            hint=f"Specify a single -start address for custom section {pl.section!r}.",
                        )
                    )
                continue
            placed_custom_ram[sec_key] = (pl.group_id, pl)
            grp = ram_groups_by_id.get(pl.group_id)
            if grp is None:
                grp = _RamGroup(pl.group_id, pl.address, reg.name, pl)
                ram_groups_by_id[pl.group_id] = grp
            grp.items.append(_RamItem("custom", sec_key, pl))

    # Reject distinct -start groups anchored at the same RAM address
    seen_anchor_addr: dict[int, _RamGroup] = {}
    for grp in ram_groups_by_id.values():
        prev_grp = seen_anchor_addr.get(grp.address)
        if prev_grp is not None:
            errors.append(
                Diagnostic(
                    "error",
                    grp.head_placement.file,
                    grp.head_placement.line,
                    "RLINK_DUPLICATE_RAM_ADDRESS",
                    (
                        f"RAM -start group starting with {grp.head_placement.section!r} anchors at "
                        f"0x{grp.address:08X}, which duplicates group starting with "
                        f"{prev_grp.head_placement.section!r}"
                    ),
                    hint=(
                        "Combine sequential sections into a single comma-separated -start group "
                        f"(e.g. {prev_grp.head_placement.section},{grp.head_placement.section}/"
                        f"{grp.address:08X}) or assign distinct non-overlapping addresses."
                    ),
                )
            )
        else:
            seen_anchor_addr[grp.address] = grp

    if errors:
        raise RlinkParseError(errors)

    # Resolve explicit ROM LMA expressions for -rom=<rom>=<ram> targets
    def _ram_output_name_for_rom_source(src_key: str) -> str | None:
        ram_sec = rom_sources.get(src_key)
        if ram_sec is None:
            return None
        ram_role = _role_for_section(ram_sec)
        if ram_role in RAM_ROLE_DEFAULT_REGION:
            return f".{ram_role}"
        if ram_sec.lower() in placed_custom_ram:
            return _custom_output_section_name(placed_custom_ram[ram_sec.lower()][1].section)
        return None

    rom_role_lma: dict[str, str] = {}
    custom_ram_lma: dict[str, str] = {}
    ram_lma_deps: dict[str, tuple[str, StartPlacement]] = {}
    rom_group_last_follower: dict[int, str] = {}
    for grp_pls in placements_by_group.values():
        grp_pls.sort(key=lambda p: p.group_index)
        if not grp_pls:
            continue
        prev_out_sec: str | None = None
        prev_is_standard_cflash_role = False
        prev_is_ram_section = False
        for idx, pl in enumerate(grp_pls):
            skey = pl.section.lower()
            if skey in rom_source_placements:
                out_sec = _ram_output_name_for_rom_source(skey)
                if out_sec is None:
                    prev_out_sec = None
                    prev_is_standard_cflash_role = False
                    prev_is_ram_section = False
                    continue
                ram_sec = rom_sources[skey]
                ram_role = _role_for_section(ram_sec)
                align = pl.align if pl.align is not None else 4
                dep_ram_sec: str | None = None
                if idx == 0:
                    lma_expr = f"0x{pl.address:08X}"
                elif prev_is_standard_cflash_role and ram_role in RAM_ROLE_DEFAULT_REGION:
                    # Preserve golden/standard CFLASH follower semantics (AT > CFLASH).
                    prev_out_sec = None
                    prev_is_standard_cflash_role = False
                    prev_is_ram_section = False
                    continue
                elif prev_out_sec is not None:
                    lma_expr = f"ALIGN(LOADADDR({prev_out_sec}) + SIZEOF({prev_out_sec}), {align})"
                    if prev_is_ram_section:
                        dep_ram_sec = prev_out_sec
                        if pl.group_id in rom_group_last_follower:
                            rom_group_last_follower[pl.group_id] = out_sec
                    else:
                        rom_group_last_follower[pl.group_id] = out_sec
                else:
                    continue
                if ram_role in RAM_ROLE_DEFAULT_REGION:
                    rom_role_lma.setdefault(ram_role, lma_expr)
                else:
                    custom_ram_lma.setdefault(ram_sec.lower(), lma_expr)
                if dep_ram_sec is not None:
                    ram_lma_deps.setdefault(out_sec, (dep_ram_sec, pl))
                prev_out_sec = out_sec
                prev_is_standard_cflash_role = False
                prev_is_ram_section = True
            else:
                role = _role_for_section(pl.section)
                if role in ROM_CFLASH_ROLES:
                    prev_out_sec = f".{role}"
                    grp_reg = model.region_for_address(pl.address)
                    prev_is_standard_cflash_role = grp_reg is None or grp_reg.name == "CFLASH"
                    prev_is_ram_section = False
                    rom_group_last_follower.pop(pl.group_id, None)
                elif skey in placed_custom_rom:
                    prev_out_sec = _custom_output_section_name(placed_custom_rom[skey][1].section)
                    prev_is_standard_cflash_role = False
                    prev_is_ram_section = False
                    rom_group_last_follower.pop(pl.group_id, None)
                else:
                    prev_out_sec = None
                    prev_is_standard_cflash_role = False
                    prev_is_ram_section = False

    # Group -fsymbol entries by canonical role or custom section key
    role_fsymbols: dict[str, list[str]] = {}
    custom_fsymbols: dict[str, list[str]] = {}
    unmatched_fsymbols: list[str] = []
    seen_unmatched: set[str] = set()
    custom_sec_keys = set(placed_custom_ram.keys()) | set(placed_custom_rom.keys())
    for sec_name, _, _ in model.fsymbols:
        role = _role_for_section(sec_name)
        if role is not None:
            role_fsymbols.setdefault(role, []).append(sec_name)
        elif sec_name.lower() in custom_sec_keys:
            custom_fsymbols.setdefault(sec_name.lower(), []).append(sec_name)
        elif sec_name.lower() not in seen_unmatched:
            seen_unmatched.add(sec_name.lower())
            unmatched_fsymbols.append(sec_name)

    def _fsym_starts(role: str) -> list[str]:
        return [f"    PROVIDE(__s.{_fsymbol_stem(sec)} = .);" for sec in role_fsymbols.get(role, ())]

    def _fsym_ends(role: str) -> list[str]:
        return [f"    PROVIDE(__e.{_fsymbol_stem(sec)} = .);" for sec in role_fsymbols.get(role, ())]

    pad_fill = (
        model.padding_fill
        if model.padding_fill is not None
        else (model.space_fill if model.space_fill is not None else 0x00)
    )

    def _pad_fill_lines() -> list[str]:
        if not model.padding:
            return []
        return [f"    FILL(0x{pad_fill:02X});"]

    def _pad_align_lines(align: int) -> list[str]:
        if not model.padding:
            return []
        return [f"    . = ALIGN({align});"]

    def _align_val(role: str, default_align: int) -> int:
        return role_align.get(role, default_align)

    rom_role_default_align: dict[str, int] = {
        "vectortable": 512,
        "eiint_table": 512,
        "text": 4,
        "rodata": 4,
    }

    ram_role_default_align: dict[str, int] = {
        "tdata": 4,
        "data": 4,
        "bss": 4,
        "stack": 8,
        "shared_data": 4,
        "shared_bss": 4,
        "heap": 8,
    }

    safe_source = _sanitize_comment_text(source_name, "<rlink>")
    lines: list[str] = [
        f"/* Auto-generated by scripts/rlink-to-ld.py from {safe_source} */",
        "/* LLD-compatible RH850/U2x linker script following bsp/rh850-u2x/memory.x conventions. */",
    ]
    if model.cpu_spec:
        safe_cpu = _sanitize_comment_text(model.cpu_spec)
        if safe_cpu:
            lines.append(f"/* Source CC-RH -cpu: {safe_cpu} */")
    if model.output_hint:
        safe_output = _sanitize_comment_text(model.output_hint)
        if safe_output:
            lines.append(f"/* Source CC-RH -output: {safe_output} */")
    if model.rom_mappings:
        pairs = ", ".join(f"{m.rom_section}={m.ram_section}" for m in model.rom_mappings)
        safe_pairs = _sanitize_comment_text(pairs)
        if safe_pairs:
            lines.append(f"/* Source CC-RH -rom: {safe_pairs} */")
    if model.inputs:
        safe_inputs = _sanitize_comment_text(", ".join(model.inputs))
        if safe_inputs:
            lines.append(f"/* Source CC-RH -input: {safe_inputs} */")
    if model.libraries:
        lib_flags = " ".join(_library_to_lld_flag(lib) for lib in model.libraries)
        safe_libs = _sanitize_comment_text(", ".join(model.libraries))
        safe_lib_flags = _sanitize_comment_text(lib_flags)
        if safe_libs:
            lines.append(f"/* Source CC-RH -library: {safe_libs} (LLD: {safe_lib_flags}) */")
    if model.binaries:
        bin_desc = ", ".join(
            f"{b.file_path}({b.section})" if b.section else b.file_path for b in model.binaries
        )
        bin_flags = " ".join(f"--format=binary {b.file_path} --format=default" for b in model.binaries)
        safe_bin_desc = _sanitize_comment_text(bin_desc)
        safe_bin_flags = _sanitize_comment_text(bin_flags)
        if safe_bin_desc:
            lines.append(f"/* Source CC-RH -binary: {safe_bin_desc} (LLD: {safe_bin_flags}) */")
    map_file = _resolved_map_file(model)
    if map_file is not None:
        safe_map = _sanitize_comment_text(map_file)
        if safe_map:
            lines.append(f"/* Source CC-RH -list: {safe_map} (LLD: -Map={safe_map}) */")
    if model.show_items:
        cref_note = (
            " (LLD: --cref)"
            if any(it.lower() in {"reference", "xreference", "symbol", "all"} for it in model.show_items)
            else ""
        )
        safe_show = _sanitize_comment_text(", ".join(model.show_items))
        if safe_show:
            lines.append(f"/* Source CC-RH -show: {safe_show}{cref_note} */")

    lines.append("")
    lines.append("MEMORY")
    lines.append("{")
    for reg in model.regions:
        lines.append(
            f"  {reg.name:<12} ({reg.flags:<3}) : ORIGIN = 0x{reg.origin:08X}, LENGTH = {_format_size(reg.length)}"
        )
    lines.append("}")
    lines.append("")
    lines.append(f"ENTRY({model.entry})")
    lines.append("")
    lines.append("PROVIDE(__STACK_SIZE = 16K);")
    lines.append("PROVIDE(__HEAP_SIZE  = 64K);")
    lines.append("__LRAM_BEGIN = ORIGIN(LOCAL_RAM);")
    lines.append("__LRAM_END   = ORIGIN(LOCAL_RAM) + LENGTH(LOCAL_RAM);")
    lines.append("__CRAM_BEGIN = ORIGIN(CLUSTER_RAM);")
    lines.append("__CRAM_END   = ORIGIN(CLUSTER_RAM) + LENGTH(CLUSTER_RAM);")
    lines.append("")
    lines.append("/* Renesas CC-RH cstart.asm register base symbols:")
    lines.append(" *   r4 (__gp): Small Data Area global pointer")
    lines.append(" *   r5 (__tp): Text / read-only constant base pointer")
    lines.append(" *   r30 (__ep): Element pointer for short-offset tiny data (.tdata) */")
    lines.append("PROVIDE(__gp = ORIGIN(LOCAL_RAM) + 0x8000);")
    lines.append("PROVIDE(__tp = ORIGIN(CFLASH));")
    lines.append("PROVIDE(__ep = ORIGIN(LOCAL_RAM));")
    if model.defines:
        lines.append("")
        lines.append("/* User-defined symbols from CC-RH -define */")
        for sym, val, _, _ in model.defines:
            lines.append(f"PROVIDE({sym} = {val});")
    lines.append("")
    lines.append("SECTIONS")
    lines.append("{")

    # .opbt
    if model.region_by_name("OPBT_AREA") is not None:
        lines.extend(
            [
                f"  .opbt : ALIGN({_align_val('opbt', 4)})",
                "  {",
                *_fsym_starts("opbt"),
                "    KEEP(*(.opbt .option_bytes OPBT))",
                *_fsym_ends("opbt"),
                "  } > OPBT_AREA",
                "",
            ]
        )

    # Unified ROM group planner: partition ROM groups by read-only region and sort by anchor address
    rom_groups_by_region: dict[str, list[_RomGroup]] = {}
    for rgrp in rom_groups_by_id.values():
        rgrp.items.sort(key=lambda it: it.placement.group_index if it.placement is not None else 0)
        rom_groups_by_region.setdefault(rgrp.region_name, []).append(rgrp)
    for r_groups in rom_groups_by_region.values():
        r_groups.sort(key=lambda g: (g.address, g.group_id))

    cflash_reg = model.region_by_name("CFLASH")
    cflash_groups = rom_groups_by_region.get("CFLASH", [])
    emitted_rom_roles: set[str] = set()

    def _emit_rom_role(
        role: str,
        vma: int | str | None,
        region_name: str = "CFLASH",
        reset_lma_region: bool = False,
    ) -> None:
        align = _align_val(role, rom_role_default_align[role])
        lines.extend(
            _emit_rom_role_section(
                role,
                vma,
                align,
                model,
                _fsym_starts(role),
                _fsym_ends(role),
                _pad_fill_lines(),
                _pad_align_lines(align),
                region_name=region_name,
                reset_lma_region=reset_lma_region,
            )
        )
        emitted_rom_roles.add(role)

    def _emit_cpp_runtime_tables(
        first_vma: str | None = None,
        reset_lma_region: bool = False,
    ) -> list[str]:
        init_addr = f" {first_vma}" if first_vma is not None else ""
        init_tail = "> CFLASH AT > CFLASH" if reset_lma_region else "> CFLASH"
        return [
            f"  .init_array{init_addr} : ALIGN(4)",
            "  {",
            "    PROVIDE_HIDDEN(__init_array_start = .);",
            "    PROVIDE_HIDDEN(___init_array_start = .);",
            "    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*) SORT_BY_INIT_PRIORITY(.ctors.*)))",
            "    KEEP(*(.init_array .ctors))",
            "    PROVIDE_HIDDEN(__init_array_end = .);",
            "    PROVIDE_HIDDEN(___init_array_end = .);",
            f"  }} {init_tail}",
            "",
            "  .fini_array : ALIGN(4)",
            "  {",
            "    PROVIDE_HIDDEN(__fini_array_start = .);",
            "    PROVIDE_HIDDEN(___fini_array_start = .);",
            "    KEEP(*(SORT_BY_INIT_PRIORITY(.fini_array.*) SORT_BY_INIT_PRIORITY(.dtors.*)))",
            "    KEEP(*(.fini_array .dtors))",
            "    PROVIDE_HIDDEN(__fini_array_end = .);",
            "    PROVIDE_HIDDEN(___fini_array_end = .);",
            "  } > CFLASH",
            "",
            "  .gcc_except_table : ALIGN(4)",
            "  {",
            "    KEEP(*(.gcc_except_table .gcc_except_table.*))",
            "  } > CFLASH",
            "",
            "  .eh_frame_hdr : ALIGN(4)",
            "  {",
            "    PROVIDE_HIDDEN(__eh_frame_hdr_start = .);",
            "    PROVIDE_HIDDEN(___eh_frame_hdr_start = .);",
            "    KEEP(*(.eh_frame_hdr))",
            "    PROVIDE_HIDDEN(__eh_frame_hdr_end = .);",
            "    PROVIDE_HIDDEN(___eh_frame_hdr_end = .);",
            "  } > CFLASH",
            "",
            "  .eh_frame : ALIGN(4)",
            "  {",
            "    PROVIDE_HIDDEN(__eh_frame_start = .);",
            "    PROVIDE_HIDDEN(___eh_frame_start = .);",
            "    KEEP(*(.eh_frame .eh_frame.*))",
            "    LONG(0);",
            "    PROVIDE_HIDDEN(__eh_frame_end = .);",
            "    PROVIDE_HIDDEN(___eh_frame_end = .);",
            "  } > CFLASH",
            "",
        ]

    last_cflash_rom_follower: str | None = (
        rom_group_last_follower.get(cflash_groups[-1].group_id) if cflash_groups else None
    )
    last_cflash_has_rom_follower = last_cflash_rom_follower is not None
    cpp_tables_emitted = False

    # Emit default .vectortable (and floating .eiint_table if space permits) before higher CFLASH groups
    vt_default_addr = 0x00000000
    first_cflash_addr = cflash_groups[0].address if cflash_groups else (
        cflash_reg.origin + cflash_reg.length if cflash_reg is not None else 0xFFFFFFFF
    )
    if (
        "vectortable" not in placed_rom_roles
        and model.vect_addr is not None
        and cflash_reg is not None
        and cflash_reg.contains(model.vect_addr)
        and model.vect_addr < first_cflash_addr
    ):
        vt_default_addr = model.vect_addr

    prev_cflash_anchor: int | None = None
    if "vectortable" not in placed_rom_roles and (not cflash_groups or vt_default_addr < cflash_groups[0].address):
        _emit_rom_role("vectortable", vt_default_addr)
        prev_cflash_anchor = vt_default_addr
        if "eiint_table" not in placed_rom_roles and (
            not cflash_groups or cflash_groups[0].address >= vt_default_addr + 512
        ):
            _emit_rom_role("eiint_table", None)

    # Emit anchored CFLASH groups in ascending address order; only group heads get explicit addresses
    for grp_idx, rgrp in enumerate(cflash_groups):
        next_grp_addr = cflash_groups[grp_idx + 1].address if (grp_idx + 1) < len(cflash_groups) else None
        for item_idx, item in enumerate(rgrp.items):
            vma = rgrp.address if (item_idx == 0 and rgrp.address != prev_cflash_anchor) else None
            if item_idx == 0:
                prev_cflash_anchor = rgrp.address
            if item.kind == "role":
                _emit_rom_role(item.name, vma)
            else:
                assert item.placement is not None
                align = item.placement.align if item.placement.align is not None else 4
                lines.extend(
                    _emit_custom_section(
                        item.placement,
                        cflash_reg,
                        vma,
                        rom_ram_targets,
                        rom_sources,
                        custom_fsymbols,
                        _pad_fill_lines(),
                        _pad_align_lines(align),
                    )
                )
        if (
            "vectortable" in emitted_rom_roles
            and "eiint_table" not in placed_rom_roles
            and "eiint_table" not in emitted_rom_roles
            and (next_grp_addr is None or next_grp_addr >= rgrp.address + 512)
        ):
            _emit_rom_role("eiint_table", None)
        # If the final CFLASH group has a trailing -rom follower (e.g. .my_hdr,.cal/00010000),
        # emit floating .rodata and C++ runtime tables right after .text/.rodata so .eh_frame
        # does not collide with the follower's AT(LOADADDR(.my_hdr) + SIZEOF(.my_hdr)) LMA.
        if (
            last_cflash_has_rom_follower
            and not cpp_tables_emitted
            and grp_idx + 1 < len(cflash_groups)
            and "text" in emitted_rom_roles
            and not any(
                it.kind == "role" and it.name in {"text", "rodata"}
                for later_grp in cflash_groups[grp_idx + 1 :]
                for it in later_grp.items
            )
        ):
            if "rodata" not in placed_rom_roles and "rodata" not in emitted_rom_roles:
                _emit_rom_role("rodata", None)
            lines.extend(_emit_cpp_runtime_tables())
            cpp_tables_emitted = True

    remaining_cflash_roles = [
        role for role in ROM_CFLASH_ROLES if role not in placed_rom_roles and role not in emitted_rom_roles
    ]
    # When the final CFLASH group ends with a -rom follower (whose explicit AT(...) does not
    # advance CFLASH's LMA cursor), defer remaining floating CFLASH roles and C++ runtime tables
    # until after RAM sections so we can anchor them past the trailing follower / chained LMAs.
    defer_cflash_tail = last_cflash_rom_follower is not None and (
        not cpp_tables_emitted or bool(remaining_cflash_roles)
    )
    if not defer_cflash_tail:
        # Emit any remaining floating standard CFLASH roles (excluding roles placed in other ROM regions)
        for role in remaining_cflash_roles:
            _emit_rom_role(role, None)
        remaining_cflash_roles = []

        # C++/runtime unwind & constructor tables (matching bsp/rh850-u2x/memory.x)
        if not cpp_tables_emitted:
            lines.extend(_emit_cpp_runtime_tables())
            cpp_tables_emitted = True

    # Non-CFLASH read-only sections (e.g. OPBT_AREA or custom -cpu ROM regions), emitted before
    # RAM sections so any RAM section chaining LOADADDR() off a custom ROM predecessor is backward.
    for reg in model.regions:
        if "w" in reg.flags or reg.name == "CFLASH":
            continue
        prev_ro_anchor: int | None = None
        for rgrp in rom_groups_by_region.get(reg.name, []):
            for item_idx, item in enumerate(rgrp.items):
                vma = rgrp.address if (item_idx == 0 and rgrp.address != prev_ro_anchor) else None
                if item_idx == 0:
                    prev_ro_anchor = rgrp.address
                if item.kind == "role":
                    _emit_rom_role(item.name, vma, region_name=reg.name)
                else:
                    assert item.placement is not None
                    align = item.placement.align if item.placement.align is not None else 4
                    lines.extend(
                        _emit_custom_section(
                            item.placement,
                            reg,
                            vma,
                            rom_ram_targets,
                            rom_sources,
                            custom_fsymbols,
                            _pad_fill_lines(),
                            _pad_align_lines(align),
                        )
                    )

    # Partition RAM anchored groups and floating standard roles by resolved writable MEMORY region
    anchored_by_region: dict[str, list[_RamGroup]] = {}
    for grp in ram_groups_by_id.values():
        anchored_by_region.setdefault(grp.region_name, []).append(grp)
    for groups in anchored_by_region.values():
        groups.sort(key=lambda g: (g.address, g.group_id))

    floating_by_region: dict[str, list[str]] = {}
    for role in RAM_ROLES:
        if role not in placed_ram_roles:
            floating_by_region.setdefault(RAM_ROLE_DEFAULT_REGION[role], []).append(role)

    stack_size_est = _parse_size_define(model.defines, "__STACK_SIZE", 16 * 1024)
    heap_size_est = _parse_size_define(model.defines, "__HEAP_SIZE", 64 * 1024)

    # Build RAM emission units across writable regions and topologically order them when
    # sequential -rom followers depend on another RAM section's LOADADDR()/SIZEOF().
    # Each entry in a unit is:
    #   ("role", role_name, vma_addr, lma_expr)
    #   ("custom", placement, vma_addr, lma_expr)
    #   ("assert", next_anchor, last_sec)
    # Each unit is (reg_idx, unit_seq, reg, sec_names, entries, is_slot0, has_unplaced_cflash_lma).
    ram_units: list[tuple[int, int, MemoryRegion, list[str], list[tuple[Any, ...]], bool, bool]] = []
    unit_deps: dict[int, set[int]] = {}
    unit_of_sec: dict[str, tuple[int, int]] = {}

    def _build_floating_entries(
        reg_floating: list[str],
        next_anchor: int | None,
    ) -> tuple[list[str], list[tuple[Any, ...]]]:
        sec_names: list[str] = []
        entries: list[tuple[Any, ...]] = []
        for role in reg_floating:
            sec_names.append(f".{role}")
            entries.append(("role", role, None, rom_role_lma.get(role)))
        if next_anchor is not None and reg_floating:
            entries.append(("assert", next_anchor, f".{reg_floating[-1]}"))
        return sec_names, entries

    def _entry_uses_unplaced_cflash_lma(entry: tuple[Any, ...]) -> bool:
        kind = entry[0]
        if kind == "role":
            _, role_name, _, lma_expr = entry
            return role_name in {"data", "shared_data"} and lma_expr is None
        if kind == "custom":
            _, pl, _, lma_expr = entry
            return pl.section.lower() in rom_ram_targets and lma_expr is None
        return False

    def _register_ram_unit(
        reg_idx: int,
        unit_seq: int,
        reg: MemoryRegion,
        sec_names: list[str],
        entries: list[tuple[Any, ...]],
        is_slot0: bool = False,
    ) -> int:
        uid = len(ram_units)
        has_unplaced_cflash = any(_entry_uses_unplaced_cflash_lma(e) for e in entries)
        ram_units.append((reg_idx, unit_seq, reg, sec_names, entries, is_slot0, has_unplaced_cflash))
        unit_deps[uid] = set()
        for pos, sname in enumerate(sec_names):
            unit_of_sec[sname] = (uid, pos)
        return uid

    for reg_idx, reg in enumerate(model.regions):
        if "w" not in reg.flags:
            continue
        reg_groups = anchored_by_region.get(reg.name, [])
        reg_floating = floating_by_region.get(reg.name, [])
        if not reg_groups and not reg_floating:
            continue
        if _is_golden_default_ram_layout(reg, reg_groups):
            reg_roles = [
                role
                for role in RAM_ROLES
                if (role in placed_ram_roles and ram_groups_by_id[placed_ram_roles[role][0]].region_name == reg.name)
                or (role not in placed_ram_roles and RAM_ROLE_DEFAULT_REGION[role] == reg.name)
            ]
            sec_names: list[str] = []
            entries: list[tuple[Any, ...]] = []
            for role in reg_roles:
                sec_names.append(f".{role}")
                entries.append(("role", role, None, rom_role_lma.get(role)))
            _register_ram_unit(reg_idx, 0, reg, sec_names, entries)
        else:
            # _is_golden_default_ram_layout returns True whenever reg_groups is empty,
            # so reg_groups is guaranteed non-empty here.
            float_slot: int | None = None
            if reg_floating:
                min_size = (stack_size_est if "stack" in reg_floating else 0) + (
                    heap_size_est if "heap" in reg_floating else 0
                )
                float_slot = _select_ram_floating_slot(reg, reg_groups, min_size)

            unit_seq = 0
            slot0_uid: int | None = None
            if float_slot == 0:
                f_secs, f_entries = _build_floating_entries(reg_floating, reg_groups[0].address)
                slot0_uid = _register_ram_unit(reg_idx, unit_seq, reg, f_secs, f_entries, is_slot0=True)
                unit_seq += 1

            for grp_idx, grp in enumerate(reg_groups):
                g_secs: list[str] = []
                g_entries: list[tuple[Any, ...]] = []
                for item_idx, item in enumerate(grp.items):
                    vma = grp.address if item_idx == 0 else None
                    if item.kind == "role":
                        g_secs.append(f".{item.name}")
                        g_entries.append(("role", item.name, vma, rom_role_lma.get(item.name)))
                    else:
                        assert item.placement is not None
                        g_secs.append(_custom_output_section_name(item.placement.section))
                        g_entries.append(("custom", item.placement, vma, custom_ram_lma.get(item.name)))
                if float_slot == grp_idx + 1:
                    next_anchor = reg_groups[grp_idx + 1].address if (grp_idx + 1) < len(reg_groups) else None
                    f_secs, f_entries = _build_floating_entries(reg_floating, next_anchor)
                    g_secs.extend(f_secs)
                    g_entries.extend(f_entries)
                gid = _register_ram_unit(reg_idx, unit_seq, reg, g_secs, g_entries)
                unit_seq += 1
                if slot0_uid is not None:
                    # Slot-0 floating sections must be emitted before any anchored group in this region.
                    unit_deps[gid].add(slot0_uid)

    # Wire sequential -rom LMA dependencies and reject impossible intra-unit/cyclic orderings.
    lma_order_errors: list[Diagnostic] = []
    for cur_sec, (dep_sec, pl) in ram_lma_deps.items():
        cur_loc = unit_of_sec.get(cur_sec)
        dep_loc = unit_of_sec.get(dep_sec)
        if cur_loc is None or dep_loc is None:
            continue
        cur_uid, cur_pos = cur_loc
        dep_uid, dep_pos = dep_loc
        if cur_uid == dep_uid:
            if dep_pos >= cur_pos:
                lma_order_errors.append(
                    Diagnostic(
                        "error",
                        pl.file,
                        pl.line,
                        "RLINK_FORWARD_ROM_LMA",
                        (
                            f"sequential -rom follower {cur_sec!r} depends on LOADADDR({dep_sec}), "
                            f"but {cur_sec!r} precedes {dep_sec!r} in the same RAM placement group"
                        ),
                        hint=(
                            f"Order {dep_sec!r} before {cur_sec!r} in the RAM -start group, "
                            "or give each -rom source its own explicit ROM -start address."
                        ),
                    )
                )
        else:
            unit_deps[cur_uid].add(dep_uid)

    if lma_order_errors:
        raise RlinkParseError(lma_order_errors)

    # When CFLASH tail is deferred (no early flush before the trailing -rom follower), ensure
    # unplaced AT > CFLASH RAM units are emitted after last_cflash_rom_follower so their LMAs
    # can chain cleanly off LOADADDR(last_cflash_rom_follower) without forward references.
    explicit_slot0_uids: set[int] = set()
    if defer_cflash_tail and not cpp_tables_emitted and last_cflash_rom_follower is not None:
        follower_loc = unit_of_sec.get(last_cflash_rom_follower)
        if follower_loc is not None:
            follower_uid = follower_loc[0]

            def _depends_on(src_uid: int, target_uid: int) -> bool:
                seen: set[int] = set()
                stack = list(unit_deps[src_uid])
                while stack:
                    cur = stack.pop()
                    if cur == target_uid:
                        return True
                    if cur not in seen:
                        seen.add(cur)
                        stack.extend(unit_deps[cur])
                return False

            for uid, (_, _, reg, _, _, is_slot0, has_unplaced_cflash) in enumerate(ram_units):
                if not has_unplaced_cflash or uid == follower_uid:
                    continue
                if is_slot0 and _depends_on(follower_uid, uid):
                    # Slot-0 floating sections in this region can be emitted after follower_uid
                    # by chaining explicit VMAs from reg.origin instead of relying on region cursor.
                    for other_uid, (_, _, other_reg, _, _, _, _) in enumerate(ram_units):
                        if other_reg.name == reg.name:
                            unit_deps[other_uid].discard(uid)
                    explicit_slot0_uids.add(uid)
                    unit_deps[uid].add(follower_uid)
                elif not _depends_on(follower_uid, uid):
                    unit_deps[uid].add(follower_uid)

    # Kahn's topological sort with min-heap keyed by original (reg_idx, unit_seq)
    # so unconstrained layouts emit in exact legacy region/address order.
    dependents: dict[int, list[int]] = {uid: [] for uid in range(len(ram_units))}
    in_degree: dict[int, int] = {}
    for uid, deps in unit_deps.items():
        in_degree[uid] = len(deps)
        for dep in deps:
            dependents[dep].append(uid)

    ready: list[tuple[int, int, int]] = []
    for uid, (reg_idx, unit_seq, _, _, _, _, _) in enumerate(ram_units):
        if in_degree[uid] == 0:
            heapq.heappush(ready, (reg_idx, unit_seq, uid))

    ordered_uids: list[int] = []
    while ready:
        _, _, uid = heapq.heappop(ready)
        ordered_uids.append(uid)
        for nxt in dependents[uid]:
            in_degree[nxt] -= 1
            if in_degree[nxt] == 0:
                nxt_reg_idx, nxt_seq, _, _, _, _, _ = ram_units[nxt]
                heapq.heappush(ready, (nxt_reg_idx, nxt_seq, nxt))

    if len(ordered_uids) != len(ram_units):
        unscheduled = set(range(len(ram_units))) - set(ordered_uids)
        cycle_diag: list[Diagnostic] = []
        for cur_sec, (dep_sec, pl) in ram_lma_deps.items():
            cur_loc = unit_of_sec.get(cur_sec)
            if cur_loc is not None and cur_loc[0] in unscheduled:
                cycle_diag.append(
                    Diagnostic(
                        "error",
                        pl.file,
                        pl.line,
                        "RLINK_FORWARD_ROM_LMA",
                        (
                            f"cyclic -rom LMA ordering involving {cur_sec!r} (LOADADDR({dep_sec})) "
                            "prevents emission without a forward LOADADDR() reference"
                        ),
                        hint="Assign explicit ROM -start addresses to break the -rom LMA dependency cycle.",
                    )
                )
                break
        raise RlinkParseError(cycle_diag)

    # Track the CFLASH LMA chain tail whenever the final CFLASH group has a trailing -rom
    # follower (whose explicit AT(...) does not advance CFLASH's LMA cursor).
    cflash_lma_tail: str | None = (
        ".eh_frame" if (last_cflash_rom_follower is not None and cpp_tables_emitted) else None
    )

    # Track whether an explicit AT(expr) section left ld.lld's sticky LMA cursor pointed at
    # another region so the next NOLOAD / non-AT(expr) section resets it via AT > <region>.
    lma_offset_dirty = False
    emitted_cluster_header = False
    for uid in ordered_uids:
        _, _, reg, _, entries, _, _ = ram_units[uid]
        if reg.name == "CLUSTER_RAM" and not emitted_cluster_header:
            lines.append("  /* Shared multi-PE Cluster RAM sections */")
            emitted_cluster_header = True
        chain_vma = uid in explicit_slot0_uids
        prev_vma_sec: str | None = None
        for entry in entries:
            kind = entry[0]
            if kind == "role":
                _, role_name, vma_addr, lma_expr = entry
                align = _align_val(role_name, ram_role_default_align[role_name])
                out_sec_name = f".{role_name}"
                eff_vma: int | str | None = vma_addr
                if chain_vma:
                    eff_vma = (
                        reg.origin
                        if prev_vma_sec is None
                        else f"ALIGN(ADDR({prev_vma_sec}) + SIZEOF({prev_vma_sec}), {align})"
                    )
                    prev_vma_sec = out_sec_name
                eff_lma = lma_expr
                if (
                    last_cflash_rom_follower is not None
                    and eff_lma is None
                    and role_name in {"data", "shared_data"}
                    and cflash_lma_tail is not None
                ):
                    eff_lma = f"ALIGN(LOADADDR({cflash_lma_tail}) + SIZEOF({cflash_lma_tail}), {align})"
                    cflash_lma_tail = out_sec_name
                is_loaded_role = role_name in {"data", "shared_data"}
                lines.extend(
                    _emit_ram_role_section(
                        role_name,
                        reg.name,
                        eff_vma,
                        align,
                        _fsym_starts(role_name),
                        _fsym_ends(role_name),
                        eff_lma,
                        reset_lma_region=(not is_loaded_role and lma_offset_dirty),
                    )
                )
                lma_offset_dirty = (eff_lma is not None) if is_loaded_role else False
                if out_sec_name == last_cflash_rom_follower and not cpp_tables_emitted:
                    cflash_lma_tail = last_cflash_rom_follower
            elif kind == "custom":
                _, pl, vma_addr, lma_expr = entry
                align = pl.align if pl.align is not None else 4
                out_sec_name = _custom_output_section_name(pl.section)
                eff_lma = lma_expr
                is_rom_mapped_custom = pl.section.lower() in rom_ram_targets
                if (
                    last_cflash_rom_follower is not None
                    and eff_lma is None
                    and is_rom_mapped_custom
                    and cflash_lma_tail is not None
                ):
                    eff_lma = f"ALIGN(LOADADDR({cflash_lma_tail}) + SIZEOF({cflash_lma_tail}), {align})"
                    cflash_lma_tail = out_sec_name
                lines.extend(
                    _emit_custom_section(
                        pl,
                        reg,
                        vma_addr,
                        rom_ram_targets,
                        rom_sources,
                        custom_fsymbols,
                        _pad_fill_lines(),
                        _pad_align_lines(align),
                        eff_lma,
                        reset_lma_region=(not is_rom_mapped_custom and lma_offset_dirty),
                    )
                )
                lma_offset_dirty = (eff_lma is not None) if is_rom_mapped_custom else False
                if out_sec_name == last_cflash_rom_follower and not cpp_tables_emitted:
                    cflash_lma_tail = last_cflash_rom_follower
            else:
                _, next_anchor, last_sec = entry
                lines.append(
                    f'  ASSERT(ADDR({last_sec}) + SIZEOF({last_sec}) <= 0x{next_anchor:08X}, '
                    f'"{reg.name} floating sections overflow into 0x{next_anchor:08X}")'
                )
                lines.append("")

    if defer_cflash_tail:
        tail_anchor = cflash_lma_tail or last_cflash_rom_follower
        for role in remaining_cflash_roles:
            role_align_val = _align_val(role, rom_role_default_align[role])
            vma_expr = (
                f"ALIGN(LOADADDR({tail_anchor}) + SIZEOF({tail_anchor}), {role_align_val})"
                if tail_anchor is not None
                else None
            )
            _emit_rom_role(role, vma_expr, reset_lma_region=lma_offset_dirty)
            lma_offset_dirty = False
            tail_anchor = None
        if not cpp_tables_emitted:
            first_vma = (
                f"ALIGN(LOADADDR({tail_anchor}) + SIZEOF({tail_anchor}), 4)"
                if tail_anchor is not None
                else None
            )
            lines.extend(_emit_cpp_runtime_tables(first_vma, reset_lma_region=lma_offset_dirty))
            lma_offset_dirty = False
            cpp_tables_emitted = True

    unmatched_anchor = (
        cflash_lma_tail
        if (last_cflash_rom_follower is not None and not defer_cflash_tail and cflash_lma_tail is not None)
        else None
    )
    for sec_name in unmatched_fsymbols:
        stem = _fsymbol_stem(sec_name)
        out_name = sec_name if sec_name.startswith(".") else f".{sec_name}"
        addr_clause = (
            f" ALIGN(LOADADDR({unmatched_anchor}) + SIZEOF({unmatched_anchor}), 4)"
            if unmatched_anchor is not None
            else ""
        )
        unmatched_anchor = None
        cflash_tail = "> CFLASH AT > CFLASH" if lma_offset_dirty else "> CFLASH"
        lma_offset_dirty = False
        lines.extend(
            [
                f"  {out_name}{addr_clause} : ALIGN(4)",
                "  {",
                *_pad_fill_lines(),
                f"    PROVIDE(__s.{stem} = .);",
                f"    KEEP(*({sec_name}))",
                *_pad_align_lines(4),
                f"    PROVIDE(__e.{stem} = .);",
                f"  }} {cflash_tail}",
                "",
            ]
        )

    lines.extend(
        [
            "  /DISCARD/ :",
            "  {",
            "    *(.ARM.exidx*)",
            "  }",
            "}",
            "",
        ]
    )
    return "\n".join(lines)


def _find_lld() -> Path | None:
    repo_root = Path(__file__).resolve().parent.parent
    candidates = [
        repo_root / "build" / "llvm-rustc" / "bin" / "ld.lld",
        repo_root / "build" / "toolchain" / "bin" / "ld.lld",
    ]
    for cand in candidates:
        if cand.is_file():
            return cand
    which_lld = shutil.which("ld.lld")
    if which_lld:
        return Path(which_lld)
    # Check rustup's bundled gcc-ld/ld.lld
    rustup_root = Path("/opt/rustup/toolchains")
    if rustup_root.is_dir():
        for p in rustup_root.glob("*/lib/rustlib/*/bin/gcc-ld/ld.lld"):
            if p.is_file():
                return p
    return None


def run_self_test() -> int:
    sample_sub = """
; Sample Renesas CC-RH rlink subcommand file for RH850/U2B
-cpu=u2b6
-entry=_start
-start=RESET,EIINTTBL/00000000,.text,.const,.data/00004000,.data.R,.sdata.R,.bss,.sbss,.stack/FDE00000
-rom=.data=.data.R,.sdata=.sdata.R
-output=app.abs
"""
    model = parse_rlink_sub(sample_sub, source_name="sample.sub")
    ld_text = emit_gnu_ld(model, "sample.sub")
    for required in (
        "CFLASH",
        "OPBT_AREA",
        "LOCAL_RAM",
        "CLUSTER_RAM",
        "PROVIDE(__gp = ORIGIN(LOCAL_RAM) + 0x8000);",
        "PROVIDE(__tp = ORIGIN(CFLASH));",
        "PROVIDE(__ep = ORIGIN(LOCAL_RAM));",
        ".vectortable 0x00000000",
        ".eiint_table",
        ".text 0x00004000",
        "AT > CFLASH",
    ):
        assert required in ld_text, f"missing expected output fragment: {required}"

    # Verify explicit RAM addresses and fail-closed validation
    explicit_sub = (
        "-cpu=u2b6\n"
        "-start=RESET/00000000,.text,.data/00004000,.my_boot/FDE00000,.data.R/FDE04000,.shared_data/FE100000\n"
        "-rom=.data=.data.R\n"
    )
    explicit_ld = emit_gnu_ld(parse_rlink_sub(explicit_sub, source_name="explicit.sub"), "explicit.sub")
    for required in (
        ".my_boot 0xFDE00000 : ALIGN(4)",
        ".data 0xFDE04000 : ALIGN(4)",
        ".shared_data 0xFE100000 : ALIGN(4)",
        "} > CLUSTER1_RAM AT > CFLASH",
    ):
        assert required in explicit_ld, f"missing expected RAM planner output: {required}"
    assert explicit_ld.index(".my_boot 0xFDE00000") < explicit_ld.index(".data 0xFDE04000")
    assert explicit_ld.index(".data 0xFDE04000") < explicit_ld.index(".bss (NOLOAD)")

    try:
        emit_gnu_ld(parse_rlink_sub("-start=.bss/DEADBEEF\n", source_name="unmapped.sub"), "unmapped.sub")
        raise AssertionError("expected RlinkParseError for unmapped RAM address")
    except RlinkParseError as exc:
        assert "unmapped.sub:1: error: [RLINK_UNMAPPED_RAM_ADDRESS]" in str(exc), str(exc)

    # Verify unsupported directive fails fast with file:line diagnostic
    bad_sub = "-start=RESET/00000000\n-compress=lzss\n"
    try:
        parse_rlink_sub(bad_sub, source_name="bad.sub")
        raise AssertionError("expected RlinkParseError for unsupported -compress directive")
    except RlinkParseError as exc:
        assert "bad.sub:2: error: [RLINK_UNSUPPORTED_DIRECTIVE]" in str(exc), str(exc)

    # Verify --allow-unsupported downgrades to warning
    warn_model = parse_rlink_sub(bad_sub, source_name="bad.sub", allow_unsupported=True)
    assert len(warn_model.diagnostics) == 1
    assert warn_model.diagnostics[0].severity == "warning"
    assert warn_model.diagnostics[0].line == 2

    # Verify comment-delimiter injection in -output is rejected
    inject_sub = '-output="app.abs*/PROVIDE(__INJECTED_MARKER=0x1);/*"\n'
    try:
        parse_rlink_sub(inject_sub, source_name="inject.sub")
        raise AssertionError("expected RlinkParseError for comment delimiters in -output")
    except RlinkParseError as exc:
        assert "inject.sub:1: error: [RLINK_BAD_OUTPUT]" in str(exc), str(exc)

    # Verify defense-in-depth comment sanitization in emit_gnu_ld for direct RlinkModel callers
    dirty_model = RlinkModel()
    dirty_model.cpu_spec = "u2b6**//PROVIDE(__CPU_INJ=0x1);/**/\nINCLUDE evil_cpu.ld"
    dirty_model.output_hint = "app.abs*/PROVIDE(__INJECTED_MARKER=0x1);/*"
    dirty_model.rom_mappings.append(RomMapping(".data**//", ".data.R*/PROVIDE(__ROM_INJ=0x1);/*", "<mem>", 1))
    sanitized_ld = emit_gnu_ld(dirty_model, "evil**// */ INCLUDE evil.ld /*\nINCLUDE evil2.ld")
    for hdr_line in sanitized_ld.splitlines()[:5]:
        assert hdr_line.startswith("/* ") and hdr_line.endswith(" */"), hdr_line
        assert "*/" not in hdr_line[2:-2], hdr_line
        assert "/*" not in hdr_line[2:-2], hdr_line
    stripped_ld = re.sub(r"/\*.*?\*/", "", sanitized_ld, flags=re.DOTALL)
    for forbidden in (
        "PROVIDE(__INJECTED_MARKER=0x1);",
        "PROVIDE(__CPU_INJ=0x1);",
        "PROVIDE(__ROM_INJ=0x1);",
        "INCLUDE evil.ld",
        "INCLUDE evil2.ld",
        "INCLUDE evil_cpu.ld",
    ):
        assert forbidden not in stripped_ld, f"injected directive escaped comments: {forbidden}"

    fallback_ld = emit_gnu_ld(RlinkModel(), "**//\n/**/")
    assert fallback_ld.splitlines()[0] == "/* Auto-generated by scripts/rlink-to-ld.py from <rlink> */"

    # Optional ld.lld link check when clang + ld.lld are available
    lld = _find_lld()
    clang = shutil.which("clang")
    if lld and clang:
        with tempfile.TemporaryDirectory() as td:
            td_path = Path(td)
            ld_path = td_path / "out.ld"
            c_path = td_path / "probe.c"
            o_path = td_path / "probe.o"
            elf_path = td_path / "probe.elf"
            ld_path.write_text(ld_text, encoding="utf-8")
            c_path.write_text(
                '__attribute__((section(".vectortable"), used)) const unsigned int vt[4] = {1,2,3,4};\n'
                '__attribute__((section(".eiint_table"), used)) const unsigned int et[4] = {0};\n'
                "int g_data = 42;\n"
                "int g_bss;\n"
                '__attribute__((section(".text._start"))) void _start(void) { g_bss = g_data; }\n',
                encoding="utf-8",
            )
            cc_proc = subprocess.run(
                [clang, "--target=i686-unknown-none-elf", "-ffreestanding", "-c", str(c_path), "-o", str(o_path)],
                capture_output=True,
                text=True,
                check=False,
            )
            if cc_proc.returncode == 0:
                lld_cmd = [str(lld)]
                if lld.name == "lld":
                    lld_cmd.extend(["-flavor", "gnu"])
                lld_cmd.extend(["-T", str(ld_path), str(o_path), "-o", str(elf_path)])
                subprocess.check_call(lld_cmd)
                parsed = elf32_util.Elf32(elf_path.read_bytes(), path=str(elf_path))
                assert parsed.e_entry >= 0x00004000, f"unexpected entry 0x{parsed.e_entry:08x}"
                print("[rlink-to-ld] Self-test PASSED (parse + emit + ld.lld link).")
                return 0

    print("[rlink-to-ld] Self-test PASSED (parse + emit).")
    return 0


def build_arg_parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(
        description="Translate Renesas CC-RH rlink .sub files and options to LLD GNU .ld"
    )
    ap.add_argument("input", nargs="?", help="Input CC-RH rlink .sub command file")
    ap.add_argument(
        "-o",
        "-output",
        "--output",
        dest="output",
        help="Output GNU .ld file (default: stdout)",
    )
    ap.add_argument(
        "--manifest",
        default=None,
        metavar="PATH",
        help="Write structured JSON manifest for rustauto-image and LLD flags to PATH",
    )
    ap.add_argument(
        "-start",
        "--start",
        action="append",
        default=[],
        metavar="SPEC",
        help="CC-RH rlink -start section placement spec (repeatable)",
    )
    ap.add_argument(
        "-rom",
        "--rom",
        action="append",
        default=[],
        metavar="ROM=RAM",
        help="CC-RH rlink -rom section copy mapping (repeatable)",
    )
    ap.add_argument(
        "-entry",
        "--entry",
        default=None,
        metavar="SYMBOL",
        help="Entry point symbol name (default: _start)",
    )
    ap.add_argument(
        "-cpu",
        "--cpu",
        default=None,
        metavar="SPEC",
        help="RH850 derivative preset (u2b6, u2b10, u2b24, g4mh, g3m) or ROM=LO-HI,RAM=LO-HI",
    )
    ap.add_argument(
        "--allow-unsupported",
        action="store_true",
        help="Downgrade unsupported rlink directives from errors to warnings",
    )
    ap.add_argument("--self-test", action="store_true", help="Run built-in self-test")
    return ap


def main(argv: Sequence[str] | None = None) -> int:
    ap = build_arg_parser()
    args = ap.parse_args(argv)

    if args.self_test:
        return run_self_test()

    if not args.input and not args.start and not args.rom and not args.cpu and not args.entry:
        ap.error("input .sub path or rlink option (-start/-rom/-cpu/-entry) is required unless --self-test is given")

    model = RlinkModel()
    source_label = "<cli>"

    try:
        if args.input:
            in_path = Path(args.input)
            if not in_path.is_file():
                print(f"error: input file not found: {args.input}", file=sys.stderr)
                return 1
            src = in_path.read_text(encoding="utf-8")
            source_label = os.path.basename(args.input)
            parse_rlink_sub(
                src,
                source_name=args.input,
                allow_unsupported=args.allow_unsupported,
                model=model,
            )

        # Apply explicit CLI overrides
        cli_errors: list[Diagnostic] = []
        if args.cpu is not None:
            _apply_cpu_spec(model, args.cpu, "<cli>", 1, cli_errors)
        if args.entry is not None:
            _apply_entry_spec(model, args.entry, "<cli>", 1, cli_errors)
        for spec in args.start:
            _apply_start_spec(model, spec, "<cli>", 1, cli_errors)
        for spec in args.rom:
            _apply_rom_spec(model, spec, "<cli>", 1, cli_errors)
        if cli_errors:
            raise RlinkParseError(cli_errors)

        out = emit_gnu_ld(model, source_label)
    except RlinkParseError as exc:
        for diag in exc.diagnostics:
            print(diag.format(), file=sys.stderr)
        return 1
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1

    for diag in model.diagnostics:
        print(diag.format(), file=sys.stderr)

    if args.output:
        Path(args.output).write_text(out, encoding="utf-8")
    else:
        sys.stdout.write(out)

    if args.manifest:
        manifest_obj = emit_manifest(model, source_label)
        manifest_path = Path(args.manifest)
        if manifest_path.parent and not manifest_path.parent.exists():
            manifest_path.parent.mkdir(parents=True, exist_ok=True)
        manifest_path.write_text(json.dumps(manifest_obj, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
