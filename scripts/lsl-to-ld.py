#!/usr/bin/env python3
"""Translate a practical subset of TASKING Linker Script Language (.lsl) files
into LLD-compatible GNU linker scripts (.ld) for Infineon AURIX TriCore.

Supported LSL constructs:
  - include "<file>"; (searched relative to current file and -I/--include-dir)
  - derivative <name> [: <base>] { ... }
  - memory <name> { mau = 8; size = <N[K|M|G]>; type = rom|ram; map (...); }
  - section_layout <space> { group <name> (ordered, run_addr = mem:<m>,
      load_addr = mem:<m>, align = <N>, fill = <N>, reserved) {
        select "<pattern>"; ...
        group <nested_name> (...) { ... }
      } }
  - stack <name> (size = <N[K|M]>, align = <N>, mem = mem:<m>);
  - csa <name> (size = <N[K|M]>, align = <N>, mem = mem:<m>);
  - heap <name> (size = <N[K|M]>, align = <N>, mem = mem:<m>);
  - entry "<sym>";
"""

from __future__ import annotations

import argparse
import bisect
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path


@dataclass(frozen=True)
class SourceLocation:
    file: str
    line: int
    col: int

    def format(self) -> str:
        return f"{self.file}:{self.line}:{self.col}"


@dataclass(frozen=True)
class Diagnostic:
    severity: str  # "error" or "warning"
    message: str
    location: SourceLocation | None = None
    hint: str | None = None

    def format(self) -> str:
        prefix = f"{self.location.format()}: " if self.location else ""
        out = f"{prefix}{self.severity}: {self.message}"
        if self.hint:
            out += f"\n  hint: {self.hint}"
        return out


class DiagnosticCollector:
    def __init__(self) -> None:
        self.items: list[Diagnostic] = []

    def add(
        self,
        severity: str,
        message: str,
        location: SourceLocation | None = None,
        hint: str | None = None,
    ) -> Diagnostic:
        diag = Diagnostic(severity=severity, message=message, location=location, hint=hint)
        self.items.append(diag)
        return diag

    def error(
        self,
        message: str,
        location: SourceLocation | None = None,
        hint: str | None = None,
    ) -> Diagnostic:
        return self.add("error", message, location=location, hint=hint)

    def warning(
        self,
        message: str,
        location: SourceLocation | None = None,
        hint: str | None = None,
    ) -> Diagnostic:
        return self.add("warning", message, location=location, hint=hint)

    def has_errors(self) -> bool:
        return any(d.severity == "error" for d in self.items)

    def errors(self) -> list[Diagnostic]:
        return [d for d in self.items if d.severity == "error"]

    def warnings(self) -> list[Diagnostic]:
        return [d for d in self.items if d.severity == "warning"]

    def emit(self, stream=None) -> None:
        target = sys.stderr if stream is None else stream
        for diag in self.items:
            print(diag.format(), file=target)


class LslError(ValueError):
    def __init__(self, diagnostic: Diagnostic) -> None:
        self.diagnostic = diagnostic
        super().__init__(diagnostic.format())


def _compute_line_starts(text: str) -> list[int]:
    starts = [0]
    idx = text.find("\n")
    while idx != -1:
        starts.append(idx + 1)
        idx = text.find("\n", idx + 1)
    return starts


def _offset_to_line_col(line_starts: list[int], offset: int) -> tuple[int, int]:
    if offset < 0:
        offset = 0
    line_idx = bisect.bisect_right(line_starts, offset) - 1
    if line_idx < 0:
        line_idx = 0
    return line_idx + 1, (offset - line_starts[line_idx]) + 1


@dataclass(frozen=True)
class _SourceSegment:
    out_start: int
    out_end: int
    file: str
    line_starts: list[int]
    orig_offset: int


class SourceMap:
    def __init__(self, segments: list[_SourceSegment], default_file: str = "<input>") -> None:
        self._segments = segments
        self._starts = [seg.out_start for seg in segments]
        self._default_file = default_file

    @classmethod
    def from_text(cls, text: str, file: str = "<input>") -> SourceMap:
        seg = _SourceSegment(
            out_start=0,
            out_end=len(text),
            file=file,
            line_starts=_compute_line_starts(text),
            orig_offset=0,
        )
        return cls([seg], default_file=file)

    def locate(self, offset: int) -> SourceLocation:
        if not self._segments:
            return SourceLocation(self._default_file, 1, 1)
        if offset < 0:
            offset = 0
        idx = bisect.bisect_right(self._starts, offset) - 1
        if idx < 0:
            idx = 0
        seg = self._segments[idx]
        rel = offset - seg.out_start
        max_rel = max(0, seg.out_end - seg.out_start)
        if rel > max_rel:
            rel = max_rel
        orig_pos = seg.orig_offset + rel
        line, col = _offset_to_line_col(seg.line_starts, orig_pos)
        return SourceLocation(seg.file, line, col)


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
    selects: list[str] = field(default_factory=list)
    location: SourceLocation | None = None


@dataclass
class SpecialBlock:
    kind: str  # "stack", "csa", "heap"
    name: str
    size: int
    align: int = 8
    mem: str | None = None
    location: SourceLocation | None = None


@dataclass
class LslModel:
    entry: str = "_start"
    memories: list[MemoryRegion] = field(default_factory=list)
    groups: list[SectionGroup] = field(default_factory=list)
    specials: list[SpecialBlock] = field(default_factory=list)


def _blank_preserving_newlines(text: str) -> str:
    return re.sub(r"[^\n]", " ", text)


