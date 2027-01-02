#!/usr/bin/env python3
"""Translate TASKING Linker Script Language (.lsl) files into LLD-compatible
GNU linker scripts (.ld) for Infineon AURIX TriCore.

Supported LSL constructs:
  - C preprocessor directives (#define, #undef, #ifdef, #ifndef, #if, #elif,
    #else, #endif, #include, #error) and CLI -D NAME[=VALUE] macro definitions
  - include "<file>" (resolved across file dir, input dir, and -I search paths
    with strict root sandboxing)
  - architecture <name> [extends|: <base>] { ... }
  - processor <name> { ... }
  - derivative <name> [: <base>] { ... }
  - core <name> { ... }
  - memory <name> { mau = 8; size = <N[K|M|G]>; type = rom|ram; map (...); }
  - section_setup [<space>] {
      copytable (...);
      vector_table "<name>" (...);
      reserved ...;
      stack / csa / heap ...;
      checksum ...;
    }
  - section_layout <space> {
      group [<name>] (ordered, contiguous, priority = <N>,
          run_addr = mem:<m>|<addr>, load_addr = mem:<m>, align = <N>,
          size = <N>, fill [= <N>], reserved, copy, nocopy) {
        select [[attr]] "<pattern>" | ("<p1>", "<p2>", ...) [(attributes = ...)];
        checksum ...;
        group ... { ... }   // recursive nested groups
      }
      overlay [<name>] (run_addr = mem:<m>|<addr>, load_addr = mem:<m>,
          align = <N>, priority = <N>) {
        group ... { ... }
      }
    }
  - stack <name> (size|min_size = <N[K|M]>, align = <N>, mem = mem:<m>);
  - csa <name> (size|min_size = <N[K|M]>, align = <N>, mem = mem:<m>);
  - heap <name> (size|min_size = <N[K|M]>, align = <N>, mem = mem:<m>);
  - checksum <name> (algorithm = crc32|crc32c|crc16|..., start = ..., end = ...);
  - entry "<sym>";

Unsupported LSL constructs (e.g. compressed copytables, unknown directives or
checksum algorithms) emit structured file:line diagnostics and fail with a
non-zero exit code unless --allow-unsupported is specified.
"""

from __future__ import annotations

import argparse
import fnmatch
import functools
import json
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path

_SCRIPT_DIR = str(Path(__file__).resolve().parent)
if _SCRIPT_DIR not in sys.path:
    sys.path.insert(0, _SCRIPT_DIR)
import elf32_util  # noqa: E402


@dataclass
class Diagnostic:
    severity: str  # "error" or "warning"
    file: str
    line: int
    code: str
    message: str
    hint: str | None = None

    def format(self) -> str:
        out = f"{self.file}:{self.line}: {self.severity}: [{self.code}] {self.message}"
        if self.hint:
            out += f"\n  hint: {self.hint}"
        return out


class LslParseError(ValueError):
    def __init__(self, diagnostics: list[Diagnostic]) -> None:
        self.diagnostics = list(diagnostics)
        msg = "\n".join(d.format() for d in self.diagnostics)
        super().__init__(msg)


def _build_unsupported_diagnostic(
    file_name: str,
    line: int,
    code: str,
    message: str,
    *,
    allow_unsupported: bool,
) -> Diagnostic:
    severity = "warning" if allow_unsupported else "error"
    hint = (
        None
        if allow_unsupported
        else "re-run with --allow-unsupported to downgrade unsupported LSL constructs to warnings"
    )
    return Diagnostic(
        severity=severity,
        file=file_name,
        line=line,
        code=code,
        message=message,
        hint=hint,
    )


@dataclass(frozen=True)
class SourceLine:
    text: str
    file: str
    line: int
    base_dir: Path | None = None


@dataclass(frozen=True)
class Token:
    kind: str  # "IDENT", "STRING", "NUMBER", "PUNCT", "PREPROC", "EOF"
    value: str
    file: str
    line: int
    base_dir: Path | None = None


@dataclass
class MemoryRegion:
    name: str
    origin: int
    size: int
    kind: str = "ram"  # "rom" or "ram"
    owner_core: str | None = None

    @property
    def flags(self) -> str:
        return "rx" if self.kind == "rom" else "rwx"


@dataclass
class BusMapping:
    name: str
    dest: str | None = None
    src_offset: int | None = None
    dest_offset: int | None = None
    size: int | None = None
    core: str | None = None


@dataclass
class CoreDef:
    name: str
    architecture: str | None = None
    space_id_offset: int | None = None
    copytable_space: str | None = None
    imports: list[str] = field(default_factory=list)


@dataclass
class CopyTableEntry:
    symbol: str
    spaces: list[str] = field(default_factory=list)


@dataclass
class CopyTableConfig:
    align: int = 4
    dest: str | None = None
    tables: list[CopyTableEntry] = field(default_factory=list)


@dataclass
class VectorTableDef:
    name: str
    size: int | None = None
    vector_size: int | None = None
    run_addr: int | None = None
    run_mem: str | None = None
    align: int | None = None
    template: str | None = None
    core_idx: str | None = None
    source_file: str = "<input>"
    source_line: int = 1


@dataclass
class ChecksumDef:
    name: str
    algorithm: str
    start: int | str
    end: int | str
    symbol: str
    width_bytes: int
    run_mem: str | None = None
    run_addr: int | None = None
    align: int = 4
    fill: int = 0xFF
    byteorder: str = "little"
    invert: bool = False
    exclude_self: bool = True
    source_file: str = "<input>"
    source_line: int = 1


@dataclass
class SelectRule:
    pattern: str
    attr_filter: str | None = None
    source_file: str = "<input>"
    source_line: int = 1


@dataclass
class SectionGroup:
    name: str
    run_mem: str | None = None
    load_mem: str | None = None
    run_addr: int | None = None
    align: int = 4
    ordered: bool = False
    contiguous: bool = False
    priority: int | None = None
    reserved: bool = False
    size: int | None = None
    fill: int | None = None
    copy: bool = False
    nocopy: bool = False
    space: str | None = None
    selects: list[SelectRule] = field(default_factory=list)
    children: list[SectionGroup] = field(default_factory=list)
    selects_before_children: bool = True
    source_file: str = "<input>"
    source_line: int = 1


@dataclass
class OverlayBlock:
    name: str
    run_mem: str | None = None
    load_mem: str | None = None
    run_addr: int | None = None
    align: int = 4
    priority: int | None = None
    space: str | None = None
    groups: list[SectionGroup] = field(default_factory=list)
    source_file: str = "<input>"
    source_line: int = 1


@dataclass
class SpecialBlock:
    kind: str  # "stack", "csa", "heap"
    name: str
    size: int
    align: int = 8
    mem: str | None = None
    core_idx: str | None = None


@dataclass
class LslModel:
    entry: str = "_start"
    memories: list[MemoryRegion] = field(default_factory=list)
    groups: list[SectionGroup] = field(default_factory=list)
    group_tree: list[SectionGroup] = field(default_factory=list)
    overlays: list[OverlayBlock] = field(default_factory=list)
    layout_items: list[SectionGroup | OverlayBlock] = field(default_factory=list)
    specials: list[SpecialBlock] = field(default_factory=list)
    architectures: list[str] = field(default_factory=list)
    processors: dict[str, str | None] = field(default_factory=dict)
    cores: list[CoreDef] = field(default_factory=list)
    bus_mappings: list[BusMapping] = field(default_factory=list)
    copytable: CopyTableConfig | None = None
    vector_tables: list[VectorTableDef] = field(default_factory=list)
    checksums: list[ChecksumDef] = field(default_factory=list)
    diagnostics: list[Diagnostic] = field(default_factory=list)


_SIZE_LITERAL_RE = re.compile(r"(0[xX][0-9a-fA-F]+|\d+)\s*([kKmMgG])?")
_MAX_SHIFT_BITS = 64
_MAX_INT_BITS = 256


def _parse_single_size_literal(s: str) -> int:
    m = _SIZE_LITERAL_RE.fullmatch(s)
    if not m:
        raise ValueError(f"Unsupported LSL size/address literal: {s!r}")
    val = int(m.group(1), 0)
    unit = (m.group(2) or "").lower()
    if unit == "k":
        val *= 1024
    elif unit == "m":
        val *= 1024 * 1024
    elif unit == "g":
        val *= 1024 * 1024 * 1024
    return val


def _eval_int_expr(expr: str, *, allow_size_suffix: bool = False) -> int:
    """Safely evaluate a constant integer expression (used for #if and size/align)."""
    toks: list[tuple[str, str]] = []
    i = 0
    n = len(expr)
    two_char_ops = ("<<", ">>", "<=", ">=", "==", "!=", "&&", "||")
    one_char_ops = set("()+-*/%&|^~!<>=?:")
    while i < n:
        ch = expr[i]
        if ch in " \t\r\f\v":
            i += 1
            continue
        if ch.isdigit():
            start = i
            if ch == "0" and i + 1 < n and expr[i + 1] in "xX":
                i += 2
                if i >= n or expr[i] not in "0123456789abcdefABCDEF":
                    raise ValueError(f"Malformed hex literal in expression: {expr!r}")
                while i < n and expr[i] in "0123456789abcdefABCDEF":
                    i += 1
            else:
                while i < n and expr[i].isdigit():
                    i += 1
            if allow_size_suffix and i < n and expr[i] in "kKmMgG" and (
                i + 1 == n or not (expr[i + 1].isalnum() or expr[i + 1] == "_")
            ):
                i += 1
            else:
                while i < n and expr[i] in "uUlL":
                    i += 1
            toks.append(("NUM", expr[start:i]))
            continue
        if i + 1 < n and expr[i : i + 2] in two_char_ops:
            toks.append(("OP", expr[i : i + 2]))
            i += 2
            continue
        if ch in one_char_ops:
            toks.append(("OP", ch))
            i += 1
            continue
        raise ValueError(f"Unsupported token {ch!r} in constant expression: {expr!r}")

    if not toks:
        raise ValueError(f"Empty constant expression: {expr!r}")

    pos = 0

    def peek() -> tuple[str, str] | None:
        return toks[pos] if pos < len(toks) else None

    def consume() -> tuple[str, str]:
        nonlocal pos
        t = toks[pos]
        pos += 1
        return t

    def parse_ternary() -> int:
        cond = parse_lor()
        if peek() == ("OP", "?"):
            consume()
            t_val = parse_ternary()
            if peek() != ("OP", ":"):
                raise ValueError(f"Expected ':' in ternary expression: {expr!r}")
            consume()
            f_val = parse_ternary()
            return t_val if cond != 0 else f_val
        return cond

    def parse_lor() -> int:
        left = parse_land()
        while peek() == ("OP", "||"):
            consume()
            right = parse_land()
            left = 1 if (left != 0 or right != 0) else 0
        return left

    def parse_land() -> int:
        left = parse_bor()
        while peek() == ("OP", "&&"):
            consume()
            right = parse_bor()
            left = 1 if (left != 0 and right != 0) else 0
        return left

    def parse_bor() -> int:
        left = parse_bxor()
        while peek() == ("OP", "|"):
            consume()
            left = left | parse_bxor()
        return left

    def parse_bxor() -> int:
        left = parse_band()
        while peek() == ("OP", "^"):
            consume()
            left = left ^ parse_band()
        return left

    def parse_band() -> int:
        left = parse_eq()
        while peek() == ("OP", "&"):
            consume()
            left = left & parse_eq()
        return left

    def parse_eq() -> int:
        left = parse_rel()
        while peek() in (("OP", "=="), ("OP", "!=")):
            op = consume()[1]
            right = parse_rel()
            left = int(left == right) if op == "==" else int(left != right)
        return left

    def parse_rel() -> int:
        left = parse_shift()
        while peek() in (("OP", "<"), ("OP", "<="), ("OP", ">"), ("OP", ">=")):
            op = consume()[1]
            right = parse_shift()
            if op == "<":
                left = int(left < right)
            elif op == "<=":
                left = int(left <= right)
            elif op == ">":
                left = int(left > right)
            else:
                left = int(left >= right)
        return left

    def parse_shift() -> int:
        left = parse_add()
        while peek() in (("OP", "<<"), ("OP", ">>")):
            op = consume()[1]
            right = parse_add()
            if right < 0:
                raise ValueError(f"Negative shift count in expression: {expr!r}")
            if right > _MAX_SHIFT_BITS:
                raise ValueError(
                    f"Shift count {right} exceeds maximum {_MAX_SHIFT_BITS} in expression: {expr!r}"
                )
            if op == "<<":
                if left != 0 and left.bit_length() + right > _MAX_INT_BITS:
                    raise ValueError(
                        f"Integer overflow in shift expression (exceeds {_MAX_INT_BITS} bits): {expr!r}"
                    )
                left = left << right
            else:
                left = left >> right
        return left

    def parse_add() -> int:
        left = parse_mul()
        while peek() in (("OP", "+"), ("OP", "-")):
            op = consume()[1]
            right = parse_mul()
            left = (left + right) if op == "+" else (left - right)
        return left

    def parse_mul() -> int:
        left = parse_unary()
        while peek() in (("OP", "*"), ("OP", "/"), ("OP", "%")):
            op = consume()[1]
            right = parse_unary()
            if op == "*":
                if left != 0 and right != 0 and left.bit_length() + right.bit_length() > _MAX_INT_BITS + 1:
                    raise ValueError(
                        f"Integer overflow in multiplication (exceeds {_MAX_INT_BITS} bits): {expr!r}"
                    )
                left *= right
                if left.bit_length() > _MAX_INT_BITS:
                    raise ValueError(
                        f"Integer overflow in multiplication (exceeds {_MAX_INT_BITS} bits): {expr!r}"
                    )
            else:
                if right == 0:
                    raise ValueError(f"Division by zero in expression: {expr!r}")
                left = int(left / right) if op == "/" else (left % right)
        return left

    def parse_unary() -> int:
        t = peek()
        if t in (("OP", "+"), ("OP", "-"), ("OP", "~"), ("OP", "!")):
            op = consume()[1]
            val = parse_unary()
            if op == "+":
                return +val
            if op == "-":
                return -val
            if op == "~":
                return ~val
            return 0 if val != 0 else 1
        return parse_primary()

    def parse_primary() -> int:
        t = peek()
        if t is None:
            raise ValueError(f"Unexpected end of expression: {expr!r}")
        if t == ("OP", "("):
            consume()
            val = parse_ternary()
            if peek() != ("OP", ")"):
                raise ValueError(f"Unmatched '(' in expression: {expr!r}")
            consume()
            return val
        if t[0] == "NUM":
            raw = consume()[1]
            if allow_size_suffix and raw[-1] in "kKmMgG":
                val = _parse_single_size_literal(raw)
            else:
                clean = raw.rstrip("uUlL")
                if clean.startswith(("0x", "0X")):
                    val = int(clean, 16)
                elif clean.startswith("0") and len(clean) > 1 and all(c in "01234567" for c in clean):
                    val = int(clean, 8)
                else:
                    val = int(clean, 10)
            if val.bit_length() > _MAX_INT_BITS:
                raise ValueError(
                    f"Integer literal exceeds {_MAX_INT_BITS} bits in expression: {expr!r}"
                )
            return val
        raise ValueError(f"Unexpected token {t[1]!r} in expression: {expr!r}")

    result = parse_ternary()
    if pos != len(toks):
        raise ValueError(f"Trailing token {toks[pos][1]!r} in expression: {expr!r}")
    return result


def parse_size(raw: str) -> int:
    s = raw.strip().rstrip(";").strip()
    if not s or "\n" in s or "\r" in s:
        raise ValueError(f"Unsupported LSL size/address literal: {raw!r}")
    if _SIZE_LITERAL_RE.fullmatch(s):
        return _parse_single_size_literal(s)
    try:
        return _eval_int_expr(s, allow_size_suffix=True)
    except ValueError as exc:
        raise ValueError(f"Unsupported LSL size/address literal: {raw!r}") from exc


_IDENT_RE = re.compile(r"\A[A-Za-z_][A-Za-z0-9_]*\Z")
_SECTION_NAME_RE = re.compile(r"\A[A-Za-z_.][A-Za-z0-9_.]*\Z")
_SELECT_ATOM_RE = re.compile(r"\A[A-Za-z0-9_.*?-]+\Z")

SUPPORTED_CHECKSUM_ALGORITHMS: dict[str, tuple[str, int]] = {
    "crc32": ("crc32", 4),
    "crc32_ieee": ("crc32", 4),
    "crc-32": ("crc32", 4),
    "ieee802.3": ("crc32", 4),
    "crc32c": ("crc32c", 4),
    "crc32_castagnoli": ("crc32c", 4),
    "crc16": ("crc16_ccitt", 2),
    "crc16_ccitt": ("crc16_ccitt", 2),
    "crc16_ccitt_false": ("crc16_ccitt", 2),
    "crc-16-ccitt": ("crc16_ccitt", 2),
    "crc16_xmodem": ("crc16_xmodem", 2),
    "crc16_modbus": ("crc16_modbus", 2),
    "crc16_ibm": ("crc16_modbus", 2),
}


def _validate_ident(name: str, kind: str) -> str:
    if not _IDENT_RE.fullmatch(name):
        raise ValueError(f"Invalid LSL {kind} identifier: {name!r}")
    return name


def _parse_select_parts(pat: str) -> tuple[str | None, str | None, str]:
    """Validate and split a TASKING select pattern into (archive, object, section).

    Supports:
      - ".data*"
      - "[.data*]"
      - "*:file.o:*"
      - "*:file.o:.data*"
      - "libfoo.a:file.o:.text*"
    Strictly rejects whitespace, newlines, parentheses, braces, semicolons, quotes,
    comment delimiters, and malformed brackets/colons to prevent linker-script injection.
    """
    if not pat or any(c.isspace() for c in pat):
        raise ValueError(f"Invalid LSL select pattern: {pat!r}")
    inner = pat
    if inner.startswith("[") or inner.endswith("]"):
        if not (inner.startswith("[") and inner.endswith("]") and len(inner) >= 3):
            raise ValueError(f"Invalid LSL select pattern: {pat!r}")
        inner = inner[1:-1]
    if "[" in inner or "]" in inner:
        raise ValueError(f"Invalid LSL select pattern: {pat!r}")

    parts = inner.split(":")
    if len(parts) > 3:
        raise ValueError(f"Invalid LSL select pattern: {pat!r}")

    sec = parts[-1]
    if not _SELECT_ATOM_RE.fullmatch(sec):
        raise ValueError(f"Invalid LSL select pattern: {pat!r}")

    if len(parts) == 1:
        return None, None, sec
    if len(parts) == 2:
        obj = parts[0]
        if obj and not _SELECT_ATOM_RE.fullmatch(obj):
            raise ValueError(f"Invalid LSL select pattern: {pat!r}")
        return None, (obj or None), sec

    arch, obj = parts[0], parts[1]
    if arch and not _SELECT_ATOM_RE.fullmatch(arch):
        raise ValueError(f"Invalid LSL select pattern: {pat!r}")
    if obj and not _SELECT_ATOM_RE.fullmatch(obj):
        raise ValueError(f"Invalid LSL select pattern: {pat!r}")
    return (arch or None), (obj or None), sec


def _validate_select_pattern(pat: str) -> str:
    _parse_select_parts(pat)
    return pat


def _select_section_part(pat: str) -> str:
    try:
        return _parse_select_parts(pat)[2]
    except ValueError:
        return pat.strip()


def _sanitize_source_name(source_name: str) -> str:
    cleaned = re.sub(r"[\x00-\x1f\x7f]+", " ", source_name)
    while "*/" in cleaned or "/*" in cleaned:
        cleaned = cleaned.replace("*/", "").replace("/*", "")
    return cleaned.strip() or "input.lsl"


def _parse_mem_ref(raw: str | None) -> tuple[str | None, int | None]:
    if not raw:
        return None, None
    s = raw.strip().strip('"')
    if "\n" in s or "\r" in s:
        raise ValueError(f"Invalid LSL memory reference: {raw!r}")
    m = re.fullmatch(r"mem:([A-Za-z_][A-Za-z0-9_]*)", s)
    if m:
        return m.group(1), None
    if re.fullmatch(r"0[xX][0-9a-fA-F]+|\d+", s):
        return None, int(s, 0)
    if _IDENT_RE.fullmatch(s):
        return s, None
    # Allow pure constant address arithmetic (e.g. 0x80000000 + 0x100) without identifiers
    if not re.search(r"[A-Za-z_]", re.sub(r"0[xX][0-9a-fA-F]+", "", s)):
        try:
            return None, _eval_int_expr(s, allow_size_suffix=True)
        except ValueError:
            pass
    raise ValueError(f"Invalid LSL memory reference: {raw!r}")


def _default_builtin_lsl_dir(script_root: Path | None = None) -> Path | None:
    """Locate the bundled AURIX derivative LSL library alongside this script."""
    root = (
        script_root.resolve()
        if script_root is not None
        else Path(__file__).resolve().parent.parent
    )
    for rel_parts in (
        ("bsp", "common", "lsl"),
        ("share", "rustauto", "bsp", "common", "lsl"),
    ):
        cur = root
        symlinked = False
        for part in rel_parts:
            cur = cur / part
            if cur.is_symlink():
                symlinked = True
                break
        if symlinked or not cur.is_dir():
            continue
        return cur.resolve()
    return None


def _resolve_include_path(
    rel_path: str,
    file_name: str,
    line: int,
    inc_base_dir: Path | None,
    root_base_dir: Path | None,
    include_dirs: Sequence[Path],
    allowed_roots: tuple[Path, ...],
    diagnostics: list[Diagnostic],
    builtin_lsl_dir: Path | None = None,
) -> Path | None:
    """Resolve an LSL include or C #include path within sandboxed root directories."""
    rel = Path(rel_path)
    if rel.is_absolute():
        diagnostics.append(
            Diagnostic(
                severity="error",
                file=file_name,
                line=line,
                code="disallowed-include",
                message=f"Absolute LSL include path is not allowed: {rel_path!r}",
            )
        )
        return None

    search_dirs: list[Path] = []
    if inc_base_dir is not None:
        search_dirs.append(inc_base_dir.resolve())
    if root_base_dir is not None and root_base_dir not in search_dirs:
        search_dirs.append(root_base_dir)
    for d in include_dirs:
        rd = d.resolve()
        if rd not in search_dirs:
            search_dirs.append(rd)
    if builtin_lsl_dir is not None:
        rb = builtin_lsl_dir.resolve()
        if rb not in search_dirs:
            search_dirs.append(rb)

    if not search_dirs:
        diagnostics.append(
            Diagnostic(
                severity="error",
                file=file_name,
                line=line,
                code="missing-include",
                message=f"Cannot find include file {rel_path!r} (searched: <no search directories configured>)",
                hint="pass -I <dir> to specify include search directories",
            )
        )
        return None

    def _within_allowed(path: Path) -> bool:
        return any(path.is_relative_to(allowed) for allowed in allowed_roots)

    primary_dir = search_dirs[0]
    primary_target = (primary_dir / rel).resolve()
    if allowed_roots and not _within_allowed(primary_target):
        diagnostics.append(
            Diagnostic(
                severity="error",
                file=file_name,
                line=line,
                code="disallowed-include",
                message=f"LSL include path {rel_path!r} resolves outside allowed root directories: {primary_target}",
            )
        )
        return None
    if primary_target.is_file():
        return primary_target

    for inc_root in search_dirs[1:]:
        candidate = (inc_root / rel).resolve()
        if allowed_roots and not _within_allowed(candidate):
            if ".." not in rel.parts:
                diagnostics.append(
                    Diagnostic(
                        severity="error",
                        file=file_name,
                        line=line,
                        code="disallowed-include",
                        message=f"LSL include path {rel_path!r} resolves outside allowed root directories: {candidate}",
                    )
                )
                return None
            continue
        if candidate.is_file():
            return candidate

    searched = ", ".join(str(d) for d in search_dirs)
    diagnostics.append(
        Diagnostic(
            severity="error",
            file=file_name,
            line=line,
            code="missing-include",
            message=f"Cannot find include file {rel_path!r} (searched: {searched})",
            hint="pass -I <dir> to specify include search directories",
        )
    )
    return None


@dataclass
class _MacroDef:
    name: str
    body: str
    params: list[str] | None = None  # None for object-like macros


class _MacroExpansionLimitError(ValueError):
    """Raised when macro expansion exceeds step or output-size budgets."""


