#!/usr/bin/env python3
"""Translate TASKING Linker Script Language (.lsl) files into LLD-compatible
GNU linker scripts (.ld) for Infineon AURIX TriCore.

Supported LSL constructs:
  - include "<file>" (resolved across file dir, input dir, and -I search paths)
  - derivative <name> [: <base>] { ... }
  - memory <name> { mau = 8; size = <N[K|M|G]>; type = rom|ram; map (...); }
  - section_layout <space> {
      group [<name>] (ordered, run_addr = mem:<m>|<addr>,
          load_addr = mem:<m>, align = <N>, size = <N>, fill [= <N>],
          reserved, copy, nocopy) {
        select "<pattern>";
        group ... { ... }   // recursive nested groups
      }
    }
  - stack <name> (size = <N[K|M]>, align = <N>, mem = mem:<m>);
  - csa <name> (size = <N[K|M]>, align = <N>, mem = mem:<m>);
  - heap <name> (size = <N[K|M]>, align = <N>, mem = mem:<m>);
  - entry "<sym>";

Unsupported LSL constructs (e.g. section_setup, contiguous, priority,
preprocessor directives) emit structured file:line diagnostics and fail with a
non-zero exit code unless --allow-unsupported is specified.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path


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

    @property
    def flags(self) -> str:
        return "rx" if self.kind == "rom" else "rwx"


@dataclass
class SectionGroup:
    name: str
    run_mem: str | None = None
    load_mem: str | None = None
    run_addr: int | None = None
    align: int = 4
    ordered: bool = False
    reserved: bool = False
    size: int | None = None
    fill: int | None = None
    copy: bool = False
    nocopy: bool = False
    selects: list[str] = field(default_factory=list)
    children: list[SectionGroup] = field(default_factory=list)
    selects_before_children: bool = True
    source_file: str = "<input>"
    source_line: int = 1


@dataclass
class SpecialBlock:
    kind: str  # "stack", "csa", "heap"
    name: str
    size: int
    align: int = 8
    mem: str | None = None


@dataclass
class LslModel:
    entry: str = "_start"
    memories: list[MemoryRegion] = field(default_factory=list)
    groups: list[SectionGroup] = field(default_factory=list)
    group_tree: list[SectionGroup] = field(default_factory=list)
    specials: list[SpecialBlock] = field(default_factory=list)
    diagnostics: list[Diagnostic] = field(default_factory=list)


def parse_size(raw: str) -> int:
    s = raw.strip().rstrip(";").strip()
    m = re.fullmatch(r"(0[xX][0-9a-fA-F]+|\d+)\s*([kKmMgG])?", s)
    if not m:
        raise ValueError(f"Unsupported LSL size/address literal: {raw!r}")
    val = int(m.group(1), 0)
    unit = (m.group(2) or "").lower()
    if unit == "k":
        val *= 1024
    elif unit == "m":
        val *= 1024 * 1024
    elif unit == "g":
        val *= 1024 * 1024 * 1024
    return val


_IDENT_RE = re.compile(r"\A[A-Za-z_][A-Za-z0-9_]*\Z")
_SECTION_NAME_RE = re.compile(r"\A[A-Za-z_.][A-Za-z0-9_.]*\Z")
_SELECT_PATTERN_RE = re.compile(r"\A[A-Za-z0-9_.*?-]+\Z")


def _validate_ident(name: str, kind: str) -> str:
    if not _IDENT_RE.fullmatch(name):
        raise ValueError(f"Invalid LSL {kind} identifier: {name!r}")
    return name


def _validate_select_pattern(pat: str) -> str:
    if not _SELECT_PATTERN_RE.fullmatch(pat):
        raise ValueError(f"Invalid LSL select pattern: {pat!r}")
    return pat


def _sanitize_source_name(source_name: str) -> str:
    cleaned = re.sub(r"[\x00-\x1f\x7f]+", " ", source_name)
    while "*/" in cleaned or "/*" in cleaned:
        cleaned = cleaned.replace("*/", "").replace("/*", "")
    return cleaned.strip() or "input.lsl"


def _parse_mem_ref(raw: str | None) -> tuple[str | None, int | None]:
    if not raw:
        return None, None
    s = raw.strip().strip('"')
    m = re.fullmatch(r"mem:([A-Za-z_][A-Za-z0-9_]*)", s)
    if m:
        return m.group(1), None
    if re.fullmatch(r"0[xX][0-9a-fA-F]+|\d+", s):
        return None, int(s, 0)
    if _IDENT_RE.fullmatch(s):
        return s, None
    raise ValueError(f"Invalid LSL memory reference: {raw!r}")


def tokenize(
    text: str,
    file_name: str = "<input>",
    base_dir: Path | None = None,
    diagnostics: list[Diagnostic] | None = None,
) -> list[Token]:
    tokens: list[Token] = []
    n = len(text)
    i = 0
    line = 1

    while i < n:
        ch = text[i]

        # Whitespace
        if ch in " \t\r\f\v":
            i += 1
            continue
        if ch == "\n":
            line += 1
            i += 1
            continue

        # Line comment
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            i += 2
            while i < n and text[i] != "\n":
                i += 1
            continue

        # Block comment
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            start_line = line
            i += 2
            closed = False
            while i + 1 < n:
                if text[i] == "\n":
                    line += 1
                if text[i] == "*" and text[i + 1] == "/":
                    i += 2
                    closed = True
                    break
                i += 1
            if not closed:
                if diagnostics is not None:
                    diagnostics.append(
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

        # Preprocessor directive (#define, #if, #include, etc.)
        if ch == "#":
            start_line = line
            start = i
            while i < n and text[i] != "\n":
                if text[i] == "\\" and i + 1 < n and text[i + 1] == "\n":
                    line += 1
                    i += 2
                    continue
                i += 1
            tokens.append(
                Token("PREPROC", text[start:i].strip(), file_name, start_line, base_dir)
            )
            continue

        # String literal
        if ch == '"':
            start_line = line
            i += 1
            buf: list[str] = []
            closed = False
            while i < n:
                c = text[i]
                if c == "\\" and i + 1 < n:
                    buf.append(text[i + 1])
                    if text[i + 1] == "\n":
                        line += 1
                    i += 2
                    continue
                if c == '"':
                    i += 1
                    closed = True
                    break
                if c == "\n":
                    line += 1
                buf.append(c)
                i += 1
            if not closed and diagnostics is not None:
                diagnostics.append(
                    Diagnostic(
                        severity="error",
                        file=file_name,
                        line=start_line,
                        code="syntax-error",
                        message="Unterminated string literal",
                    )
                )
            tokens.append(Token("STRING", "".join(buf), file_name, start_line, base_dir))
            continue

        # Numeric literal (hex or decimal, optional K/M/G suffix)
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

        # Identifier (including leading dot for section/group names like .text, .sdata2)
        if ch.isalpha() or ch == "_" or (
            ch == "." and i + 1 < n and (text[i + 1].isalpha() or text[i + 1] == "_")
        ):
            start = i
            i += 1
            while i < n and (text[i].isalnum() or text[i] in "_."):
                i += 1
            tokens.append(Token("IDENT", text[start:i], file_name, line, base_dir))
            continue

        # Punctuation / operators
        if ch in "{}()[];,=:+-*/<>|&!~?":
            tokens.append(Token("PUNCT", ch, file_name, line, base_dir))
            i += 1
            continue

        # Unknown character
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

    tokens.append(Token("EOF", "", file_name, line, base_dir))
    return tokens


SUPPORTED_GROUP_ATTRS = frozenset(
    {
        "ordered",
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

SUPPORTED_SPECIAL_ATTRS = frozenset({"size", "align", "mem", "fixed"})


class _LslParser:
    def __init__(
        self,
        tokens: list[Token],
        root_base_dir: Path | None,
        include_dirs: Sequence[Path],
        allow_unsupported: bool,
        diagnostics: list[Diagnostic],
    ) -> None:
        self.tokens = tokens
        self.pos = 0
        self.root_base_dir = root_base_dir.resolve() if root_base_dir is not None else None
        self.include_dirs = [Path(d).resolve() for d in include_dirs]
        self.allowed_roots: tuple[Path, ...] = tuple(
            r for r in (self.root_base_dir, *self.include_dirs) if r is not None
        )
        self.allow_unsupported = allow_unsupported
        self.diagnostics = diagnostics
        self.seen_files: set[Path] = set()
        self.model = LslModel()
        self._anon_group_counter = 0

    def _is_within_allowed(self, path: Path) -> bool:
        return any(path.is_relative_to(allowed) for allowed in self.allowed_roots)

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
        severity = "warning" if self.allow_unsupported else "error"
        hint = (
            None
            if self.allow_unsupported
            else "re-run with --allow-unsupported to downgrade unsupported LSL constructs to warnings"
        )
        self.diagnostics.append(
            Diagnostic(
                severity=severity,
                file=tok.file,
                line=tok.line,
                code=code,
                message=message,
                hint=hint,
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
        rel = Path(rel_path)
        if rel.is_absolute():
            self._report_error(
                inc_tok,
                "disallowed-include",
                f"Absolute LSL include path is not allowed: {rel_path!r}",
            )
            return None

        search_dirs: list[Path] = []
        if inc_tok.base_dir is not None:
            search_dirs.append(inc_tok.base_dir.resolve())
        if self.root_base_dir is not None and self.root_base_dir not in search_dirs:
            search_dirs.append(self.root_base_dir)
        for d in self.include_dirs:
            if d not in search_dirs:
                search_dirs.append(d)

        if not search_dirs:
            self._report_error(
                inc_tok,
                "missing-include",
                f"Cannot find include file {rel_path!r} (searched: <no search directories configured>)",
                hint="pass -I <dir> to specify include search directories",
            )
            return None

        primary_dir = search_dirs[0]
        primary_target = (primary_dir / rel).resolve()
        if self.allowed_roots and not self._is_within_allowed(primary_target):
            self._report_error(
                inc_tok,
                "disallowed-include",
                f"LSL include path {rel_path!r} resolves outside allowed root directories: {primary_target}",
            )
            return None
        if primary_target.is_file():
            return primary_target

        for inc_root in search_dirs[1:]:
            candidate = (inc_root / rel).resolve()
            if self.allowed_roots and not self._is_within_allowed(candidate):
                if ".." not in rel.parts:
                    self._report_error(
                        inc_tok,
                        "disallowed-include",
                        f"LSL include path {rel_path!r} resolves outside allowed root directories: {candidate}",
                    )
                    return None
                continue
            if candidate.is_file():
                return candidate

        searched = ", ".join(str(d) for d in search_dirs)
        self._report_error(
            inc_tok,
            "missing-include",
            f"Cannot find include file {rel_path!r} (searched: {searched})",
            hint="pass -I <dir> to specify include search directories",
        )
        return None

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
        inc_tokens = tokenize(
            inc_text,
            file_name=str(target),
            base_dir=target.parent,
            diagnostics=self.diagnostics,
        )
        # Splice included tokens (without trailing EOF) at current parser position
        if inc_tokens and inc_tokens[-1].kind == "EOF":
            inc_tokens = inc_tokens[:-1]
        if inc_tokens:
            self.tokens[self.pos : self.pos] = inc_tokens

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
                val_tok = self._peek()
                if val_tok.kind in ("NUMBER", "IDENT"):
                    raw = self._next().value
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
                if self._peek().kind == "IDENT":
                    self._next()
                attrs = self._collect_paren_attrs()
                for attr_tok, k, v in attrs:
                    if k in ("dest_offset", "addr") and v and origin is None:
                        try:
                            origin = parse_size(v)
                        except ValueError:
                            self._report_error(
                                attr_tok,
                                "syntax-error",
                                f"Unsupported map {k} value {v!r} in memory '{name}'",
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
                )
            )
        elif mem_tok:
            pass

    def _parse_special(self, inherited_mem: str | None = None) -> None:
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

        for attr_tok, k, v in attrs:
            if k not in SUPPORTED_SPECIAL_ATTRS:
                self._report_unsupported(
                    attr_tok,
                    "unsupported-attr",
                    f"Unsupported attribute {k!r} on {kind} '{name}'",
                )
                continue
            if k == "size" and v is not None:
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
                SpecialBlock(kind=kind, name=name, size=size, align=align, mem=mem)
            )

    def _parse_group(self, parent: SectionGroup | None = None) -> SectionGroup | None:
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
        if parent is not None:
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
            reserved=reserved,
            size=size,
            fill=fill,
            copy=copy,
            nocopy=nocopy,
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
                child = self._parse_group(parent=grp)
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
            self._report_unsupported(
                tok,
                "unsupported-directive",
                f"Unsupported directive {tok.value!r} inside group '{name}'",
            )
            self._skip_statement_or_block()

        return grp

    def _parse_select(self, grp: SectionGroup) -> None:
        sel_tok = self._next()  # consume 'select'
        if self._peek().kind == "STRING":
            pat_tok = self._next()
            try:
                pat = _validate_select_pattern(pat_tok.value)
            except ValueError as exc:
                self._report_error(pat_tok, "syntax-error", str(exc))
                self._match("PUNCT", ";")
                return
            grp.selects.append(pat)
            self._match("PUNCT", ";")
            return
        self._report_unsupported(
            sel_tok,
            "unsupported-directive",
            f"Unsupported 'select' syntax starting with {self._peek().value!r} in group '{grp.name}'",
        )
        self._skip_statement_or_block()

    def _flatten_group(self, grp: SectionGroup, inherited_run_addr: int | None = None) -> list[SectionGroup]:
        eff_run_addr = grp.run_addr if grp.run_addr is not None else inherited_run_addr
        has_own_content = bool(grp.selects or grp.reserved)

        if not grp.children:
            if not has_own_content:
                return []
            if eff_run_addr is not None and grp.run_addr is None:
                grp.run_addr = eff_run_addr
            return [grp]

        # Flatten children recursively
        flat_children: list[SectionGroup] = []
        child_addr = eff_run_addr if (not has_own_content or not grp.selects_before_children) else None
        for idx, child in enumerate(grp.children):
            sub = self._flatten_group(child, inherited_run_addr=child_addr if idx == 0 else None)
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

    def _parse_section_layout(self) -> None:
        self._next()  # consume 'section_layout'
        # Consume optional space specifier (e.g. :vtc:linear, mpe:vtc:linear) and optional (...)
        while self._peek().kind != "EOF" and not (
            self._peek().kind == "PUNCT" and self._peek().value == "{"
        ):
            if self._peek().kind == "PUNCT" and self._peek().value == "(":
                self._skip_balanced("(", ")")
            elif self._peek().kind == "PUNCT" and self._peek().value == ";":
                self._next()
                return
            else:
                self._next()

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
                grp = self._parse_group(parent=None)
                if grp is not None:
                    self.model.group_tree.append(grp)
                    self.model.groups.extend(self._flatten_group(grp))
                continue
            if tok.kind == "IDENT" and tok.value in ("stack", "csa", "heap"):
                self._parse_special()
                continue
            self._report_unsupported(
                tok,
                "unsupported-directive",
                f"Unsupported directive {tok.value!r} in section_layout",
            )
            self._skip_statement_or_block()

    def _parse_derivative(self) -> None:
        self._next()  # consume 'derivative'
        # Skip derivative name and optional ': base_derivative' until '{'
        while self._peek().kind != "EOF" and not (
            self._peek().kind == "PUNCT" and self._peek().value == "{"
        ):
            if self._peek().kind == "PUNCT" and self._peek().value == ";":
                self._next()
                return
            self._next()
        if not self._match("PUNCT", "{"):
            self._report_error(
                self._peek(), "syntax-error", "Expected '{' to open derivative block"
            )
            return
        self.parse_scope(stop_at_brace=True)

    def parse_scope(self, stop_at_brace: bool = False) -> None:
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
                if kw == "derivative":
                    self._parse_derivative()
                    continue
                if kw == "memory":
                    self._parse_memory()
                    continue
                if kw == "section_layout":
                    self._parse_section_layout()
                    continue
                if kw in ("stack", "csa", "heap"):
                    self._parse_special()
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
) -> LslModel:
    diagnostics: list[Diagnostic] = []
    tokens = tokenize(
        text,
        file_name=source_name,
        base_dir=base_dir,
        diagnostics=diagnostics,
    )
    parser = _LslParser(
        tokens=tokens,
        root_base_dir=base_dir,
        include_dirs=include_dirs or (),
        allow_unsupported=allow_unsupported,
        diagnostics=diagnostics,
    )
    if source_name and source_name != "<input>":
        src_p = Path(source_name)
        if not src_p.is_absolute() and base_dir is not None:
            src_p = base_dir / src_p
        if src_p.is_file():
            parser.seen_files.add(src_p.resolve())
    parser.parse_scope(stop_at_brace=False)
    parser.model.diagnostics = diagnostics

    errors = [d for d in diagnostics if d.severity == "error"]
    if errors:
        raise LslParseError(diagnostics)
    return parser.model


def _select_to_input_spec(pat: str) -> str:
    p = _validate_select_pattern(pat)
    return f"*({p})"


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
        for pat in grp.selects:
            pl = pat.strip().lower()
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
    pats = [p.strip().lower() for p in grp.selects]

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
    pats = [p.strip().lower() for p in grp.selects]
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


def emit_gnu_ld(model: LslModel, source_name: str = "input.lsl") -> str:
    # Remove any previous emission-stage diagnostics to keep emit_gnu_ld idempotent
    model.diagnostics = [d for d in model.diagnostics if d.code != "sda-fallback"]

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
    for m in model.memories:
        _validate_ident(m.name, "memory")
        lines.append(
            f"  {m.name} ({m.flags}) : ORIGIN = 0x{m.origin:08X}, LENGTH = 0x{m.size:X}"
        )
    lines.extend(["}", "", "SECTIONS", "{"])

    default_rom = _find_default_mem(model, "rom")
    default_ram = _find_default_mem(model, "ram")
    mem_by_name = {m.name: m for m in model.memories}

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

    bss_sections: list[str] = []
    copy_sections: list[str] = []
    emitted_sda_secs: set[str] = set()

    def _resolve_group_mems(grp: SectionGroup, sec_name: str) -> tuple[str | None, str | None]:
        run_mem = grp.run_mem
        if not run_mem and grp.run_addr is not None:
            for m in model.memories:
                if m.origin <= grp.run_addr < m.origin + m.size:
                    run_mem = m.name
                    break
        if not run_mem and grp.run_addr is None:
            run_mem = default_rom if _is_rom_like_name(sec_name) else default_ram

        load_mem = grp.load_mem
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
        if grp.run_mem is not None and grp.run_mem not in mem_by_name:
            raise ValueError(
                f"Unknown memory region in run_addr for group {grp.name!r}: {grp.run_mem!r}"
            )
        if grp.load_mem is not None and grp.load_mem not in mem_by_name:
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
        for pat in grp.selects:
            spec = _select_to_input_spec(pat)
            if ".text._start" in pat or "traptab" in pat or "inttab" in pat or "bmhd" in pat:
                lines.append(f"    KEEP({spec})")
            else:
                lines.append(f"    {spec}")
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

        # Record for __clear_table / __copy_table
        if is_bss:
            if sec_name not in bss_sections:
                bss_sections.append(sec_name)
        elif not grp.reserved and not grp.nocopy:
            is_ram = run_mem in mem_by_name and mem_by_name[run_mem].kind == "ram"
            if is_ram and (grp.copy or (load_mem is not None and load_mem != run_mem)):
                if sec_name not in copy_sections:
                    copy_sections.append(sec_name)

    emitted_specials = False
    for grp in model.groups:
        if grp.run_addr is None:
            _emit_group(grp)

    for sp in model.specials:
        emitted_specials = True
        _validate_ident(sp.name, sp.kind)
        mem = sp.mem or default_ram
        if mem not in mem_by_name:
            mem = default_ram
        sec_name = f".{sp.name}"
        lines.append(f"  {sec_name} (NOLOAD) : ALIGN({sp.align})")
        lines.append("  {")
        if sp.kind == "csa":
            idx_m = re.search(r"(\d+)$", sp.name)
            idx = idx_m.group(1) if idx_m else "0"
            lines.append(f"    __CSA{idx} = .;")
            if idx == "0":
                lines.append("    __CSA_BEGIN = .;")
            lines.append(f"    . += 0x{sp.size:X};")
            lines.append(f"    . = ALIGN({sp.align});")
            lines.append(f"    __CSA{idx}_END = .;")
            if idx == "0":
                lines.append("    __CSA_END = .;")
        elif sp.kind == "stack":
            idx_m = re.search(r"(\d+)$", sp.name)
            idx = idx_m.group(1) if idx_m else "0"
            is_istack = sp.name.lower().startswith("istack")
            if idx == "0" and not is_istack:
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

    for grp in model.groups:
        if grp.run_addr is not None:
            _emit_group(grp)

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
        key=lambda item: (_BSS_CANONICAL_ORDER.get(item[1], 100), item[0]),
    )
    ordered_copy = sorted(
        enumerate(copy_sections),
        key=lambda item: (_COPY_CANONICAL_ORDER.get(item[1], 100), item[0]),
    )

    lines.extend(
        [
            "  .clear_table : ALIGN(4)",
            "  {",
            "    __clear_table = .;",
        ]
    )
    for _, sec_name in ordered_bss:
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
            "  .copy_table : ALIGN(4)",
            "  {",
            "    __copy_table = .;",
        ]
    )
    for _, sec_name in ordered_copy:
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
            f"  }} > {default_rom}",
            "",
        ]
    )

    for m in model.memories:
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
    missing_lsl = 'include "tc39x.lsl";\nentry "_start";\n'
    try:
        parse_lsl(missing_lsl, source_name="app.lsl")
        raise AssertionError("Expected LslParseError for missing include")
    except LslParseError as exc:
        msg = str(exc)
        assert "app.lsl:1: error: [missing-include]" in msg, msg
        assert "tc39x.lsl" in msg, msg

    # 2. Unsupported directives (section_setup, contiguous, priority) fail by default
    #    and succeed as warnings with --allow-unsupported
    unsupported_lsl = """