def strip_comments(text: str) -> str:
    text = re.sub(r"/\*.*?\*/", lambda m: _blank_preserving_newlines(m.group(0)), text, flags=re.S)
    text = re.sub(r"//[^\n]*", lambda m: " " * len(m.group(0)), text)
    return text


def parse_size(raw: str, location: SourceLocation | None = None) -> int:
    s = raw.strip().rstrip(";").strip()
    m = re.fullmatch(r"(0x[0-9a-fA-F]+|\d+)\s*([kKmMgG])?", s)
    if not m:
        raise LslError(
            Diagnostic(
                severity="error",
                message=f"Unsupported LSL size/address literal: {raw.strip()!r}",
                location=location,
                hint="use a decimal or 0x-prefixed hex integer with optional K, M, or G suffix",
            )
        )
    val = int(m.group(1), 0)
    unit = (m.group(2) or "").lower()
    if unit == "k":
        val *= 1024
    elif unit == "m":
        val *= 1024 * 1024
    elif unit == "g":
        val *= 1024 * 1024 * 1024
    return val


def find_matching_brace(
    text: str,
    open_pos: int,
    source_map: SourceMap | None = None,
    base_offset: int = 0,
) -> int:
    depth = 0
    for i in range(open_pos, len(text)):
        ch = text[i]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return i
    if source_map is not None:
        loc = source_map.locate(base_offset + open_pos)
    else:
        line, col = _offset_to_line_col(_compute_line_starts(text), open_pos)
        loc = SourceLocation("<input>", line, col)
    raise LslError(
        Diagnostic(
            severity="error",
            message="Unmatched '{' without closing '}'",
            location=loc,
            hint="add a matching '}' to close this block",
        )
    )


def _extract_attr_match(attrs: str, key: str) -> re.Match[str] | None:
    return re.search(rf"\b{key}\s*=\s*([^,;)]+)", attrs)


def _extract_attr(attrs: str, key: str) -> str | None:
    m = _extract_attr_match(attrs, key)
    return m.group(1).strip() if m else None


def _parse_mem_ref(raw: str | None) -> tuple[str | None, int | None]:
    if not raw:
        return None, None
    s = raw.strip().strip('"')
    m = re.match(r"mem:([A-Za-z_][A-Za-z0-9_]*)", s)
    if m:
        return m.group(1), None
    if re.fullmatch(r"0x[0-9a-fA-F]+|\d+", s):
        return None, int(s, 0)
    return s, None


_INCLUDE_RE = re.compile(r'\binclude\s+"([^"]+)"\s*;')
_GROUP_RE = re.compile(r"\bgroup\s+([A-Za-z_.][A-Za-z0-9_.]*)\s*(?:\(([^)]*)\))?\s*\{")
_SELECT_RE = re.compile(r'\bselect\s+"([^"]+)"\s*;')


def _resolve_include(
    rel: str,
    base_dir: Path | None,
    include_dirs: Sequence[Path],
) -> tuple[Path | None, list[Path]]:
    rel_path = Path(rel)
    if rel_path.is_absolute():
        return (rel_path if rel_path.is_file() else None), [rel_path.parent]

    searched: list[Path] = []
    if base_dir is not None:
        searched.append(base_dir)
    for d in include_dirs:
        if d not in searched:
            searched.append(d)

    for directory in searched:
        candidate = directory / rel_path
        if candidate.is_file():
            return candidate, searched
    return None, searched


def _expand_includes_mapped(
    text: str,
    base_dir: Path | None,
    include_dirs: Sequence[Path] = (),
    seen: set[Path] | None = None,
    diagnostics: DiagnosticCollector | None = None,
    source_name: str = "<input>",
) -> tuple[str, SourceMap]:
    if seen is None:
        seen = set()

    stripped = strip_comments(text)
    line_starts = _compute_line_starts(stripped)
    out_chunks: list[str] = []
    segments: list[_SourceSegment] = []
    out_len = 0
    pos = 0

    def _append_local(start: int, end: int) -> None:
        nonlocal out_len
        if end <= start:
            return
        chunk = stripped[start:end]
        segments.append(
            _SourceSegment(
                out_start=out_len,
                out_end=out_len + len(chunk),
                file=source_name,
                line_starts=line_starts,
                orig_offset=start,
            )
        )
        out_chunks.append(chunk)
        out_len += len(chunk)

    for match in _INCLUDE_RE.finditer(stripped):
        _append_local(pos, match.start())
        rel = match.group(1)
        line, col = _offset_to_line_col(line_starts, match.start())
        inc_loc = SourceLocation(source_name, line, col)

        target, searched = _resolve_include(rel, base_dir, include_dirs)
        if target is None:
            searched_desc = ", ".join(str(d) for d in searched) if searched else "<none>"
            if diagnostics is not None:
                diagnostics.error(
                    f"Included file '{rel}' not found (searched: {searched_desc})",
                    location=inc_loc,
                    hint="pass -I <dir> / --include-dir <dir> or fix the include path",
                )
            blank = _blank_preserving_newlines(match.group(0))
            if blank:
                segments.append(
                    _SourceSegment(
                        out_start=out_len,
                        out_end=out_len + len(blank),
                        file=source_name,
                        line_starts=line_starts,
                        orig_offset=match.start(),
                    )
                )
                out_chunks.append(blank)
                out_len += len(blank)
        else:
            resolved = target.resolve()
            if resolved in seen:
                blank = _blank_preserving_newlines(match.group(0))
                if blank:
                    segments.append(
                        _SourceSegment(
                            out_start=out_len,
                            out_end=out_len + len(blank),
                            file=source_name,
                            line_starts=line_starts,
                            orig_offset=match.start(),
                        )
                    )
                    out_chunks.append(blank)
                    out_len += len(blank)
            else:
                seen.add(resolved)
                try:
                    inc_text = resolved.read_text(encoding="utf-8")
                except (OSError, UnicodeDecodeError) as exc:
                    if diagnostics is not None:
                        diagnostics.error(
                            f"Failed to read included file '{target}': {getattr(exc, 'strerror', None) or exc}",
                            location=inc_loc,
                            hint="verify file permissions and encoding (UTF-8)",
                        )
                else:
                    inc_expanded, inc_map = _expand_includes_mapped(
                        inc_text,
                        base_dir=resolved.parent,
                        include_dirs=include_dirs,
                        seen=seen,
                        diagnostics=diagnostics,
                        source_name=str(target),
                    )
                    if inc_expanded:
                        for seg in inc_map._segments:
                            segments.append(
                                _SourceSegment(
                                    out_start=out_len + seg.out_start,
                                    out_end=out_len + seg.out_end,
                                    file=seg.file,
                                    line_starts=seg.line_starts,
                                    orig_offset=seg.orig_offset,
                                )
                            )
                        out_chunks.append(inc_expanded)
                        out_len += len(inc_expanded)
        pos = match.end()

    _append_local(pos, len(stripped))
    return "".join(out_chunks), SourceMap(segments, default_file=source_name)