class _LslPreprocessor:
    """Line-preserving C preprocessor for TASKING LSL files."""

    _MAX_INCLUDE_DEPTH = 64
    _MAX_MACRO_EXPANSIONS = 10_000
    _MAX_EXPANDED_LINE_LEN = 65_536
    _MAX_TOTAL_EXPANDED_CHARS = 4 * 1024 * 1024

    def __init__(
        self,
        root_base_dir: Path | None,
        include_dirs: Sequence[Path],
        allow_unsupported: bool,
        diagnostics: list[Diagnostic],
        initial_defines: Mapping[str, str] | None = None,
        builtin_lsl_dir: Path | None = None,
    ) -> None:
        self.root_base_dir = root_base_dir.resolve() if root_base_dir is not None else None
        self.include_dirs = [Path(d).resolve() for d in include_dirs]
        self.builtin_lsl_dir = (
            builtin_lsl_dir.resolve() if builtin_lsl_dir is not None else None
        )
        self.allowed_roots: tuple[Path, ...] = tuple(
            r
            for r in (self.root_base_dir, *self.include_dirs, self.builtin_lsl_dir)
            if r is not None
        )
        self.allow_unsupported = allow_unsupported
        self.diagnostics = diagnostics
        self.macros: dict[str, _MacroDef] = {}
        self._macro_expansions = 0
        self._total_expanded_chars = 0
        self._aborted = False
        if initial_defines:
            for k, v in initial_defines.items():
                self.macros[k] = _MacroDef(name=k, body=str(v))

    def _abort_macro_limit(self, file_name: str, line: int, message: str) -> None:
        self.diagnostics.append(
            Diagnostic(
                severity="error",
                file=file_name,
                line=line,
                code="macro-limit",
                message=message,
            )
        )
        self._aborted = True

    def _report_unsupported(self, file_name: str, line: int, code: str, message: str) -> None:
        self.diagnostics.append(
            _build_unsupported_diagnostic(
                file_name,
                line,
                code,
                message,
                allow_unsupported=self.allow_unsupported,
            )
        )

    def _strip_comments_preserving_lines(
        self, text: str, file_name: str
    ) -> list[tuple[int, str]]:
        """Return list of (1-based line_no, line_text) with // and /* */ stripped."""
        out_lines: list[tuple[int, str]] = []
        buf: list[str] = []
        line = 1
        i = 0
        n = len(text)
        in_str = False

        while i < n:
            ch = text[i]
            if in_str:
                buf.append(ch)
                if ch == "\\" and i + 1 < n:
                    i += 1
                    buf.append(text[i])
                    if text[i] == "\n":
                        out_lines.append((line, "".join(buf[:-1])))
                        buf = []
                        line += 1
                    i += 1
                    continue
                if ch == '"':
                    in_str = False
                elif ch == "\n":
                    out_lines.append((line, "".join(buf[:-1])))
                    buf = []
                    line += 1
                i += 1
                continue

            if ch == '"':
                in_str = True
                buf.append(ch)
                i += 1
                continue

            if ch == "/" and i + 1 < n and text[i + 1] == "/":
                i += 2
                while i < n and text[i] != "\n":
                    i += 1
                continue

            if ch == "/" and i + 1 < n and text[i + 1] == "*":
                start_line = line
                i += 2
                closed = False
                buf.append(" ")
                while i + 1 < n:
                    if text[i] == "\n":
                        out_lines.append((line, "".join(buf)))
                        buf = []
                        line += 1
                    if text[i] == "*" and text[i + 1] == "/":
                        i += 2
                        closed = True
                        break
                    i += 1
                if not closed:
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=start_line,
                            code="syntax-error",
                            message="Unterminated block comment '/*'",
                        )
                    )
                    break
                continue

            if ch == "\r":
                i += 1
                continue

            if ch == "\n":
                out_lines.append((line, "".join(buf)))
                buf = []
                line += 1
                i += 1
                continue

            buf.append(ch)
            i += 1

        if buf or not out_lines:
            out_lines.append((line, "".join(buf)))
        return out_lines

    def _consume_macro_step(self, name: str) -> None:
        self._macro_expansions += 1
        if self._macro_expansions > self._MAX_MACRO_EXPANSIONS:
            raise _MacroExpansionLimitError(
                f"Macro expansion limit ({self._MAX_MACRO_EXPANSIONS} steps) exceeded while expanding {name!r}"
            )

    def _substitute_macro_params(
        self, name: str, body: str, param_map: dict[str, str]
    ) -> str:
        running_len = len(body)
        if running_len > self._MAX_EXPANDED_LINE_LEN:
            raise _MacroExpansionLimitError(
                f"Expanded macro {name!r} exceeds maximum line length ({self._MAX_EXPANDED_LINE_LEN} chars)"
            )

        def _repl(m: re.Match[str]) -> str:
            nonlocal running_len
            tok = m.group(0)
            rep = param_map.get(tok)
            if rep is None:
                return tok
            running_len += len(rep) - len(tok)
            if running_len > self._MAX_EXPANDED_LINE_LEN:
                raise _MacroExpansionLimitError(
                    f"Expanded macro {name!r} exceeds maximum line length ({self._MAX_EXPANDED_LINE_LEN} chars)"
                )
            return rep

        return re.sub(r"\b[A-Za-z_][A-Za-z0-9_]*\b", _repl, body)

    def _expand_macros(
        self,
        text: str,
        seen: frozenset[str] = frozenset(),
        *,
        _top_level: bool = True,
    ) -> str:
        """Expand defined macros in text while preserving string literals."""
        if not self.macros:
            return text
        if len(text) > self._MAX_EXPANDED_LINE_LEN:
            raise _MacroExpansionLimitError(
                f"Macro expansion input exceeds maximum line length ({self._MAX_EXPANDED_LINE_LEN} chars)"
            )
        out: list[str] = []
        out_len = 0

        def _append(chunk: str) -> None:
            nonlocal out_len
            out_len += len(chunk)
            if out_len > self._MAX_EXPANDED_LINE_LEN:
                raise _MacroExpansionLimitError(
                    f"Expanded line exceeds maximum length ({self._MAX_EXPANDED_LINE_LEN} chars)"
                )
            if _top_level and self._total_expanded_chars + out_len > self._MAX_TOTAL_EXPANDED_CHARS:
                raise _MacroExpansionLimitError(
                    f"Total macro-expanded output exceeds maximum budget ({self._MAX_TOTAL_EXPANDED_CHARS} chars)"
                )
            out.append(chunk)

        i = 0
        n = len(text)
        while i < n:
            ch = text[i]
            if ch == '"':
                start = i
                i += 1
                while i < n:
                    if text[i] == "\\" and i + 1 < n:
                        i += 2
                        continue
                    if text[i] == '"':
                        i += 1
                        break
                    i += 1
                _append(text[start:i])
                continue
            if ch.isalpha() or ch == "_":
                start = i
                i += 1
                while i < n and (text[i].isalnum() or text[i] == "_"):
                    i += 1
                ident = text[start:i]
                mdef = self.macros.get(ident)
                if mdef is None or ident in seen:
                    _append(ident)
                    continue
                if mdef.params is None:
                    self._consume_macro_step(ident)
                    _append(
                        self._expand_macros(
                            mdef.body, seen | {ident}, _top_level=False
                        )
                    )
                    continue
                # Function-like macro invocation: must be followed by '('
                j = i
                while j < n and text[j] in " \t":
                    j += 1
                if j >= n or text[j] != "(":
                    _append(ident)
                    continue
                # Parse arguments respecting nested parentheses and strings
                j += 1
                args: list[str] = []
                arg_buf: list[str] = []
                depth = 1
                while j < n and depth > 0:
                    c = text[j]
                    if c == '"':
                        arg_buf.append(c)
                        j += 1
                        while j < n:
                            arg_buf.append(text[j])
                            if text[j] == "\\" and j + 1 < n:
                                j += 1
                                arg_buf.append(text[j])
                                j += 1
                                continue
                            if text[j] == '"':
                                j += 1
                                break
                            j += 1
                        continue
                    if c == "(":
                        depth += 1
                        arg_buf.append(c)
                    elif c == ")":
                        depth -= 1
                        if depth == 0:
                            if arg_buf or args or mdef.params:
                                args.append("".join(arg_buf).strip())
                        else:
                            arg_buf.append(c)
                    elif c == "," and depth == 1:
                        args.append("".join(arg_buf).strip())
                        arg_buf = []
                    else:
                        arg_buf.append(c)
                    j += 1
                if depth != 0 or len(args) != len(mdef.params):
                    _append(ident)
                    continue
                i = j
                self._consume_macro_step(ident)
                expanded_args = [
                    self._expand_macros(a, seen, _top_level=False) for a in args
                ]
                param_map = dict(zip(mdef.params, expanded_args, strict=True))
                sub = self._substitute_macro_params(ident, mdef.body, param_map)
                _append(self._expand_macros(sub, seen | {ident}, _top_level=False))
                continue
            _append(ch)
            i += 1
        result = "".join(out)
        if _top_level:
            self._total_expanded_chars += len(result)
            if self._total_expanded_chars > self._MAX_TOTAL_EXPANDED_CHARS:
                raise _MacroExpansionLimitError(
                    f"Total macro-expanded output exceeds maximum budget ({self._MAX_TOTAL_EXPANDED_CHARS} chars)"
                )
        return result

    def _eval_if_expr(self, expr: str, file_name: str, line: int) -> bool:
        """Evaluate a C preprocessor #if / #elif constant expression."""
        # Step 1: resolve defined(X) and defined X before macro expansion
        def _repl_defined(m: re.Match[str]) -> str:
            sym = m.group(1) or m.group(2)
            return "1" if sym in self.macros else "0"

        step1 = re.sub(
            r"\bdefined\s*\(\s*([A-Za-z_][A-Za-z0-9_]*)\s*\)|\bdefined\s+([A-Za-z_][A-Za-z0-9_]*)\b",
            _repl_defined,
            expr,
        )
        # Reject malformed 'defined' without identifier
        if re.search(r"\bdefined\b", step1):
            self._report_unsupported(
                file_name,
                line,
                "unsupported-preproc",
                f"Malformed 'defined' operator in #if expression: {expr!r}",
            )
            return False

        # Step 2: expand remaining macros
        try:
            step2 = self._expand_macros(step1)
        except _MacroExpansionLimitError as exc:
            self._abort_macro_limit(file_name, line, str(exc))
            return False

        # Reject undefined function-like calls such as foo(1) or floating-point/string literals
        if re.search(r'"|\'|\b\d+\.\d+', step2) or re.search(r"\b[A-Za-z_][A-Za-z0-9_]*\s*\(", step2):
            self._report_unsupported(
                file_name,
                line,
                "unsupported-preproc",
                f"Unsupported #if expression: {expr!r}",
            )
            return False

        # Step 3: replace remaining bare identifiers with 0 (C preprocessor rule)
        step3 = re.sub(
            r"(?<!0[xX])\b[A-Za-z_][A-Za-z0-9_]*\b",
            "0",
            step2,
        )
        try:
            return _eval_int_expr(step3, allow_size_suffix=False) != 0
        except ValueError as exc:
            self._report_unsupported(
                file_name,
                line,
                "unsupported-preproc",
                f"Unsupported #if expression {expr!r}: {exc}",
            )
            return False

    def preprocess(
        self,
        text: str,
        file_name: str = "<input>",
        base_dir: Path | None = None,
        _include_stack: tuple[Path, ...] = (),
    ) -> list[SourceLine]:
        if self._aborted:
            return []
        raw_lines = self._strip_comments_preserving_lines(text, file_name)
        out: list[SourceLine] = []
        # Conditional stack entries: (parent_active, branch_taken, current_active, seen_else, start_line)
        cond_stack: list[list[object]] = []

        def is_active() -> bool:
            return all(bool(frame[2]) for frame in cond_stack)

        idx = 0
        total = len(raw_lines)
        while idx < total:
            line_no, line_text = raw_lines[idx]
            idx += 1

            stripped = line_text.lstrip()
            if not stripped.startswith("#"):
                if is_active():
                    try:
                        expanded = self._expand_macros(line_text)
                    except _MacroExpansionLimitError as exc:
                        self._abort_macro_limit(file_name, line_no, str(exc))
                        return []
                    out.append(SourceLine(expanded, file_name, line_no, base_dir))
                continue

            # Join backslash-continued preprocessor directive lines
            directive_buf = stripped[1:]
            while directive_buf.endswith("\\") and idx < total:
                directive_buf = directive_buf[:-1] + raw_lines[idx][1]
                idx += 1

            directive_str = directive_buf.strip()
            if not directive_str:
                continue  # null directive '#'

            m = re.match(r"([A-Za-z_][A-Za-z0-9_]*)(.*)", directive_str, re.DOTALL)
            if not m:
                self._report_unsupported(
                    file_name,
                    line_no,
                    "unsupported-directive",
                    f"Malformed preprocessor directive: #{directive_str}",
                )
                continue

            kw = m.group(1)
            rest = m.group(2).strip()

            if kw == "ifdef":
                parent_act = is_active()
                if not _IDENT_RE.fullmatch(rest):
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line_no,
                            code="syntax-error",
                            message=f"Expected macro name after #ifdef, found {rest!r}",
                        )
                    )
                    taken = False
                else:
                    taken = parent_act and (rest in self.macros)
                cond_stack.append([parent_act, taken, taken, False, line_no])
                continue

            if kw == "ifndef":
                parent_act = is_active()
                if not _IDENT_RE.fullmatch(rest):
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line_no,
                            code="syntax-error",
                            message=f"Expected macro name after #ifndef, found {rest!r}",
                        )
                    )
                    taken = False
                else:
                    taken = parent_act and (rest not in self.macros)
                cond_stack.append([parent_act, taken, taken, False, line_no])
                continue

            if kw == "if":
                parent_act = is_active()
                taken = parent_act and self._eval_if_expr(rest, file_name, line_no)
                if self._aborted:
                    return []
                cond_stack.append([parent_act, taken, taken, False, line_no])
                continue

            if kw == "elif":
                if not cond_stack:
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line_no,
                            code="syntax-error",
                            message="#elif without matching #if",
                        )
                    )
                    continue
                frame = cond_stack[-1]
                if frame[3]:
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line_no,
                            code="syntax-error",
                            message="#elif after #else",
                        )
                    )
                    continue
                parent_act = bool(frame[0])
                already_taken = bool(frame[1])
                if parent_act and not already_taken:
                    now_taken = self._eval_if_expr(rest, file_name, line_no)
                    if self._aborted:
                        return []
                    frame[1] = now_taken
                    frame[2] = now_taken
                else:
                    frame[2] = False
                continue

            if kw == "else":
                if not cond_stack:
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line_no,
                            code="syntax-error",
                            message="#else without matching #if",
                        )
                    )
                    continue
                frame = cond_stack[-1]
                if frame[3]:
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line_no,
                            code="syntax-error",
                            message="Duplicate #else directive",
                        )
                    )
                    continue
                frame[3] = True
                parent_act = bool(frame[0])
                already_taken = bool(frame[1])
                frame[2] = parent_act and not already_taken
                frame[1] = True
                continue

            if kw == "endif":
                if not cond_stack:
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line_no,
                            code="syntax-error",
                            message="#endif without matching #if",
                        )
                    )
                    continue
                cond_stack.pop()
                continue

            if not is_active():
                continue

            if kw == "define":
                # Check function-like macro: NAME(p1, p2) body (no space before '(')
                fm = re.match(r"([A-Za-z_][A-Za-z0-9_]*)\(([^)]*)\)(.*)", rest, re.DOTALL)
                if fm:
                    mname = fm.group(1)
                    raw_params = fm.group(2).strip()
                    mbody = fm.group(3).strip()
                    if "..." in raw_params:
                        self._report_unsupported(
                            file_name,
                            line_no,
                            "unsupported-preproc",
                            f"Variadic macro {mname!r} is not supported",
                        )
                        continue
                    params = [p.strip() for p in raw_params.split(",") if p.strip()] if raw_params else []
                    if any(not _IDENT_RE.fullmatch(p) for p in params):
                        self.diagnostics.append(
                            Diagnostic(
                                severity="error",
                                file=file_name,
                                line=line_no,
                                code="syntax-error",
                                message=f"Invalid macro parameter list for {mname!r}: {raw_params!r}",
                            )
                        )
                        continue
                    self.macros[mname] = _MacroDef(name=mname, body=mbody, params=params)
                    continue
                om = re.match(r"([A-Za-z_][A-Za-z0-9_]*)(?:\s+(.*))?", rest, re.DOTALL)
                if not om:
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line_no,
                            code="syntax-error",
                            message=f"Invalid #define directive: {rest!r}",
                        )
                    )
                    continue
                mname = om.group(1)
                mbody = (om.group(2) or "").strip()
                self.macros[mname] = _MacroDef(name=mname, body=mbody, params=None)
                continue

            if kw == "undef":
                if not _IDENT_RE.fullmatch(rest):
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line_no,
                            code="syntax-error",
                            message=f"Expected macro name after #undef, found {rest!r}",
                        )
                    )
                    continue
                self.macros.pop(rest, None)
                continue

            if kw == "include":
                try:
                    inc_spec = self._expand_macros(rest).strip()
                except _MacroExpansionLimitError as exc:
                    self._abort_macro_limit(file_name, line_no, str(exc))
                    return []
                im = re.fullmatch(r'"([^"]+)"|<([^>]+)>', inc_spec)
                if not im:
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line_no,
                            code="syntax-error",
                            message=f"Invalid #include path: {rest!r}",
                        )
                    )
                    continue
                rel_path = im.group(1) or im.group(2)
                target = _resolve_include_path(
                    rel_path=rel_path,
                    file_name=file_name,
                    line=line_no,
                    inc_base_dir=base_dir,
                    root_base_dir=self.root_base_dir,
                    include_dirs=self.include_dirs,
                    allowed_roots=self.allowed_roots,
                    diagnostics=self.diagnostics,
                    builtin_lsl_dir=self.builtin_lsl_dir,
                )
                if target is None:
                    continue
                if target in _include_stack or len(_include_stack) >= self._MAX_INCLUDE_DEPTH:
                    self.diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line_no,
                            code="syntax-error",
                            message=f"Recursive #include detected for {rel_path!r}",
                        )
                    )
                    continue
                inc_text = target.read_text(encoding="utf-8")
                out.extend(
                    self.preprocess(
                        inc_text,
                        file_name=str(target),
                        base_dir=target.parent,
                        _include_stack=(*_include_stack, target),
                    )
                )
                if self._aborted:
                    return []
                continue

            if kw == "error":
                self.diagnostics.append(
                    Diagnostic(
                        severity="error",
                        file=file_name,
                        line=line_no,
                        code="preproc-error",
                        message=f"#error {rest}".strip(),
                    )
                )
                continue

            self._report_unsupported(
                file_name,
                line_no,
                "unsupported-directive",
                f"Unsupported preprocessor directive: #{kw}",
            )

        for frame in cond_stack:
            self.diagnostics.append(
                Diagnostic(
                    severity="error",
                    file=file_name,
                    line=int(frame[4]),  # type: ignore[arg-type]
                    code="syntax-error",
                    message="Unterminated #if/#ifdef/#ifndef conditional block (missing #endif)",
                )
            )
        return out


def tokenize_lines(
    source_lines: Sequence[SourceLine],
    diagnostics: list[Diagnostic] | None = None,
) -> list[Token]:
    """Tokenize preprocessed SourceLines while preserving exact file and line attribution."""
    tokens: list[Token] = []
    last_file = "<input>"
    last_line = 1
    last_dir: Path | None = None

    for sl in source_lines:
        text = sl.text
        file_name = sl.file
        line = sl.line
        base_dir = sl.base_dir
        last_file, last_line, last_dir = file_name, line, base_dir
        n = len(text)
        i = 0

        while i < n:
            ch = text[i]

            if ch in " \t\r\f\v\n":
                i += 1
                continue

            if ch == "/" and i + 1 < n and text[i + 1] == "/":
                break

            if ch == '"':
                i += 1
                buf: list[str] = []
                closed = False
                while i < n:
                    c = text[i]
                    if c == "\\" and i + 1 < n:
                        buf.append(text[i + 1])
                        i += 2
                        continue
                    if c == '"':
                        i += 1
                        closed = True
                        break
                    buf.append(c)
                    i += 1
                if not closed and diagnostics is not None:
                    diagnostics.append(
                        Diagnostic(
                            severity="error",
                            file=file_name,
                            line=line,
                            code="syntax-error",
                            message="Unterminated string literal",
                        )
                    )
                tokens.append(Token("STRING", "".join(buf), file_name, line, base_dir))
                continue

            if ch.isdigit():
                start = i
                if ch == "0" and i + 1 < n and text[i + 1] in "xX":
                    i += 2
                    while i < n and text[i] in "0123456789abcdefABCDEF":
                        i += 1
                else:
                    while i < n and text[i].isdigit():
                        i += 1
                if i < n and text[i] in "kKmMgG" and (
                    i + 1 == n or not (text[i + 1].isalnum() or text[i + 1] == "_")
                ):
                    i += 1
                tokens.append(Token("NUMBER", text[start:i], file_name, line, base_dir))
                continue

            if ch.isalpha() or ch == "_" or (
                ch == "." and i + 1 < n and (text[i + 1].isalpha() or text[i + 1] == "_")
            ):
                start = i
                i += 1
                while i < n and (text[i].isalnum() or text[i] in "_."):
                    i += 1
                tokens.append(Token("IDENT", text[start:i], file_name, line, base_dir))
                continue

            if ch == "." and i + 1 < n and text[i + 1] == ".":
                tokens.append(Token("PUNCT", "..", file_name, line, base_dir))
                i += 2
                continue

            if ch in "{}()[];,=:+-*/<>|&!~?":
                tokens.append(Token("PUNCT", ch, file_name, line, base_dir))
                i += 1
                continue

            if diagnostics is not None:
                diagnostics.append(
                    Diagnostic(
                        severity="error",
                        file=file_name,
                        line=line,
                        code="syntax-error",
                        message=f"Unexpected character {ch!r}",
                    )
                )
            i += 1

    tokens.append(Token("EOF", "", last_file, last_line, last_dir))
    return tokens


SUPPORTED_GROUP_ATTRS = frozenset(
    {
        "ordered",
        "contiguous",
        "priority",
        "run_addr",
        "load_addr",
        "align",
        "size",
        "reserved",
        "fill",
        "copy",
        "nocopy",
    }
)

SUPPORTED_OVERLAY_ATTRS = frozenset(
    {
        "ordered",
        "contiguous",
        "priority",
        "run_addr",
        "load_addr",
        "align",
        "copy",
        "nocopy",
    }
)

SUPPORTED_SPECIAL_ATTRS = frozenset({"size", "min_size", "align", "mem", "fixed", "id"})


def _extract_core_idx(name: str | None) -> str | None:
    if not name:
        return None
    m = re.search(r"(?:tc|core|cpu)(\d+)", name, re.IGNORECASE)
    if m:
        return m.group(1)
    m2 = re.search(r"(\d+)$", name)
    return m2.group(1) if m2 else None


