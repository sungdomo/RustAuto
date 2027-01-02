#!/usr/bin/env python3
"""Deterministically generate RustAuto's static AUTOSAR Classic 4.x MemMap headers.

Usage:
  python3 scripts/gen-autosar-memmap.py           # Regenerate all 4 MemMap headers
  python3 scripts/gen-autosar-memmap.py --check   # Verify committed headers match generator
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import difflib
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent
REGEN_CMD = "python3 scripts/gen-autosar-memmap.py"
MEMMAP_PREFIXES = ("", "SWC_", "BSW_", "MCAL_", "RTE_")
WIDTH_SUFFIXES = ("UNSPECIFIED", "8", "16", "32")


@dataclass(frozen=True)
class SectionSpec:
    banner: str
    elf_section: str
    kind: str  # "code", "const", "data", "fast_data", "bss", "noinit", "base_noinit"
    suffixes: tuple[str, ...]
    canonical_suffix: str


def _sized(stem: str, *, include_bare: bool = True) -> tuple[str, ...]:
    items = [stem] if include_bare else []
    items.extend(f"{stem}_{w}" for w in WIDTH_SUFFIXES)
    return tuple(items)


def _build_section_specs() -> list[SectionSpec]:
    specs: list[SectionSpec] = [
        SectionSpec(
            "Code sections (.text.autosar_code)",
            ".text.autosar_code",
            "code",
            ("CODE",),
            "CODE",
        ),
        SectionSpec(
            "Read-only constant sections (.rodata.autosar_const)",
            ".rodata.autosar_const",
            "const",
            _sized("CONST", include_bare=False),
            "CONST_UNSPECIFIED",
        ),
        SectionSpec(
            "Initialized variable sections (.data.autosar_data)",
            ".data.autosar_data",
            "data",
            _sized("VAR_INIT", include_bare=False),
            "VAR_INIT_UNSPECIFIED",
        ),
        SectionSpec(
            "Zero-initialized (cleared / BSS) variable sections (.bss.autosar_bss)",
            ".bss.autosar_bss",
            "bss",
            _sized("VAR_CLEARED", include_bare=False),
            "VAR_CLEARED_UNSPECIFIED",
        ),
        SectionSpec(
            "Non-initialized (noinit / noclear) variable sections (.noinit.autosar_noinit)",
            ".noinit.autosar_noinit",
            "base_noinit",
            (*_sized("VAR_NO_INIT", include_bare=False), "VAR_NOINIT_UNSPECIFIED"),
            "VAR_NO_INIT_UNSPECIFIED",
        ),
        SectionSpec(
            "Fast code sections (PSPR0 on TriCore, CFLASH on RH850) (.text_fast.autosar_code_fast)",
            ".text_fast.autosar_code_fast",
            "code",
            ("CODE_FAST",),
            "CODE_FAST",
        ),
        SectionSpec(
            "Fast read-only constant sections (.sdata2 on TriCore, .rodata on RH850) (.srodata.autosar_const_fast)",
            ".srodata.autosar_const_fast",
            "const",
            _sized("CONST_FAST"),
            "CONST_FAST_UNSPECIFIED",
        ),
        SectionSpec(
            "Fast initialized variable sections (SDA .sdata) (.sdata.autosar_var_fast)",
            ".sdata.autosar_var_fast",
            "fast_data",
            _sized("VAR_FAST_INIT"),
            "VAR_FAST_INIT_UNSPECIFIED",
        ),
        SectionSpec(
            "Fast zero-initialized variable sections (SDA .sbss) (.sbss.autosar_var_fast)",
            ".sbss.autosar_var_fast",
            "bss",
            _sized("VAR_FAST_CLEARED"),
            "VAR_FAST_CLEARED_UNSPECIFIED",
        ),
        SectionSpec(
            "Fast non-initialized variable sections (.noinit.autosar_var_fast)",
            ".noinit.autosar_var_fast",
            "noinit",
            _sized("VAR_FAST_NO_INIT"),
            "VAR_FAST_NO_INIT_UNSPECIFIED",
        ),
        SectionSpec(
            "Calibration constant sections (.cal_overlay)",
            ".cal_overlay",
            "const",
            _sized("CALIB", include_bare=False),
            "CALIB_UNSPECIFIED",
        ),
    ]

    for core in range(6):
        specs.extend(
            [
                SectionSpec(
                    f"TriCore CPU{core} PSPR code section (.pspr_code_tc{core})",
                    f".pspr_code_tc{core}",
                    "code",
                    (f"CODE_TC{core}",),
                    f"CODE_TC{core}",
                ),
                SectionSpec(
                    f"TriCore CPU{core} DSPR initialized data section (.data_tc{core})",
                    f".data_tc{core}",
                    "data",
                    _sized(f"VAR_INIT_TC{core}"),
                    f"VAR_INIT_TC{core}_UNSPECIFIED",
                ),
                SectionSpec(
                    f"TriCore CPU{core} DSPR cleared BSS section (.bss_tc{core})",
                    f".bss_tc{core}",
                    "bss",
                    _sized(f"VAR_CLEARED_TC{core}"),
                    f"VAR_CLEARED_TC{core}_UNSPECIFIED",
                ),
                SectionSpec(
                    f"TriCore CPU{core} DSPR no-init section (.noinit_tc{core})",
                    f".noinit_tc{core}",
                    "noinit",
                    _sized(f"VAR_NO_INIT_TC{core}"),
                    f"VAR_NO_INIT_TC{core}_UNSPECIFIED",
                ),
            ]
        )

    for pe in range(4):
        specs.extend(
            [
                SectionSpec(
                    f"RH850 PE{pe} Local RAM initialized data section (.data_pe{pe})",
                    f".data_pe{pe}",
                    "data",
                    _sized(f"VAR_INIT_PE{pe}"),
                    f"VAR_INIT_PE{pe}_UNSPECIFIED",
                ),
                SectionSpec(
                    f"RH850 PE{pe} Local RAM cleared BSS section (.bss_pe{pe})",
                    f".bss_pe{pe}",
                    "bss",
                    _sized(f"VAR_CLEARED_PE{pe}"),
                    f"VAR_CLEARED_PE{pe}_UNSPECIFIED",
                ),
            ]
        )

    for p_u, p_l in (
        ("QM", "qm"),
        ("ASIL_A", "asil_a"),
        ("ASIL_B", "asil_b"),
        ("ASIL_C", "asil_c"),
        ("ASIL_D", "asil_d"),
    ):
        specs.extend(
            [
                SectionSpec(
                    f"MPU safety partition {p_u} code section (.autosar_code_{p_l})",
                    f".autosar_code_{p_l}",
                    "code",
                    (f"CODE_{p_u}",),
                    f"CODE_{p_u}",
                ),
                SectionSpec(
                    f"MPU safety partition {p_u} const section (.autosar_const_{p_l})",
                    f".autosar_const_{p_l}",
                    "const",
                    _sized(f"CONST_{p_u}"),
                    f"CONST_{p_u}_UNSPECIFIED",
                ),
                SectionSpec(
                    f"MPU safety partition {p_u} initialized data section (.autosar_data_{p_l})",
                    f".autosar_data_{p_l}",
                    "data",
                    _sized(f"VAR_INIT_{p_u}"),
                    f"VAR_INIT_{p_u}_UNSPECIFIED",
                ),
                SectionSpec(
                    f"MPU safety partition {p_u} cleared BSS section (.autosar_bss_{p_l})",
                    f".autosar_bss_{p_l}",
                    "bss",
                    _sized(f"VAR_CLEARED_{p_u}"),
                    f"VAR_CLEARED_{p_u}_UNSPECIFIED",
                ),
                SectionSpec(
                    f"MPU safety partition {p_u} no-init section (.autosar_noinit_{p_l})",
                    f".autosar_noinit_{p_l}",
                    "noinit",
                    _sized(f"VAR_NO_INIT_{p_u}"),
                    f"VAR_NO_INIT_{p_u}_UNSPECIFIED",
                ),
            ]
        )

    return specs


def _pragmas_for(kind: str, sec: str) -> tuple[tuple[str, str, str], tuple[str, str, str]]:
    if kind == "code":
        return (
            (
                f'#pragma section code "{sec}"',
                f'#pragma section "{sec}" ax',
                f"#pragma section text {sec}",
            ),
            (
                "#pragma section code restore",
                "#pragma section",
                "#pragma section text default",
            ),
        )
    if kind == "const":
        return (
            (
                f'#pragma section farrom "{sec}"',
                f'#pragma section "{sec}" a',
                f'#pragma section const "{sec}"',
            ),
            (
                "#pragma section restore",
                "#pragma section",
                "#pragma section default",
            ),
        )
    if kind == "data":
        return (
            (
                f'#pragma section fardata "{sec}"',
                f'#pragma section "{sec}" aw',
                f"#pragma section data {sec}",
            ),
            (
                "#pragma section restore",
                "#pragma section",
                "#pragma section default",
            ),
        )
    if kind == "fast_data":
        return (
            (
                f'#pragma section fardata "{sec}"',
                f'#pragma section "{sec}" aws',
                f"#pragma section gp_disp16 {sec}",
            ),
            (
                "#pragma section restore",
                "#pragma section",
                "#pragma section default",
            ),
        )
    if kind == "bss":
        return (
            (
                f'#pragma section farbss "{sec}"',
                f'#pragma section "{sec}" awB',
                f"#pragma section bss {sec}",
            ),
            (
                "#pragma section restore",
                "#pragma section",
                "#pragma section default",
            ),
        )
    if kind == "noinit":
        return (
            (
                f'#pragma section farbss "{sec}"',
                f'#pragma section "{sec}" awc',
                f"#pragma section bss {sec}",
            ),
            (
                "#pragma section restore",
                "#pragma section",
                "#pragma section default",
            ),
        )
    if kind == "base_noinit":
        return (
            (
                "#pragma noclear",
                f'#pragma section "{sec}" awc',
                f"#pragma section bss {sec}",
            ),
            (
                "#pragma endnoclear",
                "#pragma section",
                "#pragma section default",
            ),
        )
    raise ValueError(f"Unknown MemMap section kind: {kind}")


def _format_cond(directive: str, macros: list[str]) -> list[str]:
    if len(macros) == 1:
        return [f"{directive} defined({macros[0]})"]
    lines = [f"{directive} defined({macros[0]}) || \\"]
    for i, m in enumerate(macros[1:], start=1):
        trail = " || \\" if i < len(macros) - 1 else ""
        lines.append(f"    defined({m}){trail}")
    return lines


def render_memmap_h(specs: list[SectionSpec]) -> str:
    lines: list[str] = [
        "/*",
        " * RustAuto AUTOSAR Classic 4.x reference MemMap.h (SWS_MemoryMapping, opt-in).",
        " * Generated by scripts/gen-autosar-memmap.py — DO NOT EDIT DIRECTLY.",
        f" * Regenerate with: {REGEN_CMD}",
        " *",
        " * Intentionally has NO include guard: AUTOSAR modules include MemMap.h",
        " * repeatedly around code, const, calibration, fast, per-core, MPU-partition,",
        " * initialized data, cleared BSS, and no-init sections after defining a",
        " * *_START_SEC_* or *_STOP_SEC_* macro.",
        " *",
        " * Pragma style selection (maps onto RustAuto #pragma section primitives):",
        " *   - RUSTAUTO_MEMMAP_STYLE_TASKING : TASKING VX-toolset style (default on __TRICORE__)",
        " *   - RUSTAUTO_MEMMAP_STYLE_HIGHTEC : HighTec AURIX GCC style",
        " *   - RUSTAUTO_MEMMAP_STYLE_CCRH    : Renesas CC-RH style (default on __RH850__)",
        " */",
        "",
        "#define MEMMAP_ERROR",
        "",
        "#if defined(__TRICORE__) || defined(__RH850__)",
        "#if defined(RUSTAUTO_MEMMAP_STYLE_TASKING)",
        "#define _RA_MEMMAP_USE_TASKING 1",
        "#elif defined(RUSTAUTO_MEMMAP_STYLE_HIGHTEC)",
        "#define _RA_MEMMAP_USE_HIGHTEC 1",
        "#elif defined(RUSTAUTO_MEMMAP_STYLE_CCRH)",
        "#define _RA_MEMMAP_USE_CCRH 1",
        "#elif defined(__TRICORE__)",
        "#define _RA_MEMMAP_USE_TASKING 1",
        "#elif defined(__RH850__)",
        "#define _RA_MEMMAP_USE_CCRH 1",
        "#endif",
        "#endif",
        "",
    ]

    for idx, spec in enumerate(specs):
        start_pragmas, stop_pragmas = _pragmas_for(spec.kind, spec.elf_section)
        lines.extend(
            [
                "/* =========================================================================",
                f" * {spec.banner}",
                " * ========================================================================= */",
            ]
        )

        for phase, pragmas in (("START_SEC", start_pragmas), ("STOP_SEC", stop_pragmas)):
            directive = "#if" if (idx == 0 and phase == "START_SEC") else "#elif"
            macros = [f"{pfx}{phase}_{suf}" for pfx in MEMMAP_PREFIXES for suf in spec.suffixes]
            lines.extend(_format_cond(directive, macros))
            lines.extend(f"#undef {m}" for m in macros)
            lines.append("#undef MEMMAP_ERROR")
            lines.extend(
                [
                    "#if defined(_RA_MEMMAP_USE_TASKING)",
                    pragmas[0],
                    "#elif defined(_RA_MEMMAP_USE_HIGHTEC)",
                    pragmas[1],
                    "#elif defined(_RA_MEMMAP_USE_CCRH)",
                    pragmas[2],
                    "#endif",
                    "",
                ]
            )

    # Remove trailing blank line before closing #endif
    if lines and lines[-1] == "":
        lines.pop()

    lines.extend(
        [
            "#endif",
            "",
            "#undef _RA_MEMMAP_USE_TASKING",
            "#undef _RA_MEMMAP_USE_HIGHTEC",
            "#undef _RA_MEMMAP_USE_CCRH",
            "",
            "#ifdef MEMMAP_ERROR",
            '#error "MemMap.h: unknown or missing AUTOSAR memory section macro"',
            "#endif",
            "",
        ]
    )
    return "\n".join(lines)


def render_module_wrapper(
    filename: str,
    prefix: str,
    module_label: str,
    specs: list[SectionSpec],
) -> str:
    lines: list[str] = [
        "/*",
        f" * RustAuto AUTOSAR Classic 4.1+ {filename} (SWS_MemoryMapping, opt-in).",
        " * Generated by scripts/gen-autosar-memmap.py — DO NOT EDIT DIRECTLY.",
        f" * Regenerate with: {REGEN_CMD}",
        " *",
        f" * Intentionally has NO include guard: delegates {prefix}* section macros onto",
        " * <MemMap.h> so compiler-specific pragma dispatch stays centralized.",
        " */",
        "",
    ]

    for idx, spec in enumerate(specs):
        for phase in ("START_SEC", "STOP_SEC"):
            directive = "#if" if (idx == 0 and phase == "START_SEC") else "#elif"
            macros = [f"{prefix}{phase}_{suf}" for suf in spec.suffixes]
            lines.extend(_format_cond(directive, macros))
            lines.extend(f"#undef {m}" for m in macros)
            lines.append(f"#define {phase}_{spec.canonical_suffix}")
            lines.append("#include <MemMap.h>")
            lines.append("")

    lines.extend(
        [
            "#else",
            f'#error "{filename}: unknown or missing AUTOSAR {module_label} memory section macro"',
            "#endif",
            "",
        ]
    )
    return "\n".join(lines)


def run(*, check: bool, root: Path) -> int:
    specs = _build_section_specs()
    outputs: list[tuple[str, str]] = [
        ("runtime/c/include/autosar/MemMap.h", render_memmap_h(specs)),
        (
            "runtime/c/include/autosar/Swc_MemMap.h",
            render_module_wrapper("Swc_MemMap.h", "SWC_", "SW-C", specs),
        ),
        (
            "runtime/c/include/autosar/Bsw_MemMap.h",
            render_module_wrapper("Bsw_MemMap.h", "BSW_", "BSW", specs),
        ),
        (
            "runtime/c/include/autosar/Rte_MemMap.h",
            render_module_wrapper("Rte_MemMap.h", "RTE_", "RTE", specs),
        ),
    ]

    drifted: list[tuple[str, str]] = []
    for rel, expected in outputs:
        out_path = root / rel
        if check:
            if not out_path.is_file():
                drifted.append((rel, "file is missing"))
                continue
            actual = out_path.read_text(encoding="utf-8")
            if actual != expected:
                diff_lines = list(
                    difflib.unified_diff(
                        actual.splitlines(keepends=True),
                        expected.splitlines(keepends=True),
                        fromfile=f"a/{rel}",
                        tofile=f"b/{rel}",
                        n=2,
                    )
                )
                snippet = "".join(diff_lines[:30])
                if len(diff_lines) > 30:
                    snippet += f"... ({len(diff_lines) - 30} more diff lines)\n"
                drifted.append((rel, snippet))
        else:
            out_path.parent.mkdir(parents=True, exist_ok=True)
            out_path.write_text(expected, encoding="utf-8", newline="\n")

    if check:
        if drifted:
            for rel, detail in drifted:
                print(
                    f"ERROR: generated AUTOSAR MemMap header out of sync: {rel}\n"
                    f"  Fix: {REGEN_CMD}\n"
                    f"{detail}",
                    file=sys.stderr,
                )
            print(
                f"[gen-autosar-memmap] FAIL: {len(drifted)}/{len(outputs)} header(s) "
                f"differ from generator output. Run `{REGEN_CMD}`.",
                file=sys.stderr,
            )
            return 1
        print(
            f"[gen-autosar-memmap] OK: all {len(outputs)} generated AUTOSAR MemMap headers match generator."
        )
        return 0

    print(f"[gen-autosar-memmap] Regenerated {len(outputs)} AUTOSAR MemMap headers.")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify committed AUTOSAR MemMap headers match generator output without modifying files.",
    )
    parser.add_argument(
        "--root",
        type=Path,
        default=ROOT,
        help="Repository root directory (defaults to parent of scripts/).",
    )
    args = parser.parse_args(argv)
    return run(check=args.check, root=args.root.resolve())


if __name__ == "__main__":
    raise SystemExit(main())
