#!/usr/bin/env python3
"""Translate Renesas CC-RH rlink .sub command files and options into
LLD-compatible GNU linker scripts (.ld) for Renesas RH850/U2x.

Supported CC-RH rlink constructs:
  - .sub command files (';' and '#' line comments, quoted arguments, '\\' continuations)
  - -start=<sec1>,<sec2>,.../<hex_addr>[,...]  (section placement by address)
  - -rom=<rom_sec>=<ram_sec>[,...]             (ROM-to-RAM copy section mapping)
  - -entry=<symbol>                            (ELF entry symbol, default: _start)
  - -cpu=<preset | REGION=LO-HI,...>           (RH850 derivative or memory range spec)
  - -output=<path>                             (recorded as metadata comment in .sub)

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
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Sequence
from pathlib import Path

_SCRIPT_DIR = str(Path(__file__).resolve().parent)
if _SCRIPT_DIR not in sys.path:
    sys.path.insert(0, _SCRIPT_DIR)
import elf32_util  # noqa: E402

_HEX_RE = re.compile(r"^(?:0[xX])?([0-9A-Fa-f]+)$")
_IDENT_RE = re.compile(r"^[A-Za-z_.$][A-Za-z0-9_.$*?-]*$")
_SYM_RE = re.compile(r"^[A-Za-z_.$][A-Za-z0-9_.$]*$")
_SEC_ALIGN_RE = re.compile(r"^([A-Za-z0-9_.$*?-]+)(?:\(([0-9]+)\))?$")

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

# Preset overrides for RH850 derivatives (CFLASH size, CLUSTER_RAM size)
CPU_PRESETS: dict[str, tuple[int, int]] = {
    "u2b6": (6 * 1024 * 1024, 384 * 1024),
    "u2b10": (10 * 1024 * 1024, 512 * 1024),
    "u2b24": (24 * 1024 * 1024, 512 * 1024),
    "r7f702544": (24 * 1024 * 1024, 512 * 1024),
    "r7f701587": (4 * 1024 * 1024, 256 * 1024),
    "g4mh": (6 * 1024 * 1024, 384 * 1024),
    "g3m": (4 * 1024 * 1024, 256 * 1024),
    "rh850": (6 * 1024 * 1024, 384 * 1024),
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


class RlinkModel:
    """Intermediate representation of parsed CC-RH rlink directives."""

    __slots__ = (
        "regions",
        "placements",
        "rom_mappings",
        "entry",
        "cpu_spec",
        "output_hint",
        "diagnostics",
        "_next_group_id",
    )

    def __init__(self) -> None:
        self.regions: list[MemoryRegion] = [
            MemoryRegion(name, flags, origin, length)
            for name, flags, origin, length in DEFAULT_U2B_REGIONS
        ]
        self.placements: list[StartPlacement] = []
        self.rom_mappings: list[RomMapping] = []
        self.entry: str = "_start"
        self.cpu_spec: str | None = None
        self.output_hint: str | None = None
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
        cflash_len, cram_len = CPU_PRESETS[key]
        for reg in model.regions:
            if reg.name == "CFLASH":
                reg.length = cflash_len
            elif reg.name in ("CLUSTER_RAM", "CLUSTER1_RAM"):
                reg.length = cram_len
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
            elif kind_upper in ("RAM", "LOCAL_RAM", "LRAM") and lo == 0xFDE00000:
                reg = model.region_by_name("LOCAL_RAM")
                if reg is not None:
                    reg.origin = lo
                    reg.length = length
            elif kind_upper in ("CRAM", "CLUSTER_RAM") or (kind_upper == "RAM" and lo == 0xFE000000):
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
    else:
        severity = "warning" if allow_unsupported else "error"
        diag = Diagnostic(
            severity,
            source,
            line,
            "RLINK_UNSUPPORTED_DIRECTIVE",
            f"unsupported rlink directive {opt_name!r}",
            hint="Supported directives: -start, -rom, -entry, -cpu, -output (or pass --allow-unsupported).",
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
                    hint="Use rlink options (-start, -rom, -entry, -cpu, -output) or pass --allow-unsupported.",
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
                if key in ("-start", "-rom", "-entry", "-cpu", "-output") and (t_idx + 1) < len(tokens):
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


def _emit_ram_role_section(
    role: str,
    region_name: str,
    vma_addr: int | None,
    align: int,
) -> list[str]:
    addr_expr = f" 0x{vma_addr:08X}" if vma_addr is not None else ""
    if role == "tdata":
        return [
            f"  .tdata{addr_expr} (NOLOAD) : ALIGN({align})",
            "  {",
            "    __TDATA_BEGIN = .;",
            "    *(.tdata .tdata.*)",
            "    . = ALIGN(4);",
            "    __TDATA_END = .;",
            f"  }} > {region_name}",
            "",
        ]
    if role == "data":
        return [
            f"  .data{addr_expr} : ALIGN({align})",
            "  {",
            "    __DATA_BEGIN = .;",
            "    *(.data .data.* .data.R)",
            "    *(.sdata .sdata.* .sdata.R)",
            "    . = ALIGN(4);",
            "    __DATA_END = .;",
            f"  }} > {region_name} AT > CFLASH",
            "  __DATA_LMA = LOADADDR(.data);",
            "",
        ]
    if role == "bss":
        return [
            f"  .bss{addr_expr} (NOLOAD) : ALIGN({align})",
            "  {",
            "    __BSS_BEGIN = .;",
            "    *(.bss .bss.*)",
            "    *(.sbss .sbss.*)",
            "    *(COMMON)",
            "    . = ALIGN(4);",
            "    __BSS_END = .;",
            f"  }} > {region_name}",
            "",
        ]
    if role == "stack":
        return [
            f"  .stack{addr_expr} (NOLOAD) : ALIGN({align})",
            "  {",
            "    __STACK_END = .;",
            "    PROVIDE(___STACK_END = .);",
            "    . += __STACK_SIZE;",
            "    . = ALIGN(8);",
            "    __STACK_BEGIN = .;",
            "    PROVIDE(___STACK_BEGIN = .);",
            f"  }} > {region_name}",
            "",
        ]
    if role == "shared_data":
        return [
            f"  .shared_data{addr_expr} : ALIGN({align})",
            "  {",
            "    __SHARED_DATA_BEGIN = .;",
            "    *(.shared_data .shared_data.*)",
            "    . = ALIGN(4);",
            "    __SHARED_DATA_END = .;",
            f"  }} > {region_name} AT > CFLASH",
            "  __SHARED_DATA_LMA = LOADADDR(.shared_data);",
            "",
        ]
    if role == "shared_bss":
        return [
            f"  .shared_bss{addr_expr} (NOLOAD) : ALIGN({align})",
            "  {",
            "    __SHARED_BSS_BEGIN = .;",
            "    *(.shared_bss .shared_bss.*)",
            "    . = ALIGN(4);",
            "    __SHARED_BSS_END = .;",
            f"  }} > {region_name}",
            "",
        ]
    if role == "heap":
        return [
            f"  .heap{addr_expr} (NOLOAD) : ALIGN({align})",
            "  {",
            "    __HEAP_BEGIN = .;",
            "    PROVIDE(___HEAP_BEGIN = .);",
            "    . += __HEAP_SIZE;",
            "    . = ALIGN(8);",
            "    __HEAP_END = .;",
            "    PROVIDE(___HEAP_END = .);",
            f"  }} > {region_name}",
            "",
        ]
    raise ValueError(f"unknown RAM role: {role!r}")


def _emit_custom_section(
    pl: StartPlacement,
    region: MemoryRegion | None,
    vma_addr: int | None,
    rom_ram_targets: dict[str, str],
    rom_sources: dict[str, str],
) -> list[str]:
    sec_key = pl.section.lower()
    out_name = pl.section.rstrip("*")
    if not out_name.startswith("."):
        out_name = f".{out_name}"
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

    if region is not None and is_rom_mapped:
        return [
            f"  {out_name}{addr_expr} : ALIGN({align})",
            "  {",
            *keep_lines,
            f"  }} > {region.name} AT > CFLASH",
            "",
        ]
    if region is not None:
        return [
            f"  {out_name}{addr_expr} : ALIGN({align})",
            "  {",
            *keep_lines,
            f"  }} > {region.name}",
            "",
        ]
    return [
        f"  {out_name}{addr_expr} : ALIGN({align})",
        "  {",
        *keep_lines,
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


def emit_gnu_ld(model: RlinkModel, source_name: str = "<rlink>") -> str:
    """Emit an LLD-compatible GNU linker script (.ld) from an RlinkModel."""
    # Determine explicit start addresses by canonical role and plan RAM placements
    role_addr: dict[str, int] = {}
    role_align: dict[str, int] = {}
    rom_custom_placements: list[StartPlacement] = []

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
    ram_groups_by_id: dict[int, _RamGroup] = {}
    placed_ram_roles: dict[str, tuple[int, StartPlacement]] = {}
    placed_custom_ram: dict[str, tuple[int, StartPlacement]] = {}

    for pl in model.placements:
        role = _role_for_section(pl.section)
        sec_key = pl.section.lower()
        if role is not None:
            if role not in role_addr:
                role_addr[role] = pl.address
            if pl.align is not None and role not in role_align:
                role_align[role] = pl.align
            if role in RAM_ROLE_DEFAULT_REGION:
                # A section on the LHS of -rom=<rom>=<ram> is a ROM LMA source, not a RAM VMA.
                if sec_key in rom_sources:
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
        else:
            if sec_key in rom_sources and rom_sources[sec_key].lower() in custom_ram_target_keys:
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
                    rom_custom_placements.append(pl)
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

    def _addr_expr(role: str, default_addr: int | None = None) -> str:
        addr = role_addr.get(role, default_addr)
        if addr is None:
            return ""
        return f" 0x{addr:08X}"

    def _align_val(role: str, default_align: int) -> int:
        return role_align.get(role, default_align)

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
    lines.append("")
    lines.append("SECTIONS")
    lines.append("{")

    # .opbt
    lines.extend(
        [
            f"  .opbt : ALIGN({_align_val('opbt', 4)})",
            "  {",
            "    KEEP(*(.opbt .option_bytes OPBT))",
            "  } > OPBT_AREA",
            "",
        ]
    )

    # .vectortable
    vt_addr = _addr_expr("vectortable", 0x00000000)
    lines.extend(
        [
            f"  .vectortable{vt_addr} : ALIGN({_align_val('vectortable', 512)})",
            "  {",
            "    KEEP(*(.vectortable RESET RESET.*))",
            "  } > CFLASH",
            "",
        ]
    )

    # .eiint_table
    eiint_addr = ""
    if "eiint_table" in role_addr and role_addr["eiint_table"] != role_addr.get("vectortable", 0x00000000):
        eiint_addr = f" 0x{role_addr['eiint_table']:08X}"
    lines.extend(
        [
            f"  .eiint_table{eiint_addr} : ALIGN({_align_val('eiint_table', 512)})",
            "  {",
            "    __EIINT_TABLE = .;",
            "    KEEP(*(.eiint_table .eiint_table.* EIINTTBL EIINTTBL.*))",
            "  } > CFLASH",
            "",
        ]
    )

    # .text
    text_addr = ""
    if "text" in role_addr and role_addr["text"] > role_addr.get("vectortable", 0x00000000):
        text_addr = f" 0x{role_addr['text']:08X}"
    lines.extend(
        [
            f"  .text{text_addr} : ALIGN({_align_val('text', 4)})",
            "  {",
            "    KEEP(*(.text._start))",
            "    *(.text .text.* .textf .textf.*)",
            "  } > CFLASH",
            "",
        ]
    )

    # .rodata
    rodata_addr = ""
    if (
        "rodata" in role_addr
        and role_addr["rodata"] != role_addr.get("text")
        and role_addr["rodata"] > role_addr.get("vectortable", 0x00000000)
    ):
        rodata_addr = f" 0x{role_addr['rodata']:08X}"
    lines.extend(
        [
            f"  .rodata{rodata_addr} : ALIGN({_align_val('rodata', 4)})",
            "  {",
            "    *(.rodata .rodata.* .const .const.* .constf .constf.*)",
            "  } > CFLASH",
            "",
        ]
    )

    # C++/runtime unwind & constructor tables (matching bsp/rh850-u2x/memory.x)
    lines.extend(
        [
            "  .init_array : ALIGN(4)",
            "  {",
            "    PROVIDE_HIDDEN(__init_array_start = .);",
            "    PROVIDE_HIDDEN(___init_array_start = .);",
            "    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*) SORT_BY_INIT_PRIORITY(.ctors.*)))",
            "    KEEP(*(.init_array .ctors))",
            "    PROVIDE_HIDDEN(__init_array_end = .);",
            "    PROVIDE_HIDDEN(___init_array_end = .);",
            "  } > CFLASH",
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

    for reg in model.regions:
        if "w" not in reg.flags:
            continue
        reg_groups = anchored_by_region.get(reg.name, [])
        reg_floating = floating_by_region.get(reg.name, [])
        if not reg_groups and not reg_floating:
            continue
        if reg.name == "CLUSTER_RAM":
            lines.append("  /* Shared multi-PE Cluster RAM sections */")
        if _is_golden_default_ram_layout(reg, reg_groups):
            reg_roles = [
                role
                for role in RAM_ROLES
                if (role in placed_ram_roles and ram_groups_by_id[placed_ram_roles[role][0]].region_name == reg.name)
                or (role not in placed_ram_roles and RAM_ROLE_DEFAULT_REGION[role] == reg.name)
            ]
            for role in reg_roles:
                lines.extend(
                    _emit_ram_role_section(
                        role,
                        reg.name,
                        None,
                        _align_val(role, ram_role_default_align[role]),
                    )
                )
        else:
            for grp in reg_groups:
                for item_idx, item in enumerate(grp.items):
                    vma = grp.address if item_idx == 0 else None
                    if item.kind == "role":
                        lines.extend(
                            _emit_ram_role_section(
                                item.name,
                                reg.name,
                                vma,
                                _align_val(item.name, ram_role_default_align[item.name]),
                            )
                        )
                    else:
                        assert item.placement is not None
                        lines.extend(
                            _emit_custom_section(
                                item.placement,
                                reg,
                                vma,
                                rom_ram_targets,
                                rom_sources,
                            )
                        )
            for role in reg_floating:
                lines.extend(
                    _emit_ram_role_section(
                        role,
                        reg.name,
                        None,
                        _align_val(role, ram_role_default_align[role]),
                    )
                )

    # Non-RAM (e.g. CFLASH/ROM) custom user sections from -start
    seen_rom_custom: set[str] = set()
    for pl in rom_custom_placements:
        sec_key = pl.section.lower()
        if sec_key in seen_rom_custom:
            continue
        seen_rom_custom.add(sec_key)
        reg = model.region_for_address(pl.address)
        lines.extend(
            _emit_custom_section(
                pl,
                reg,
                pl.address,
                rom_ram_targets,
                rom_sources,
            )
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
    bad_sub = "-start=RESET/00000000\n-form=stype\n"
    try:
        parse_rlink_sub(bad_sub, source_name="bad.sub")
        raise AssertionError("expected RlinkParseError for unsupported -form directive")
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
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