class _LslParser:
    def __init__(
        self,
        tokens: list[Token],
        root_base_dir: Path | None,
        include_dirs: Sequence[Path],
        allow_unsupported: bool,
        diagnostics: list[Diagnostic],
        preprocessor: _LslPreprocessor | None = None,
        builtin_lsl_dir: Path | None = None,
    ) -> None:
        self.tokens = tokens
        self.pos = 0
        self.root_base_dir = root_base_dir.resolve() if root_base_dir is not None else None
        self.include_dirs = [Path(d).resolve() for d in include_dirs]
        self.builtin_lsl_dir = (
            builtin_lsl_dir.resolve() if builtin_lsl_dir is not None else None
        )
        self.allowed_roots: tuple[Path, ...] = tuple(
            r
            for r in (self.root_base_dir, *self.include_dirs, self.builtin_lsl_dir)
            if r is not None
        )
        self.allow_unsupported = allow_unsupported
        self.diagnostics = diagnostics
        self.preprocessor = preprocessor or _LslPreprocessor(
            root_base_dir=root_base_dir,
            include_dirs=include_dirs,
            allow_unsupported=allow_unsupported,
            diagnostics=diagnostics,
            builtin_lsl_dir=self.builtin_lsl_dir,
        )
        self.seen_files: set[Path] = set()
        self.model = LslModel()
        self._anon_group_counter = 0
        self._core_stack: list[str] = []

    def _active_core(self) -> str | None:
        return self._core_stack[-1] if self._core_stack else None

    def _active_core_idx(self) -> str | None:
        return _extract_core_idx(self._active_core())

    def _peek(self, offset: int = 0) -> Token:
        idx = self.pos + offset
        if idx >= len(self.tokens):
            return self.tokens[-1]
        return self.tokens[idx]

    def _next(self) -> Token:
        tok = self._peek()
        if self.pos < len(self.tokens) - 1:
            self.pos += 1
        return tok

    def _match(self, kind: str, value: str | None = None) -> Token | None:
        tok = self._peek()
        if tok.kind == kind and (value is None or tok.value == value):
            return self._next()
        return None

    def _report_unsupported(self, tok: Token, code: str, message: str) -> None:
        self.diagnostics.append(
            _build_unsupported_diagnostic(
                tok.file,
                tok.line,
                code,
                message,
                allow_unsupported=self.allow_unsupported,
            )
        )

    def _report_error(
        self, tok: Token, code: str, message: str, hint: str | None = None
    ) -> None:
        self.diagnostics.append(
            Diagnostic(
                severity="error",
                file=tok.file,
                line=tok.line,
                code=code,
                message=message,
                hint=hint,
            )
        )

    def _skip_balanced(self, open_ch: str, close_ch: str) -> None:
        start_tok = self._next()  # consume open_ch
        depth = 1
        while self._peek().kind != "EOF":
            tok = self._next()
            if tok.kind == "PUNCT" and tok.value == open_ch:
                depth += 1
            elif tok.kind == "PUNCT" and tok.value == close_ch:
                depth -= 1
                if depth == 0:
                    return
        self._report_error(
            start_tok, "syntax-error", f"Unmatched '{open_ch}' before end of file"
        )

    def _skip_statement_or_block(self) -> None:
        while self._peek().kind != "EOF":
            tok = self._peek()
            if tok.kind == "PUNCT" and tok.value == ";":
                self._next()
                return
            if tok.kind == "PUNCT" and tok.value == "{":
                self._skip_balanced("{", "}")
                self._match("PUNCT", ";")
                return
            if tok.kind == "PUNCT" and tok.value == "}":
                return
            if tok.kind == "PUNCT" and tok.value == "(":
                self._skip_balanced("(", ")")
                continue
            self._next()

    def _collect_paren_attrs(self) -> list[tuple[Token, str, str | None]]:
        """Parse `(key = val, flag, ...)` into list of (key_token, key_name, raw_val_or_None)."""
        attrs: list[tuple[Token, str, str | None]] = []
        open_tok = self._match("PUNCT", "(")
        if not open_tok:
            return attrs

        while self._peek().kind != "EOF":
            if self._match("PUNCT", ")"):
                return attrs
            if self._match("PUNCT", ","):
                continue

            key_tok = self._peek()
            if key_tok.kind != "IDENT":
                self._report_error(
                    key_tok,
                    "syntax-error",
                    f"Expected attribute name, found {key_tok.value!r}",
                )
                # Advance to next comma or closing paren
                while self._peek().kind != "EOF" and not (
                    self._peek().kind == "PUNCT" and self._peek().value in (",", ")")
                ):
                    self._next()
                continue

            self._next()
            if self._match("PUNCT", "="):
                val_parts: list[str] = []
                prev_tok: Token | None = None
                paren_depth = 0
                bracket_depth = 0
                while self._peek().kind != "EOF":
                    t = self._peek()
                    if (
                        paren_depth == 0
                        and bracket_depth == 0
                        and t.kind == "PUNCT"
                        and t.value in (",", ")")
                    ):
                        break
                    self._next()
                    if t.kind == "PUNCT" and t.value == "(":
                        paren_depth += 1
                    elif t.kind == "PUNCT" and t.value == ")":
                        paren_depth -= 1
                    elif t.kind == "PUNCT" and t.value == "[":
                        bracket_depth += 1
                    elif t.kind == "PUNCT" and t.value == "]":
                        bracket_depth -= 1
                    if (
                        prev_tok is not None
                        and prev_tok.kind in ("IDENT", "NUMBER", "STRING")
                        and t.kind in ("IDENT", "NUMBER", "STRING")
                    ):
                        val_parts.append(" ")
                    val_parts.append(t.value)
                    prev_tok = t
                attrs.append((key_tok, key_tok.value, "".join(val_parts).strip()))
            else:
                attrs.append((key_tok, key_tok.value, None))

        self._report_error(open_tok, "syntax-error", "Unmatched '(' in attribute list")
        return attrs

    def _resolve_include(self, rel_path: str, inc_tok: Token) -> Path | None:
        return _resolve_include_path(
            rel_path=rel_path,
            file_name=inc_tok.file,
            line=inc_tok.line,
            inc_base_dir=inc_tok.base_dir,
            root_base_dir=self.root_base_dir,
            include_dirs=self.include_dirs,
            allowed_roots=self.allowed_roots,
            diagnostics=self.diagnostics,
            builtin_lsl_dir=self.builtin_lsl_dir,
        )

    def _parse_include(self) -> None:
        inc_tok = self._next()  # consume 'include'
        rel_path: str | None = None
        if self._peek().kind == "STRING":
            rel_path = self._next().value
        elif self._match("PUNCT", "<"):
            parts: list[str] = []
            while self._peek().kind != "EOF" and not (
                self._peek().kind == "PUNCT" and self._peek().value == ">"
            ):
                parts.append(self._next().value)
            self._match("PUNCT", ">")
            rel_path = "".join(parts)
        else:
            self._report_error(
                self._peek(),
                "syntax-error",
                f"Expected include filename after 'include', found {self._peek().value!r}",
            )
            self._skip_statement_or_block()
            return

        self._match("PUNCT", ";")
        target = self._resolve_include(rel_path, inc_tok)
        if target is None or target in self.seen_files:
            return
        self.seen_files.add(target)
        inc_text = target.read_text(encoding="utf-8")
        inc_lines = self.preprocessor.preprocess(
            inc_text,
            file_name=str(target),
            base_dir=target.parent,
            _include_stack=(target,),
        )
        inc_tokens = tokenize_lines(inc_lines, diagnostics=self.diagnostics)
        # Splice included tokens (without trailing EOF) at current parser position
        if inc_tokens and inc_tokens[-1].kind == "EOF":
            inc_tokens = inc_tokens[:-1]
        if inc_tokens:
            self.tokens[self.pos : self.pos] = inc_tokens

    def _collect_expr_until(self, stop_puncts: set[str]) -> tuple[Token, str]:
        first_tok = self._peek()
        parts: list[str] = []
        prev_tok: Token | None = None
        paren_depth = 0
        while self._peek().kind != "EOF":
            t = self._peek()
            if paren_depth == 0 and t.kind == "PUNCT" and t.value in stop_puncts:
                break
            self._next()
            if t.kind == "PUNCT" and t.value == "(":
                paren_depth += 1
            elif t.kind == "PUNCT" and t.value == ")":
                paren_depth -= 1
            if (
                prev_tok is not None
                and prev_tok.kind in ("IDENT", "NUMBER", "STRING")
                and t.kind in ("IDENT", "NUMBER", "STRING")
            ):
                parts.append(" ")
            parts.append(t.value)
            prev_tok = t
        return first_tok, "".join(parts).strip()

    def _parse_entry(self) -> None:
        self._next()  # consume 'entry'
        tok = self._peek()
        if tok.kind in ("STRING", "IDENT"):
            self.model.entry = self._next().value
        else:
            self._report_error(
                tok, "syntax-error", f"Expected entry symbol, found {tok.value!r}"
            )
        self._match("PUNCT", ";")

    def _parse_memory(self) -> None:
        mem_tok = self._next()  # consume 'memory'
        name_tok = self._peek()
        if name_tok.kind != "IDENT":
            self._report_error(
                name_tok, "syntax-error", f"Expected memory name, found {name_tok.value!r}"
            )
            self._skip_statement_or_block()
            return
        name = self._next().value

        if not self._match("PUNCT", "{"):
            self._report_error(
                self._peek(),
                "syntax-error",
                f"Expected '{{' after 'memory {name}'",
            )
            self._skip_statement_or_block()
            return

        size = 0
        kind = "ram"
        origin: int | None = None
        mapped_core: str | None = None

        while self._peek().kind != "EOF":
            if self._match("PUNCT", "}"):
                break
            tok = self._peek()
            if tok.kind == "PUNCT" and tok.value == ";":
                self._next()
                continue
            if tok.kind == "IDENT" and tok.value == "include":
                self._parse_include()
                continue
            if tok.kind == "PREPROC":
                self._report_unsupported(
                    tok,
                    "unsupported-directive",
                    f"Unsupported preprocessor directive in memory '{name}': {tok.value}",
                )
                self._next()
                continue
            if tok.kind == "IDENT" and tok.value == "size":
                self._next()
                self._match("PUNCT", "=")
                val_tok, raw = self._collect_expr_until({";", "}"})
                if raw:
                    try:
                        size = parse_size(raw)
                    except ValueError as exc:
                        self._report_error(val_tok, "syntax-error", str(exc))
                self._match("PUNCT", ";")
                continue
            if tok.kind == "IDENT" and tok.value == "type":
                self._next()
                self._match("PUNCT", "=")
                val_tok = self._peek()
                if val_tok.kind == "IDENT":
                    tval = self._next().value.lower()
                    kind = "rom" if tval == "rom" else "ram"
                self._match("PUNCT", ";")
                continue
            if tok.kind == "IDENT" and tok.value == "map":
                self._next()
                # Optional map name before '('
                map_name = name
                if self._peek().kind == "IDENT":
                    map_name = self._next().value
                attrs = self._collect_paren_attrs()
                bm_dest: str | None = None
                bm_src_off: int | None = None
                bm_dest_off: int | None = None
                bm_size: int | None = None
                for attr_tok, k, v in attrs:
                    if k == "dest" and v:
                        bm_dest = v
                        if mapped_core is None:
                            cm = re.search(r"bus:([A-Za-z_][A-Za-z0-9_]*):", v)
                            if cm:
                                mapped_core = cm.group(1)
                    elif k == "src_offset" and v:
                        try:
                            bm_src_off = parse_size(v)
                        except ValueError:
                            pass
                    elif k == "size" and v:
                        try:
                            bm_size = parse_size(v)
                        except ValueError:
                            pass
                    elif k in ("dest_offset", "addr") and v:
                        try:
                            parsed_off = parse_size(v)
                            bm_dest_off = parsed_off
                            if origin is None:
                                origin = parsed_off
                        except ValueError:
                            self._report_error(
                                attr_tok,
                                "syntax-error",
                                f"Unsupported map {k} value {v!r} in memory '{name}'",
                            )
                self.model.bus_mappings.append(
                    BusMapping(
                        name=map_name,
                        dest=bm_dest,
                        src_offset=bm_src_off,
                        dest_offset=bm_dest_off,
                        size=bm_size,
                        core=self._active_core(),
                    )
                )
                self._match("PUNCT", ";")
                continue
            if tok.kind == "IDENT" and tok.value in ("mau", "speed", "priority", "fill"):
                self._skip_statement_or_block()
                continue
            # Skip any other unknown memory property cleanly
            self._skip_statement_or_block()

        if size > 0:
            self.model.memories.append(
                MemoryRegion(
                    name=name,
                    origin=origin if origin is not None else 0,
                    size=size,
                    kind=kind,
                    owner_core=self._active_core() or mapped_core,
                )
            )
        elif mem_tok:
            pass

    def _parse_special(
        self,
        inherited_mem: str | None = None,
        core_idx: str | None = None,
    ) -> None:
        kind_tok = self._next()
        kind = kind_tok.value
        name_tok = self._peek()
        if name_tok.kind != "IDENT":
            self._report_error(
                name_tok,
                "syntax-error",
                f"Expected {kind} name, found {name_tok.value!r}",
            )
            self._skip_statement_or_block()
            return
        name = self._next().value
        attrs = self._collect_paren_attrs()
        self._match("PUNCT", ";")

        size: int | None = None
        default_align = 64 if kind == "csa" else 8
        align = default_align
        mem = inherited_mem
        eff_core_idx = core_idx or self._active_core_idx()

        for attr_tok, k, v in attrs:
            if k not in SUPPORTED_SPECIAL_ATTRS:
                self._report_unsupported(
                    attr_tok,
                    "unsupported-attr",
                    f"Unsupported attribute {k!r} on {kind} '{name}'",
                )
                continue
            if k in ("size", "min_size") and v is not None:
                try:
                    size = parse_size(v)
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif k == "align" and v is not None:
                try:
                    align = parse_size(v)
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif k == "mem" and v is not None:
                try:
                    mem = _parse_mem_ref(v)[0]
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))

        if size is not None:
            self.model.specials.append(
                SpecialBlock(
                    kind=kind,
                    name=name,
                    size=size,
                    align=align,
                    mem=mem,
                    core_idx=eff_core_idx,
                )
            )

    def _collect_bracket_filter(self) -> str | None:
        """Consume a balanced `[...]` attribute filter and return its text."""
        if not (self._peek().kind == "PUNCT" and self._peek().value == "["):
            return None
        start_tok = self._next()  # consume '['
        depth = 1
        parts: list[str] = []
        while self._peek().kind != "EOF":
            tok = self._next()
            if tok.kind == "PUNCT" and tok.value == "[":
                depth += 1
                parts.append(tok.value)
            elif tok.kind == "PUNCT" and tok.value == "]":
                depth -= 1
                if depth == 0:
                    return "".join(parts).strip()
                parts.append(tok.value)
            else:
                parts.append(tok.value)
        self._report_error(
            start_tok, "syntax-error", "Unmatched '[' in select attribute filter"
        )
        return "".join(parts).strip()

    def _parse_group(
        self,
        parent: SectionGroup | None = None,
        layout_space: str | None = None,
    ) -> SectionGroup | None:
        grp_tok = self._next()  # consume 'group'
        if self._peek().kind == "IDENT":
            name = self._next().value
        else:
            self._anon_group_counter += 1
            base = parent.name if parent else "group"
            name = f"{base}_sub{self._anon_group_counter}"

        attrs = self._collect_paren_attrs()

        run_mem: str | None = None
        run_addr: int | None = None
        load_mem: str | None = None
        align: int = 4
        ordered = False
        contiguous = False
        priority: int | None = None
        reserved = False
        size: int | None = None
        fill: int | None = None
        explicit_copy = False
        explicit_nocopy = False

        for attr_tok, k, v in attrs:
            if k not in SUPPORTED_GROUP_ATTRS:
                self._report_unsupported(
                    attr_tok,
                    "unsupported-attr",
                    f"Unsupported group attribute {k!r} on group '{name}'",
                )
                continue
            if k == "ordered":
                ordered = True
            elif k == "contiguous":
                contiguous = True
            elif k == "priority":
                if v is None:
                    self._report_error(
                        attr_tok,
                        "syntax-error",
                        f"Expected integer value for priority on group '{name}'",
                    )
                else:
                    try:
                        priority = parse_size(v)
                    except ValueError as exc:
                        self._report_error(attr_tok, "syntax-error", str(exc))
            elif k == "reserved":
                reserved = True
            elif k == "copy":
                explicit_copy = True
                explicit_nocopy = False
            elif k == "nocopy":
                explicit_nocopy = True
                explicit_copy = False
            elif k == "fill":
                if v is None:
                    fill = 0
                else:
                    try:
                        fill = parse_size(v)
                    except ValueError as exc:
                        self._report_error(attr_tok, "syntax-error", str(exc))
            elif k == "align" and v is not None:
                try:
                    align = parse_size(v)
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif k == "size" and v is not None:
                try:
                    size = parse_size(v)
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif k == "run_addr" and v is not None:
                try:
                    rm, ra = _parse_mem_ref(v)
                    run_mem, run_addr = rm, ra
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif k == "load_addr" and v is not None:
                try:
                    lm, _ = _parse_mem_ref(v)
                    load_mem = lm
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))

        # Inherit placement and attributes from parent group if nested
        eff_space = layout_space
        if parent is not None:
            if eff_space is None:
                eff_space = parent.space
            if run_mem is None and run_addr is None:
                run_mem = parent.run_mem
            if explicit_nocopy:
                copy = False
                nocopy = True
            elif explicit_copy:
                copy = True
                nocopy = False
            else:
                copy = parent.copy
                nocopy = parent.nocopy
            if load_mem is None and not nocopy:
                load_mem = parent.load_mem
            ordered = ordered or parent.ordered
            reserved = reserved or parent.reserved
            if fill is None:
                fill = parent.fill
        else:
            copy = explicit_copy
            nocopy = explicit_nocopy

        grp = SectionGroup(
            name=name,
            run_mem=run_mem,
            load_mem=load_mem,
            run_addr=run_addr,
            align=align,
            ordered=ordered,
            contiguous=contiguous,
            priority=priority,
            reserved=reserved,
            size=size,
            fill=fill,
            copy=copy,
            nocopy=nocopy,
            space=eff_space,
            source_file=grp_tok.file,
            source_line=grp_tok.line,
        )

        # Group may terminate with ';' or have a '{ ... }' body
        if self._match("PUNCT", ";"):
            return grp

        if not self._match("PUNCT", "{"):
            self._report_error(
                self._peek(),
                "syntax-error",
                f"Expected '{{' or ';' after group '{name}' header",
            )
            self._skip_statement_or_block()
            return grp

        seen_first_item: str | None = None
        while self._peek().kind != "EOF":
            if self._match("PUNCT", "}"):
                break
            tok = self._peek()
            if tok.kind == "PUNCT" and tok.value == ";":
                self._next()
                continue
            if tok.kind == "IDENT" and tok.value == "include":
                self._parse_include()
                continue
            if tok.kind == "PREPROC":
                self._report_unsupported(
                    tok,
                    "unsupported-directive",
                    f"Unsupported preprocessor directive in group '{name}': {tok.value}",
                )
                self._next()
                continue
            if tok.kind == "IDENT" and tok.value == "group":
                if seen_first_item is None:
                    seen_first_item = "child"
                    grp.selects_before_children = False
                child = self._parse_group(parent=grp, layout_space=eff_space)
                if child is not None:
                    grp.children.append(child)
                continue
            if tok.kind == "IDENT" and tok.value == "select":
                if seen_first_item is None:
                    seen_first_item = "select"
                    grp.selects_before_children = True
                self._parse_select(grp)
                continue
            if tok.kind == "IDENT" and tok.value in ("stack", "csa", "heap"):
                self._parse_special(inherited_mem=grp.run_mem)
                continue
            if tok.kind == "IDENT" and tok.value == "checksum":
                self._parse_checksum(inherited_mem=grp.run_mem)
                continue
            self._report_unsupported(
                tok,
                "unsupported-directive",
                f"Unsupported directive {tok.value!r} inside group '{name}'",
            )
            self._skip_statement_or_block()

        return grp

    def _parse_select(self, grp: SectionGroup) -> None:
        sel_tok = self._next()  # consume 'select'

        # Optional leading TASKING attribute filter: select [r+w] ".data*";
        leading_filter = self._collect_bracket_filter()

        patterns: list[tuple[Token, str | None]] = []
        if self._peek().kind == "STRING":
            patterns.append((self._next(), leading_filter))
            # Allow optional union '|' or ',' between multiple string patterns
            while self._peek().kind == "PUNCT" and self._peek().value in ("|", ","):
                self._next()
                item_filter = self._collect_bracket_filter()
                if self._peek().kind == "STRING":
                    patterns.append(
                        (
                            self._next(),
                            item_filter if item_filter is not None else leading_filter,
                        )
                    )
                else:
                    self._report_error(
                        self._peek(),
                        "syntax-error",
                        f"Expected select pattern string, found {self._peek().value!r}",
                    )
                    break
        elif self._peek().kind == "PUNCT" and self._peek().value == "(":
            open_tok = self._next()
            pending_filter: str | None = None
            while self._peek().kind != "EOF":
                if self._match("PUNCT", ")"):
                    break
                if self._peek().kind == "PUNCT" and self._peek().value in (",", "|"):
                    self._next()
                    pending_filter = None
                    continue
                if self._peek().kind == "PUNCT" and self._peek().value == "[":
                    pending_filter = self._collect_bracket_filter()
                    continue
                if self._peek().kind == "STRING":
                    eff_f = pending_filter if pending_filter is not None else leading_filter
                    patterns.append((self._next(), eff_f))
                    pending_filter = None
                    continue
                self._report_error(
                    self._peek(),
                    "syntax-error",
                    f"Expected select pattern string inside '(...)', found {self._peek().value!r}",
                )
                self._skip_balanced("(", ")") if self._peek().value == "(" else self._next()
                break
            else:
                self._report_error(open_tok, "syntax-error", "Unmatched '(' in select")
        else:
            self._report_unsupported(
                sel_tok,
                "unsupported-directive",
                f"Unsupported 'select' syntax starting with {self._peek().value!r} in group '{grp.name}'",
            )
            self._skip_statement_or_block()
            return

        # Optional trailing attribute filter: select ".text*" (attributes = rx);
        trailing_filter: str | None = None
        if self._peek().kind == "PUNCT" and self._peek().value == "(":
            sel_attrs = self._collect_paren_attrs()
            for _atok, k, v in sel_attrs:
                if k.lower() in ("attributes", "attribute") and v is not None:
                    trailing_filter = v.strip().strip('"')

        self._match("PUNCT", ";")

        for pat_tok, item_filter in patterns:
            try:
                pat = _validate_select_pattern(pat_tok.value)
            except ValueError as exc:
                self._report_error(pat_tok, "syntax-error", str(exc))
                continue
            combined_filter: str | None
            if item_filter and trailing_filter:
                combined_filter = f"{item_filter}+{trailing_filter}"
            else:
                combined_filter = item_filter or trailing_filter
            grp.selects.append(
                SelectRule(
                    pattern=pat,
                    attr_filter=combined_filter,
                    source_file=pat_tok.file,
                    source_line=pat_tok.line,
                )
            )

    def _parse_checksum(self, inherited_mem: str | None = None) -> None:
        cs_tok = self._next()  # consume 'checksum'
        if self._peek().kind in ("IDENT", "STRING"):
            raw_name = self._next().value
        else:
            raw_name = f"crc_{len(self.model.checksums)}"
        name = re.sub(r"[^A-Za-z0-9_]", "_", raw_name)
        if not name or not (name[0].isalpha() or name[0] == "_"):
            name = f"crc_{name}"

        attrs = self._collect_paren_attrs()
        self._match("PUNCT", ";")

        alg_raw: str | None = None
        alg_tok: Token = cs_tok
        start_val: int | str | None = None
        end_val: int | str | None = None
        run_mem: str | None = inherited_mem
        run_addr: int | None = None
        align: int | None = None
        fill = 0xFF
        symbol: str | None = None
        byteorder = "little"
        invert = False
        exclude_self = True

        def _parse_addr_or_sym(v: str, atok: Token, label: str) -> int | str | None:
            cleaned = v.strip().strip('"')
            try:
                return parse_size(cleaned)
            except ValueError:
                if _IDENT_RE.fullmatch(cleaned):
                    return cleaned
                self._report_error(atok, "syntax-error", f"Invalid checksum {label}: {v!r}")
                return None

        for attr_tok, k, v in attrs:
            kl = k.lower()
            if kl in ("algorithm", "algo", "type") and v is not None:
                alg_raw = v.strip().strip('"')
                alg_tok = attr_tok
            elif kl in ("start", "start_addr", "begin") and v is not None:
                start_val = _parse_addr_or_sym(v, attr_tok, k)
            elif kl in ("end", "end_addr") and v is not None:
                end_val = _parse_addr_or_sym(v, attr_tok, k)
            elif kl == "range" and v is not None:
                if ".." in v:
                    lo_s, hi_s = v.split("..", 1)
                    start_val = _parse_addr_or_sym(lo_s, attr_tok, "range start")
                    end_val = _parse_addr_or_sym(hi_s, attr_tok, "range end")
                else:
                    self._report_error(attr_tok, "syntax-error", f"Expected 'START .. END' in range, got {v!r}")
            elif kl in ("run_addr", "mem") and v is not None:
                try:
                    rm, ra = _parse_mem_ref(v)
                    if rm is not None:
                        run_mem = rm
                    if ra is not None:
                        run_addr = ra
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif kl == "align" and v is not None:
                try:
                    align = parse_size(v)
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif kl == "fill" and v is not None:
                try:
                    fill = parse_size(v) & 0xFF
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif kl == "symbol" and v is not None:
                cand = v.strip().strip('"')
                if not _IDENT_RE.fullmatch(cand):
                    self._report_error(attr_tok, "syntax-error", f"Invalid checksum symbol: {cand!r}")
                else:
                    symbol = cand
            elif kl == "byteorder" and v is not None:
                bo = v.strip().strip('"').lower()
                if bo not in ("little", "big"):
                    self._report_error(attr_tok, "syntax-error", f"Invalid checksum byteorder: {v!r}")
                else:
                    byteorder = bo
            elif kl == "invert":
                invert = True if v is None else v.strip().lower() in ("1", "true", "yes")
            elif kl == "exclude_self":
                exclude_self = True if v is None else v.strip().lower() in ("1", "true", "yes")
            else:
                self._report_unsupported(
                    attr_tok,
                    "unsupported-attr",
                    f"Unsupported attribute {k!r} on checksum '{name}'",
                )

        if alg_raw is None:
            self._report_error(cs_tok, "syntax-error", f"Checksum '{name}' missing required 'algorithm' attribute")
            return
        alg_key = alg_raw.lower()
        if alg_key not in SUPPORTED_CHECKSUM_ALGORITHMS:
            self._report_unsupported(
                alg_tok,
                "unsupported-checksum",
                f"Unsupported checksum algorithm {alg_raw!r} on checksum '{name}'",
            )
            return
        canon_alg, width_bytes = SUPPORTED_CHECKSUM_ALGORITHMS[alg_key]

        if start_val is None or end_val is None:
            self._report_error(
                cs_tok,
                "syntax-error",
                f"Checksum '{name}' requires both 'start' and 'end' (or 'range = START .. END')",
            )
            return

        self.model.checksums.append(
            ChecksumDef(
                name=name,
                algorithm=canon_alg,
                start=start_val,
                end=end_val,
                symbol=symbol or f"__CHECKSUM_{name}",
                width_bytes=width_bytes,
                run_mem=run_mem,
                run_addr=run_addr,
                align=align if align is not None else width_bytes,
                fill=fill,
                byteorder=byteorder,
                invert=invert,
                exclude_self=exclude_self,
                source_file=cs_tok.file,
                source_line=cs_tok.line,
            )
        )

    def _parse_overlay(self, layout_space: str | None = None) -> OverlayBlock | None:
        ov_tok = self._next()  # consume 'overlay'
        if self._peek().kind == "IDENT":
            name = self._next().value
        else:
            self._anon_group_counter += 1
            name = f"overlay_{self._anon_group_counter}"

        attrs = self._collect_paren_attrs()

        run_mem: str | None = None
        run_addr: int | None = None
        load_mem: str | None = None
        align = 4
        priority: int | None = None

        for attr_tok, k, v in attrs:
            if k not in SUPPORTED_OVERLAY_ATTRS:
                self._report_unsupported(
                    attr_tok,
                    "unsupported-attr",
                    f"Unsupported overlay attribute {k!r} on overlay '{name}'",
                )
                continue
            if k == "align" and v is not None:
                try:
                    align = parse_size(v)
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif k == "priority":
                if v is None:
                    self._report_error(
                        attr_tok,
                        "syntax-error",
                        f"Expected integer value for priority on overlay '{name}'",
                    )
                else:
                    try:
                        priority = parse_size(v)
                    except ValueError as exc:
                        self._report_error(attr_tok, "syntax-error", str(exc))
            elif k == "run_addr" and v is not None:
                try:
                    rm, ra = _parse_mem_ref(v)
                    run_mem, run_addr = rm, ra
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif k == "load_addr" and v is not None:
                try:
                    lm, _ = _parse_mem_ref(v)
                    load_mem = lm
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))

        if not self._match("PUNCT", "{"):
            self._report_error(
                self._peek(),
                "syntax-error",
                f"Expected '{{' to open overlay '{name}'",
            )
            self._skip_statement_or_block()
            return None

        ov = OverlayBlock(
            name=name,
            run_mem=run_mem,
            load_mem=load_mem,
            run_addr=run_addr,
            align=align,
            priority=priority,
            space=layout_space,
            source_file=ov_tok.file,
            source_line=ov_tok.line,
        )

        # Synthetic parent so child groups inherit overlay run_mem / load_mem / space
        ov_parent = SectionGroup(
            name=name,
            run_mem=run_mem,
            load_mem=load_mem,
            align=align,
            space=layout_space,
            source_file=ov_tok.file,
            source_line=ov_tok.line,
        )

        while self._peek().kind != "EOF":
            if self._match("PUNCT", "}"):
                break
            tok = self._peek()
            if tok.kind == "PUNCT" and tok.value == ";":
                self._next()
                continue
            if tok.kind == "IDENT" and tok.value == "include":
                self._parse_include()
                continue
            if tok.kind == "IDENT" and tok.value == "group":
                child = self._parse_group(parent=ov_parent, layout_space=layout_space)
                if child is not None:
                    ov.groups.extend(_flatten_section_group(child))
                continue
            self._report_unsupported(
                tok,
                "unsupported-directive",
                f"Unsupported directive {tok.value!r} inside overlay '{name}'",
            )
            self._skip_statement_or_block()

        return ov

    def _parse_section_layout(self) -> None:
        self._next()  # consume 'section_layout'
        # Capture optional space specifier (e.g. :vtc:linear, :tc0:linear, mpe:tc1:linear)
        space_parts: list[str] = []
        while self._peek().kind != "EOF" and not (
            self._peek().kind == "PUNCT" and self._peek().value == "{"
        ):
            if self._peek().kind == "PUNCT" and self._peek().value == "(":
                self._skip_balanced("(", ")")
            elif self._peek().kind == "PUNCT" and self._peek().value == ";":
                self._next()
                return
            else:
                space_parts.append(self._next().value)

        layout_space = "".join(space_parts).strip() or None

        if not self._match("PUNCT", "{"):
            self._report_error(
                self._peek(),
                "syntax-error",
                "Expected '{' to open section_layout block",
            )
            return

        while self._peek().kind != "EOF":
            if self._match("PUNCT", "}"):
                break
            tok = self._peek()
            if tok.kind == "PUNCT" and tok.value == ";":
                self._next()
                continue
            if tok.kind == "IDENT" and tok.value == "include":
                self._parse_include()
                continue
            if tok.kind == "PREPROC":
                self._report_unsupported(
                    tok,
                    "unsupported-directive",
                    f"Unsupported preprocessor directive in section_layout: {tok.value}",
                )
                self._next()
                continue
            if tok.kind == "IDENT" and tok.value == "group":
                grp = self._parse_group(parent=None, layout_space=layout_space)
                if grp is not None:
                    self.model.group_tree.append(grp)
                    self.model.layout_items.append(grp)
                    self.model.groups.extend(_flatten_section_group(grp))
                continue
            if tok.kind == "IDENT" and tok.value == "overlay":
                ov = self._parse_overlay(layout_space=layout_space)
                if ov is not None:
                    self.model.overlays.append(ov)
                    self.model.layout_items.append(ov)
                continue
            if tok.kind == "IDENT" and tok.value in ("stack", "csa", "heap"):
                self._parse_special(core_idx=_extract_core_idx(layout_space))
                continue
            if tok.kind == "IDENT" and tok.value == "checksum":
                self._parse_checksum()
                continue
            self._report_unsupported(
                tok,
                "unsupported-directive",
                f"Unsupported directive {tok.value!r} in section_layout",
            )
            self._skip_statement_or_block()

    def _parse_copytable(self) -> None:
        self._next()  # consume 'copytable'
        cfg = self.model.copytable or CopyTableConfig()
        if self._match("PUNCT", "("):
            while self._peek().kind != "EOF":
                if self._match("PUNCT", ")"):
                    break
                if self._match("PUNCT", ","):
                    continue
                tok = self._peek()
                if tok.kind == "IDENT" and tok.value == "align":
                    self._next()
                    self._match("PUNCT", "=")
                    val_tok, raw = self._collect_expr_until({",", ")"})
                    if raw:
                        try:
                            cfg.align = parse_size(raw)
                        except ValueError as exc:
                            self._report_error(val_tok, "syntax-error", str(exc))
                    continue
                if tok.kind == "IDENT" and tok.value == "dest":
                    self._next()
                    self._match("PUNCT", "=")
                    _vt, raw = self._collect_expr_until({",", ")"})
                    cfg.dest = raw or None
                    continue
                if tok.kind == "IDENT" and tok.value == "table":
                    self._next()
                    if self._match("PUNCT", "{"):
                        sym_name = ""
                        spaces: list[str] = []
                        while self._peek().kind != "EOF":
                            if self._match("PUNCT", "}"):
                                break
                            if self._match("PUNCT", ";"):
                                continue
                            tt = self._peek()
                            if tt.kind == "IDENT" and tt.value == "symbol":
                                self._next()
                                self._match("PUNCT", "=")
                                if self._peek().kind in ("STRING", "IDENT"):
                                    sym_name = self._next().value
                                self._match("PUNCT", ";")
                                continue
                            if tt.kind == "IDENT" and tt.value == "space":
                                self._next()
                                self._match("PUNCT", "=")
                                _st, raw_sp = self._collect_expr_until({";", "}"})
                                for sp_item in raw_sp.split(","):
                                    s_clean = sp_item.strip()
                                    if s_clean:
                                        spaces.append(s_clean)
                                self._match("PUNCT", ";")
                                continue
                            self._report_unsupported(
                                tt,
                                "unsupported-copytable-option",
                                f"Unsupported copytable table option {tt.value!r}",
                            )
                            self._skip_statement_or_block()
                        if sym_name:
                            cfg.tables.append(CopyTableEntry(symbol=sym_name, spaces=spaces))
                    continue
                self._report_unsupported(
                    tok,
                    "unsupported-copytable-option",
                    f"Unsupported copytable option {tok.value!r}",
                )
                self._next()
                if self._match("PUNCT", "="):
                    self._collect_expr_until({",", ")"})
                elif self._peek().kind == "PUNCT" and self._peek().value == "{":
                    self._skip_balanced("{", "}")
        self._match("PUNCT", ";")
        self.model.copytable = cfg

    def _parse_vector_table(self, space_core_idx: str | None = None) -> None:
        vt_tok = self._next()  # consume 'vector_table'
        if self._peek().kind in ("STRING", "IDENT"):
            raw_name = self._next().value
        else:
            raw_name = f"vectab_{len(self.model.vector_tables)}"
        attrs = self._collect_paren_attrs()
        self._match("PUNCT", ";")

        size: int | None = None
        vector_size: int | None = None
        run_addr: int | None = None
        run_mem: str | None = None
        align: int | None = None
        template: str | None = None

        for attr_tok, k, v in attrs:
            kl = k.lower()
            if kl == "size" and v is not None:
                try:
                    size = parse_size(v)
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif kl == "vector_size" and v is not None:
                try:
                    vector_size = parse_size(v)
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif kl == "align" and v is not None:
                try:
                    align = parse_size(v)
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif kl == "run_addr" and v is not None:
                try:
                    rm, ra = _parse_mem_ref(v)
                    run_mem, run_addr = rm, ra
                except ValueError as exc:
                    self._report_error(attr_tok, "syntax-error", str(exc))
            elif kl == "template" and v is not None:
                template = v.strip().strip('"')

        core_idx = _extract_core_idx(raw_name) or space_core_idx or self._active_core_idx()
        self.model.vector_tables.append(
            VectorTableDef(
                name=raw_name,
                size=size,
                vector_size=vector_size,
                run_addr=run_addr,
                run_mem=run_mem,
                align=align,
                template=template,
                core_idx=core_idx,
                source_file=vt_tok.file,
                source_line=vt_tok.line,
            )
        )

    def _parse_reserved_directive(self) -> None:
        res_tok = self._next()  # consume 'reserved'
        self._anon_group_counter += 1
        name = f".reserved_{self._anon_group_counter}"
        run_addr: int | None = None
        run_mem: str | None = None
        size: int | None = None
        align = 4

        if self._peek().kind == "IDENT" and self._peek(1).kind == "PUNCT" and self._peek(1).value == "(":
            name = self._next().value
        if self._peek().kind == "PUNCT" and self._peek().value == "(":
            attrs = self._collect_paren_attrs()
            for attr_tok, k, v in attrs:
                if k == "run_addr" and v is not None:
                    try:
                        run_mem, run_addr = _parse_mem_ref(v)
                    except ValueError as exc:
                        self._report_error(attr_tok, "syntax-error", str(exc))
                elif k == "size" and v is not None:
                    try:
                        size = parse_size(v)
                    except ValueError as exc:
                        self._report_error(attr_tok, "syntax-error", str(exc))
                elif k == "align" and v is not None:
                    try:
                        align = parse_size(v)
                    except ValueError as exc:
                        self._report_error(attr_tok, "syntax-error", str(exc))
            self._match("PUNCT", ";")
        else:
            # Form: reserved <start> .. <end>;
            lo_tok, lo_s = self._collect_expr_until({"..", ";", "}"})
            if self._match("PUNCT", ".."):
                hi_tok, hi_s = self._collect_expr_until({";", "}"})
                try:
                    lo = parse_size(lo_s)
                    hi = parse_size(hi_s)
                    run_addr = lo
                    size = max(0, hi - lo + 1)
                except ValueError as exc:
                    self._report_error(lo_tok if not lo_s else hi_tok, "syntax-error", str(exc))
            self._match("PUNCT", ";")

        grp = SectionGroup(
            name=name,
            run_mem=run_mem,
            run_addr=run_addr,
            align=align,
            reserved=True,
            size=size,
            source_file=res_tok.file,
            source_line=res_tok.line,
        )
        self.model.group_tree.append(grp)
        self.model.layout_items.append(grp)
        self.model.groups.append(grp)

    def _parse_section_setup(self) -> None:
        self._next()  # consume 'section_setup'
        space_parts: list[str] = []
        while self._peek().kind != "EOF" and not (
            self._peek().kind == "PUNCT" and self._peek().value == "{"
        ):
            if self._peek().kind == "PUNCT" and self._peek().value == "(":
                self._skip_balanced("(", ")")
            elif self._peek().kind == "PUNCT" and self._peek().value == ";":
                self._next()
                return
            else:
                space_parts.append(self._next().value)

        space_core_idx = _extract_core_idx("".join(space_parts))
        if not self._match("PUNCT", "{"):
            self._report_error(
                self._peek(),
                "syntax-error",
                "Expected '{' to open section_setup block",
            )
            return

        while self._peek().kind != "EOF":
            if self._match("PUNCT", "}"):
                break
            tok = self._peek()
            if tok.kind == "PUNCT" and tok.value == ";":
                self._next()
                continue
            if tok.kind == "IDENT" and tok.value == "include":
                self._parse_include()
                continue
            if tok.kind == "IDENT" and tok.value == "copytable":
                self._parse_copytable()
                continue
            if tok.kind == "IDENT" and tok.value == "vector_table":
                self._parse_vector_table(space_core_idx=space_core_idx)
                continue
            if tok.kind == "IDENT" and tok.value == "reserved":
                self._parse_reserved_directive()
                continue
            if tok.kind == "IDENT" and tok.value in ("stack", "csa", "heap"):
                self._parse_special(core_idx=space_core_idx)
                continue
            if tok.kind == "IDENT" and tok.value == "checksum":
                self._parse_checksum()
                continue
            self._report_unsupported(
                tok,
                "unsupported-directive",
                f"Unsupported directive {tok.value!r} in section_setup",
            )
            self._skip_statement_or_block()

    def _parse_bus_or_space(self) -> None:
        kind = self._next().value  # 'bus' or 'space'
        name = self._next().value if self._peek().kind == "IDENT" else kind
        # Optional inline (...) attribute block
        if self._peek().kind == "PUNCT" and self._peek().value == "(":
            self._skip_balanced("(", ")")
        if self._match("PUNCT", ";"):
            return
        if not self._match("PUNCT", "{"):
            self._skip_statement_or_block()
            return
        while self._peek().kind != "EOF":
            if self._match("PUNCT", "}"):
                break
            tok = self._peek()
            if tok.kind == "PUNCT" and tok.value == ";":
                self._next()
                continue
            if tok.kind == "IDENT" and tok.value == "include":
                self._parse_include()
                continue
            if tok.kind == "IDENT" and tok.value == "map":
                self._next()
                map_name = name
                if self._peek().kind == "IDENT":
                    map_name = self._next().value
                attrs = self._collect_paren_attrs()
                bm = BusMapping(name=map_name, core=self._active_core())
                for _at, k, v in attrs:
                    if k == "dest" and v:
                        bm.dest = v
                    elif k == "src_offset" and v:
                        try:
                            bm.src_offset = parse_size(v)
                        except ValueError:
                            pass
                    elif k == "dest_offset" and v:
                        try:
                            bm.dest_offset = parse_size(v)
                        except ValueError:
                            pass
                    elif k == "size" and v:
                        try:
                            bm.size = parse_size(v)
                        except ValueError:
                            pass
                self.model.bus_mappings.append(bm)
                self._match("PUNCT", ";")
                continue
            self._skip_statement_or_block()

    def _consume_scoped_block_header(self, block_desc: str) -> bool:
        while self._peek().kind != "EOF" and not (
            self._peek().kind == "PUNCT" and self._peek().value == "{"
        ):
            if self._peek().kind == "PUNCT" and self._peek().value == ";":
                self._next()
                return False
            self._next()
        if not self._match("PUNCT", "{"):
            self._report_error(
                self._peek(), "syntax-error", f"Expected '{{' to open {block_desc}"
            )
            return False
        return True

    def _parse_architecture(self) -> None:
        self._next()  # consume 'architecture'
        arch_name = self._next().value if self._peek().kind == "IDENT" else "<anon>"
        self.model.architectures.append(arch_name)
        if not self._consume_scoped_block_header(f"architecture '{arch_name}'"):
            return
        self.parse_scope(stop_at_brace=True, allow_arch_items=True)

    def _parse_processor(self) -> None:
        self._next()  # consume 'processor'
        proc_name = self._next().value if self._peek().kind == "IDENT" else "<anon>"
        self.model.processors.setdefault(proc_name, None)
        if not self._consume_scoped_block_header(f"processor '{proc_name}'"):
            return
        self.parse_scope(stop_at_brace=True, processor_name=proc_name, allow_arch_items=True)

    def _parse_core(self) -> None:
        self._next()  # consume 'core'
        core_name = self._next().value if self._peek().kind == "IDENT" else f"core{len(self.model.cores)}"
        core_def = CoreDef(name=core_name)
        self.model.cores.append(core_def)
        if not self._consume_scoped_block_header(f"core '{core_name}'"):
            return
        self._core_stack.append(core_name)
        try:
            self.parse_scope(stop_at_brace=True, core_def=core_def, allow_arch_items=True)
        finally:
            self._core_stack.pop()

    def _parse_derivative(self) -> None:
        self._next()  # consume 'derivative'
        # Skip derivative name and optional ': base_derivative' / 'extends base' until '{'
        if not self._consume_scoped_block_header("derivative block"):
            return
        self.parse_scope(stop_at_brace=True, allow_arch_items=True)

    def parse_scope(
        self,
        stop_at_brace: bool = False,
        *,
        core_def: CoreDef | None = None,
        processor_name: str | None = None,
        allow_arch_items: bool = False,
    ) -> None:
        while self._peek().kind != "EOF":
            tok = self._peek()
            if stop_at_brace and tok.kind == "PUNCT" and tok.value == "}":
                self._next()
                return
            if tok.kind == "PUNCT" and tok.value == ";":
                self._next()
                continue
            if tok.kind == "PREPROC":
                self._report_unsupported(
                    tok,
                    "unsupported-directive",
                    f"Unsupported preprocessor directive: {tok.value}",
                )
                self._next()
                continue
            if tok.kind == "IDENT":
                kw = tok.value
                if kw == "include":
                    self._parse_include()
                    continue
                if kw == "entry":
                    self._parse_entry()
                    continue
                if kw == "architecture":
                    if core_def is not None and self._peek(1).kind == "PUNCT" and self._peek(1).value == "=":
                        self._next()
                        self._next()
                        _vt, val = self._collect_expr_until({";", "}"})
                        core_def.architecture = val or None
                        self._match("PUNCT", ";")
                        continue
                    self._parse_architecture()
                    continue
                if kw == "processor":
                    self._parse_processor()
                    continue
                if kw == "core":
                    self._parse_core()
                    continue
                if kw == "derivative":
                    if processor_name is not None and self._peek(1).kind == "PUNCT" and self._peek(1).value == "=":
                        self._next()
                        self._next()
                        _vt, val = self._collect_expr_until({";", "}"})
                        self.model.processors[processor_name] = val or None
                        self._match("PUNCT", ";")
                        continue
                    self._parse_derivative()
                    continue
                if kw == "memory":
                    self._parse_memory()
                    continue
                if kw == "section_layout":
                    self._parse_section_layout()
                    continue
                if kw == "section_setup":
                    self._parse_section_setup()
                    continue
                if kw in ("stack", "csa", "heap"):
                    self._parse_special()
                    continue
                if kw == "checksum":
                    self._parse_checksum()
                    continue
                if kw in ("bus", "space"):
                    self._parse_bus_or_space()
                    continue
                if allow_arch_items and kw in ("endianness", "vector_table"):
                    if kw == "vector_table":
                        self._parse_vector_table()
                    else:
                        self._skip_statement_or_block()
                    continue
                if core_def is not None and kw == "space_id_offset":
                    self._next()
                    self._match("PUNCT", "=")
                    _vt, val = self._collect_expr_until({";", "}"})
                    if val:
                        try:
                            core_def.space_id_offset = parse_size(val)
                        except ValueError:
                            pass
                    self._match("PUNCT", ";")
                    continue
                if core_def is not None and kw == "copytable_space":
                    self._next()
                    self._match("PUNCT", "=")
                    _vt, val = self._collect_expr_until({";", "}"})
                    core_def.copytable_space = val or None
                    self._match("PUNCT", ";")
                    continue
                if core_def is not None and kw == "import":
                    self._next()
                    if self._peek().kind == "IDENT":
                        core_def.imports.append(self._next().value)
                    self._match("PUNCT", ";")
                    continue
                self._report_unsupported(
                    tok,
                    "unsupported-directive",
                    f"Unsupported LSL directive {kw!r}",
                )
                self._skip_statement_or_block()
                continue

            self._report_error(
                tok,
                "syntax-error",
                f"Unexpected token {tok.value!r}",
            )
            self._next()