def expand_includes(
    text: str,
    base_dir: Path | None,
    seen: set[Path] | None = None,
    include_dirs: Sequence[Path] = (),
    diagnostics: DiagnosticCollector | None = None,
    source_name: str = "<input>",
) -> str:
    expanded, _ = _expand_includes_mapped(
        text,
        base_dir=base_dir,
        include_dirs=include_dirs,
        seen=seen,
        diagnostics=diagnostics,
        source_name=source_name,
    )
    return expanded


def _unwrap_derivatives(src: str, source_map: SourceMap | None = None) -> str:
    out = src
    while True:
        dm = re.search(r"\bderivative\s+[A-Za-z0-9_]+\s*(?::[^{]*)?\{", out)
        if not dm:
            break
        end = find_matching_brace(out, dm.end() - 1, source_map=source_map)
        header_blank = _blank_preserving_newlines(out[dm.start() : dm.end()])
        out = out[: dm.start()] + header_blank + out[dm.end() : end] + " " + out[end + 1 :]
    return out


def parse_lsl(
    text: str,
    base_dir: Path | None = None,
    include_dirs: Sequence[Path] = (),
    diagnostics: DiagnosticCollector | None = None,
    source_name: str = "<input>",
    source_path: Path | None = None,
) -> LslModel:
    seen: set[Path] = set()
    if source_path is not None:
        seen.add(source_path.resolve())

    expanded, source_map = _expand_includes_mapped(
        text,
        base_dir=base_dir,
        include_dirs=include_dirs,
        seen=seen,
        diagnostics=diagnostics,
        source_name=source_name,
    )
    model = LslModel()

    try:
        src = _unwrap_derivatives(expanded, source_map=source_map)
    except LslError as exc:
        if diagnostics is None:
            raise
        diagnostics.items.append(exc.diagnostic)
        return model

    em = re.search(r'\bentry\s+"?([A-Za-z_][A-Za-z0-9_]*)"?\s*;', src)
    if em:
        model.entry = em.group(1)

    for m in re.finditer(r"\bmemory\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{", src):
        name = m.group(1)
        mem_loc = source_map.locate(m.start())
        try:
            end = find_matching_brace(src, m.end() - 1, source_map=source_map)
        except LslError as exc:
            if diagnostics is None:
                raise
            diagnostics.items.append(exc.diagnostic)
            return model
        body_offset = m.end()
        body = src[body_offset:end]
        size_m = re.search(r"\bsize\s*=\s*([^;]+);", body)
        type_m = re.search(r"\btype\s*=\s*([a-zA-Z]+)\s*;", body)
        dest_m = re.search(r"\bdest_offset\s*=\s*(0x[0-9a-fA-F]+|\d+)", body)
        run_m = re.search(r"\bmap\s*\([^)]*\b(?:dest_offset|addr)\s*=\s*(0x[0-9a-fA-F]+|\d+)", body)
        try:
            size = (
                parse_size(size_m.group(1), location=source_map.locate(body_offset + size_m.start(1)))
                if size_m
                else 0
            )
            kind = "rom" if (type_m and type_m.group(1).lower() == "rom") else "ram"
            if dest_m:
                origin = parse_size(
                    dest_m.group(1), location=source_map.locate(body_offset + dest_m.start(1))
                )
            elif run_m:
                origin = parse_size(
                    run_m.group(1), location=source_map.locate(body_offset + run_m.start(1))
                )
            else:
                origin = 0
        except LslError as exc:
            if diagnostics is None:
                raise
            diagnostics.items.append(exc.diagnostic)
            continue

        if size > 0:
            model.memories.append(MemoryRegion(name=name, origin=origin, size=size, kind=kind))
        elif diagnostics is not None:
            diagnostics.warning(
                f"memory block '{name}' has no positive 'size' attribute and was skipped",
                location=mem_loc,
                hint="add 'size = <N[K|M|G]>;' inside the memory block",
            )

    def parse_groups(
        scope: str,
        scope_offset: int,
        parent: SectionGroup | None = None,
    ) -> None:
        pos = 0
        while True:
            gm = _GROUP_RE.search(scope, pos)
            if not gm:
                break
            abs_start = gm.start()
            grp_loc = source_map.locate(scope_offset + abs_start)
            brace_pos = gm.end() - 1
            brace_end = find_matching_brace(
                scope, brace_pos, source_map=source_map, base_offset=scope_offset
            )
            body_offset = scope_offset + brace_pos + 1
            body = scope[brace_pos + 1 : brace_end]
            attrs = gm.group(2) or ""
            attrs_offset = scope_offset + gm.start(2) if gm.group(2) is not None else scope_offset + abs_start

            run_addr_m = _extract_attr_match(attrs, "run_addr")
            load_addr_m = _extract_attr_match(attrs, "load_addr")
            align_m = _extract_attr_match(attrs, "align")
            size_m = _extract_attr_match(attrs, "size")

            if run_addr_m is not None:
                run_mem, run_addr = _parse_mem_ref(run_addr_m.group(1).strip())
            elif parent is not None:
                run_mem, run_addr = parent.run_mem, parent.run_addr
            else:
                run_mem, run_addr = None, None

            if load_addr_m is not None:
                load_mem, _ = _parse_mem_ref(load_addr_m.group(1).strip())
            elif parent is not None:
                load_mem = parent.load_mem
            else:
                load_mem = None

            try:
                if align_m is not None:
                    align_val = parse_size(
                        align_m.group(1).strip(),
                        location=source_map.locate(attrs_offset + align_m.start(1)),
                    )
                elif parent is not None:
                    align_val = parent.align
                else:
                    align_val = 4

                size_val = (
                    parse_size(
                        size_m.group(1).strip(),
                        location=source_map.locate(attrs_offset + size_m.start(1)),
                    )
                    if size_m is not None
                    else None
                )
            except LslError as exc:
                if diagnostics is None:
                    raise
                diagnostics.items.append(exc.diagnostic)
                pos = brace_end + 1
                continue

            ordered = bool(re.search(r"\bordered\b", attrs)) or (parent.ordered if parent else False)
            reserved = bool(re.search(r"\breserved\b", attrs))

            grp = SectionGroup(
                name=gm.group(1),
                run_mem=run_mem,
                load_mem=load_mem,
                run_addr=run_addr,
                align=align_val,
                ordered=ordered,
                reserved=reserved,
                size=size_val,
                location=grp_loc,
            )

            # Locate direct child groups first so nested selects are not flattened into parent.
            child_spans: list[tuple[int, int]] = []
            cpos = 0
            while True:
                cgm = _GROUP_RE.search(body, cpos)
                if not cgm:
                    break
                c_brace_pos = cgm.end() - 1
                c_brace_end = find_matching_brace(
                    body, c_brace_pos, source_map=source_map, base_offset=body_offset
                )
                child_spans.append((cgm.start(), c_brace_end + 1))
                cpos = c_brace_end + 1

            prev = 0
            for cs, ce in child_spans:
                for sm in _SELECT_RE.finditer(body, prev, cs):
                    grp.selects.append(sm.group(1))
                prev = ce
            for sm in _SELECT_RE.finditer(body, prev):
                grp.selects.append(sm.group(1))

            if grp.selects or grp.reserved:
                model.groups.append(grp)
            elif not child_spans and diagnostics is not None:
                diagnostics.warning(
                    f"group '{grp.name}' has no 'select' rules or 'reserved' attribute and was skipped",
                    location=grp_loc,
                    hint="add 'select \"<pattern>\";', mark the group 'reserved' with 'size = <N>', or remove it",
                )

            for cs, ce in child_spans:
                parse_groups(body[cs:ce], body_offset + cs, parent=grp)

            pos = brace_end + 1
            if pos <= abs_start:
                break

    for sl in re.finditer(r"\bsection_layout\b[^{]*\{", src):
        try:
            end = find_matching_brace(src, sl.end() - 1, source_map=source_map)
            parse_groups(src[sl.end() : end], sl.end(), parent=None)
        except LslError as exc:
            if diagnostics is None:
                raise
            diagnostics.items.append(exc.diagnostic)
            return model

    for sp in re.finditer(
        r"\b(stack|csa|heap)\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(([^)]*)\)\s*;", src
    ):
        kind, name, attrs = sp.group(1), sp.group(2), sp.group(3)
        sp_loc = source_map.locate(sp.start())
        attrs_offset = sp.start(3)
        size_m = _extract_attr_match(attrs, "size")
        align_m = _extract_attr_match(attrs, "align")
        mem_s = _extract_attr(attrs, "mem")
        if not size_m:
            if diagnostics is not None:
                diagnostics.warning(
                    f"{kind} block '{name}' has no 'size' attribute and was skipped",
                    location=sp_loc,
                    hint=f"add 'size = <N[K|M]>' to {kind} '{name}'",
                )
            continue
        default_align = 64 if kind == "csa" else 8
        try:
            size_val = parse_size(
                size_m.group(1).strip(),
                location=source_map.locate(attrs_offset + size_m.start(1)),
            )
            align_val = (
                parse_size(
                    align_m.group(1).strip(),
                    location=source_map.locate(attrs_offset + align_m.start(1)),
                )
                if align_m
                else default_align
            )
        except LslError as exc:
            if diagnostics is None:
                raise
            diagnostics.items.append(exc.diagnostic)
            continue

        if size_val <= 0:
            if diagnostics is not None:
                diagnostics.warning(
                    f"{kind} block '{name}' has non-positive size ({size_val}) and was skipped",
                    location=sp_loc,
                    hint=f"set a positive 'size = <N[K|M]>' on {kind} '{name}'",
                )
            continue

        model.specials.append(
            SpecialBlock(
                kind=kind,
                name=name,
                size=size_val,
                align=align_val,
                mem=_parse_mem_ref(mem_s)[0] if mem_s else None,
                location=sp_loc,
            )
        )

    return model