memory PFLASH0 { mau = 8; size = 1M; type = rom; map ( dest_offset=0x80000000, size=1M ); }
memory DSPR0 { mau = 8; size = 128K; type = ram; map ( dest_offset=0x70000000, size=128K ); }
section_setup :vtc:linear { vector_table "vt0" (size = 256); }
section_layout :vtc:linear
{
    group .text (ordered, contiguous, priority = 1, run_addr=mem:PFLASH0, align=4)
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
        assert "section_setup" in msg, msg
        assert "contiguous" in msg, msg
        assert "priority" in msg, msg
        assert "vendor.lsl:" in msg, msg

    warn_model = parse_lsl(
        unsupported_lsl, source_name="vendor.lsl", allow_unsupported=True
    )
    assert all(d.severity == "warning" for d in warn_model.diagnostics)
    assert any("section_setup" in d.message for d in warn_model.diagnostics)
    assert any("contiguous" in d.message for d in warn_model.diagnostics)
    assert any("priority" in d.message for d in warn_model.diagnostics)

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

        # Verify CLI exit codes and stderr for missing include vs -I include resolution
        app_path = td_path / "cli_app.lsl"
        app_path.write_text(full_lsl, encoding="utf-8")
        proc_fail = subprocess.run(
            [sys.executable, str(Path(__file__).resolve()), str(app_path)],
            text=True,
            capture_output=True,
        )
        assert proc_fail.returncode != 0, proc_fail.returncode
        assert "tc39x.lsl" in proc_fail.stderr, proc_fail.stderr

        proc_ok = subprocess.run(
            [sys.executable, str(Path(__file__).resolve()), "-I", str(inc_search), str(app_path)],
            text=True,
            capture_output=True,
        )
        assert proc_ok.returncode == 0, proc_ok.stderr
        assert ".inner_vectors : ALIGN(32)" in proc_ok.stdout, proc_ok.stdout
        assert "FILL(0xAA);" in proc_ok.stdout, proc_ok.stdout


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
            print("[lsl-to-ld] Self-test PASSED (parse + emit + ld.lld TriCore link).")
    else:
        print("[lsl-to-ld] Self-test PASSED (parse + emit; ld.lld not yet built).")
    return 0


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
        model = parse_lsl(
            src,
            base_dir=in_path.parent,
            include_dirs=include_dirs,
            source_name=args.input,
            allow_unsupported=args.allow_unsupported,
        )
        out = emit_gnu_ld(model, os.path.basename(args.input))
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
        Path(args.output).write_text(out, encoding="utf-8")
    else:
        sys.stdout.write(out)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