def parse_lsl(
    text: str,
    base_dir: Path | None = None,
    include_dirs: Sequence[Path] | None = None,
    source_name: str = "<input>",
    allow_unsupported: bool = False,
    defines: Mapping[str, str] | None = None,
    use_builtin_lsl: bool = True,
) -> LslModel:
    diagnostics: list[Diagnostic] = []
    builtin_dir = _default_builtin_lsl_dir() if use_builtin_lsl else None
    pp = _LslPreprocessor(
        root_base_dir=base_dir,
        include_dirs=include_dirs or (),
        allow_unsupported=allow_unsupported,
        diagnostics=diagnostics,
        initial_defines=defines,
        builtin_lsl_dir=builtin_dir,
    )
    init_stack: tuple[Path, ...] = ()
    if source_name and source_name != "<input>":
        src_p = Path(source_name)
        if not src_p.is_absolute() and base_dir is not None:
            src_p = base_dir / src_p
        if src_p.is_file():
            init_stack = (src_p.resolve(),)
    source_lines = pp.preprocess(
        text,
        file_name=source_name,
        base_dir=base_dir,
        _include_stack=init_stack,
    )
    tokens = tokenize_lines(source_lines, diagnostics=diagnostics)
    parser = _LslParser(
        tokens=tokens,
        root_base_dir=base_dir,
        include_dirs=include_dirs or (),
        allow_unsupported=allow_unsupported,
        diagnostics=diagnostics,
        preprocessor=pp,
        builtin_lsl_dir=builtin_dir,
    )
    if init_stack:
        parser.seen_files.add(init_stack[0])
    parser.parse_scope(stop_at_brace=False)
    parser.model.diagnostics = diagnostics

    errors = [d for d in diagnostics if d.severity == "error"]
    if errors:
        raise LslParseError(diagnostics)
    return parser.model


SHF_WRITE = 0x1
SHF_ALLOC = 0x2
SHF_EXECINSTR = 0x4


@dataclass(frozen=True)
class ElfObjectSections:
    path: str
    basename: str
    sections: tuple[tuple[str, int], ...]  # (sh_name, sh_flags)


def load_elf32_objects(object_paths: Sequence[str | Path]) -> list[ElfObjectSections]:
    """Load allocatable ELF32 section headers from object files using elf32_util."""
    expanded: list[Path] = []
    for raw_p in object_paths:
        if isinstance(raw_p, str) and "," in raw_p and not Path(raw_p).is_file():
            for part in raw_p.split(","):
                part = part.strip()
                if part:
                    expanded.append(Path(part))
        else:
            expanded.append(Path(raw_p))

    result: list[ElfObjectSections] = []
    for p in expanded:
        if not p.is_file():
            raise ValueError(f"Object file not found for --objects: {p}")
        secs: list[tuple[str, int]] = []
        for sh in elf32_util.read_elf32_section_headers(p):
            if sh.name and (sh.sh_flags & SHF_ALLOC):
                secs.append((sh.name, sh.sh_flags))
        result.append(
            ElfObjectSections(
                path=str(p),
                basename=p.name,
                sections=tuple(secs),
            )
        )
    return result


def _parse_attr_filter(expr: str) -> tuple[set[str], set[str]]:
    """Parse a TASKING select attribute filter (e.g. 'rx', 'r+w', 'r-w', '+r+x-w')."""
    s = expr.strip().lower()
    req: set[str] = set()
    forbid: set[str] = set()
    negate = False
    has_explicit_neg = False
    for ch in s:
        if ch in " \t+":
            negate = False
            continue
        if ch in "-!":
            negate = True
            has_explicit_neg = True
            continue
        if ch in "rwx":
            if negate:
                forbid.add(ch)
            else:
                req.add(ch)
            negate = False
        else:
            # Other TASKING modifiers (e.g. s, i, p, c) do not negate following flags
            negate = False
    if not has_explicit_neg and "r" in req:
        if "w" not in req:
            forbid.add("w")
        if "x" not in req:
            forbid.add("x")
    return req, forbid


_ATTR_FLAG_MAP: dict[str, int] = {
    "r": SHF_ALLOC,
    "w": SHF_WRITE,
    "x": SHF_EXECINSTR,
}
_ATTR_MASK_BITS = SHF_WRITE | SHF_ALLOC | SHF_EXECINSTR
_ALLOC_FLAG_BUCKETS: tuple[int, ...] = (
    SHF_ALLOC,
    SHF_ALLOC | SHF_WRITE,
    SHF_ALLOC | SHF_EXECINSTR,
    SHF_ALLOC | SHF_WRITE | SHF_EXECINSTR,
)


@functools.lru_cache(maxsize=256)
def _compile_attr_filter(expr: str) -> tuple[int, int]:
    """Compile a TASKING select attribute filter into ``(req_mask, forbid_mask)``."""
    req, forbid = _parse_attr_filter(expr)
    req_mask = SHF_ALLOC
    for key in req:
        req_mask |= _ATTR_FLAG_MAP[key]
    forbid_mask = 0
    for key in forbid:
        forbid_mask |= _ATTR_FLAG_MAP[key]
    return req_mask, forbid_mask


def _matches_attr_filter(sh_flags: int, expr: str) -> bool:
    """Return True if ELF32 sh_flags satisfies TASKING attribute filter expression."""
    req_mask, forbid_mask = _compile_attr_filter(expr)
    return (sh_flags & req_mask) == req_mask and (sh_flags & forbid_mask) == 0


@functools.lru_cache(maxsize=1024)
def _compile_fnmatch(pat: str) -> Callable[[str], object]:
    """Compile a glob pattern once using fnmatch.translate semantics."""
    return re.compile(fnmatch.translate(pat)).match


def _is_literal_glob(pat: str) -> bool:
    """Return True when ``pat`` contains no fnmatch wildcard metacharacters."""
    return "*" not in pat and "?" not in pat and "[" not in pat


class _ElfObjectIndex:
    """Pre-indexed ELF32 object metadata and flag-bucketed sections for fast filter resolution."""

    __slots__ = (
        "basename_counts",
        "obj_paths",
        "obj_basenames",
        "obj_specs",
        "by_bucket",
        "by_bucket_literal",
        "obj_buckets",
        "_obj_pat_cache",
        "_resolve_cache",
    )

    def __init__(self, elf_objects: Sequence[ElfObjectSections]) -> None:
        basename_counts: dict[str, int] = {}
        for obj in elf_objects:
            basename_counts[obj.basename] = basename_counts.get(obj.basename, 0) + 1
        self.basename_counts = basename_counts

        obj_paths: list[str] = []
        obj_basenames: list[str] = []
        obj_specs: list[str] = []
        by_bucket: dict[int, list[tuple[int, int, str]]] = {b: [] for b in _ALLOC_FLAG_BUCKETS}
        by_bucket_literal: dict[int, dict[str, list[tuple[int, int]]]] = {
            b: {} for b in _ALLOC_FLAG_BUCKETS
        }
        obj_buckets: list[dict[int, list[tuple[int, str]]]] = []

        for obj_idx, obj in enumerate(elf_objects):
            obj_paths.append(obj.path)
            obj_basenames.append(obj.basename)
            obj_spec = (
                f"*{obj.basename}"
                if basename_counts[obj.basename] == 1 and _SELECT_ATOM_RE.fullmatch(obj.basename)
                else obj.path
            )
            obj_specs.append(obj_spec)

            per_obj: dict[int, list[tuple[int, str]]] = {}
            for sec_idx, (sec_name, sh_flags) in enumerate(obj.sections):
                if not (sh_flags & SHF_ALLOC):
                    continue
                bucket = sh_flags & _ATTR_MASK_BITS
                by_bucket[bucket].append((obj_idx, sec_idx, sec_name))
                by_bucket_literal[bucket].setdefault(sec_name, []).append((obj_idx, sec_idx))
                per_obj.setdefault(bucket, []).append((sec_idx, sec_name))
            obj_buckets.append(per_obj)

        self.obj_paths = tuple(obj_paths)
        self.obj_basenames = tuple(obj_basenames)
        self.obj_specs = tuple(obj_specs)
        self.by_bucket = by_bucket
        self.by_bucket_literal = by_bucket_literal
        self.obj_buckets = obj_buckets
        self._obj_pat_cache: dict[str, tuple[tuple[int, ...], frozenset[int]]] = {}
        self._resolve_cache: dict[tuple[str | None, str, int, int], tuple[tuple[str, str], ...]] = {}

    def match_objects(self, obj_pat: str) -> tuple[tuple[int, ...], frozenset[int]]:
        cached = self._obj_pat_cache.get(obj_pat)
        if cached is not None:
            return cached
        obj_match = _compile_fnmatch(obj_pat)
        indices = tuple(
            i
            for i in range(len(self.obj_paths))
            if obj_match(self.obj_basenames[i]) is not None
            or obj_match(self.obj_paths[i]) is not None
        )
        res = (indices, frozenset(indices))
        self._obj_pat_cache[obj_pat] = res
        return res


def _select_rule_pattern(rule: SelectRule | str) -> str:
    return rule.pattern if isinstance(rule, SelectRule) else rule


def _select_to_input_spec(pat: str) -> str:
    arch, obj, sec = _parse_select_parts(pat)
    if arch in (None, "*") and obj in (None, "*"):
        return f"*({sec})"
    if arch in (None, "*"):
        assert obj is not None
        obj_spec = obj if obj.startswith("*") else f"*{obj}"
        return f"{obj_spec}({sec})"
    assert arch is not None
    arch_spec = arch if arch.startswith("*") else f"*{arch}"
    if obj in (None, "*"):
        return f"{arch_spec}:*({sec})"
    return f"{arch_spec}:{obj}({sec})"