def _select_to_input_spec(pat: str) -> str:
    p = pat.strip()
    if p.startswith(".text") or p.startswith(".rodata") or p.startswith("."):
        return f"*({p})"
    if p.startswith("*"):
        return f"*({p})"
    return f"*({p})"


def _find_default_mem(model: LslModel, kind: str) -> str:
    for m in model.memories:
        if m.kind == kind:
            return m.name
    return model.memories[0].name if model.memories else "RAM"


def emit_gnu_ld(
    model: LslModel,
    source_name: str = "input.lsl",
    diagnostics: DiagnosticCollector | None = None,
    best_effort: bool = False,
) -> str:
    lines: list[str] = [
        f"/* Auto-generated from TASKING LSL '{source_name}' by scripts/lsl-to-ld.py */",
        'OUTPUT_FORMAT("elf32-tricore")',
        "OUTPUT_ARCH(tricore)",
        f"ENTRY({model.entry})",
        "",
        "MEMORY",
        "{",
    ]
    for m in model.memories:
        lines.append(f"  {m.name} ({m.flags}) : ORIGIN = 0x{m.origin:08X}, LENGTH = 0x{m.size:X}")
    lines.extend(["}", "", "SECTIONS", "{"])

    default_rom = _find_default_mem(model, "rom")
    default_ram = _find_default_mem(model, "ram")
    mem_by_name = {m.name: m for m in model.memories}
    avail_mems = ", ".join(mem_by_name.keys()) if mem_by_name else "<none>"

    def _validate_mem_ref(
        mem_name: str,
        owner_desc: str,
        attr_desc: str,
        location: SourceLocation | None,
    ) -> str:
        if mem_name in mem_by_name:
            return mem_name
        if best_effort:
            if diagnostics is not None:
                diagnostics.warning(
                    f"{owner_desc} {attr_desc} references undefined memory '{mem_name}'; "
                    f"falling back to '{default_ram}'",
                    location=location,
                    hint=f"define 'memory {mem_name} {{ ... }}' (available: {avail_mems})",
                )
            return default_ram
        if diagnostics is not None:
            diagnostics.error(
                f"{owner_desc} {attr_desc} references undefined memory '{mem_name}'",
                location=location,
                hint=(
                    f"define 'memory {mem_name} {{ ... }}' (available: {avail_mems}) "
                    f"or pass --best-effort to fall back to '{default_ram}'"
                ),
            )
        return mem_name

    def _emit_group(grp: SectionGroup) -> None:
        sec_name = grp.name if grp.name.startswith(".") else f".{grp.name}"
        addr_part = f" 0x{grp.run_addr:08X}" if grp.run_addr is not None else ""
        noload = " (NOLOAD)" if grp.reserved or "bss" in sec_name else ""
        lines.append(f"  {sec_name}{addr_part}{noload} : ALIGN({grp.align})")
        lines.append("  {")
        if grp.reserved and grp.size is not None:
            lines.append(f"    . += 0x{grp.size:X};")
        for pat in grp.selects:
            spec = _select_to_input_spec(pat)
            if ".text._start" in pat or "traptab" in pat or "inttab" in pat or "bmhd" in pat:
                lines.append(f"    KEEP({spec})")
            else:
                lines.append(f"    {spec}")
        if (
            "sdata" in sec_name
            and "sdata2" not in sec_name
            and "sdata3" not in sec_name
            and "sdata4" not in sec_name
        ):
            lines.append("    PROVIDE(_SMALL_DATA_ = ADDR(" + sec_name + "));")
            lines.append("    PROVIDE(__A0_MEM = _SMALL_DATA_);")
        lines.append(f"    . = ALIGN({grp.align});")
        lines.append("  }")
        run_mem = grp.run_mem
        if run_mem is not None:
            run_mem = _validate_mem_ref(run_mem, f"group '{grp.name}'", "run_addr", grp.location)
        if not run_mem and grp.run_addr is not None:
            for m in model.memories:
                if m.origin <= grp.run_addr < m.origin + m.size:
                    run_mem = m.name
                    break
        if not run_mem and grp.run_addr is None:
            run_mem = default_rom if ("text" in sec_name or "rodata" in sec_name) else default_ram
        load_mem = grp.load_mem
        if load_mem is not None:
            load_mem = _validate_mem_ref(load_mem, f"group '{grp.name}'", "load_addr", grp.location)
        if run_mem:
            if load_mem and load_mem != run_mem:
                lines[-1] += f" > {run_mem} AT > {load_mem}"
            else:
                lines[-1] += f" > {run_mem}"
        lines.append("")

    emitted_specials = False
    for grp in model.groups:
        if grp.run_addr is None:
            _emit_group(grp)

    for sp in model.specials:
        emitted_specials = True
        if sp.mem is not None:
            mem = _validate_mem_ref(sp.mem, f"{sp.kind} '{sp.name}'", "mem", sp.location)
        else:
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

    # Emit TASKING/iLLD startup copy/clear tables when .data/.bss exist.
    has_data = any(g.name.lstrip(".") == "data" and g.load_mem for g in model.groups)
    has_bss = any(g.name.lstrip(".") == "bss" for g in model.groups)
    lines.extend(
        [
            "  .clear_table : ALIGN(4)",
            "  {",
            "    __clear_table = .;",
        ]
    )
    if has_bss:
        lines.extend(
            [
                "    LONG(ADDR(.bss));",
                "    LONG(SIZEOF(.bss));",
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
    if has_data:
        lines.extend(
            [
                "    LONG(LOADADDR(.data));",
                "    LONG(ADDR(.data));",
                "    LONG(SIZEOF(.data));",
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

    lines.extend(
        [
            "  PROVIDE(_SMALL_DATA_ = ORIGIN(" + default_ram + "));",
            "  PROVIDE(__A0_MEM = _SMALL_DATA_);",
            "  PROVIDE(_SMALL_DATA2_ = ORIGIN(" + default_rom + "));",
            "  PROVIDE(__A1_MEM = _SMALL_DATA2_);",
            "  PROVIDE(_SMALL_DATA3_ = ORIGIN(" + default_ram + "));",
            "  PROVIDE(__A8_MEM = _SMALL_DATA3_);",
            "  PROVIDE(_SMALL_DATA4_ = ORIGIN(" + default_ram + "));",
            "  PROVIDE(__A9_MEM = _SMALL_DATA4_);",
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


def _run_cli(argv: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(Path(__file__).resolve()), *argv],
        text=True,
        capture_output=True,
    )


def run_self_test() -> int:
    root = Path(__file__).resolve().parent.parent
    llvm_mc = root / "build" / "llvm-rustc" / "bin" / "llvm-mc"
    lld = root / "build" / "llvm-rustc" / "bin" / "lld"

    # 1. Baseline positive test (include + derivative + multi-core specials + emit)
    with tempfile.TemporaryDirectory() as inc_td:
        inc_dir = Path(inc_td)
        (inc_dir / "tc1_extra.lsl").write_text(
            "memory DSPR1 { mau = 8; size = 64K; type = ram; "
            "map ( dest=bus:tc1:fpi_bus, dest_offset=0x60000000, size=64K ); }\n"
            "csa csa1 (size = 4K, align = 64, mem = mem:DSPR1);\n"
            "stack ustack1 (size = 8K, align = 8, mem = mem:DSPR1);\n"
            "stack istack0 (size = 2K, align = 8, mem = mem:DSPR0);\n",
            encoding="utf-8",
        )
        wrapped_lsl = (
            'include "tc1_extra.lsl";\n'
            "derivative tc4dx {\n"
            + SELF_TEST_LSL
            + "}\n"
        )
        diags = DiagnosticCollector()
        model = parse_lsl(wrapped_lsl, base_dir=inc_dir, diagnostics=diags, source_name="self_test.lsl")
    assert not diags.items, [d.format() for d in diags.items]
    assert len(model.memories) == 3, model.memories
    assert model.memories[1].origin == 0x80000000
    assert model.memories[2].origin == 0x70000000
    assert any(g.name == ".text" and g.run_mem == "PFLASH0" for g in model.groups)
    assert any(g.name == ".data" and g.load_mem == "PFLASH0" for g in model.groups)
    assert any(s.kind == "csa" and s.name == "csa0" and s.size == 8192 for s in model.specials)
    assert any(s.kind == "csa" and s.name == "csa1" and s.size == 4096 for s in model.specials)

    emit_diags = DiagnosticCollector()
    ld_text = emit_gnu_ld(model, "self_test.lsl", diagnostics=emit_diags)
    assert not emit_diags.items, [d.format() for d in emit_diags.items]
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
    assert "__PFLASH0_UNCACHED = ORIGIN(PFLASH0) + 0x20000000" in ld_text

    # 2. -I / --include-dir resolution + duplicate include deduplication + missing include error
    with tempfile.TemporaryDirectory() as td:
        td_path = Path(td)
        sdk_dir = td_path / "sdk"
        sdk_dir.mkdir()
        (sdk_dir / "board_mem.lsl").write_text(
            "memory PFLASH0 { mau = 8; size = 512K; type = rom; "
            "map ( dest=bus:tc0:fpi_bus, dest_offset=0x80000000, size=512K ); }\n"
            "memory DSPR0 { mau = 8; size = 64K; type = ram; "
            "map ( dest=bus:tc0:fpi_bus, dest_offset=0x70000000, size=64K ); }\n",
            encoding="utf-8",
        )
        main_lsl = td_path / "main.lsl"
        main_lsl.write_text(
            'include "board_mem.lsl";\n'
            'include "board_mem.lsl";\n'
            "section_layout :vtc:linear {\n"
            '  group .text (run_addr=mem:PFLASH0, align=4) { select ".text*"; }\n'
            "}\n",
            encoding="utf-8",
        )
        # Without -I: must fail with formatted <file>:<line>:<col>: error: on stderr
        proc_missing = _run_cli([str(main_lsl)])
        assert proc_missing.returncode != 0, proc_missing.stdout
        assert proc_missing.stdout == "", proc_missing.stdout
        assert f"{main_lsl}:1:1: error:" in proc_missing.stderr, proc_missing.stderr
        assert "board_mem.lsl" in proc_missing.stderr, proc_missing.stderr
        assert "Traceback" not in proc_missing.stderr, proc_missing.stderr

        # With -I: resolves include once (deduplicated) and succeeds cleanly
        proc_ok = _run_cli(["-I", str(sdk_dir), str(main_lsl)])
        assert proc_ok.returncode == 0, proc_ok.stderr
        assert proc_ok.stderr == "", proc_ok.stderr
        assert proc_ok.stdout.count("PFLASH0 (rx)") == 1, proc_ok.stdout
        assert proc_ok.stdout.count("DSPR0 (rwx)") == 1, proc_ok.stdout

    # 3. Recursive nested groups: separate sections, attribute inheritance & override
    nested_lsl = """
    memory PFLASH0 { size = 1M; type = rom; map (dest_offset=0x80000000); }
    memory PFLASH1 { size = 1M; type = rom; map (dest_offset=0x80100000); }
    memory DSPR0 { size = 128K; type = ram; map (dest_offset=0x70000000); }
    section_layout :vtc:linear {
        group outer_flash (ordered, run_addr=mem:PFLASH0, align=16) {
            group .text_boot (align=32) {
                select ".text._start";
            }
            group .text_app {
                select ".text*";
            }
            group .ram_code (run_addr=mem:DSPR0, load_addr=mem:PFLASH1, align=8) {
                select ".ramfunc*";
            }
        }
    }
    """
    nested_diags = DiagnosticCollector()
    nested_model = parse_lsl(nested_lsl, diagnostics=nested_diags, source_name="nested.lsl")
    nested_ld = emit_gnu_ld(nested_model, "nested.lsl", diagnostics=nested_diags)
    assert not nested_diags.items, [d.format() for d in nested_diags.items]
    assert [g.name for g in nested_model.groups] == [".text_boot", ".text_app", ".ram_code"], nested_model.groups
    g_boot, g_app, g_ram = nested_model.groups
    assert g_boot.run_mem == "PFLASH0" and g_boot.align == 32 and g_boot.selects == [".text._start"]
    assert g_app.run_mem == "PFLASH0" and g_app.align == 16 and g_app.selects == [".text*"]
    assert g_ram.run_mem == "DSPR0" and g_ram.load_mem == "PFLASH1" and g_ram.align == 8
    assert ".text_boot : ALIGN(32)" in nested_ld and "> PFLASH0" in nested_ld
    assert ".text_app : ALIGN(16)" in nested_ld
    assert ".ram_code : ALIGN(8)" in nested_ld and "> DSPR0 AT > PFLASH1" in nested_ld
    assert ".outer_flash" not in nested_ld

    # Parent group with its own direct select plus nested child group (no select flattening)
    mixed_nested_lsl = """
    memory PFLASH0 { size = 1M; type = rom; map (dest_offset=0x80000000); }
    section_layout :vtc:linear {
        group .parent (run_addr=mem:PFLASH0, align=16) {
            select ".parent*";
            group .child (align=32) {
                select ".child*";
            }
        }
    }
    """
    mixed_diags = DiagnosticCollector()
    mixed_model = parse_lsl(mixed_nested_lsl, diagnostics=mixed_diags, source_name="mixed.lsl")
    assert not mixed_diags.items, [d.format() for d in mixed_diags.items]
    assert [g.name for g in mixed_model.groups] == [".parent", ".child"]
    assert mixed_model.groups[0].selects == [".parent*"]
    assert mixed_model.groups[1].selects == [".child*"]
    assert mixed_model.groups[1].run_mem == "PFLASH0" and mixed_model.groups[1].align == 32

    # 4. Unsized memory, unsized stack/csa/heap, and empty non-reserved group warnings
    warn_lsl = """
    memory PFLASH0 { size = 1M; type = rom; map (dest_offset=0x80000000); }
    memory DSPR0 { size = 128K; type = ram; map (dest_offset=0x70000000); }
    memory UNSIZED_MEM { type = ram; }
    section_layout :vtc:linear {
        group .text (run_addr=mem:PFLASH0) { select ".text*"; }
        group .empty_grp (run_addr=mem:DSPR0) { }
    }
    stack bad_stack (align = 8, mem = mem:DSPR0);
    csa bad_csa (align = 64, mem = mem:DSPR0);
    heap bad_heap (align = 8, mem = mem:DSPR0);
    """
    warn_diags = DiagnosticCollector()
    warn_model = parse_lsl(warn_lsl, diagnostics=warn_diags, source_name="warn.lsl")
    emit_gnu_ld(warn_model, "warn.lsl", diagnostics=warn_diags)
    assert not warn_diags.has_errors(), [d.format() for d in warn_diags.items]
    warn_msgs = [d.format() for d in warn_diags.warnings()]
    assert len(warn_msgs) == 5, warn_msgs
    assert any("UNSIZED_MEM" in w and "warn.lsl:4:" in w for w in warn_msgs), warn_msgs
    assert any(".empty_grp" in w and "warn.lsl:7:" in w for w in warn_msgs), warn_msgs
    assert any("bad_stack" in w and "warn.lsl:9:" in w for w in warn_msgs), warn_msgs
    assert any("bad_csa" in w and "warn.lsl:10:" in w for w in warn_msgs), warn_msgs
    assert any("bad_heap" in w and "warn.lsl:11:" in w for w in warn_msgs), warn_msgs

    # 5. Undefined memory targets: strict error by default, warning + fallback with --best-effort
    with tempfile.TemporaryDirectory() as td:
        undef_path = Path(td) / "undef.lsl"
        undef_path.write_text(
            "memory PFLASH0 { size = 1M; type = rom; map (dest_offset=0x80000000); }\n"
            "memory DSPR0 { size = 128K; type = ram; map (dest_offset=0x70000000); }\n"
            "section_layout :vtc:linear {\n"
            '  group .bad_grp (run_addr=mem:NO_SUCH_RUN, load_addr=mem:NO_SUCH_LOAD) { select ".data*"; }\n'
            "}\n"
            "stack ustack0 (size = 4K, align = 8, mem = mem:NO_SUCH_STACK);\n",
            encoding="utf-8",
        )
        proc_strict = _run_cli([str(undef_path)])
        assert proc_strict.returncode != 0
        assert proc_strict.stdout == ""
        assert f"{undef_path}:4:" in proc_strict.stderr and "NO_SUCH_RUN" in proc_strict.stderr
        assert "NO_SUCH_LOAD" in proc_strict.stderr
        assert f"{undef_path}:6:" in proc_strict.stderr and "NO_SUCH_STACK" in proc_strict.stderr
        assert ": error:" in proc_strict.stderr

        proc_best = _run_cli(["--best-effort", str(undef_path)])
        assert proc_best.returncode == 0, proc_best.stderr
        assert ": warning:" in proc_best.stderr
        assert ": error:" not in proc_best.stderr
        assert "> DSPR0" in proc_best.stdout

    # 6. Syntax error locations (multiline comment preservation, included file, parse_size, missing input)
    with tempfile.TemporaryDirectory() as td:
        td_path = Path(td)
        # 6a. Unmatched brace after multiline block comment
        brace_path = td_path / "unmatched.lsl"
        brace_path.write_text(
            "/* line 1\n"
            "   line 2\n"
            "   line 3 */\n"
            "memory PFLASH0 {\n"
            "  size = 1M;\n",
            encoding="utf-8",
        )
        proc_brace = _run_cli([str(brace_path)])
        assert proc_brace.returncode != 0
        assert f"{brace_path}:4:16: error:" in proc_brace.stderr, proc_brace.stderr
        assert "Traceback" not in proc_brace.stderr

        # 6b. Syntax error inside an included file reports the included file & line
        bad_inc = td_path / "bad_inc.lsl"
        bad_inc.write_text(
            "// ok line 1\n"
            "memory BAD {\n"
            "  size = 999XYZ;\n"
            "}\n",
            encoding="utf-8",
        )
        parent_lsl = td_path / "parent.lsl"
        parent_lsl.write_text('include "bad_inc.lsl";\n', encoding="utf-8")
        proc_inc_err = _run_cli([str(parent_lsl)])
        assert proc_inc_err.returncode != 0
        assert f"{bad_inc}:3:" in proc_inc_err.stderr, proc_inc_err.stderr
        assert "999XYZ" in proc_inc_err.stderr
        assert "Traceback" not in proc_inc_err.stderr

        # 6c. Missing input file produces clean diagnostic without traceback
        missing_in = td_path / "does_not_exist.lsl"
        proc_nofile = _run_cli([str(missing_in)])
        assert proc_nofile.returncode != 0
        assert ": error:" in proc_nofile.stderr, proc_nofile.stderr
        assert "Traceback" not in proc_nofile.stderr

    # 7. --help exposes supported LSL subset
    proc_help = _run_cli(["--help"])
    assert proc_help.returncode == 0
    assert "Supported LSL constructs:" in proc_help.stdout
    assert "--include-dir" in proc_help.stdout
    assert "--best-effort" in proc_help.stdout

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
            print("[lsl-to-ld] Self-test PASSED (parse + emit + diagnostics + ld.lld TriCore link).")
    else:
        print("[lsl-to-ld] Self-test PASSED (parse + emit + diagnostics; ld.lld not yet built).")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    ap.add_argument("input", nargs="?", help="Input TASKING .lsl file")
    ap.add_argument("-o", "--output", help="Output GNU .ld file (default: stdout)")
    ap.add_argument(
        "-I",
        "--include-dir",
        action="append",
        default=[],
        metavar="DIR",
        help="Add directory to search for included .lsl files (repeatable)",
    )
    ap.add_argument(
        "--best-effort",
        action="store_true",
        help="Downgrade undefined memory target errors to warnings and fall back to default RAM",
    )
    ap.add_argument("--self-test", action="store_true", help="Run built-in self-test")
    args = ap.parse_args()

    if args.self_test:
        return run_self_test()
    if not args.input:
        ap.error("input .lsl path is required unless --self-test is given")

    diagnostics = DiagnosticCollector()
    in_path = Path(args.input).resolve()
    try:
        src = in_path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as exc:
        diagnostics.error(
            f"Cannot read input file '{args.input}': {getattr(exc, 'strerror', None) or exc}",
            location=SourceLocation(args.input, 1, 1),
            hint="verify that the file exists and is readable UTF-8",
        )
        diagnostics.emit(sys.stderr)
        return 1

    include_dirs = [Path(d) for d in args.include_dir]
    try:
        model = parse_lsl(
            src,
            base_dir=in_path.parent,
            include_dirs=include_dirs,
            diagnostics=diagnostics,
            source_name=args.input,
            source_path=in_path,
        )
        out = emit_gnu_ld(
            model,
            os.path.basename(args.input),
            diagnostics=diagnostics,
            best_effort=args.best_effort,
        )
    except LslError as exc:
        diagnostics.items.append(exc.diagnostic)
        diagnostics.emit(sys.stderr)
        return 1
    except ValueError as exc:
        diagnostics.error(str(exc), location=SourceLocation(args.input, 1, 1))
        diagnostics.emit(sys.stderr)
        return 1

    diagnostics.emit(sys.stderr)
    if diagnostics.has_errors():
        return 1

    if args.output:
        try:
            Path(args.output).write_text(out, encoding="utf-8")
        except OSError as exc:
            err = Diagnostic(
                severity="error",
                message=f"Cannot write output file '{args.output}': {exc.strerror or exc}",
                location=SourceLocation(args.output, 1, 1),
                hint="verify that the parent directory exists and is writable",
            )
            print(err.format(), file=sys.stderr)
            return 1
    else:
        sys.stdout.write(out)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
