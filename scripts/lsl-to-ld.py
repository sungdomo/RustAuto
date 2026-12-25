#!/usr/bin/env python3
"""Translate a practical subset of TASKING Linker Script Language (.lsl) files
into LLD-compatible GNU linker scripts (.ld) for Infineon AURIX TriCore.

Supported LSL constructs:
  - memory <name> { mau = 8; size = <N[K|M|G]>; type = rom|ram; map (...); }
  - section_layout <space> { group <name> (ordered, run_addr = mem:<m>,
      load_addr = mem:<m>, align = <N>, fill = <N>, reserved) {
        select "<pattern>"; ...
      } }
  - stack <name> (size = <N[K|M]>, align = <N>);
  - csa <name> (size = <N[K|M]>, align = <N>);
  - heap <name> (size = <N[K|M]>, align = <N>);
  - entry "<sym>";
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
    specials: list[SpecialBlock] = field(default_factory=list)


def strip_comments(text: str) -> str:
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    text = re.sub(r"//[^\n]*", "", text)
    return text


def parse_size(raw: str) -> int:
    s = raw.strip().rstrip(";").strip()
    m = re.fullmatch(r"(0x[0-9a-fA-F]+|\d+)\s*([kKmMgG])?", s)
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


def find_matching_brace(text: str, open_pos: int) -> int:
    depth = 0
    for i in range(open_pos, len(text)):
        ch = text[i]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return i
    raise ValueError(f"Unmatched '{{' at offset {open_pos}")


def _extract_attr(attrs: str, key: str) -> str | None:
    m = re.search(rf"\b{key}\s*=\s*([^,;)]+)", attrs)
    return m.group(1).strip() if m else None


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
    if re.fullmatch(r"0x[0-9a-fA-F]+|\d+", s):
        return None, int(s, 0)
    if _IDENT_RE.fullmatch(s):
        return s, None
    raise ValueError(f"Invalid LSL memory reference: {raw!r}")


def expand_includes(
    text: str,
    base_dir: Path | None,
    seen: set[Path] | None = None,
    root_dir: Path | None = None,
    include_dirs: Sequence[Path] | None = None,
) -> str:
    if seen is None:
        seen = set()

    effective_root: Path | None = None
    resolved_include_dirs: tuple[Path, ...] = ()
    allowed_roots: tuple[Path, ...] = ()
    if base_dir is not None:
        effective_root = root_dir.resolve() if root_dir is not None else base_dir.resolve()
        resolved_include_dirs = tuple(Path(d).resolve() for d in (include_dirs or ()))
        allowed_roots = (effective_root, *resolved_include_dirs)

    def _is_within_allowed(path: Path) -> bool:
        return any(path.is_relative_to(allowed) for allowed in allowed_roots)

    def _repl(match: re.Match[str]) -> str:
        rel = match.group(1)
        if base_dir is None:
            return match.group(0)
        rel_path = Path(rel)
        if rel_path.is_absolute():
            raise ValueError(f"Absolute LSL include path is not allowed: {rel!r}")
        target = (base_dir / rel_path).resolve()
        if not _is_within_allowed(target):
            raise ValueError(
                f"LSL include path {rel!r} resolves outside allowed root directories: {target}"
            )
        if not target.is_file() and resolved_include_dirs:
            for inc_root in resolved_include_dirs:
                candidate = (inc_root / rel_path).resolve()
                if _is_within_allowed(candidate):
                    if candidate.is_file():
                        target = candidate
                        break
                elif ".." not in rel_path.parts:
                    raise ValueError(
                        f"LSL include path {rel!r} resolves outside allowed root directories: {candidate}"
                    )
        if target in seen or not target.is_file():
            return ""
        seen.add(target)
        inc_text = target.read_text(encoding="utf-8")
        return expand_includes(
            inc_text,
            target.parent,
            seen,
            root_dir=effective_root,
            include_dirs=resolved_include_dirs,
        )

    return re.sub(r'\binclude\s+"([^"]+)"\s*;', _repl, strip_comments(text))


def _unwrap_derivatives(src: str) -> str:
    out = src
    while True:
        dm = re.search(r"\bderivative\s+[A-Za-z0-9_]+\s*(?::[^{]*)?\{", out)
        if not dm:
            break
        end = find_matching_brace(out, dm.end() - 1)
        inner = out[dm.end() : end]
        out = out[: dm.start()] + "\n" + inner + "\n" + out[end + 1 :]
    return out


def parse_lsl(
    text: str,
    base_dir: Path | None = None,
    include_dirs: Sequence[Path] | None = None,
) -> LslModel:
    src = _unwrap_derivatives(expand_includes(text, base_dir, include_dirs=include_dirs))
    model = LslModel()

    em = re.search(r'\bentry\s+"?([A-Za-z_][A-Za-z0-9_]*)"?\s*;', src)
    if em:
        model.entry = em.group(1)

    for m in re.finditer(r"\bmemory\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{", src):
        name = m.group(1)
        end = find_matching_brace(src, m.end() - 1)
        body = src[m.end() : end]
        size_m = re.search(r"\bsize\s*=\s*([^;]+);", body)
        type_m = re.search(r"\btype\s*=\s*([a-zA-Z]+)\s*;", body)
        dest_m = re.search(r"\bdest_offset\s*=\s*(0x[0-9a-fA-F]+|\d+)", body)
        run_m = re.search(r"\bmap\s*\([^)]*\b(?:dest_offset|addr)\s*=\s*(0x[0-9a-fA-F]+|\d+)", body)
        size = parse_size(size_m.group(1)) if size_m else 0
        kind = "rom" if (type_m and type_m.group(1).lower() == "rom") else "ram"
        if dest_m:
            origin = parse_size(dest_m.group(1))
        elif run_m:
            origin = parse_size(run_m.group(1))
        else:
            origin = 0
        if size > 0:
            model.memories.append(MemoryRegion(name=name, origin=origin, size=size, kind=kind))

    def parse_groups(scope: str) -> None:
        pos = 0
        while True:
            gm = re.search(
                r"\bgroup\s+([A-Za-z_.][A-Za-z0-9_.]*)\s*(?:\(([^)]*)\))?\s*\{",
                scope[pos:],
            )
            if not gm:
                break
            abs_start = pos + gm.start()
            brace_pos = pos + gm.end() - 1
            brace_end = find_matching_brace(scope, brace_pos)
            body = scope[brace_pos + 1 : brace_end]
            attrs = gm.group(2) or ""
            run_mem, run_addr = _parse_mem_ref(_extract_attr(attrs, "run_addr"))
            load_mem, _ = _parse_mem_ref(_extract_attr(attrs, "load_addr"))
            align_s = _extract_attr(attrs, "align")
            size_s = _extract_attr(attrs, "size")
            grp = SectionGroup(
                name=gm.group(1),
                run_mem=run_mem,
                load_mem=load_mem,
                run_addr=run_addr,
                align=parse_size(align_s) if align_s else 4,
                ordered="ordered" in attrs,
                reserved="reserved" in attrs,
                size=parse_size(size_s) if size_s else None,
            )
            for sm in re.finditer(r'\bselect\s+"([^"]+)"\s*;', body):
                grp.selects.append(_validate_select_pattern(sm.group(1)))
            if grp.selects or grp.reserved:
                model.groups.append(grp)
            pos = brace_end + 1
            if pos <= abs_start:
                break

    for sl in re.finditer(r"\bsection_layout\b[^{]*\{", src):
        end = find_matching_brace(src, sl.end() - 1)
        parse_groups(src[sl.end() : end])

    for sp in re.finditer(
        r"\b(stack|csa|heap)\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(([^)]*)\)\s*;", src
    ):
        kind, name, attrs = sp.group(1), sp.group(2), sp.group(3)
        size_s = _extract_attr(attrs, "size")
        align_s = _extract_attr(attrs, "align")
        mem_s = _extract_attr(attrs, "mem")
        if not size_s:
            continue
        default_align = 64 if kind == "csa" else 8
        model.specials.append(
            SpecialBlock(
                kind=kind,
                name=name,
                size=parse_size(size_s),
                align=parse_size(align_s) if align_s else default_align,
                mem=_parse_mem_ref(mem_s)[0] if mem_s else None,
            )
        )

    return model


def _select_to_input_spec(pat: str) -> str:
    p = _validate_select_pattern(pat)
    return f"*({p})"


def _find_default_mem(model: LslModel, kind: str) -> str:
    for m in model.memories:
        if m.kind == kind:
            return m.name
    return model.memories[0].name if model.memories else "RAM"


def emit_gnu_ld(model: LslModel, source_name: str = "input.lsl") -> str:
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
        lines.append(f"  {m.name} ({m.flags}) : ORIGIN = 0x{m.origin:08X}, LENGTH = 0x{m.size:X}")
    lines.extend(["}", "", "SECTIONS", "{"])

    default_rom = _find_default_mem(model, "rom")
    default_ram = _find_default_mem(model, "ram")
    mem_by_name = {m.name: m for m in model.memories}

    def _emit_group(grp: SectionGroup) -> None:
        if not _SECTION_NAME_RE.fullmatch(grp.name):
            raise ValueError(f"Invalid LSL group name: {grp.name!r}")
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
        if run_mem is not None and run_mem not in mem_by_name:
            raise ValueError(f"Unknown memory region in run_addr for group {grp.name!r}: {run_mem!r}")
        if grp.load_mem is not None and grp.load_mem not in mem_by_name:
            raise ValueError(f"Unknown memory region in load_addr for group {grp.name!r}: {grp.load_mem!r}")
        if not run_mem and grp.run_addr is not None:
            for m in model.memories:
                if m.origin <= grp.run_addr < m.origin + m.size:
                    run_mem = m.name
                    break
        if not run_mem and grp.run_addr is None:
            run_mem = default_rom if ("text" in sec_name or "rodata" in sec_name) else default_ram
        if run_mem:
            if grp.load_mem and grp.load_mem != run_mem:
                lines[-1] += f" > {run_mem} AT > {grp.load_mem}"
            else:
                lines[-1] += f" > {run_mem}"
        lines.append("")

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
        model = parse_lsl(wrapped_lsl, base_dir=inc_dir)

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
    assert "__PFLASH0_UNCACHED = ORIGIN(PFLASH0) + 0x20000000" in ld_text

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
        help="Additional allowed root directory for LSL include resolution (repeatable)",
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
        model = parse_lsl(src, base_dir=in_path.parent, include_dirs=include_dirs)
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    out = emit_gnu_ld(model, os.path.basename(args.input))
    if args.output:
        Path(args.output).write_text(out, encoding="utf-8")
    else:
        sys.stdout.write(out)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