def _resolve_filtered_select(
    rule: SelectRule,
    elf_objects: Sequence[ElfObjectSections],
    *,
    index: _ElfObjectIndex | None = None,
) -> list[tuple[str, str]]:
    """Resolve an attribute-filtered SelectRule against loaded ELF32 objects.

    Returns deduplicated list of (gnu_input_spec, section_name).
    """
    assert rule.attr_filter is not None
    _arch_pat, obj_pat, sec_pat = _parse_select_parts(rule.pattern)
    req_mask, forbid_mask = _compile_attr_filter(rule.attr_filter)
    norm_obj_pat = None if obj_pat in (None, "*") else obj_pat
    cache_key = (norm_obj_pat, sec_pat, req_mask, forbid_mask)

    idx = index if index is not None else _ElfObjectIndex(elf_objects)
    cached = idx._resolve_cache.get(cache_key)
    if cached is not None:
        return list(cached)

    matching_buckets = [
        b for b in _ALLOC_FLAG_BUCKETS if (b & req_mask) == req_mask and (b & forbid_mask) == 0
    ]
    if not matching_buckets:
        idx._resolve_cache[cache_key] = ()
        return []

    hits: list[tuple[int, int, str]] = []
    needs_sort = len(matching_buckets) > 1

    if norm_obj_pat is None:
        if _is_literal_glob(sec_pat):
            for b in matching_buckets:
                locs = idx.by_bucket_literal[b].get(sec_pat)
                if locs:
                    for obj_idx, sec_idx in locs:
                        hits.append((obj_idx, sec_idx, sec_pat))
        elif sec_pat == "*":
            for b in matching_buckets:
                hits.extend(idx.by_bucket[b])
        else:
            sec_match = _compile_fnmatch(sec_pat)
            needs_sort = True
            for b in matching_buckets:
                for sec_name, locs in idx.by_bucket_literal[b].items():
                    if sec_match(sec_name) is not None:
                        for obj_idx, sec_idx in locs:
                            hits.append((obj_idx, sec_idx, sec_name))
    else:
        matched_objs, matched_obj_set = idx.match_objects(norm_obj_pat)
        if not matched_objs:
            idx._resolve_cache[cache_key] = ()
            return []
        if _is_literal_glob(sec_pat):
            for b in matching_buckets:
                locs = idx.by_bucket_literal[b].get(sec_pat)
                if locs:
                    for obj_idx, sec_idx in locs:
                        if obj_idx in matched_obj_set:
                            hits.append((obj_idx, sec_idx, sec_pat))
        else:
            sec_match = None if sec_pat == "*" else _compile_fnmatch(sec_pat)
            for obj_idx in matched_objs:
                per_obj = idx.obj_buckets[obj_idx]
                for b in matching_buckets:
                    entries = per_obj.get(b)
                    if not entries:
                        continue
                    for sec_idx, sec_name in entries:
                        if sec_match is None or sec_match(sec_name) is not None:
                            hits.append((obj_idx, sec_idx, sec_name))

    if needs_sort and len(hits) > 1:
        hits.sort()

    matched: list[tuple[str, str]] = []
    seen: set[tuple[str, str]] = set()
    obj_specs = idx.obj_specs
    obj_paths = idx.obj_paths
    for obj_idx, _sec_idx, sec_name in hits:
        if not _SELECT_ATOM_RE.fullmatch(sec_name):
            raise ValueError(
                f"Unsafe ELF section name {sec_name!r} in {obj_paths[obj_idx]!r}"
            )
        spec = f"{obj_specs[obj_idx]}({sec_name})"
        key = (spec, sec_name)
        if key not in seen:
            seen.add(key)
            matched.append(key)

    idx._resolve_cache[cache_key] = tuple(matched)
    return matched


def _normalize_space(sp: str | None) -> str | None:
    if not sp:
        return None
    cleaned = sp.strip().lower()
    if not cleaned:
        return None
    parts = cleaned.split(":")
    if len(parts) == 3 and parts[0]:
        # Strip processor prefix: mpe:tc0:linear -> :tc0:linear
        return f":{parts[1]}:{parts[2]}"
    if len(parts) == 2 and parts[0]:
        return f":{parts[0]}:{parts[1]}"
    return cleaned


def _space_core_name(norm_sp: str | None) -> str | None:
    if not norm_sp:
        return None
    parts = [p for p in norm_sp.split(":") if p]
    return parts[0] if parts else None


def _infer_section_owner(
    grp: SectionGroup,
    run_mem: str | None,
    mem_by_name: Mapping[str, MemoryRegion],
) -> tuple[str | None, str | None]:
    norm_sp = _normalize_space(grp.space)
    sp_core = _space_core_name(norm_sp)
    if sp_core and sp_core != "vtc":
        return norm_sp, sp_core

    if run_mem and run_mem in mem_by_name:
        mc = mem_by_name[run_mem].owner_core
        if mc and mc.lower() != "vtc":
            return norm_sp, mc.lower()

    mem_idx = _extract_core_idx(run_mem)
    if mem_idx is not None:
        return norm_sp, f"tc{mem_idx}"

    grp_idx = _extract_core_idx(grp.name)
    if grp_idx is not None:
        return norm_sp, f"tc{grp_idx}"

    return norm_sp, sp_core


def _normalize_copytable_spaces(tbl_spaces: Sequence[str]) -> tuple[set[str], set[str]]:
    norm_tbl_spaces = {s for s in (_normalize_space(sp) for sp in tbl_spaces) if s}
    tbl_cores = {c for c in (_space_core_name(s) for s in norm_tbl_spaces) if c}
    return norm_tbl_spaces, tbl_cores


def _section_matches_copytable(
    sec_space: str | None,
    sec_core: str | None,
    tbl_spaces: Sequence[str],
    *,
    single_table: bool,
    norm_tbl_spaces: set[str] | frozenset[str] | None = None,
    tbl_cores: set[str] | frozenset[str] | None = None,
) -> bool:
    if not tbl_spaces:
        return True
    if norm_tbl_spaces is None or tbl_cores is None:
        norm_tbl_spaces, tbl_cores = _normalize_copytable_spaces(tbl_spaces)

    if sec_space and sec_space in norm_tbl_spaces:
        return True
    if sec_core:
        if sec_core in tbl_cores:
            return True
        if sec_core != "vtc" and tbl_cores and sec_core not in tbl_cores:
            return False
    if single_table and (sec_core is None or sec_core == "vtc"):
        return True
    return False


def _flatten_section_group(
    grp: SectionGroup,
    inherited_run_addr: int | None = None,
    *,
    sort_by_priority: bool = False,
) -> list[SectionGroup]:
    """Flatten a SectionGroup tree, optionally sorting contiguous children by priority."""
    eff_run_addr = grp.run_addr if grp.run_addr is not None else inherited_run_addr
    has_own_content = bool(grp.selects or grp.reserved)

    if not grp.children:
        if not has_own_content:
            return []
        if eff_run_addr is not None and grp.run_addr is None:
            grp.run_addr = eff_run_addr
        return [grp]

    children = list(grp.children)
    if sort_by_priority and grp.contiguous and not grp.ordered:
        children = [
            c
            for _, c in sorted(
                enumerate(children),
                key=lambda item: (-(item[1].priority or 0), item[0]),
            )
        ]

    flat_children: list[SectionGroup] = []
    child_addr = eff_run_addr if (not has_own_content or not grp.selects_before_children) else None
    for idx, child in enumerate(children):
        sub = _flatten_section_group(
            child,
            inherited_run_addr=child_addr if idx == 0 else None,
            sort_by_priority=sort_by_priority,
        )
        if sub and idx == 0:
            child_addr = None
        flat_children.extend(sub)

    if not has_own_content:
        return flat_children

    if grp.selects_before_children:
        if eff_run_addr is not None and grp.run_addr is None:
            grp.run_addr = eff_run_addr
        return [grp, *flat_children]

    # Children appeared before parent's own selects (e.g. inner_vectors then .text*)
    if flat_children:
        grp.run_addr = None  # already transferred to first child if present
    return [*flat_children, grp]


def _emit_copytable_block(
    lines: list[str],
    *,
    section_name: str,
    symbol_lines: Sequence[str],
    ct_align: int,
    default_rom: str,
    copytable_abi: str,
    copy_secs: Sequence[str],
    bss_secs: Sequence[str] = (),
) -> None:
    """Emit a GNU or TASKING copytable output section with records and terminator."""
    lines.extend(
        [
            f"  {section_name} : ALIGN({ct_align})",
            "  {",
            *symbol_lines,
        ]
    )
    if copytable_abi == "gnu":
        for sec_name in copy_secs:
            lines.extend(
                [
                    f"    LONG(LOADADDR({sec_name}));",
                    f"    LONG(ADDR({sec_name}));",
                    f"    LONG(SIZEOF({sec_name}));",
                ]
            )
        lines.extend(
            [
                "    LONG(-1);",
                "    LONG(-1);",
                "    LONG(-1);",
            ]
        )
    else:
        for sec_name in copy_secs:
            lines.extend(
                [
                    "    LONG(1);",
                    f"    LONG(ADDR({sec_name}));",
                    f"    LONG(LOADADDR({sec_name}));",
                    f"    LONG(SIZEOF({sec_name}));",
                ]
            )
        for sec_name in bss_secs:
            lines.extend(
                [
                    "    LONG(2);",
                    f"    LONG(ADDR({sec_name}));",
                    "    LONG(0);",
                    f"    LONG(SIZEOF({sec_name}));",
                ]
            )
        lines.extend(
            [
                "    LONG(0);",
                "    LONG(0);",
                "    LONG(0);",
                "    LONG(0);",
            ]
        )
    lines.extend(
        [
            f"  }} > {default_rom}",
            "",
        ]
    )


def _order_layout_items(
    model: LslModel,
) -> tuple[list[SectionGroup | OverlayBlock], list[SectionGroup | OverlayBlock]]:
    """Order non-fixed layout items by descending priority while keeping contiguous groups adjacent."""
    raw_items: list[SectionGroup | OverlayBlock] = (
        list(model.layout_items)
        if model.layout_items
        else list(model.group_tree) + list(model.overlays)
    )
    non_fixed_units: list[tuple[int, int, int, list[SectionGroup | OverlayBlock]]] = []
    fixed_items: list[SectionGroup | OverlayBlock] = []

    for top_idx, item in enumerate(raw_items):
        if isinstance(item, OverlayBlock):
            if item.run_addr is not None:
                fixed_items.append(item)
            else:
                non_fixed_units.append((item.priority or 0, top_idx, 0, [item]))
            continue

        flat = _flatten_section_group(item, sort_by_priority=True)
        non_fixed_sub = [g for g in flat if g.run_addr is None]
        fixed_sub = [g for g in flat if g.run_addr is not None]
        fixed_items.extend(fixed_sub)
        if not non_fixed_sub:
            continue

        if item.contiguous or item.ordered:
            if item.priority is not None:
                unit_prio = item.priority
            elif item.contiguous:
                unit_prio = max((g.priority for g in non_fixed_sub if g.priority is not None), default=0)
            else:
                unit_prio = 0
            non_fixed_units.append((unit_prio, top_idx, 0, list(non_fixed_sub)))
        else:
            for sub_idx, g in enumerate(non_fixed_sub):
                eff_prio = g.priority if g.priority is not None else (item.priority or 0)
                non_fixed_units.append((eff_prio, top_idx, sub_idx, [g]))

    non_fixed_units.sort(key=lambda u: (-u[0], u[1], u[2]))
    ordered_non_fixed: list[SectionGroup | OverlayBlock] = []
    for _prio, _ti, _si, chunk in non_fixed_units:
        ordered_non_fixed.extend(chunk)
    return ordered_non_fixed, fixed_items


def _find_default_mem(model: LslModel, kind: str) -> str:
    for m in model.memories:
        if m.kind == kind:
            return m.name
    return model.memories[0].name if model.memories else "RAM"


def _sec_name(grp: SectionGroup) -> str:
    return grp.name if grp.name.startswith(".") else f".{grp.name}"


def _is_bss_group(grp: SectionGroup, run_mem: str | None, mem_by_name: dict[str, MemoryRegion]) -> bool:
    if grp.reserved or grp.fill is not None:
        return False
    cname = grp.name.lstrip(".").lower()
    if cname in {"bss", "sbss", "zbss", "sbss3", "sbss4"} or "bss" in cname:
        return True
    is_ram = run_mem in mem_by_name and mem_by_name[run_mem].kind == "ram"
    if is_ram:
        for rule in grp.selects:
            pl = _select_section_part(_select_rule_pattern(rule)).lower()
            if any(
                pl.startswith(prefix)
                for prefix in (".bss", ".sbss", ".zbss", ".sbss3", ".sbss4")
            ):
                return True
    return False


def _is_rom_like_name(sec_name: str) -> bool:
    low = sec_name.lower()
    return any(
        tok in low
        for tok in (
            "text",
            "rodata",
            "sdata2",
            "srodata",
            "zrodata",
            "vector",
            "traptab",
            "inttab",
            "bmhd",
        )
    )


def _match_sda_role(grp: SectionGroup) -> str | None:
    """Return which SDA symbol group this section satisfies, if any."""
    cname = grp.name.lstrip(".").lower()
    pats = [_select_section_part(_select_rule_pattern(p)).lower() for p in grp.selects]

    if cname in ("sdata2", "srodata", "zrodata") or any(
        p.startswith((".sdata2", ".srodata", ".zrodata")) for p in pats
    ):
        return "a1"
    if cname in ("sdata3", "a8data") or any(
        p.startswith((".sdata3", ".a8data")) for p in pats
    ):
        return "a8"
    if cname in ("sdata4", "a9data") or any(
        p.startswith((".sdata4", ".a9data")) for p in pats
    ):
        return "a9"
    if (
        cname == "sdata"
        or (
            "sdata" in cname
            and "sdata2" not in cname
            and "sdata3" not in cname
            and "sdata4" not in cname
        )
        or any(
            p.startswith(".sdata")
            and not p.startswith((".sdata2", ".sdata3", ".sdata4"))
            for p in pats
        )
    ):
        return "a0"
    return None


def _match_sda_bss_fallback(grp: SectionGroup) -> str | None:
    cname = grp.name.lstrip(".").lower()
    pats = [_select_section_part(_select_rule_pattern(p)).lower() for p in grp.selects]
    if cname == "sbss3" or any(p.startswith(".sbss3") for p in pats):
        return "a8"
    if cname == "sbss4" or any(p.startswith(".sbss4") for p in pats):
        return "a9"
    if cname == "sbss" or any(
        p.startswith(".sbss") and not p.startswith((".sbss3", ".sbss4")) for p in pats
    ):
        return "a0"
    return None


_BSS_CANONICAL_ORDER = {".bss": 0, ".sbss": 1, ".zbss": 2, ".sbss3": 3, ".sbss4": 4}
_COPY_CANONICAL_ORDER = {".data": 0, ".sdata": 1, ".zdata": 2, ".sdata3": 3, ".sdata4": 4}


def emit_gnu_ld(
    model: LslModel,
    source_name: str = "input.lsl",
    *,
    copytable_abi: str = "gnu",
    objects: Sequence[str | Path] | None = None,
) -> str:
    if copytable_abi not in ("gnu", "tasking"):
        raise ValueError(
            f"Unsupported --copytable-abi {copytable_abi!r} (expected 'gnu' or 'tasking')"
        )

    elf_objects = load_elf32_objects(objects) if objects else []
    elf_index = _ElfObjectIndex(elf_objects) if elf_objects else None

    # Remove any previous emission-stage diagnostics to keep emit_gnu_ld idempotent
    model.diagnostics = [
        d for d in model.diagnostics if d.code not in ("sda-fallback", "unsupported-select-filter")
    ]

    safe_source_name = _sanitize_source_name(source_name)
    entry_sym = _validate_ident(model.entry, "entry")
    lines: list[str] = [
        f"/* Auto-generated from TASKING LSL '{safe_source_name}' by scripts/lsl-to-ld.py */",
        'OUTPUT_FORMAT("elf32-tricore")',
        "OUTPUT_ARCH(tricore)",
        f"ENTRY({entry_sym})",
        "",
        "MEMORY",
        "{",
    ]
    # Deduplicate memory regions by name (preserving first order, keeping latest definition)
    dedup_mems: dict[str, MemoryRegion] = {}
    for m in model.memories:
        dedup_mems[m.name] = m
    unique_memories = list(dedup_mems.values())

    for m in unique_memories:
        _validate_ident(m.name, "memory")
        lines.append(
            f"  {m.name} ({m.flags}) : ORIGIN = 0x{m.origin:08X}, LENGTH = 0x{m.size:X}"
        )
    lines.extend(["}", "", "SECTIONS", "{"])

    default_rom = _find_default_mem(model, "rom")
    default_ram = _find_default_mem(model, "ram")
    mem_by_name = {m.name: m for m in unique_memories}
    mem_by_lower = {m.name.lower(): m.name for m in unique_memories}

    def _resolve_mem_name(name: str | None) -> str | None:
        if name is None:
            return None
        if name in mem_by_name:
            return name
        return mem_by_lower.get(name.lower())

    # Resolve SDA section bindings ahead of emission
    sda_sections: dict[str, str] = {}
    for grp in model.groups:
        role = _match_sda_role(grp)
        if role and role not in sda_sections:
            sda_sections[role] = _sec_name(grp)
    for grp in model.groups:
        role = _match_sda_bss_fallback(grp)
        if role and role not in sda_sections:
            sda_sections[role] = _sec_name(grp)

    sda_symbols_by_sec: dict[str, list[tuple[str, str]]] = {}
    sda_defs = [
        ("a0", "_SMALL_DATA_", "__A0_MEM", default_ram),
        ("a1", "_SMALL_DATA2_", "__A1_MEM", default_rom),
        ("a8", "_SMALL_DATA3_", "__A8_MEM", default_ram),
        ("a9", "_SMALL_DATA4_", "__A9_MEM", default_ram),
    ]
    for role, sym, alias, _fallback_mem in sda_defs:
        sec = sda_sections.get(role)
        if sec is not None:
            sda_symbols_by_sec.setdefault(sec, []).append((sym, alias))

    bss_sections: list[tuple[str, str | None, str | None]] = []
    bss_seen: set[str] = set()
    copy_sections: list[tuple[str, str | None, str | None]] = []
    copy_seen: set[str] = set()
    emitted_sda_secs: set[str] = set()

    def _emit_select_lines(grp: SectionGroup, indent: str = "    ") -> None:
        for rule in grp.selects:
            pat = _select_rule_pattern(rule)
            if isinstance(rule, SelectRule) and rule.attr_filter is not None:
                if elf_objects:
                    resolved = _resolve_filtered_select(rule, elf_objects, index=elf_index)
                    if not resolved:
                        lines.append(
                            f"{indent}/* no ELF sections matched {pat} [{rule.attr_filter}] */"
                        )
                    for spec, sec_part in resolved:
                        if (
                            ".text._start" in sec_part
                            or "traptab" in sec_part
                            or "inttab" in sec_part
                            or "bmhd" in sec_part
                        ):
                            lines.append(f"{indent}KEEP({spec})")
                        else:
                            lines.append(f"{indent}{spec}")
                    continue
                model.diagnostics.append(
                    Diagnostic(
                        severity="warning",
                        file=rule.source_file,
                        line=rule.source_line,
                        code="unsupported-select-filter",
                        message=(
                            f"Select attribute filter {rule.attr_filter!r} on {pat!r} "
                            f"in group '{grp.name}' cannot be enforced without --objects"
                        ),
                        hint="pass --objects <file.o ...> to resolve select attribute filters against ELF32 section flags",
                    )
                )
                safe_filter = _sanitize_source_name(rule.attr_filter)
                lines.append(
                    f"{indent}/* WARNING [unsupported-select-filter]: filter '{safe_filter}' requires --objects */"
                )
            spec = _select_to_input_spec(pat)
            sec_part = _select_section_part(pat)
            if ".text._start" in sec_part or "traptab" in sec_part or "inttab" in sec_part or "bmhd" in sec_part:
                lines.append(f"{indent}KEEP({spec})")
            else:
                lines.append(f"{indent}{spec}")

    def _resolve_group_mems(grp: SectionGroup, sec_name: str) -> tuple[str | None, str | None]:
        run_mem = _resolve_mem_name(grp.run_mem)
        if not run_mem and grp.run_addr is not None:
            for m in model.memories:
                if m.origin <= grp.run_addr < m.origin + m.size:
                    run_mem = m.name
                    break
        if not run_mem and grp.run_addr is None:
            run_mem = default_rom if _is_rom_like_name(sec_name) else default_ram

        load_mem = _resolve_mem_name(grp.load_mem)
        if (
            load_mem is None
            and grp.copy
            and not grp.nocopy
            and run_mem in mem_by_name
            and mem_by_name[run_mem].kind == "ram"
            and default_rom != run_mem
        ):
            load_mem = default_rom
        return run_mem, load_mem

    def _emit_group(grp: SectionGroup) -> None:
        if not _SECTION_NAME_RE.fullmatch(grp.name):
            raise ValueError(f"Invalid LSL group name: {grp.name!r}")
        if grp.run_mem is not None and _resolve_mem_name(grp.run_mem) is None:
            raise ValueError(
                f"Unknown memory region in run_addr for group {grp.name!r}: {grp.run_mem!r}"
            )
        if grp.load_mem is not None and _resolve_mem_name(grp.load_mem) is None:
            raise ValueError(
                f"Unknown memory region in load_addr for group {grp.name!r}: {grp.load_mem!r}"
            )
        sec_name = _sec_name(grp)
        run_mem, load_mem = _resolve_group_mems(grp, sec_name)
        is_bss = _is_bss_group(grp, run_mem, mem_by_name)
        addr_part = f" 0x{grp.run_addr:08X}" if grp.run_addr is not None else ""
        noload = " (NOLOAD)" if (grp.reserved or is_bss) and grp.fill is None else ""

        lines.append(f"  {sec_name}{addr_part}{noload} : ALIGN({grp.align})")
        lines.append("  {")
        if grp.fill is not None:
            lines.append(f"    FILL(0x{grp.fill:X});")
        if grp.reserved and grp.size is not None:
            lines.append(f"    . += 0x{grp.size:X};")
        _emit_select_lines(grp, indent="    ")
        if sec_name in sda_symbols_by_sec and sec_name not in emitted_sda_secs:
            emitted_sda_secs.add(sec_name)
            for sym, alias in sda_symbols_by_sec[sec_name]:
                lines.append(f"    PROVIDE({sym} = ADDR({sec_name}));")
                lines.append(f"    PROVIDE({alias} = {sym});")
        lines.append(f"    . = ALIGN({grp.align});")
        lines.append("  }")

        suffix = ""
        if run_mem:
            if load_mem and load_mem != run_mem:
                suffix += f" > {run_mem} AT > {load_mem}"
            else:
                suffix += f" > {run_mem}"
        if grp.fill is not None:
            suffix += f" =0x{grp.fill:X}"
        if suffix:
            lines[-1] += suffix
        lines.append("")

        # Record for __clear_table / __copy_table with owning space/core
        sec_space, sec_core = _infer_section_owner(grp, run_mem, mem_by_name)
        if is_bss:
            if sec_name not in bss_seen:
                bss_seen.add(sec_name)
                bss_sections.append((sec_name, sec_space, sec_core))
        elif not grp.reserved and not grp.nocopy:
            is_ram = run_mem in mem_by_name and mem_by_name[run_mem].kind == "ram"
            if is_ram and (grp.copy or (load_mem is not None and load_mem != run_mem)):
                if sec_name not in copy_seen:
                    copy_seen.add(sec_name)
                    copy_sections.append((sec_name, sec_space, sec_core))

    def _emit_overlay(ov: OverlayBlock) -> None:
        resolved_run_mem = _resolve_mem_name(ov.run_mem)
        resolved_load_mem = _resolve_mem_name(ov.load_mem)
        if ov.run_mem is not None and resolved_run_mem is None:
            raise ValueError(
                f"Unknown memory region in run_addr for overlay {ov.name!r}: {ov.run_mem!r}"
            )
        if ov.load_mem is not None and resolved_load_mem is None:
            raise ValueError(
                f"Unknown memory region in load_addr for overlay {ov.name!r}: {ov.load_mem!r}"
            )
        if not ov.groups:
            return
        run_mem = resolved_run_mem
        if not run_mem and ov.run_addr is not None:
            for m in unique_memories:
                if m.origin <= ov.run_addr < m.origin + m.size:
                    run_mem = m.name
                    break
        if not run_mem:
            run_mem = default_ram
        load_mem = resolved_load_mem
        if not load_mem:
            load_mem = default_rom

        addr_part = f" 0x{ov.run_addr:08X}" if ov.run_addr is not None else ""
        ov_id = re.sub(r"[^A-Za-z0-9_]", "_", ov.name.lstrip(".")) or "ov"
        has_lma = bool(load_mem and load_mem != run_mem)
        if has_lma:
            lines.append(
                f"  .__ov_lma_start_{ov_id} : ALIGN({ov.align}) "
                f"{{ __ov_lma_start_{ov_id} = .; }} > {load_mem}"
            )
            lines.append(f"  OVERLAY{addr_part} : AT(__ov_lma_start_{ov_id})")
        else:
            lines.append(f"  OVERLAY{addr_part} :")
        lines.append("  {")
        emitted_ov_secs: list[tuple[str, str]] = []
        for grp in ov.groups:
            if not _SECTION_NAME_RE.fullmatch(grp.name):
                raise ValueError(f"Invalid LSL overlay group name: {grp.name!r}")
            sec_name = _sec_name(grp)
            clean_name = re.sub(r"[^A-Za-z0-9_]", "_", sec_name.lstrip("."))
            lines.append(f"    {sec_name}")
            lines.append("    {")
            _emit_select_lines(grp, indent="      ")
            lines.append("    }")
            emitted_ov_secs.append((sec_name, clean_name))
        lines.append(f"  }} > {run_mem}")
        if has_lma:
            last_sec = emitted_ov_secs[-1][0]
            lines.append(
                f"  .__ov_lma_end_{ov_id} (LOADADDR({last_sec}) + SIZEOF({last_sec})) : "
                f"ALIGN({ov.align}) {{ __ov_lma_end_{ov_id} = .; }} > {load_mem}"
            )
        for sec_name, clean_name in emitted_ov_secs:
            lines.append(f"  PROVIDE(__load_start_{clean_name} = LOADADDR({sec_name}));")
            lines.append(
                f"  PROVIDE(__load_stop_{clean_name} = LOADADDR({sec_name}) + SIZEOF({sec_name}));"
            )
        lines.append("")

    # Emit vector tables declared in section_setup (before general code groups)
    for vt in model.vector_tables:
        vt_clean = re.sub(r"[^A-Za-z0-9_]", "_", vt.name.lstrip("."))
        if not vt_clean or not (vt_clean[0].isalpha() or vt_clean[0] == "_"):
            vt_clean = f"vt_{vt_clean}"
        sec_name = f".{vt_clean}"
        vlow = vt_clean.lower()
        idx = vt.core_idx or _extract_core_idx(vt_clean) or "0"
        if vt.align is not None:
            vt_align = vt.align
        elif "inttab" in vlow:
            vt_align = 8192
        else:
            vt_align = 256
        run_mem = _resolve_mem_name(vt.run_mem)
        if not run_mem and vt.run_addr is not None:
            for m in unique_memories:
                if m.origin <= vt.run_addr < m.origin + m.size:
                    run_mem = m.name
                    break
        if not run_mem:
            run_mem = default_rom
        addr_part = f" 0x{vt.run_addr:08X}" if vt.run_addr is not None else ""
        lines.append(f"  {sec_name}{addr_part} : ALIGN({vt_align})")
        lines.append("  {")
        if "traptab" in vlow:
            lines.append(f"    __TRAPTAB_CPU{idx} = .;")
            lines.append(f"    KEEP(*(.{vt_clean} .traptab_tc{idx} .traptab*))")
        elif "inttab" in vlow:
            lines.append(f"    __INTTAB_CPU{idx} = .;")
            lines.append(f"    KEEP(*(.{vt_clean} .inttab_tc{idx} .inttab*))")
        elif "hvtab" in vlow:
            lines.append(f"    __HVTAB_CPU{idx} = .;")
            lines.append(f"    KEEP(*(.{vt_clean} .hvtab_tc{idx} .hvtab*))")
        else:
            lines.append(f"    __VECTAB_{vt_clean} = .;")
            if vt.template and _SELECT_ATOM_RE.fullmatch(vt.template):
                lines.append(f"    KEEP(*(.{vt_clean} {vt.template}*))")
            else:
                lines.append(f"    KEEP(*(.{vt_clean} .{vt_clean}.*))")
        lines.append(f"    . = ALIGN({vt_align});")
        lines.append(f"  }} > {run_mem}")
        lines.append("")

    ordered_non_fixed, fixed_items = _order_layout_items(model)

    emitted_specials = False
    for item in ordered_non_fixed:
        if isinstance(item, OverlayBlock):
            _emit_overlay(item)
        else:
            _emit_group(item)

    seen_special_secs: set[str] = set()
    for sp in model.specials:
        emitted_specials = True
        _validate_ident(sp.name, sp.kind)
        idx_m = re.search(r"(\d+)$", sp.name)
        idx = idx_m.group(1) if idx_m else (sp.core_idx or "0")

        mem = _resolve_mem_name(sp.mem)
        if mem is None and sp.core_idx is not None:
            for cand in (f"DSPR{sp.core_idx}", f"dspr{sp.core_idx}", f"DSPR_CPU{sp.core_idx}"):
                resolved_cand = _resolve_mem_name(cand)
                if resolved_cand is not None:
                    mem = resolved_cand
                    break
        if mem is None or mem not in mem_by_name:
            mem = default_ram

        sec_name = f".{sp.name}"
        if sec_name in seen_special_secs or (not idx_m and sp.core_idx is not None):
            sec_name = f".{sp.name}_tc{idx}"
        seen_special_secs.add(sec_name)

        lines.append(f"  {sec_name} (NOLOAD) : ALIGN({sp.align})")
        lines.append("  {")
        if sp.kind == "csa":
            lines.append(f"    __CSA{idx} = .;")
            lines.append(f"    __CSA{idx}_BEGIN = .;")
            if idx == "0":
                lines.append("    __CSA_BEGIN = .;")
            lines.append(f"    . += 0x{sp.size:X};")
            lines.append(f"    . = ALIGN({sp.align});")
            lines.append(f"    __CSA{idx}_END = .;")
            if idx == "0":
                lines.append("    __CSA_END = .;")
        elif sp.kind == "stack":
            is_istack = sp.name.lower().startswith("istack")
            if is_istack:
                lines.append(f"    __ISTACK{idx}_END = .;")
            else:
                lines.append(f"    __USTACK{idx}_END = .;")
                if idx == "0":
                    lines.append("    __STACK_END = .;")
            lines.append(f"    . += 0x{sp.size:X};")
            lines.append(f"    . = ALIGN({sp.align});")
            if is_istack:
                lines.append(f"    __ISTACK{idx} = .;")
            else:
                if idx == "0":
                    lines.append("    __STACK_BEGIN = .;")
                lines.append(f"    __USTACK{idx} = .;")
        else:
            lines.append("    __HEAP_BEGIN = .;")
            lines.append(f"    . += 0x{sp.size:X};")
            lines.append(f"    . = ALIGN({sp.align});")
            lines.append("    __HEAP_END = .;")
        lines.append(f"  }} > {mem}")
        lines.append("")

    # Emit aligned placeholder sections/symbols for LSL-declared checksums
    for cs in model.checksums:
        _validate_ident(cs.symbol, "checksum symbol")
        cs_mem = _resolve_mem_name(cs.run_mem)
        if not cs_mem and cs.run_addr is not None:
            for m in unique_memories:
                if m.origin <= cs.run_addr < m.origin + m.size:
                    cs_mem = m.name
                    break
        if not cs_mem or cs_mem not in mem_by_name:
            cs_mem = default_rom
        addr_part = f" 0x{cs.run_addr:08X}" if cs.run_addr is not None else ""
        lines.append(f"  .checksum_{cs.name}{addr_part} : ALIGN({cs.align})")
        lines.append("  {")
        lines.append(f"    {cs.symbol} = .;")
        if cs.width_bytes == 4:
            lines.append("    LONG(0x00000000);")
            if cs.invert:
                lines.append("    LONG(0xFFFFFFFF);")
        else:
            lines.append("    SHORT(0x0000);")
            if cs.invert:
                lines.append("    SHORT(0xFFFF);")
        lines.append(f"    . = ALIGN({cs.align});")
        lines.append(f"  }} > {cs_mem}")
        lines.append("")

    for item in fixed_items:
        if isinstance(item, OverlayBlock):
            _emit_overlay(item)
        else:
            _emit_group(item)

    if not emitted_specials:
        lines.extend(
            [
                "  .csa (NOLOAD) : ALIGN(64)",
                "  {",
                "    __CSA_BEGIN = .;",
                "    . += 0x2000;",
                "    . = ALIGN(64);",
                "    __CSA_END = .;",
                f"  }} > {default_ram}",
                "",
                "  .stack (NOLOAD) : ALIGN(8)",
                "  {",
                "    __STACK_END = .;",
                "    . += 0x4000;",
                "    . = ALIGN(8);",
                "    __STACK_BEGIN = .;",
                f"  }} > {default_ram}",
                "",
            ]
        )

    # Sort BSS and copy sections with canonical iLLD ordering first, preserving order for extras
    ordered_bss = sorted(
        enumerate(bss_sections),
        key=lambda item: (_BSS_CANONICAL_ORDER.get(item[1][0], 100), item[0]),
    )
    ordered_copy = sorted(
        enumerate(copy_sections),
        key=lambda item: (_COPY_CANONICAL_ORDER.get(item[1][0], 100), item[0]),
    )

    ct_align = model.copytable.align if model.copytable is not None else 4
    ct_tables = model.copytable.tables if model.copytable is not None else []

    if copytable_abi == "gnu":
        lines.extend(
            [
                f"  .clear_table : ALIGN({ct_align})",
                "  {",
                "    __clear_table = .;",
            ]
        )
        for _, (sec_name, _sp, _core) in ordered_bss:
            lines.extend(
                [
                    f"    LONG(ADDR({sec_name}));",
                    f"    LONG(SIZEOF({sec_name}));",
                ]
            )
        lines.extend(
            [
                "    LONG(-1);",
                "    LONG(-1);",
                f"  }} > {default_rom}",
                "",
            ]
        )
        _emit_copytable_block(
            lines,
            section_name=".copy_table",
            symbol_lines=("    __copy_table = .;",),
            ct_align=ct_align,
            default_rom=default_rom,
            copytable_abi=copytable_abi,
            copy_secs=[sec_name for _, (sec_name, _sp, _core) in ordered_copy],
        )

        # Emit dedicated per-core copytable sections filtered by tbl.spaces
        single_tbl = len(ct_tables) == 1
        for tbl in ct_tables:
            if not _IDENT_RE.fullmatch(tbl.symbol):
                raise ValueError(f"Invalid copytable symbol identifier: {tbl.symbol!r}")
            norm_tbl_spaces, tbl_cores = _normalize_copytable_spaces(tbl.spaces)
            matched_copy = [
                sec_name
                for _, (sec_name, sec_sp, sec_core) in ordered_copy
                if _section_matches_copytable(
                    sec_sp,
                    sec_core,
                    tbl.spaces,
                    single_table=single_tbl,
                    norm_tbl_spaces=norm_tbl_spaces,
                    tbl_cores=tbl_cores,
                )
            ]
            _emit_copytable_block(
                lines,
                section_name=f".copy_table_{tbl.symbol}",
                symbol_lines=(f"    {tbl.symbol} = .;",),
                ct_align=ct_align,
                default_rom=default_rom,
                copytable_abi=copytable_abi,
                copy_secs=matched_copy,
            )
    else:
        # TASKING c_init ABI: (action, dest, src, len) 4-word records terminated by action == 0
        # action=1: copy, action=2: clear, action=0: end of table
        if ct_tables:
            single_tbl = len(ct_tables) == 1
            emitted_tbl_syms: list[str] = []
            for tbl in ct_tables:
                if not _IDENT_RE.fullmatch(tbl.symbol):
                    raise ValueError(f"Invalid copytable symbol identifier: {tbl.symbol!r}")
                emitted_tbl_syms.append(tbl.symbol)
                norm_tbl_spaces, tbl_cores = _normalize_copytable_spaces(tbl.spaces)
                matched_copy = [
                    sec_name
                    for _, (sec_name, sec_sp, sec_core) in ordered_copy
                    if _section_matches_copytable(
                        sec_sp,
                        sec_core,
                        tbl.spaces,
                        single_table=single_tbl,
                        norm_tbl_spaces=norm_tbl_spaces,
                        tbl_cores=tbl_cores,
                    )
                ]
                matched_bss = [
                    sec_name
                    for _, (sec_name, sec_sp, sec_core) in ordered_bss
                    if _section_matches_copytable(
                        sec_sp,
                        sec_core,
                        tbl.spaces,
                        single_table=single_tbl,
                        norm_tbl_spaces=norm_tbl_spaces,
                        tbl_cores=tbl_cores,
                    )
                ]
                _emit_copytable_block(
                    lines,
                    section_name=f".copy_table_{tbl.symbol}",
                    symbol_lines=(f"    {tbl.symbol} = .;",),
                    ct_align=ct_align,
                    default_rom=default_rom,
                    copytable_abi=copytable_abi,
                    copy_secs=matched_copy,
                    bss_secs=matched_bss,
                )
            if "_lc_ub_table" not in emitted_tbl_syms and emitted_tbl_syms:
                lines.append(f"  PROVIDE(_lc_ub_table = {emitted_tbl_syms[0]});")
                lines.append("")
        else:
            _emit_copytable_block(
                lines,
                section_name=".copy_table",
                symbol_lines=(
                    "    _lc_ub_table = .;",
                    "    PROVIDE(__copy_table = _lc_ub_table);",
                ),
                ct_align=ct_align,
                default_rom=default_rom,
                copytable_abi=copytable_abi,
                copy_secs=[sec_name for _, (sec_name, _sp, _core) in ordered_copy],
                bss_secs=[sec_name for _, (sec_name, _sp, _core) in ordered_bss],
            )

    for m in unique_memories:
        if m.kind == "rom" and 0x80000000 <= m.origin < 0xA0000000:
            lines.append(
                f"  PROVIDE(__{m.name}_UNCACHED = ORIGIN({m.name}) + 0x20000000);"
            )

    # Emit fallback ORIGIN bindings only for SDA regions with no matching section,
    # and record an explicit diagnostic warning for each fallback.
    for role, sym, alias, fallback_mem in sda_defs:
        if role not in sda_sections:
            model.diagnostics.append(
                Diagnostic(
                    severity="warning",
                    file=source_name,
                    line=1,
                    code="sda-fallback",
                    message=(
                        f"No small-data section found for {sym}/{alias}; "
                        f"falling back to ORIGIN({fallback_mem})"
                    ),
                )
            )
            lines.append(f"  PROVIDE({sym} = ORIGIN({fallback_mem}));")
            lines.append(f"  PROVIDE({alias} = {sym});")

    lines.extend(
        [
            "  /DISCARD/ : { *(.ARM.exidx*) }",
            "}",
            "",
        ]
    )
    return "\n".join(lines)


def emit_crc_manifest(model: LslModel, source_name: str = "input.lsl") -> dict[str, object]:
    """Emit a structured JSON-serializable checksum manifest for post-link ELF patching."""
    entries: list[dict[str, object]] = []
    for cs in model.checksums:
        start_val: str = f"0x{cs.start:08X}" if isinstance(cs.start, int) else cs.start
        end_val: str = f"0x{cs.end:08X}" if isinstance(cs.end, int) else cs.end
        entries.append(
            {
                "name": cs.name,
                "symbol": cs.symbol,
                "algorithm": cs.algorithm,
                "width_bytes": cs.width_bytes,
                "byteorder": cs.byteorder,
                "start": start_val,
                "end": end_val,
                "fill": cs.fill,
                "exclude_self": cs.exclude_self,
                "invert": cs.invert,
            }
        )
    return {
        "version": 1,
        "source": _sanitize_source_name(source_name),
        "checksums": entries,
    }


SELF_TEST_LSL = """
// Minimal TASKING LSL fixture for AURIX TC4Dx RAM-only / PFLASH test
entry "_start";

memory PFLASH0
{
    mau = 8;
    size = 1M;
    type = rom;
    map ( dest=bus:tc0:fpi_bus, dest_offset=0x80000000, size=1M );
}

memory DSPR0
{
    mau = 8;
    size = 128K;
    type = ram;
    map ( dest=bus:tc0:fpi_bus, dest_offset=0x70000000, size=128K );
}

section_layout :vtc:linear
{
    group .text (ordered, run_addr=mem:PFLASH0, align=4)
    {
        select ".text._start";
        select ".text*";
    }
    group .rodata (ordered, run_addr=mem:PFLASH0, align=4)
    {
        select ".rodata*";
    }
    group .sdata (ordered, run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        select ".sdata*";
    }
    group .data (ordered, run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        select ".data*";
    }
    group .bss (ordered, run_addr=mem:DSPR0, align=4)
    {
        select ".bss*";
    }
    group .reserved_hdr (reserved, run_addr=0x7001F000, size=128, align=64)
    {
    }
}

csa csa0 (size = 8K, align = 64, mem = mem:DSPR0);
stack ustack0 (size = 16K, align = 8, mem = mem:DSPR0);
heap heap0 (size = 4K, align = 8, mem = mem:DSPR0);
"""


def _run_extended_self_tests() -> None:
    # 1. Missing include must fail with file:line diagnostic naming the missing file
    #    (both for nonexistent files and when built-in derivative fallback is disabled)
    missing_lsl = 'include "tc39x.lsl";\nentry "_start";\n'
    try:
        parse_lsl(missing_lsl, source_name="app.lsl", use_builtin_lsl=False)
        raise AssertionError("Expected LslParseError for missing include with use_builtin_lsl=False")
    except LslParseError as exc:
        msg = str(exc)
        assert "app.lsl:1: error: [missing-include]" in msg, msg
        assert "tc39x.lsl" in msg, msg

    try:
        parse_lsl('include "does_not_exist_derivative.lsl";\n', source_name="app.lsl")
        raise AssertionError("Expected LslParseError for nonexistent include")
    except LslParseError as exc:
        msg = str(exc)
        assert "app.lsl:1: error: [missing-include]" in msg, msg
        assert "does_not_exist_derivative.lsl" in msg, msg

    # 2. Unsupported directives/attributes/copytable options fail by default
    #    and succeed as warnings with --allow-unsupported
    unsupported_lsl = """
memory PFLASH0 { mau = 8; size = 1M; type = rom; map ( dest_offset=0x80000000, size=1M ); }
memory DSPR0 { mau = 8; size = 128K; type = ram; map ( dest_offset=0x70000000, size=128K ); }
unknown_top_directive foo { size = 256; }
section_setup :vtc:linear
{
    copytable (align = 4, compression = lzss, table { symbol = "_lc_ub_table_tc0"; space = :tc0:linear; });
}
section_layout :vtc:linear
{
    group .text (ordered, mystery_attr = 1, run_addr=mem:PFLASH0, align=4)
    {
        select ".text*";
    }
}
"""
    try:
        parse_lsl(unsupported_lsl, source_name="vendor.lsl")
        raise AssertionError("Expected LslParseError for unsupported directives")
    except LslParseError as exc:
        codes = {d.code for d in exc.diagnostics}
        msg = str(exc)
        assert "unsupported-directive" in codes, exc.diagnostics
        assert "unsupported-attr" in codes, exc.diagnostics
        assert "unsupported-copytable-option" in codes, exc.diagnostics
        assert "unknown_top_directive" in msg, msg
        assert "mystery_attr" in msg, msg
        assert "compression" in msg, msg
        assert "vendor.lsl:" in msg, msg

    warn_model = parse_lsl(
        unsupported_lsl, source_name="vendor.lsl", allow_unsupported=True
    )
    assert all(d.severity == "warning" for d in warn_model.diagnostics)
    assert any("unknown_top_directive" in d.message for d in warn_model.diagnostics)
    assert any("mystery_attr" in d.message for d in warn_model.diagnostics)
    assert any(
        d.code == "unsupported-copytable-option" and "compression" in d.message
        for d in warn_model.diagnostics
    )

    # 3. Full scenario: -I include search path, nested groups, fill = 0xAA,
    #    all small-data/zero-data startup tables, nocopy exclusion, and SDA bindings
    with tempfile.TemporaryDirectory() as td:
        td_path = Path(td)
        inc_search = td_path / "inc_dir"
        inc_search.mkdir()
        (inc_search / "tc39x.lsl").write_text(
            "memory PFLASH0 { mau = 8; size = 2M; type = rom; "
            "map ( dest=bus:tc0:fpi_bus, dest_offset=0x80000000, size=2M ); }\n"
            "memory DSPR0 { mau = 8; size = 240K; type = ram; "
            "map ( dest=bus:tc0:fpi_bus, dest_offset=0x70000000, size=240K ); }\n",
            encoding="utf-8",
        )
        full_lsl = """
include "tc39x.lsl";
entry "_start";

section_layout :vtc:linear
{
    group outer_code (ordered, run_addr=mem:PFLASH0, align=4, fill=0xAA)
    {
        group inner_vectors (ordered, align=32)
        {
            select ".text.vectors*";
        }
        select ".text._start";
        select ".text*";
    }
    group .sdata2 (ordered, run_addr=mem:PFLASH0, align=4)
    {
        select ".sdata2*";
    }
    group ram_init (ordered, run_addr=mem:DSPR0, load_addr=mem:PFLASH0)
    {
        group .sdata (align=4) { select ".sdata*"; }
        group .sdata3 (align=4) { select ".sdata3*"; }
        group .sdata4 (align=4) { select ".sdata4*"; }
        group .zdata (align=4) { select ".zdata*"; }
        group .data (align=4) { select ".data*"; }
        group .noinit_data (nocopy, align=4) { select ".noinit_data*"; }
    }
    group ram_bss (ordered, run_addr=mem:DSPR0)
    {
        group .sbss (align=4) { select ".sbss*"; }
        group .sbss3 (align=4) { select ".sbss3*"; }
        group .sbss4 (align=4) { select ".sbss4*"; }
        group .zbss (align=4) { select ".zbss*"; }
        group .bss (align=4) { select ".bss*"; }
    }
}
"""
        model = parse_lsl(
            full_lsl,
            base_dir=td_path,
            include_dirs=[inc_search],
            source_name="full_test.lsl",
        )
        ld = emit_gnu_ld(model, "full_test.lsl")

        # Nested group inner_vectors alignment=32 and inherited fill=0xAA
        assert ".inner_vectors : ALIGN(32)" in ld, ld
        assert "FILL(0xAA);" in ld, ld
        assert "> PFLASH0 =0xAA" in ld, ld
        assert ".outer_code : ALIGN(4)" in ld, ld

        # Full __clear_table coverage: .bss, .sbss, .zbss, .sbss3, .sbss4
        for sec in (".bss", ".sbss", ".zbss", ".sbss3", ".sbss4"):
            assert f"LONG(ADDR({sec}));" in ld, f"Missing {sec} in __clear_table"
            assert f"LONG(SIZEOF({sec}));" in ld, f"Missing SIZEOF({sec}) in __clear_table"

        # Full __copy_table coverage: .data, .sdata, .zdata, .sdata3, .sdata4; nocopy excluded
        for sec in (".data", ".sdata", ".zdata", ".sdata3", ".sdata4"):
            assert f"LONG(LOADADDR({sec}));" in ld, f"Missing {sec} in __copy_table"
            assert f"LONG(ADDR({sec}));" in ld, f"Missing ADDR({sec}) in __copy_table"
            assert f"LONG(SIZEOF({sec}));" in ld, f"Missing SIZEOF({sec}) in __copy_table"
        assert "LOADADDR(.noinit_data)" not in ld, "nocopy group leaked into __copy_table"

        # All 4 SDA symbols bound to actual section addresses, zero fallback warnings
        assert "PROVIDE(_SMALL_DATA_ = ADDR(.sdata));" in ld, ld
        assert "PROVIDE(__A0_MEM = _SMALL_DATA_);" in ld, ld
        assert "PROVIDE(_SMALL_DATA2_ = ADDR(.sdata2));" in ld, ld
        assert "PROVIDE(__A1_MEM = _SMALL_DATA2_);" in ld, ld
        assert "PROVIDE(_SMALL_DATA3_ = ADDR(.sdata3));" in ld, ld
        assert "PROVIDE(__A8_MEM = _SMALL_DATA3_);" in ld, ld
        assert "PROVIDE(_SMALL_DATA4_ = ADDR(.sdata4));" in ld, ld
        assert "PROVIDE(__A9_MEM = _SMALL_DATA4_);" in ld, ld
        assert not any(d.code == "sda-fallback" for d in model.diagnostics), model.diagnostics

        # Verify `copy` attribute without explicit load_addr defaults load_mem to default_rom
        copy_only_lsl = """
include "tc39x.lsl";
section_layout :vtc:linear
{
    group .zdata (ordered, run_addr=mem:DSPR0, copy, align=4) { select ".zdata*"; }
}
"""
        copy_model = parse_lsl(
            copy_only_lsl, base_dir=td_path, include_dirs=[inc_search], source_name="copy.lsl"
        )
        copy_ld = emit_gnu_ld(copy_model, "copy.lsl")
        assert "> DSPR0 AT > PFLASH0" in copy_ld, copy_ld
        assert "LONG(LOADADDR(.zdata));" in copy_ld, copy_ld

        # Verify CLI exit codes and stderr for --no-builtin-lsl, bundled fallback, and -I override
        app_path = td_path / "cli_app.lsl"
        app_path.write_text(full_lsl, encoding="utf-8")
        proc_fail = subprocess.run(
            [sys.executable, str(Path(__file__).resolve()), "--no-builtin-lsl", str(app_path)],
            text=True,
            capture_output=True,
        )
        assert proc_fail.returncode != 0, proc_fail.returncode
        assert "missing-include" in proc_fail.stderr, proc_fail.stderr
        assert "tc39x.lsl" in proc_fail.stderr, proc_fail.stderr

        # Without -I, bundled tc39x.lsl resolves offline (PFLASH0 = 3M = 0x300000)
        proc_builtin = subprocess.run(
            [sys.executable, str(Path(__file__).resolve()), str(app_path)],
            text=True,
            capture_output=True,
        )
        assert proc_builtin.returncode == 0, proc_builtin.stderr
        assert "PFLASH0 (rx) : ORIGIN = 0x80000000, LENGTH = 0x300000" in proc_builtin.stdout, (
            proc_builtin.stdout
        )
        assert ".inner_vectors : ALIGN(32)" in proc_builtin.stdout, proc_builtin.stdout

        # With -I <inc_search>, user-supplied tc39x.lsl overrides bundled (PFLASH0 = 2M = 0x200000)
        proc_ok = subprocess.run(
            [sys.executable, str(Path(__file__).resolve()), "-I", str(inc_search), str(app_path)],
            text=True,
            capture_output=True,
        )
        assert proc_ok.returncode == 0, proc_ok.stderr
        assert "PFLASH0 (rx) : ORIGIN = 0x80000000, LENGTH = 0x200000" in proc_ok.stdout, (
            proc_ok.stdout
        )
        assert ".inner_vectors : ALIGN(32)" in proc_ok.stdout, proc_ok.stdout
        assert "FILL(0xAA);" in proc_ok.stdout, proc_ok.stdout

    # 3b. Bundled AURIX derivative library: all 5 derivatives resolve offline without -I,
    #     lowercase ADS memory names resolve cleanly, local override takes precedence,
    #     and bundled TC3xx/TC39x/TC4Dx layouts match bsp/common/ld/targets.json.
    builtin_dir = _default_builtin_lsl_dir()
    assert builtin_dir is not None and builtin_dir.is_dir(), (
        "Bundled AURIX LSL directory (bsp/common/lsl) must be discoverable"
    )
    for deriv_file, expected_pflash_len, expected_dspr0_len in (
        ("tc27x.lsl", "0x200000", "0x1C000"),
        ("tc3xx.lsl", "0x300000", "0x3C000"),
        ("tc37x.lsl", "0x300000", "0x3C000"),
        ("tc39x.lsl", "0x300000", "0x3C000"),
        ("tc4dx.lsl", "0x400000", "0x3C000"),
    ):
        ads_script = (
            f'include "{deriv_file}";\n'
            'entry "_start";\n'
            "section_layout :vtc:linear {\n"
            '    group .text (ordered, run_addr=mem:pflash0, align=4) { select ".text*"; }\n'
            '    group .bss (ordered, run_addr=mem:dspr0, align=4) { select ".bss*"; }\n'
            "}\n"
        )
        d_model = parse_lsl(ads_script, source_name=f"ads_{deriv_file}")
        d_ld = emit_gnu_ld(d_model, f"ads_{deriv_file}")
        assert f"PFLASH0 (rx) : ORIGIN = 0x80000000, LENGTH = {expected_pflash_len}" in d_ld, d_ld
        assert f"DSPR0 (rwx) : ORIGIN = 0x70000000, LENGTH = {expected_dspr0_len}" in d_ld, d_ld
        assert "> PFLASH0" in d_ld and "> DSPR0" in d_ld, d_ld

    # Project-local override (base_dir) takes precedence over bundled tc3xx.lsl
    with tempfile.TemporaryDirectory() as td:
        local_dir = Path(td) / "proj"
        local_dir.mkdir()
        (local_dir / "tc3xx.lsl").write_text(
            "memory PFLASH0 { mau = 8; size = 1M; type = rom; "
            "map (dest=bus:tc0:fpi_bus, dest_offset=0x80000000, size=1M); }\n"
            "memory DSPR0 { mau = 8; size = 64K; type = ram; "
            "map (dest=bus:tc0:fpi_bus, dest_offset=0x70000000, size=64K); }\n",
            encoding="utf-8",
        )
        local_model = parse_lsl(
            'include "tc3xx.lsl";\n',
            base_dir=local_dir,
            source_name="local_override.lsl",
        )
        local_ld = emit_gnu_ld(local_model, "local_override.lsl")
        assert "PFLASH0 (rx) : ORIGIN = 0x80000000, LENGTH = 0x100000" in local_ld, local_ld
        assert "DSPR0 (rwx) : ORIGIN = 0x70000000, LENGTH = 0x10000" in local_ld, local_ld

        # Path traversal remains blocked even when bundled LSL dir is enabled
        try:
            parse_lsl('include "../escape.lsl";\n', base_dir=local_dir, source_name="trav.lsl")
            raise AssertionError("Expected LslParseError for path traversal")
        except LslParseError as exc:
            assert any(d.code == "disallowed-include" for d in exc.diagnostics), exc.diagnostics

        # Symlinked built-in LSL directory is rejected by _default_builtin_lsl_dir
        fake_root = Path(td) / "fake_root"
        real_lsl = Path(td) / "real_lsl"
        real_lsl.mkdir()
        (fake_root / "bsp" / "common").mkdir(parents=True)
        (fake_root / "bsp" / "common" / "lsl").symlink_to(real_lsl)
        assert _default_builtin_lsl_dir(fake_root) is None, (
            "_default_builtin_lsl_dir must reject symlinked lsl directory"
        )

    # Lowercase memory names in checksum blocks resolve case-insensitively (e.g. pflash1 -> PFLASH1)
    cs_lsl = (
        'include "tc37x.lsl";\n'
        "section_layout :vtc:linear {\n"
        '    group .text (ordered, run_addr=mem:pflash0, align=4) { select ".text*"; }\n'
        "    group .crc (ordered, run_addr=mem:pflash1, align=4) {\n"
        "        checksum (algorithm=crc32, range = 0x80000000 .. 0x80010000);\n"
        "    }\n"
        "}\n"
    )
    cs_model = parse_lsl(cs_lsl, source_name="cs_lower.lsl")
    cs_ld = emit_gnu_ld(cs_model, "cs_lower.lsl")
    assert ".checksum_crc_0" in cs_ld and "} > PFLASH1" in cs_ld, cs_ld

    # Cross-check bundled tc3xx/tc39x/tc4dx memory regions against bsp/common/ld/targets.json
    targets_json_path = builtin_dir.parent / "ld" / "targets.json"
    if targets_json_path.is_file():
        targets_doc = json.loads(targets_json_path.read_text(encoding="utf-8"))
        by_output = {t["output"]: t for t in targets_doc.get("targets", [])}
        for deriv_file, target_out in (
            ("tc3xx.lsl", "bsp/tricore-tc3xx/aurix-tc3xx-illd.ld"),
            ("tc39x.lsl", "bsp/tricore-tc3xx/aurix-tc3xx-illd.ld"),
            ("tc4dx.lsl", "bsp/tricore-tc4xx/aurix-tc4dx-illd.ld"),
        ):
            t_spec = by_output.get(target_out)
            assert t_spec is not None, target_out
            d_model = parse_lsl(f'include "{deriv_file}";\n', source_name=f"xcheck_{deriv_file}")
            mem_map = {m.name: m for m in d_model.memories}
            for grp in t_spec.get("memory_groups", []):
                for name, _flags, origin_s, size_s in grp:
                    assert name in mem_map, f"{deriv_file} missing region {name}"
                    reg = mem_map[name]
                    assert reg.origin == int(origin_s, 0), (
                        f"{deriv_file}:{name} origin 0x{reg.origin:X} != {origin_s}"
                    )
                    assert reg.size == parse_size(size_s), (
                        f"{deriv_file}:{name} size 0x{reg.size:X} != {size_s}"
                    )

    # 4. Audit iLLD fixture: #define, #ifndef, #if/#elif/#else/#endif, #undef, #include,
    #    architecture/processor/core blocks, section_setup (copytable, vector_table, reserved),
    #    extended select ([.data*], *:file.o:*, parenthesized, attribute filters), and checksums
    with tempfile.TemporaryDirectory() as td:
        root_dir = Path(td)
        proj_dir = root_dir / "proj"
        inc_dir = root_dir / "illd_inc"
        proj_dir.mkdir()
        inc_dir.mkdir()

        (inc_dir / "tc4dx_arch.lsl").write_text(
            """
#ifndef __TC4DX_ARCH_LSL__
#define __TC4DX_ARCH_LSL__
#define PFLASH_BASE 0x80000000
#define DSPR0_BASE  0x70000000
#define DSPR1_BASE  0x60000000

architecture TC
{
    endianness { little; }
    bus fpi_bus { mau = 8; width = 32; }
    space linear
    {
        id = 1;
        mau = 8;
        map (src_offset=0x0, dest_offset=0x0, size=4G, dest=bus:fpi_bus);
    }
}

architecture TC1V1.8 extends TC
{
}

processor mpe
{
    derivative = tc4dx;
}

derivative tc4dx
{
    core tc0
    {
        architecture = TC1V1.8;
        space_id_offset = 100;
        copytable_space = vtc:linear;
        memory PFLASH0
        {
            mau = 8;
            size = 4M;
            type = rom;
            map (dest=bus:tc0:fpi_bus, dest_offset=PFLASH_BASE, size=4M);
        }
        memory DSPR0
        {
            mau = 8;
            size = 240K;
            type = ram;
            map (dest=bus:tc0:fpi_bus, dest_offset=DSPR0_BASE, size=240K);
        }
        csa csa (size = CSA_SIZE, align = 64);
        stack ustack (min_size = 16K, fixed, align = 8);
        stack istack (min_size = 4K, fixed, align = 8);
    }
    core tc1
    {
        architecture = TC1V1.8;
        space_id_offset = 200;
        memory DSPR1
        {
            mau = 8;
            size = 240K;
            type = ram;
            map (dest=bus:tc1:fpi_bus, dest_offset=DSPR1_BASE, size=240K);
        }
        csa csa (size = 8K, align = 64);
        stack ustack (min_size = 8K, fixed, align = 8);
    }
    core vtc
    {
        architecture = TC;
        import tc0;
        import tc1;
    }
}
#endif
""",
            encoding="utf-8",
        )

        audit_lsl = """
#ifndef CSA_SIZE
#define CSA_SIZE 8K
#endif
#define ENABLE_CRC 1
#define TEMP_MACRO 99
#undef TEMP_MACRO
#if defined(ENABLE_CRC) && (ENABLE_CRC == 1) && !defined(TEMP_MACRO)
#define CRC_ALGO crc32
#elif 0
#define CRC_ALGO bad_algo
#else
#define CRC_ALGO crc16
#endif

#include "tc4dx_arch.lsl"

entry "_start";

section_setup :vtc:linear
{
    copytable
    (
        align = 4,
        dest = linear,
        table
        {
            symbol = "_lc_ub_table_tc0";
            space = :tc0:linear, :tc0:abs18;
        }
    );
    vector_table "traptab_tc0" (vector_size = 32, size = 8, run_addr = PFLASH_BASE + 0x100);
    vector_table "inttab_tc0" (vector_size = 32, size = 256, run_addr = PFLASH_BASE + 0x2000);
    reserved 0x7003B000 .. 0x7003B0FF;
    checksum app_crc (algorithm = CRC_ALGO, start = PFLASH_BASE, end = 0x80004000, align = 4);
    checksum app_crc16 (algorithm = crc16_ccitt, range = 0x80000000 .. 0x80001000, align = 2, invert = true);
}

section_layout :vtc:linear
{
    group .text (ordered, run_addr=mem:PFLASH0, align=4)
    {
        select [x] ".text._start";
        select ("[.text*]", "*:file.o:*");
    }
    group .sdata2 (ordered, run_addr=mem:PFLASH0, align=4)
    {
        select "[.sdata2*]";
    }
    group .sdata (ordered, run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        select [r+w] "[.sdata*]";
    }
    group .sdata3 (ordered, run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        select "[.sdata3*]";
    }
    group .sdata4 (ordered, run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        select "[.sdata4*]";
    }
    group .data (ordered, run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        select "[.data*]";
        select "*:driver.o:.data*" (attributes = rw);
    }
    group .bss (ordered, run_addr=mem:DSPR0, align=4)
    {
        select "[.bss*]";
    }
}
"""
        audit_path = proj_dir / "audit_illd.lsl"
        out_ld_path = proj_dir / "audit_illd.ld"
        audit_path.write_text(audit_lsl, encoding="utf-8")

        proc_audit = subprocess.run(
            [
                sys.executable,
                str(Path(__file__).resolve()),
                "-I",
                str(inc_dir),
                "-D",
                "CSA_SIZE=12K",
                "-o",
                str(out_ld_path),
                str(audit_path),
            ],
            text=True,
            capture_output=True,
        )
        assert proc_audit.returncode == 0, f"Audit fixture failed:\n{proc_audit.stderr}"
        ld_out = out_ld_path.read_text(encoding="utf-8")
        crc_manifest_path = out_ld_path.with_suffix(".crc.json")
        assert crc_manifest_path.is_file(), "Expected auto-generated .crc.json manifest"
        manifest = json.loads(crc_manifest_path.read_text(encoding="utf-8"))
        assert len(manifest["checksums"]) == 2, manifest
        assert manifest["checksums"][0]["algorithm"] == "crc32", manifest
        assert manifest["checksums"][0]["symbol"] == "__CHECKSUM_app_crc", manifest
        assert manifest["checksums"][1]["algorithm"] == "crc16_ccitt", manifest
        assert manifest["checksums"][1]["invert"] is True, manifest

        assert "PFLASH0 (rx) : ORIGIN = 0x80000000, LENGTH = 0x400000" in ld_out, ld_out
        assert "DSPR0 (rwx) : ORIGIN = 0x70000000, LENGTH = 0x3C000" in ld_out, ld_out
        assert "DSPR1 (rwx) : ORIGIN = 0x60000000, LENGTH = 0x3C000" in ld_out, ld_out
        assert "__TRAPTAB_CPU0 = .;" in ld_out, ld_out
        assert "__INTTAB_CPU0 = .;" in ld_out, ld_out
        assert ".copy_table__lc_ub_table_tc0 : ALIGN(4)" in ld_out, ld_out
        assert "_lc_ub_table_tc0 = .;" in ld_out, ld_out
        assert "unsupported-select-filter" in proc_audit.stderr, proc_audit.stderr
        assert ". += 0x3000;" in ld_out, ld_out  # -D CSA_SIZE=12K applied
        assert "__CSA0_END = .;" in ld_out, ld_out
        assert "__CSA1_END = .;" in ld_out, ld_out
        assert "__USTACK0 = .;" in ld_out, ld_out
        assert "__USTACK1 = .;" in ld_out, ld_out
        assert "__ISTACK0 = .;" in ld_out, ld_out
        assert "*file.o(*)" in ld_out, ld_out
        assert "*driver.o(.data*)" in ld_out, ld_out
        assert "*(.data*)" in ld_out, ld_out
        assert "__CHECKSUM_app_crc = .;" in ld_out, ld_out
        assert "__CHECKSUM_app_crc16 = .;" in ld_out, ld_out

        # Verify model hierarchy metadata
        audit_model = parse_lsl(
            audit_lsl,
            base_dir=proj_dir,
            include_dirs=[inc_dir],
            source_name="audit_illd.lsl",
            defines={"CSA_SIZE": "12K"},
        )
        assert "TC" in audit_model.architectures and "TC1V1.8" in audit_model.architectures
        assert audit_model.processors.get("mpe") == "tc4dx"
        assert [c.name for c in audit_model.cores] == ["tc0", "tc1", "vtc"]
        assert len(audit_model.bus_mappings) >= 4

        # Verify exact file:line diagnostic preservation across #include + macro expansion
        (inc_dir / "bad_inc.lsl").write_text(
            "/* line 1 */\n"
            "/* line 2 */\n"
            "bad_unknown_directive foo;\n",
            encoding="utf-8",
        )
        try:
            parse_lsl(
                '#define M 1\n#include "bad_inc.lsl"\n',
                base_dir=proj_dir,
                include_dirs=[inc_dir],
                source_name="main.lsl",
            )
            raise AssertionError("Expected LslParseError for bad_inc.lsl")
        except LslParseError as exc:
            msg = str(exc)
            assert "bad_inc.lsl:3: error: [unsupported-directive]" in msg, msg

        # Verify #include respects sandbox (blocks ../ traversal, absolute paths, and escaping symlinks)
        outside = root_dir / "secret.lsl"
        outside.write_text('entry "SECRET";\n', encoding="utf-8")
        esc_link = proj_dir / "esc.lsl"
        esc_link.symlink_to(outside)
        for bad_pp_inc in (
            '#include "../secret.lsl"\n',
            f'#include "{outside}"\n',
            '#include "esc.lsl"\n',
        ):
            try:
                parse_lsl(bad_pp_inc, base_dir=proj_dir)
                raise AssertionError(f"Expected LslParseError for disallowed #include: {bad_pp_inc!r}")
            except LslParseError as exc:
                assert any(d.code == "disallowed-include" for d in exc.diagnostics), exc.diagnostics

        # Verify unsupported #if expression and unknown checksum algorithm fail with file:line errors
        try:
            parse_lsl("#if unknown_fn(1)\n#endif\n", source_name="bad_if.lsl")
            raise AssertionError("Expected LslParseError for unsupported #if expression")
        except LslParseError as exc:
            assert "bad_if.lsl:1: error: [unsupported-preproc]" in str(exc), str(exc)

        try:
            parse_lsl(
                "memory PFLASH0 { mau = 8; size = 1M; type = rom; map (dest_offset=0x80000000, size=1M); }\n"
                "section_setup :vtc:linear { checksum c0 (algorithm = sha999, start = 0x80000000, end = 0x80000100); }\n",
                source_name="bad_crc.lsl",
            )
            raise AssertionError("Expected LslParseError for unknown checksum algorithm")
        except LslParseError as exc:
            assert "bad_crc.lsl:2: error: [unsupported-checksum]" in str(exc), str(exc)

    # 5. Overlays, priority descending ordering, and contiguous child group adjacency
    ov_prio_lsl = """
memory PFLASH0 { mau = 8; size = 1M; type = rom; map (dest_offset=0x80000000, size=1M); }
memory DSPR0 { mau = 8; size = 128K; type = ram; map (dest_offset=0x70000000, size=128K); }
section_layout :tc0:linear
{
    group .low_prio (priority = 1, run_addr=mem:DSPR0, align=4) { select ".low*"; }
    group calib_block (contiguous, priority = 5, run_addr=mem:DSPR0, align=4)
    {
        group .cal_a (align=4) { select ".cal_a*"; }
        group .cal_b (align=4) { select ".cal_b*"; }
    }
    group .high_prio (priority = 10, run_addr=mem:DSPR0, align=4) { select ".high*"; }
    overlay cal_overlay (priority = 3, run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        group .ov_page0 (align=4) { select ".ov_page0*"; }
        group .ov_page1 (align=4) { select ".ov_page1*"; }
    }
}
"""
    ov_model = parse_lsl(ov_prio_lsl, source_name="ov_prio.lsl")
    ov_ld = emit_gnu_ld(ov_model, "ov_prio.lsl")
    idx_high = ov_ld.index(".high_prio : ALIGN(4)")
    idx_cal_a = ov_ld.index(".cal_a : ALIGN(4)")
    idx_cal_b = ov_ld.index(".cal_b : ALIGN(4)")
    idx_ov = ov_ld.index("OVERLAY : AT(__ov_lma_start_cal_overlay)")
    idx_low = ov_ld.index(".low_prio : ALIGN(4)")
    assert idx_high < idx_cal_a < idx_cal_b < idx_ov < idx_low, ov_ld
    assert ".__ov_lma_start_cal_overlay" in ov_ld, ov_ld
    assert ".__ov_lma_end_cal_overlay" in ov_ld, ov_ld
    assert "PROVIDE(__load_start_ov_page0 = LOADADDR(.ov_page0));" in ov_ld, ov_ld
    assert "PROVIDE(__load_stop_ov_page0 = LOADADDR(.ov_page0) + SIZEOF(.ov_page0));" in ov_ld, ov_ld
    assert "PROVIDE(__load_start_ov_page1 = LOADADDR(.ov_page1));" in ov_ld, ov_ld
    assert "PROVIDE(__load_stop_ov_page1 = LOADADDR(.ov_page1) + SIZEOF(.ov_page1));" in ov_ld, ov_ld
    assert "} > DSPR0" in ov_ld, ov_ld
    assert "> PFLASH0" in ov_ld, ov_ld
    assert "LONG(LOADADDR(.ov_page0));" not in ov_ld, ov_ld

    # 6. Select attribute filters with --objects ELF32 flag resolution vs warning without --objects
    def _build_synthetic_elf32_obj(sections: Sequence[tuple[str, int]]) -> bytes:
        return elf32_util.build_elf32(
            e_type=elf32_util.ET_REL,
            e_machine=elf32_util.EM_TRICORE,
            sections=[
                elf32_util.Elf32SectionSpec(
                    name=sname,
                    data=b"\x00" * 4,
                    sh_flags=sflags,
                    sh_addralign=4,
                )
                for sname, sflags in sections
            ],
        )

    filter_lsl = """
memory PFLASH0 { mau = 8; size = 1M; type = rom; map (dest_offset=0x80000000, size=1M); }
memory DSPR0 { mau = 8; size = 128K; type = ram; map (dest_offset=0x70000000, size=128K); }
section_layout :tc0:linear
{
    group .shared_code (run_addr=mem:PFLASH0, align=4)
    {
        select ".shared*" (attributes = rx);
    }
    group .shared_data (run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        select [r+w] ".shared*";
    }
}
"""
    with tempfile.TemporaryDirectory() as td:
        obj_p = Path(td) / "shared.o"
        obj_p.write_bytes(
            _build_synthetic_elf32_obj(
                [
                    (".shared.rx", SHF_ALLOC | SHF_EXECINSTR),
                    (".shared.rw", SHF_ALLOC | SHF_WRITE),
                    (".shared.ro", SHF_ALLOC),
                ]
            )
        )
        f_model = parse_lsl(filter_lsl, source_name="filter.lsl")
        f_ld_resolved = emit_gnu_ld(f_model, "filter.lsl", objects=[obj_p])
        assert "INPUT_SECTION_FLAGS" not in f_ld_resolved, f_ld_resolved
        assert not any(
            d.code == "unsupported-select-filter" for d in f_model.diagnostics
        ), f_model.diagnostics
        code_blk = f_ld_resolved.split(".shared_code : ALIGN(4)")[1].split("}")[0]
        data_blk = f_ld_resolved.split(".shared_data : ALIGN(4)")[1].split("}")[0]
        assert "*shared.o(.shared.rx)" in code_blk, code_blk
        assert ".shared.rw" not in code_blk, code_blk
        assert "*shared.o(.shared.rw)" in data_blk, data_blk
        assert ".shared.rx" not in data_blk, data_blk

        # Without --objects, must emit structured unsupported-select-filter diagnostics
        f_ld_no_obj = emit_gnu_ld(f_model, "filter.lsl")
        filt_diags = [d for d in f_model.diagnostics if d.code == "unsupported-select-filter"]
        assert len(filt_diags) == 2, f_model.diagnostics
        assert "WARNING [unsupported-select-filter]" in f_ld_no_obj, f_ld_no_obj

        # 7. Dual-core per-core copytables in GNU and TASKING c_init ABIs
        dual_lsl = """
memory PFLASH0 { mau = 8; size = 2M; type = rom; map (dest=bus:tc0:fpi_bus, dest_offset=0x80000000, size=2M); }
memory DSPR0 { mau = 8; size = 128K; type = ram; map (dest=bus:tc0:fpi_bus, dest_offset=0x70000000, size=128K); }
memory DSPR1 { mau = 8; size = 128K; type = ram; map (dest=bus:tc1:fpi_bus, dest_offset=0x60000000, size=128K); }
section_setup :vtc:linear
{
    copytable
    (
        align = 4,
        dest = linear,
        table { symbol = "_lc_ub_table_tc0"; space = :tc0:linear; },
        table { symbol = "_lc_ub_table_tc1"; space = :tc1:linear; }
    );
}
section_layout :tc0:linear
{
    group .data_tc0 (run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4) { select ".data.tc0*"; }
    group .bss_tc0 (run_addr=mem:DSPR0, align=4) { select ".bss.tc0*"; }
}
section_layout :tc1:linear
{
    group .data_tc1 (run_addr=mem:DSPR1, load_addr=mem:PFLASH0, align=4) { select ".data.tc1*"; }
    group .bss_tc1 (run_addr=mem:DSPR1, align=4) { select ".bss.tc1*"; }
}
"""
        dual_model = parse_lsl(dual_lsl, source_name="dual.lsl")
        dual_gnu = emit_gnu_ld(dual_model, "dual.lsl", copytable_abi="gnu")
        tc0_gnu = dual_gnu.split(".copy_table__lc_ub_table_tc0 : ALIGN(4)")[1].split("}")[0]
        tc1_gnu = dual_gnu.split(".copy_table__lc_ub_table_tc1 : ALIGN(4)")[1].split("}")[0]
        assert "_lc_ub_table_tc0 = .;" in tc0_gnu, tc0_gnu
        assert "LONG(LOADADDR(.data_tc0));" in tc0_gnu, tc0_gnu
        assert ".data_tc1" not in tc0_gnu, tc0_gnu
        assert "LONG(-1);" in tc0_gnu, tc0_gnu
        assert "_lc_ub_table_tc1 = .;" in tc1_gnu, tc1_gnu
        assert "LONG(LOADADDR(.data_tc1));" in tc1_gnu, tc1_gnu
        assert ".data_tc0" not in tc1_gnu, tc1_gnu

        dual_tsk = emit_gnu_ld(dual_model, "dual.lsl", copytable_abi="tasking")
        tc0_tsk = dual_tsk.split(".copy_table__lc_ub_table_tc0 : ALIGN(4)")[1].split("}")[0]
        tc1_tsk = dual_tsk.split(".copy_table__lc_ub_table_tc1 : ALIGN(4)")[1].split("}")[0]
        assert "LONG(1);\n    LONG(ADDR(.data_tc0));\n    LONG(LOADADDR(.data_tc0));\n    LONG(SIZEOF(.data_tc0));" in tc0_tsk, tc0_tsk
        assert "LONG(2);\n    LONG(ADDR(.bss_tc0));\n    LONG(0);\n    LONG(SIZEOF(.bss_tc0));" in tc0_tsk, tc0_tsk
        assert "LONG(0);" in tc0_tsk, tc0_tsk
        assert "LONG(-1);" not in tc0_tsk, tc0_tsk
        assert ".data_tc1" not in tc0_tsk and ".bss_tc1" not in tc0_tsk, tc0_tsk
        assert "LONG(1);\n    LONG(ADDR(.data_tc1));\n    LONG(LOADADDR(.data_tc1));\n    LONG(SIZEOF(.data_tc1));" in tc1_tsk, tc1_tsk
        assert "LONG(2);\n    LONG(ADDR(.bss_tc1));\n    LONG(0);\n    LONG(SIZEOF(.bss_tc1));" in tc1_tsk, tc1_tsk
        assert ".data_tc0" not in tc1_tsk and ".bss_tc0" not in tc1_tsk, tc1_tsk

        # Verify CLI --copytable-abi=tasking and --objects end-to-end
        dual_p = Path(td) / "dual.lsl"
        dual_p.write_text(dual_lsl, encoding="utf-8")
        proc_tsk = subprocess.run(
            [
                sys.executable,
                str(Path(__file__).resolve()),
                "--copytable-abi=tasking",
                str(dual_p),
            ],
            text=True,
            capture_output=True,
        )
        assert proc_tsk.returncode == 0, proc_tsk.stderr
        assert "_lc_ub_table_tc0 = .;" in proc_tsk.stdout, proc_tsk.stdout
        assert "_lc_ub_table_tc1 = .;" in proc_tsk.stdout, proc_tsk.stdout

        filt_p = Path(td) / "filter.lsl"
        filt_p.write_text(filter_lsl, encoding="utf-8")
        proc_obj = subprocess.run(
            [
                sys.executable,
                str(Path(__file__).resolve()),
                "--objects",
                str(obj_p),
                str(filt_p),
            ],
            text=True,
            capture_output=True,
        )
        assert proc_obj.returncode == 0, proc_obj.stderr
        assert "*shared.o(.shared.rx)" in proc_obj.stdout, proc_obj.stdout
        assert "*shared.o(.shared.rw)" in proc_obj.stdout, proc_obj.stdout
        assert "unsupported-select-filter" not in proc_obj.stderr, proc_obj.stderr

        # 8. Regression checks for bitmask filters, multi-bucket ordering, duplicate basenames,
        # literal vs glob lookups, and matched vs unmatched unsafe section names.
        assert _matches_attr_filter(SHF_ALLOC | SHF_EXECINSTR, "rx")
        assert not _matches_attr_filter(SHF_ALLOC | SHF_WRITE | SHF_EXECINSTR, "rx")
        assert _matches_attr_filter(SHF_ALLOC | SHF_WRITE | SHF_EXECINSTR, "w")
        assert _matches_attr_filter(SHF_ALLOC | SHF_WRITE, "w")
        assert not _matches_attr_filter(SHF_ALLOC, "w")
        assert not _matches_attr_filter(SHF_ALLOC, "-r")
        assert not _matches_attr_filter(SHF_WRITE | SHF_EXECINSTR, "rx")

        dup_a = Path(td) / "dir_a"
        dup_b = Path(td) / "dir_b"
        dup_a.mkdir()
        dup_b.mkdir()
        dup_obj_a = dup_a / "dup.o"
        dup_obj_b = dup_b / "dup.o"
        # Interleave sections across flag buckets (SHF_ALLOC|SHF_WRITE vs SHF_ALLOC|SHF_WRITE|SHF_EXECINSTR)
        # and include an unmatched unsafe section name that must not break unrelated rules.
        dup_obj_a.write_bytes(
            _build_synthetic_elf32_obj(
                [
                    (".mb.1_rwx", SHF_ALLOC | SHF_WRITE | SHF_EXECINSTR),
                    (".mb.2_rw", SHF_ALLOC | SHF_WRITE),
                    (".mb.3_rwx", SHF_ALLOC | SHF_WRITE | SHF_EXECINSTR),
                    (".exact.lit", SHF_ALLOC),
                    (".unmatched bad name", SHF_ALLOC),
                ]
            )
        )
        dup_obj_b.write_bytes(
            _build_synthetic_elf32_obj(
                [
                    (".mb.4_rw", SHF_ALLOC | SHF_WRITE),
                    (".mb.5_rwx", SHF_ALLOC | SHF_WRITE | SHF_EXECINSTR),
                    (".exact.lit", SHF_ALLOC),
                ]
            )
        )
        mb_lsl = """
memory PFLASH0 { mau = 8; size = 1M; type = rom; map (dest=bus:tc0:fpi_bus, dest_offset=0x80000000, size=1M); }
memory DSPR0 { mau = 8; size = 128K; type = ram; map (dest=bus:tc0:fpi_bus, dest_offset=0x70000000, size=128K); }
section_layout :tc0:linear
{
    group .mb_out (run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        select ".mb.*" (attributes = w);
    }
    group .lit_out (run_addr=mem:PFLASH0, align=4)
    {
        select ".exact.lit" (attributes = r);
    }
    group .obj_filtered (run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        select "*dir_b*dup.o:.mb.*" (attributes = w);
    }
}
"""
        mb_model = parse_lsl(mb_lsl, source_name="mb.lsl")
        mb_ld = emit_gnu_ld(mb_model, "mb.lsl", objects=[dup_obj_a, dup_obj_b])
        mb_blk = mb_ld.split(".mb_out : ALIGN(4)")[1].split("}")[0]
        # Duplicate basenames must emit full paths, and multi-bucket order must preserve (obj, sec) order.
        expected_mb_order = [
            f"{dup_obj_a}(.mb.1_rwx)",
            f"{dup_obj_a}(.mb.2_rw)",
            f"{dup_obj_a}(.mb.3_rwx)",
            f"{dup_obj_b}(.mb.4_rw)",
            f"{dup_obj_b}(.mb.5_rwx)",
        ]
        positions = [mb_blk.index(item) for item in expected_mb_order]
        assert positions == sorted(positions), (expected_mb_order, mb_blk)
        assert "*dup.o(" not in mb_ld, mb_ld

        lit_blk = mb_ld.split(".lit_out : ALIGN(4)")[1].split("}")[0]
        assert f"{dup_obj_a}(.exact.lit)" in lit_blk, lit_blk
        assert f"{dup_obj_b}(.exact.lit)" in lit_blk, lit_blk
        assert lit_blk.index(f"{dup_obj_a}(.exact.lit)") < lit_blk.index(
            f"{dup_obj_b}(.exact.lit)"
        ), lit_blk

        obj_blk = mb_ld.split(".obj_filtered : ALIGN(4)")[1].split("}")[0]
        assert f"{dup_obj_b}(.mb.4_rw)" in obj_blk, obj_blk
        assert f"{dup_obj_b}(.mb.5_rwx)" in obj_blk, obj_blk
        assert str(dup_obj_a) not in obj_blk, obj_blk

        # Matching the unsafe section name must still raise ValueError.
        unsafe_lsl = """
memory PFLASH0 { mau = 8; size = 1M; type = rom; map (dest=bus:tc0:fpi_bus, dest_offset=0x80000000, size=1M); }
section_layout :tc0:linear
{
    group .bad_out (run_addr=mem:PFLASH0, align=4)
    {
        select ".unmatched*" (attributes = r);
    }
}
"""
        unsafe_model = parse_lsl(unsafe_lsl, source_name="unsafe.lsl")
        try:
            emit_gnu_ld(unsafe_model, "unsafe.lsl", objects=[dup_obj_a])
        except ValueError as exc:
            assert "Unsafe ELF section name" in str(exc), str(exc)
        else:
            raise AssertionError("Expected ValueError for matched unsafe ELF section name")


def run_self_test() -> int:
    root = Path(__file__).resolve().parent.parent
    llvm_mc = root / "build" / "llvm-rustc" / "bin" / "llvm-mc"
    lld = root / "build" / "llvm-rustc" / "bin" / "lld"

    with tempfile.TemporaryDirectory() as inc_td:
        outer_dir = Path(inc_td)
        inc_dir = outer_dir / "project"
        sub_dir = inc_dir / "nested"
        shared_dir = outer_dir / "shared"
        sub_dir.mkdir(parents=True)
        shared_dir.mkdir(parents=True)

        (inc_dir / "tc1_extra.lsl").write_text(
            "memory DSPR1 { mau = 8; size = 64K; type = ram; "
            "map ( dest=bus:tc1:fpi_bus, dest_offset=0x60000000, size=64K ); }\n"
            "csa csa1 (size = 4K, align = 64, mem = mem:DSPR1);\n"
            "stack ustack1 (size = 8K, align = 8, mem = mem:DSPR1);\n"
            'include "nested/istack.lsl";\n',
            encoding="utf-8",
        )
        (sub_dir / "istack.lsl").write_text(
            "stack istack0 (size = 2K, align = 8, mem = mem:DSPR0);\n",
            encoding="utf-8",
        )
        outside_file = outer_dir / "outside.lsl"
        outside_file.write_text('entry "CANARY_OUTSIDE_READ";\n', encoding="utf-8")
        shared_file = shared_dir / "common.lsl"
        shared_file.write_text('entry "SHARED_ENTRY";\n', encoding="utf-8")
        symlink_escape = inc_dir / "escape_link.lsl"
        symlink_escape.symlink_to(outside_file)

        wrapped_lsl = (
            'include "tc1_extra.lsl";\n'
            "derivative tc4dx {\n"
            + SELF_TEST_LSL
            + "}\n"
        )
        model = parse_lsl(wrapped_lsl, base_dir=inc_dir, source_name="self_test.lsl")

        # Verify path traversal, absolute paths, and escaping symlinks are rejected.
        for bad_inc in (
            'include "../outside.lsl";\n',
            f'include "{outside_file}";\n',
            'include "escape_link.lsl";\n',
        ):
            try:
                parse_lsl(bad_inc, base_dir=inc_dir)
            except ValueError:
                pass
            else:
                raise AssertionError(f"Expected ValueError for disallowed include: {bad_inc!r}")

        # Verify nested include cannot escape the original root_dir via ../../.
        (sub_dir / "escape_nested.lsl").write_text('include "../../outside.lsl";\n', encoding="utf-8")
        try:
            parse_lsl('include "nested/escape_nested.lsl";\n', base_dir=inc_dir)
        except ValueError:
            pass
        else:
            raise AssertionError("Expected ValueError for nested traversal outside root_dir")

        # Verify explicit include_dirs opt-in allows shared directory includes while still
        # rejecting paths outside all allowed roots.
        shared_rel_model = parse_lsl(
            'include "../shared/common.lsl";\n',
            base_dir=inc_dir,
            include_dirs=[shared_dir],
        )
        assert shared_rel_model.entry == "SHARED_ENTRY", shared_rel_model.entry
        shared_direct_model = parse_lsl(
            'include "common.lsl";\n',
            base_dir=inc_dir,
            include_dirs=[shared_dir],
        )
        assert shared_direct_model.entry == "SHARED_ENTRY", shared_direct_model.entry
        try:
            parse_lsl(
                'include "../outside.lsl";\n',
                base_dir=inc_dir,
                include_dirs=[shared_dir],
            )
        except ValueError:
            pass
        else:
            raise AssertionError("Expected ValueError for include outside root_dir and include_dirs")
    assert len(model.memories) == 3, model.memories
    assert model.memories[1].origin == 0x80000000
    assert model.memories[2].origin == 0x70000000
    assert any(g.name == ".text" and g.run_mem == "PFLASH0" for g in model.groups)
    assert any(g.name == ".data" and g.load_mem == "PFLASH0" for g in model.groups)
    assert any(s.kind == "csa" and s.name == "csa0" and s.size == 8192 for s in model.specials)
    assert any(s.kind == "csa" and s.name == "csa1" and s.size == 4096 for s in model.specials)

    ld_text = emit_gnu_ld(model, "self_test.lsl")
    assert "ENTRY(_start)" in ld_text
    assert "PFLASH0 (rx) : ORIGIN = 0x80000000, LENGTH = 0x100000" in ld_text
    assert "DSPR0 (rwx) : ORIGIN = 0x70000000, LENGTH = 0x20000" in ld_text
    assert "DSPR1 (rwx) : ORIGIN = 0x60000000, LENGTH = 0x10000" in ld_text
    assert "> DSPR0 AT > PFLASH0" in ld_text
    assert "__CSA0_END = .;" in ld_text
    assert "__CSA1_END = .;" in ld_text
    assert "__USTACK0 = .;" in ld_text
    assert "__USTACK1 = .;" in ld_text
    assert "__ISTACK0 = .;" in ld_text
    assert "__clear_table = .;" in ld_text
    assert "__copy_table = .;" in ld_text
    assert "LONG(LOADADDR(.sdata));" in ld_text
    assert "__PFLASH0_UNCACHED = ORIGIN(PFLASH0) + 0x20000000" in ld_text
    # Missing secondary SDA sections in minimal fixture produce explicit fallback warnings
    fallback_msgs = [d.message for d in model.diagnostics if d.code == "sda-fallback"]
    assert any("_SMALL_DATA2_" in m for m in fallback_msgs), fallback_msgs
    assert any("_SMALL_DATA3_" in m for m in fallback_msgs), fallback_msgs
    assert any("_SMALL_DATA4_" in m for m in fallback_msgs), fallback_msgs

    _run_extended_self_tests()

    # Security regression checks: reject crafted select, run_addr, load_addr, and neutralize source_name.
    def _expect_value_error(label: str, fn) -> None:
        try:
            fn()
        except ValueError:
            return
        raise AssertionError(f"Expected ValueError for {label}")

    base_mem = (
        "memory RAM { mau = 8; size = 64K; type = ram; "
        "map ( dest=bus:tc0:fpi_bus, dest_offset=0x70000000, size=64K ); }\n"
    )
    _expect_value_error(
        "select breakout",
        lambda: parse_lsl(
            base_mem
            + 'section_layout :vtc:linear { group .text (run_addr=mem:RAM) '
            '{ select ".text) INCLUDE INJECTED_SELECT_MARKER.ld *(.x"; } }\n'
        ),
    )
    _expect_value_error(
        "select bracket breakout",
        lambda: parse_lsl(
            base_mem
            + 'section_layout :vtc:linear { group .text (run_addr=mem:RAM) '
            '{ select "[.text) INCLUDE evil.ld]"; } }\n'
        ),
    )
    _expect_value_error(
        "select colon breakout",
        lambda: parse_lsl(
            base_mem
            + 'section_layout :vtc:linear { group .text (run_addr=mem:RAM) '
            '{ select "*:file.o):.text*"; } }\n'
        ),
    )
    _expect_value_error(
        "select too many colons",
        lambda: parse_lsl(
            base_mem
            + 'section_layout :vtc:linear { group .text (run_addr=mem:RAM) '
            '{ select "a:b:c:.text*"; } }\n'
        ),
    )
    _expect_value_error(
        "select whitespace/newline",
        lambda: _select_to_input_spec(".text*\n"),
    )
    _expect_value_error(
        "run_addr fallback injection",
        lambda: parse_lsl(
            base_mem
            + "section_layout :vtc:linear { group .text (run_addr=RAM\n"
            'INCLUDE INJECTED_MEMREF_MARKER.ld) { select ".text*"; } }\n'
        ),
    )
    _expect_value_error(
        "run_addr trailing payload after mem:",
        lambda: parse_lsl(
            base_mem
            + "section_layout :vtc:linear { group .text (run_addr=mem:RAM INCLUDE evil.ld) "
            '{ select ".text*"; } }\n'
        ),
    )
    _expect_value_error(
        "load_addr injection",
        lambda: parse_lsl(
            base_mem
            + "section_layout :vtc:linear { group .data (run_addr=mem:RAM, "
            'load_addr=RAM\nINCLUDE evil.ld) { select ".data*"; } }\n'
        ),
    )
    _expect_value_error(
        "undeclared run_addr memory region",
        lambda: emit_gnu_ld(
            parse_lsl(
                base_mem
                + 'section_layout :vtc:linear { group .text (run_addr=mem:UNKNOWN_MEM) { select ".text*"; } }\n'
            )
        ),
    )
    _expect_value_error(
        "undeclared load_addr memory region",
        lambda: emit_gnu_ld(
            parse_lsl(
                base_mem
                + "section_layout :vtc:linear { group .data (run_addr=mem:RAM, load_addr=mem:UNKNOWN_ROM) "
                '{ select ".data*"; } }\n'
            )
        ),
    )
    sanitized_ld = emit_gnu_ld(model, "evil**// */ INCLUDE evil.ld /*\nINCLUDE evil2.ld")
    header_line = sanitized_ld.splitlines()[0]
    assert header_line.startswith("/* ") and header_line.endswith(" */"), header_line
    assert "*/" not in header_line[2:-2], header_line
    assert "/*" not in header_line[2:-2], header_line
    assert "\nINCLUDE evil2.ld" not in sanitized_ld, sanitized_ld

    # Resource-exhaustion regression checks: cap shift counts and macro expansion budgets.
    assert _eval_int_expr("1 << 63") == (1 << 63)
    assert _eval_int_expr("1 << 64") == (1 << 64)
    assert _eval_int_expr("0 << 64") == 0
    assert _eval_int_expr("(1 << 63) >> 63") == 1
    _expect_value_error("excessive left shift in _eval_int_expr", lambda: _eval_int_expr("1 << 100000"))
    _expect_value_error("excessive zero left shift", lambda: _eval_int_expr("0 << 65"))
    _expect_value_error("excessive right shift", lambda: _eval_int_expr("1 >> 65"))
    _expect_value_error("chained shift overflow", lambda: _eval_int_expr("1 << 64 << 64 << 64 << 64 << 64"))
    _expect_value_error("excessive shift in parse_size", lambda: parse_size("1 << 100000"))
    _expect_value_error("excessive shift in _parse_mem_ref", lambda: _parse_mem_ref("1 << 100000"))

    try:
        parse_lsl(
            "#if (1 << 100000) > 0\n"
            "memory PFLASH { mau = 8; size = 64k; type = rom; }\n"
            "#endif\n",
            source_name="shift_if.lsl",
        )
        raise AssertionError("Expected LslParseError for excessive left shift in #if")
    except LslParseError as exc:
        assert "shift_if.lsl:1: error: [unsupported-preproc]" in str(exc), str(exc)

    try:
        parse_lsl(
            "memory PFLASH { mau = 8; size = 1 << 100000; type = rom; "
            "map ( dest=bus:tc0:fpi_bus, dest_offset=0x80000000, size=64K ); }\n",
            source_name="shift_size.lsl",
        )
        raise AssertionError("Expected LslParseError for excessive left shift in size")
    except LslParseError as exc:
        assert "shift_size.lsl:1: error: [syntax-error]" in str(exc), str(exc)

    # Exponential object-like macro DAG (16-level doubling chain = 65,536 terms)
    doubling_chain = "#define M0 0\n" + "".join(
        f"#define M{k} M{k - 1}+M{k - 1}\n" for k in range(1, 17)
    ) + "#if (M16) == 0\n#endif\n"
    try:
        parse_lsl(doubling_chain, source_name="macro_dag.lsl")
        raise AssertionError("Expected LslParseError for exponential macro DAG")
    except LslParseError as exc:
        assert "macro_dag.lsl:18: error: [macro-limit]" in str(exc), str(exc)

    # Nested function-like macro parameter amplification (4^10 terms)
    nested_fn_macro = (
        "#define F(x) x x x x\n"
        "memory RAM { mau = 8; size = F(F(F(F(F(F(F(F(F(F(1)))))))))); type = ram; }\n"
    )
    try:
        parse_lsl(nested_fn_macro, source_name="macro_fn.lsl")
        raise AssertionError("Expected LslParseError for nested function-like macro bomb")
    except LslParseError as exc:
        assert "macro_fn.lsl:2: error: [macro-limit]" in str(exc), str(exc)

    # Valid 64-bit shift and normal macros continue to pass
    valid_macro_lsl = (
        "#define SHIFT_SZ (1 << 16)\n"
        "#define DOUBLE(x) ((x) + (x))\n"
        "#if (1 << 63) > 0\n"
        "memory RAM { mau = 8; size = DOUBLE(SHIFT_SZ); type = ram; "
        "map ( dest=bus:tc0:fpi_bus, dest_offset=0x70000000, size=128K ); }\n"
        "#endif\n"
    )
    valid_macro_model = parse_lsl(valid_macro_lsl, source_name="valid_macro.lsl")
    assert len(valid_macro_model.memories) == 1
    assert valid_macro_model.memories[0].size == 131072, valid_macro_model.memories[0].size

    if llvm_mc.is_file() and lld.is_file():
        with tempfile.TemporaryDirectory() as td:
            asm_p = Path(td) / "t.s"
            obj_p = Path(td) / "t.o"
            ld_p = Path(td) / "t.ld"
            elf_p = Path(td) / "t.elf"
            asm_p.write_text(
                ".section .text._start,\"ax\",@progbits\n"
                ".globl _start\n_start:\n  mov d2, 42\n  ret\n"
                ".section .data,\"aw\",@progbits\n.globl val\nval: .long 0x12345678\n"
                ".section .bss,\"aw\",@nobits\n.globl z\nz: .space 16\n",
                encoding="utf-8",
            )
            ld_p.write_text(ld_text, encoding="utf-8")
            subprocess.check_call(
                [str(llvm_mc), "-triple=tricore-unknown-none-eabi", "-mcpu=tc49x",
                 "-filetype=obj", str(asm_p), "-o", str(obj_p)]
            )
            subprocess.check_call(
                [str(lld), "-flavor", "gnu", "-T", str(ld_p), str(obj_p), "-o", str(elf_p)]
            )
            assert elf_p.is_file() and elf_p.stat().st_size > 0

            # Also verify overlay + contiguous + priority + --objects + --copytable-abi=tasking
            # + tricore_run_c_init_table link cleanly with ld.lld
            mc_asm = Path(td) / "mc_tasking.s"
            mc_obj = Path(td) / "mc_tasking.o"
            mc_ld = Path(td) / "mc_tasking.ld"
            mc_elf = Path(td) / "mc_tasking.elf"
            mc_asm.write_text(
                '.include "bsp/common/tricore_startup.inc"\n'
                '.section .text._start,"ax",@progbits\n'
                ".globl _start\n_start:\n"
                "  tricore_run_c_init_table _lc_ub_table_tc0\n"
                "  mov d2, 0\n  ret\n"
                '.section .shared.rx,"ax",@progbits\n.globl sh_fn\nsh_fn:\n  ret\n'
                '.section .shared.rw,"aw",@progbits\n.globl sh_var\nsh_var: .long 7\n'
                '.section .ov_p0,"aw",@progbits\n.globl cal0\ncal0: .long 0x11111111\n'
                '.section .ov_p1,"aw",@progbits\n.globl cal1\ncal1: .long 0x22222222\n'
                '.section .data.tc0,"aw",@progbits\n.globl d0v\nd0v: .long 1\n'
                '.section .bss.tc0,"aw",@nobits\n.globl b0v\nb0v: .space 8\n'
                '.section .data.tc1,"aw",@progbits\n.globl d1v\nd1v: .long 2\n'
                '.section .bss.tc1,"aw",@nobits\n.globl b1v\nb1v: .space 8\n',
                encoding="utf-8",
            )
            subprocess.check_call(
                [
                    str(llvm_mc),
                    "-triple=tricore-unknown-none-eabi",
                    "-mcpu=tc49x",
                    "-I",
                    str(root),
                    "-I",
                    str(root / "bsp" / "common"),
                    "-filetype=obj",
                    str(mc_asm),
                    "-o",
                    str(mc_obj),
                ]
            )
            mc_lsl = """
entry "_start";
memory PFLASH0 { mau = 8; size = 1M; type = rom; map (dest=bus:tc0:fpi_bus, dest_offset=0x80000000, size=1M); }
memory DSPR0 { mau = 8; size = 128K; type = ram; map (dest=bus:tc0:fpi_bus, dest_offset=0x70000000, size=128K); }
memory DSPR1 { mau = 8; size = 128K; type = ram; map (dest=bus:tc1:fpi_bus, dest_offset=0x60000000, size=128K); }
section_setup :vtc:linear
{
    copytable (
        align = 4,
        dest = linear,
        table { symbol = "_lc_ub_table_tc0"; space = :tc0:linear; },
        table { symbol = "_lc_ub_table_tc1"; space = :tc1:linear; }
    );
}
section_layout :tc0:linear
{
    group .text (ordered, priority = 10, run_addr=mem:PFLASH0, align=4)
    {
        select ".text._start";
        select ".shared*" (attributes = rx);
    }
    group contig_ram (contiguous, priority = 5, run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        group .shared_rw (align=4) { select [r+w] ".shared*"; }
        group .data_tc0 (align=4) { select ".data.tc0*"; }
    }
    group .bss_tc0 (priority = 2, run_addr=mem:DSPR0, align=4) { select ".bss.tc0*"; }
    overlay cal_ov (priority = 1, run_addr=mem:DSPR0, load_addr=mem:PFLASH0, align=4)
    {
        group .ov_p0 (align=4) { select ".ov_p0*"; }
        group .ov_p1 (align=4) { select ".ov_p1*"; }
    }
}
section_layout :tc1:linear
{
    group .data_tc1 (run_addr=mem:DSPR1, load_addr=mem:PFLASH0, align=4) { select ".data.tc1*"; }
    group .bss_tc1 (run_addr=mem:DSPR1, align=4) { select ".bss.tc1*"; }
}
"""
            mc_model = parse_lsl(mc_lsl, source_name="mc_tasking.lsl")
            mc_ld_text = emit_gnu_ld(
                mc_model,
                "mc_tasking.lsl",
                copytable_abi="tasking",
                objects=[mc_obj],
            )
            mc_ld.write_text(mc_ld_text, encoding="utf-8")
            subprocess.check_call(
                [str(lld), "-flavor", "gnu", "-T", str(mc_ld), str(mc_obj), "-o", str(mc_elf)]
            )
            assert mc_elf.is_file() and mc_elf.stat().st_size > 0
            print("[lsl-to-ld] Self-test PASSED (parse + emit + ld.lld TriCore link).")
    else:
        print("[lsl-to-ld] Self-test PASSED (parse + emit; ld.lld not yet built).")
    return 0


def _parse_cli_defines(raw_defines: Sequence[str]) -> dict[str, str]:
    defines: dict[str, str] = {}
    for item in raw_defines:
        if "=" in item:
            name, val = item.split("=", 1)
        else:
            name, val = item, "1"
        name = name.strip()
        if not _IDENT_RE.fullmatch(name):
            raise ValueError(f"Invalid macro name in -D: {item!r}")
        defines[name] = val
    return defines


def main() -> int:
    ap = argparse.ArgumentParser(description="Translate TASKING .lsl to LLD GNU .ld")
    ap.add_argument("input", nargs="?", help="Input TASKING .lsl file")
    ap.add_argument("-o", "--output", help="Output GNU .ld file (default: stdout)")
    ap.add_argument(
        "-I",
        "--include-dir",
        action="append",
        default=[],
        help="Additional allowed root directory to search for LSL include files (repeatable)",
    )
    ap.add_argument(
        "-D",
        "--define",
        action="append",
        default=[],
        metavar="NAME[=VALUE]",
        help="Predefine a preprocessor macro (repeatable)",
    )
    ap.add_argument(
        "--crc-manifest",
        default=None,
        help="Output path for JSON checksum manifest (auto-written beside -o when checksums exist)",
    )
    ap.add_argument(
        "--objects",
        action="append",
        default=[],
        metavar="OBJ[,OBJ...]",
        help="Input ELF32 object file(s) (.o) used to resolve select attribute filters (repeatable or comma-separated)",
    )
    ap.add_argument(
        "--copytable-abi",
        choices=("gnu", "tasking"),
        default="gnu",
        help="Copytable binary ABI to emit: 'gnu' ({src,dst,len}, default) or 'tasking' (c_init {action,dest,src,len})",
    )
    ap.add_argument(
        "--no-builtin-lsl",
        action="store_true",
        help="Disable built-in AURIX derivative LSL include search directory",
    )
    ap.add_argument(
        "--allow-unsupported",
        action="store_true",
        help="Downgrade unsupported LSL directives/attributes from errors to warnings",
    )
    ap.add_argument("--self-test", action="store_true", help="Run built-in self-test")
    args = ap.parse_args()

    if args.self_test:
        return run_self_test()
    if not args.input:
        ap.error("input .lsl path is required unless --self-test is given")

    in_path = Path(args.input).resolve()
    include_dirs = [Path(d).resolve() for d in args.include_dir]
    src = in_path.read_text(encoding="utf-8")

    try:
        defines = _parse_cli_defines(args.define)
        model = parse_lsl(
            src,
            base_dir=in_path.parent,
            include_dirs=include_dirs,
            source_name=args.input,
            allow_unsupported=args.allow_unsupported,
            defines=defines,
            use_builtin_lsl=not args.no_builtin_lsl,
        )
        out = emit_gnu_ld(
            model,
            os.path.basename(args.input),
            copytable_abi=args.copytable_abi,
            objects=args.objects,
        )
    except LslParseError as exc:
        for diag in exc.diagnostics:
            print(diag.format(), file=sys.stderr)
        return 1
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1

    for diag in model.diagnostics:
        print(diag.format(), file=sys.stderr)
    if args.output:
        out_path = Path(args.output)
        out_path.write_text(out, encoding="utf-8")
        if args.crc_manifest or model.checksums:
            manifest_path = (
                Path(args.crc_manifest)
                if args.crc_manifest
                else out_path.with_suffix(".crc.json")
            )
            manifest = emit_crc_manifest(model, os.path.basename(args.input))
            manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    else:
        sys.stdout.write(out)
        if args.crc_manifest:
            manifest = emit_crc_manifest(model, os.path.basename(args.input))
            Path(args.crc_manifest).write_text(
                json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
            )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
