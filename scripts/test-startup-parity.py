#!/usr/bin/env python3
"""Verify TriCore and RH850 startup assembly and linker script parity contracts.

Supports two modes:
  --static-only  Host-fast static contract checks + mutation self-tests (no target
                 LLVM toolchain required; wired into `make test` and `host-fast` CI).
  (default)      Static checks + full `llvm-mc` / `lld` / `llvm-objdump` link and
                 ELF verification across all 12 linker scripts and 8 startup files
                 (wired into `make test-startup-parity` and full CI).
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile

try:
    import elf32_util
except ImportError:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import elf32_util

ROOT = Path(__file__).resolve().parent.parent
SHT_NOBITS = 8

RH850_CCRH_ALIASES = (
    "___init_array_start",
    "___init_array_end",
    "___fini_array_start",
    "___fini_array_end",
    "___eh_frame_hdr_start",
    "___eh_frame_hdr_end",
    "___eh_frame_start",
    "___eh_frame_end",
    "___HEAP_BEGIN",
    "___HEAP_END",
    "___start___llvm_prf_names",
    "___stop___llvm_prf_names",
    "___start___llvm_prf_data",
    "___stop___llvm_prf_data",
    "___start___llvm_prf_cnts",
    "___stop___llvm_prf_cnts",
    "___start___llvm_prf_bits",
    "___stop___llvm_prf_bits",
)

SIZE_SYMBOLS = (
    "__CSA_SIZE",
    "__CSA0_SIZE",
    "__STACK_SIZE",
    "__USTACK0_SIZE",
    "__ISTACK0_SIZE",
    "__HEAP_SIZE",
)

RH850_NON_RESET_HANDLERS = (
    "_syserr_handler",
    "_hvtrap_handler",
    "_fetrap_handler",
    "_trap0_handler",
    "_trap1_handler",
    "_rie_handler",
    "_fpe_handler",
    "_ucpop_handler",
    "_mip_handler",
    "_pie_handler",
    "_rfu_0b0_handler",
    "_mae_handler",
    "_rfu_0d0_handler",
    "_fenmi_handler",
    "_feint_handler",
    "_eiint0_handler",
    "_eiint1_handler",
    "_eiint2_handler",
    "_eiint3_handler",
    "_eiint4_handler",
    "_eiint5_handler",
    "_eiint6_handler",
    "_eiint7_handler",
    "_eiint8_handler",
    "_eiint9_handler",
    "_eiint10_handler",
    "_eiint11_handler",
    "_eiint12_handler",
    "_eiint13_handler",
    "_eiint14_handler",
    "_eiint15_handler",
)

TRICORE_TRAP_HANDLERS = (
    "_trap_class0_mmu",
    "_trap_class1_protection",
    "_trap_class2_instruction",
    "_trap_class3_context",
    "_trap_class4_bus",
    "_trap_class5_assertion",
    "_trap_class6_syscall",
    "_trap_class7_nmi",
)

TRICORE_HV_TRAP_HANDLERS = (
    "_hv_trap_class0_hvcall",
    "_hv_trap_class1",
    "_hv_trap_class2",
    "_hv_trap_class3",
    "_hv_trap_class4",
    "_hv_trap_class5",
    "_hv_trap_class6",
    "_hv_trap_class7",
)

# All 12 linker scripts with their expected default sizes, override test sizes,
# section-size mappings, startup pairing, and invariants.
LINKER_SCRIPT_SPECS = [
    {
        "path": "bsp/tricore-tc3xx/memory.x",
        "arch": "tricore",
        "cpu": "tc37x",
        "start": "bsp/tricore-tc3xx/start.s",
        "defaults": {"__CSA_SIZE": 8 * 1024, "__STACK_SIZE": 16 * 1024, "__HEAP_SIZE": 16 * 1024},
        "overrides": {"__CSA_SIZE": 12 * 1024, "__STACK_SIZE": 20 * 1024, "__HEAP_SIZE": 24 * 1024},
        "sections": {"__CSA_SIZE": ".csa", "__STACK_SIZE": ".stack", "__HEAP_SIZE": ".heap"},
        "ram_only": False,
        "has_copy_table": True,
        "has_clear_table": True,
        "has_pspr_code": True,
    },
    {
        "path": "bsp/tricore-tc3xx/qemu-testboard.x",
        "arch": "tricore",
        "cpu": "tc37x",
        "start": "bsp/tricore-tc3xx/start_qemu.s",
        "defaults": {"__CSA_SIZE": 8 * 1024, "__STACK_SIZE": 12 * 1024, "__HEAP_SIZE": 12 * 1024, "__ISTACK0_SIZE": 2 * 1024},
        "overrides": {"__CSA_SIZE": 10 * 1024, "__STACK_SIZE": 14 * 1024, "__HEAP_SIZE": 14 * 1024, "__ISTACK0_SIZE": 3 * 1024},
        "sections": {"__CSA_SIZE": ".csa", "__STACK_SIZE": ".stack", "__HEAP_SIZE": ".heap", "__ISTACK0_SIZE": ".istack"},
        "ram_only": False,
        "has_copy_table": True,
        "has_clear_table": True,
        "has_pspr_code": True,
    },
    {
        "path": "bsp/tricore-tc3xx/aurix-tc3xx-illd.ld",
        "arch": "tricore",
        "cpu": "tc37x",
        "start": "bsp/tricore-tc3xx/start.s",
        "defaults": {
            "__CSA0_SIZE": 8 * 1024,
            "__USTACK0_SIZE": 16 * 1024,
            "__ISTACK0_SIZE": 4 * 1024,
            "__HEAP_SIZE": 16 * 1024,
        },
        "overrides": {
            "__CSA0_SIZE": 12 * 1024,
            "__USTACK0_SIZE": 20 * 1024,
            "__ISTACK0_SIZE": 6 * 1024,
            "__HEAP_SIZE": 24 * 1024,
        },
        "sections": {
            "__CSA0_SIZE": ".csa",
            "__USTACK0_SIZE": ".ustack",
            "__ISTACK0_SIZE": ".istack",
            "__HEAP_SIZE": ".heap",
        },
        "ram_only": False,
        "has_copy_table": True,
        "has_clear_table": True,
        "has_pspr_code": True,
        "multicore_flash": True,
        "is_illd": True,
    },
    {
        "path": "bsp/tricore-tc4xx/memory.x",
        "arch": "tricore",
        "cpu": "tc4dx",
        "start": "bsp/tricore-tc4xx/start.s",
        "defaults": {"__CSA_SIZE": 16 * 1024, "__STACK_SIZE": 16 * 1024, "__HEAP_SIZE": 16 * 1024},
        "overrides": {"__CSA_SIZE": 20 * 1024, "__STACK_SIZE": 24 * 1024, "__HEAP_SIZE": 24 * 1024},
        "sections": {"__CSA_SIZE": ".csa", "__STACK_SIZE": ".stack", "__HEAP_SIZE": ".heap"},
        "ram_only": False,
        "has_copy_table": True,
        "has_clear_table": True,
        "has_pspr_code": True,
    },
    {
        "path": "bsp/tricore-tc4xx/ram-hil.x",
        "arch": "tricore",
        "cpu": "tc4dx",
        "start": "bsp/tricore-tc4xx/start_ram.s",
        "defaults": {
            "__CSA_SIZE": 8 * 1024,
            "__HEAP_SIZE": 4 * 1024,
            "__STACK_SIZE": 4 * 1024,
            "__ISTACK0_SIZE": 2 * 1024,
        },
        "overrides": {
            "__CSA_SIZE": 10 * 1024,
            "__HEAP_SIZE": 6 * 1024,
            "__STACK_SIZE": 6 * 1024,
            "__ISTACK0_SIZE": 3 * 1024,
        },
        "sections": {
            "__CSA_SIZE": ".csa",
            "__HEAP_SIZE": ".heap",
            "__STACK_SIZE": ".stack",
            "__ISTACK0_SIZE": ".istack",
        },
        "ram_only": True,
        "ram_ranges": ((0x70030000, 0x70038000), (0x70100000, 0x70110000)),
        "has_copy_table": False,
        "has_clear_table": True,
        "has_pspr_code": True,
    },
    {
        "path": "bsp/tricore-tc4xx/ram-hil-std.x",
        "arch": "tricore",
        "cpu": "tc4dx",
        "start": "bsp/tricore-tc4xx/start_ram.s",
        "defaults": {
            "__CSA_SIZE": 8 * 1024,
            "__HEAP_SIZE": 16 * 1024,
            "__STACK_SIZE": 16 * 1024,
            "__ISTACK0_SIZE": 4 * 1024,
        },
        "overrides": {
            "__CSA_SIZE": 12 * 1024,
            "__HEAP_SIZE": 24 * 1024,
            "__STACK_SIZE": 20 * 1024,
            "__ISTACK0_SIZE": 6 * 1024,
        },
        "sections": {
            "__CSA_SIZE": ".csa",
            "__HEAP_SIZE": ".heap",
            "__STACK_SIZE": ".stack",
            "__ISTACK0_SIZE": ".istack",
        },
        "ram_only": True,
        "ram_ranges": ((0x70010000, 0x70031000), (0x70100000, 0x70110000)),
        "has_copy_table": False,
        "has_clear_table": True,
        "has_pspr_code": True,
    },
    {
        "path": "bsp/tricore-tc4xx/aurix-tc4dx-illd.ld",
        "arch": "tricore",
        "cpu": "tc4dx",
        "start": "bsp/tricore-tc4xx/start.s",
        "defaults": {
            "__CSA0_SIZE": 8 * 1024,
            "__USTACK0_SIZE": 16 * 1024,
            "__ISTACK0_SIZE": 4 * 1024,
            "__HEAP_SIZE": 16 * 1024,
        },
        "overrides": {
            "__CSA0_SIZE": 12 * 1024,
            "__USTACK0_SIZE": 20 * 1024,
            "__ISTACK0_SIZE": 6 * 1024,
            "__HEAP_SIZE": 24 * 1024,
        },
        "sections": {
            "__CSA0_SIZE": ".csa",
            "__USTACK0_SIZE": ".ustack",
            "__ISTACK0_SIZE": ".istack",
            "__HEAP_SIZE": ".heap",
        },
        "ram_only": False,
        "has_copy_table": True,
        "has_clear_table": True,
        "has_pspr_code": True,
        "multicore_flash": True,
        "is_illd": True,
    },
    {
        "path": "runtime/c/ld/tricore_default.ld",
        "arch": "tricore",
        "cpu": "tc37x",
        "start": "runtime/c/crt/tricore_crt0.s",
        "defaults": {"__CSA_SIZE": 8 * 1024, "__STACK_SIZE": 16 * 1024, "__HEAP_SIZE": 16 * 1024},
        "overrides": {"__CSA_SIZE": 10 * 1024, "__STACK_SIZE": 12 * 1024, "__HEAP_SIZE": 12 * 1024},
        "sections": {"__CSA_SIZE": ".csa", "__STACK_SIZE": ".stack", "__HEAP_SIZE": ".heap"},
        "ram_only": False,
        "has_copy_table": True,
        "has_clear_table": True,
        "has_pspr_code": True,
    },
    {
        "path": "bsp/rh850-u2x/memory.x",
        "arch": "rh850",
        "cpu": "rh850g4mh",
        "start": "bsp/rh850-u2x/start.s",
        "defaults": {"__STACK_SIZE": 16 * 1024, "__HEAP_SIZE": 64 * 1024},
        "overrides": {"__STACK_SIZE": 20 * 1024, "__HEAP_SIZE": 80 * 1024},
        "sections": {"__STACK_SIZE": ".stack", "__HEAP_SIZE": ".heap"},
        "ram_only": False,
        "has_ccrh_aliases": True,
    },
    {
        "path": "bsp/rh850-u2x/ram-hil-u2b.x",
        "arch": "rh850",
        "cpu": "rh850g4mh",
        "start": "bsp/rh850-u2x/start_ram.s",
        "defaults": {"__STACK_SIZE": 16 * 1024, "__HEAP_SIZE": 4 * 1024},
        "overrides": {"__STACK_SIZE": 20 * 1024, "__HEAP_SIZE": 8 * 1024},
        "sections": {"__STACK_SIZE": ".stack", "__HEAP_SIZE": ".heap"},
        "ram_only": True,
        "ram_ranges": ((0xFDE00000, 0xFDE10000), (0xFE000000, 0xFE040000)),
    },
    {
        "path": "bsp/rh850-u2x/ram-hil-u2b-std.x",
        "arch": "rh850",
        "cpu": "rh850g4mh",
        "start": "bsp/rh850-u2x/start_ram.s",
        "defaults": {"__STACK_SIZE": 16 * 1024, "__HEAP_SIZE": 24 * 1024},
        "overrides": {"__STACK_SIZE": 20 * 1024, "__HEAP_SIZE": 28 * 1024},
        "sections": {"__STACK_SIZE": ".stack", "__HEAP_SIZE": ".heap"},
        "ram_only": True,
        "ram_ranges": ((0xFDE00000, 0xFDE10000), (0xFE000000, 0xFE040000)),
    },
    {
        "path": "runtime/c/ld/rh850_default.ld",
        "arch": "rh850",
        "cpu": "rh850g4mh",
        "start": "runtime/c/crt/rh850_crt0.s",
        "defaults": {"__STACK_SIZE": 16 * 1024, "__HEAP_SIZE": 64 * 1024},
        "overrides": {"__STACK_SIZE": 20 * 1024, "__HEAP_SIZE": 80 * 1024},
        "sections": {"__STACK_SIZE": ".stack", "__HEAP_SIZE": ".heap"},
        "ram_only": False,
        "has_ccrh_aliases": True,
    },
]

TRICORE_STARTUPS = [
    ("runtime/c/crt/tricore_crt0.s", "tc37x", True, "__rustauto_crt_start", False),
    ("bsp/tricore-tc3xx/start_qemu.s", "tc37x", True, "rust_main", False),
    ("bsp/tricore-tc3xx/start.s", "tc37x", True, "rust_main", True),
    ("bsp/tricore-tc4xx/start.s", "tc4dx", True, "rust_main", True),
    ("bsp/tricore-tc4xx/start_ram.s", "tc4dx", False, "rust_main", True),
]

RH850_STARTUPS = [
    ("bsp/rh850-u2x/start.s", "rh850g4mh", "rust_main", True),
    ("bsp/rh850-u2x/start_ram.s", "rh850g4mh", "rust_main", False),
    ("runtime/c/crt/rh850_crt0.s", "rh850g4mh", "__rustauto_crt_start", True),
]


def _parse_size_literal(tok: str) -> int:
    tok = tok.strip()
    if tok.endswith(("K", "k")):
        return int(tok[:-1], 0) * 1024
    if tok.endswith(("M", "m")):
        return int(tok[:-1], 0) * 1024 * 1024
    return int(tok, 0)


def _strip_c_comments(text: str) -> str:
    return re.sub(r"/\*.*?\*/", "", text, flags=re.S)


def verify_static_contracts(root: Path) -> None:
    """Validate all static startup assembly and linker script contracts."""
    # 1. Verify all 12 linker scripts wrap every size symbol in PROVIDE(...) with expected defaults.
    assert len(LINKER_SCRIPT_SPECS) == 12, "Expected exactly 12 linker scripts"
    for spec in LINKER_SCRIPT_SPECS:
        ld_path = root / spec["path"]
        assert ld_path.is_file(), f"Missing linker script: {spec['path']}"
        raw = ld_path.read_text(encoding="utf-8")
        cleaned = _strip_c_comments(raw)

        for sym in SIZE_SYMBOLS:
            bare = re.search(rf"^\s*{re.escape(sym)}\s*=", cleaned, re.M)
            assert bare is None, f"{spec['path']}: bare assignment for {sym} (must use PROVIDE({sym} = ...))"

        for sym, expected_bytes in spec["defaults"].items():
            m = re.search(rf"PROVIDE\s*\(\s*{re.escape(sym)}\s*=\s*([^)\s;]+)\s*\)\s*;", cleaned)
            assert m is not None, f"{spec['path']}: missing PROVIDE({sym} = ...);"
            got = _parse_size_literal(m.group(1))
            assert got == expected_bytes, (
                f"{spec['path']}: {sym} default mismatch: got {got}, expected {expected_bytes}"
            )

        assert "__HEAP_SIZE" in spec["defaults"], (
            f"{spec['path']}: spec must verify PROVIDE(__HEAP_SIZE = ...)"
        )

        # Unwind retention: never discard .eh_frame* and always emit unwind tables + terminator.
        discard_m = re.search(r"/DISCARD/\s*:\s*\{([^}]*)\}", cleaned, re.S)
        if discard_m is not None:
            assert ".eh_frame" not in discard_m.group(1), (
                f"{spec['path']}: /DISCARD/ must not discard .eh_frame*"
            )
        assert re.search(r"\.gcc_except_table\s*:\s*ALIGN\s*\(", cleaned), (
            f"{spec['path']}: missing .gcc_except_table section"
        )
        eh_hdr_m = re.search(r"\.eh_frame_hdr\s*:\s*ALIGN\s*\([^)]*\)\s*\{([^}]*)\}", cleaned, re.S)
        assert eh_hdr_m is not None, f"{spec['path']}: missing .eh_frame_hdr section"
        for sym in ("__eh_frame_hdr_start", "__eh_frame_hdr_end"):
            assert sym in eh_hdr_m.group(1), f"{spec['path']}: .eh_frame_hdr missing {sym}"

        eh_m = re.search(r"\.eh_frame\s*:\s*ALIGN\s*\([^)]*\)\s*\{([^}]*)\}", cleaned, re.S)
        assert eh_m is not None, f"{spec['path']}: missing .eh_frame section"
        for sym in ("__eh_frame_start", "__eh_frame_end"):
            assert sym in eh_m.group(1), f"{spec['path']}: .eh_frame missing {sym}"
        assert re.search(r"LONG\s*\(\s*0\s*\)\s*;", eh_m.group(1)), (
            f"{spec['path']}: .eh_frame missing trailing LONG(0); terminator"
        )

        # Constructor and destructor arrays.
        init_m = re.search(r"\.init_array\s*:\s*ALIGN\s*\([^)]*\)\s*\{([^}]*)\}", cleaned, re.S)
        assert init_m is not None, f"{spec['path']}: missing .init_array section"
        for sym in ("__init_array_start", "__init_array_end"):
            assert sym in init_m.group(1), f"{spec['path']}: .init_array missing {sym}"

        fini_m = re.search(r"\.fini_array\s*:\s*ALIGN\s*\([^)]*\)\s*\{([^}]*)\}", cleaned, re.S)
        assert fini_m is not None, f"{spec['path']}: missing .fini_array section"
        for sym in ("__fini_array_start", "__fini_array_end"):
            assert sym in fini_m.group(1), f"{spec['path']}: .fini_array missing {sym}"

        # Uninitialized persistent .noinit (NOLOAD) section (for TASKING #pragma noclear & boot status).
        noinit_m = re.search(
            r"\.noinit\s*\(\s*NOLOAD\s*\)\s*:\s*ALIGN\s*\([^)]*\)\s*\{([^}]*)\}\s*>\s*([A-Za-z0-9_]+)",
            cleaned,
            re.S,
        )
        assert noinit_m is not None, f"{spec['path']}: missing .noinit (NOLOAD) section"
        assert "*(.noinit .noinit.*)" in noinit_m.group(1), (
            f"{spec['path']}: .noinit must collect *(.noinit .noinit.*)"
        )

        # Heap section (NOLOAD) exporting __HEAP_BEGIN / __HEAP_END.
        heap_m = re.search(
            r"\.heap\s*\(\s*NOLOAD\s*\)\s*:\s*ALIGN\s*\([^)]*\)\s*\{([^}]*)\}", cleaned, re.S
        )
        assert heap_m is not None, f"{spec['path']}: missing .heap (NOLOAD) section"
        for sym in ("__HEAP_BEGIN", "__HEAP_END", "__HEAP_SIZE"):
            assert sym in heap_m.group(1), f"{spec['path']}: .heap missing {sym}"

        # Flash/QEMU/default scripts must mark coverage RAM buffers (NOLOAD).
        if not spec["ram_only"]:
            for cov_sec in ("__llvm_prf_cnts", "__llvm_prf_bits"):
                assert re.search(rf"\b{cov_sec}\s*\(\s*NOLOAD\s*\)\s*:", cleaned), (
                    f"{spec['path']}: {cov_sec} must be marked (NOLOAD)"
                )

        if spec.get("has_ccrh_aliases"):
            for alias in RH850_CCRH_ALIASES:
                assert alias in cleaned, f"{spec['path']}: missing CC-RH alias {alias}"

        if spec["ram_only"]:
            for forbidden in ("PFLASH", "CFLASH", "0x80000000", "0x00000000"):
                assert forbidden not in cleaned, (
                    f"{spec['path']}: RAM-only linker script must not reference {forbidden}"
                )

        if spec["arch"] == "tricore":
            if spec.get("has_clear_table"):
                assert "__clear_table" in cleaned, f"{spec['path']}: missing __clear_table"
                clear_secs = [".bss", ".sbss", ".sbss3", ".sbss4"]
                if not spec["ram_only"]:
                    clear_secs.extend(["__llvm_prf_cnts", "__llvm_prf_bits"])
                for sec_name in clear_secs:
                    assert f"ADDR({sec_name})" in cleaned and f"SIZEOF({sec_name})" in cleaned, (
                        f"{spec['path']}: __clear_table missing {sec_name}"
                    )
                assert "ADDR(.mailbox)" not in cleaned, (
                    f"{spec['path']}: __clear_table must not clear .mailbox"
                )
                assert "ADDR(.noinit)" not in cleaned, (
                    f"{spec['path']}: __clear_table must not clear .noinit"
                )
            if spec.get("has_copy_table"):
                assert "__copy_table" in cleaned, f"{spec['path']}: missing __copy_table"
                for sec_name in (".data", ".sdata", ".sdata3", ".sdata4"):
                    assert f"LOADADDR({sec_name})" in cleaned and f"SIZEOF({sec_name})" in cleaned, (
                        f"{spec['path']}: __copy_table missing {sec_name}"
                    )
            elif spec["ram_only"]:
                copy_m = re.search(
                    r"\.copy_sec\s*:\s*ALIGN\s*\([^)]*\)\s*\{([^}]*)\}\s*>\s*[A-Za-z0-9_]+",
                    cleaned,
                    re.S,
                )
                assert copy_m is not None, (
                    f"{spec['path']}: RAM-HIL linker script missing .copy_sec section"
                )
                copy_body = copy_m.group(1)
                assert "__copy_table" in copy_body, (
                    f"{spec['path']}: .copy_sec missing __copy_table"
                )
                assert re.search(
                    r"LONG\s*\(\s*-1\s*\)\s*;\s*LONG\s*\(\s*-1\s*\)\s*;\s*LONG\s*\(\s*-1\s*\)\s*;",
                    copy_body,
                ), f"{spec['path']}: RAM-HIL __copy_table must emit LONG(-1); LONG(-1); LONG(-1); terminator"
                assert "LOADADDR(" not in copy_body, (
                    f"{spec['path']}: RAM-HIL __copy_table must not copy from flash"
                )
            if spec.get("has_pspr_code"):
                assert ".pspr_code" in cleaned, f"{spec['path']}: missing .pspr_code section"
                assert "__PSPR_BEGIN" in cleaned and "__PSPR_END" in cleaned, (
                    f"{spec['path']}: missing __PSPR_BEGIN/__PSPR_END"
                )
            if spec.get("is_illd"):
                assert "LOADADDR(__llvm_prf_data)" in cleaned, (
                    f"{spec['path']}: __copy_table missing __llvm_prf_data"
                )
                assert "ADDR(__llvm_prf_cnts)" in cleaned and "ADDR(__llvm_prf_bits)" in cleaned, (
                    f"{spec['path']}: __clear_table missing __llvm_prf_cnts/__llvm_prf_bits"
                )
                trap_pos = cleaned.find(".traptab_tc0")
                int_pos = cleaned.find(".inttab_tc0")
                assert 0 <= trap_pos < int_pos, (
                    f"{spec['path']}: .traptab_tc0 must precede .inttab_tc0"
                )
            if spec.get("multicore_flash") or spec["path"] in (
                "bsp/tricore-tc3xx/memory.x",
                "bsp/tricore-tc4xx/memory.x",
            ):
                if spec["path"] in (
                    "bsp/tricore-tc3xx/memory.x",
                    "bsp/tricore-tc4xx/memory.x",
                ):
                    start_m = re.search(
                        r"\.text\._start\s+ORIGIN\s*\(\s*PFLASH0?0\s*\)\s*:\s*ALIGN\s*\(\s*4\s*\)\s*\{([^}]*)\}",
                        cleaned,
                        re.S,
                    )
                    assert start_m is not None, (
                        f"{spec['path']}: missing .text._start ORIGIN(PFLASH...) section"
                    )
                    assert "KEEP(*(.text._start))" in start_m.group(1), (
                        f"{spec['path']}: .text._start must KEEP(*(.text._start))"
                    )
                    start_pos = start_m.start()
                    trap_pos = cleaned.find(".traptab_tc0")
                    int_pos = cleaned.find(".inttab_tc0")
                    assert 0 <= start_pos < trap_pos < int_pos, (
                        f"{spec['path']}: .text._start must precede .traptab_tc0 and .inttab_tc0"
                    )
                    if "tc4xx" in spec["path"]:
                        hv_pos = cleaned.find(".hvtab_tc0")
                        assert int_pos < hv_pos, (
                            f"{spec['path']}: .inttab_tc0 must precede .hvtab_tc0"
                        )
                for region in (
                    "UCB_BMHD0_ORIG",
                    "DSPR1",
                    "DSPR5",
                    "PSPR1",
                    "PSPR5",
                    "DLMU0",
                    "DLMU5",
                ):
                    assert region in cleaned, f"{spec['path']}: missing multi-core/UCB region {region}"
                assert "> UCB_BMHD0_ORIG" in cleaned, (
                    f"{spec['path']}: .bmhd_0 must be placed in UCB_BMHD0_ORIG"
                )
                for core in range(1, 6):
                    assert f".traptab_tc{core}" in cleaned, (
                        f"{spec['path']}: missing per-core .traptab_tc{core} section"
                    )
                    assert f".inttab_tc{core}" in cleaned, (
                        f"{spec['path']}: missing per-core .inttab_tc{core} section"
                    )
                    assert f"PROVIDE(__TRAPTAB_CPU{core}" in cleaned, (
                        f"{spec['path']}: missing fallback PROVIDE(__TRAPTAB_CPU{core} ...)"
                    )
                    assert f"PROVIDE(__INTTAB_CPU{core}" in cleaned, (
                        f"{spec['path']}: missing fallback PROVIDE(__INTTAB_CPU{core} ...)"
                    )
                    if "tc4xx" in spec["path"]:
                        assert f".hvtab_tc{core}" in cleaned, (
                            f"{spec['path']}: missing per-core .hvtab_tc{core} section"
                        )
                        assert f"PROVIDE(__HVTAB_CPU{core}" in cleaned, (
                            f"{spec['path']}: missing fallback PROVIDE(__HVTAB_CPU{core} ...)"
                        )
            if spec["path"] == "bsp/tricore-tc3xx/qemu-testboard.x":
                for sym in (
                    ".traptab_tc0",
                    ".inttab_tc0",
                    "__TRAPTAB_CPU0",
                    "__INTTAB_CPU0",
                    "__ISTACK0",
                    "__init_array_start",
                    "__init_array_end",
                ):
                    assert sym in cleaned, f"{spec['path']}: missing required QEMU vector/init symbol {sym}"
            if spec["path"] in ("bsp/tricore-tc4xx/ram-hil.x", "bsp/tricore-tc4xx/ram-hil-std.x"):
                for sym in (
                    ".traptab_tc0",
                    ".inttab_tc0",
                    ".hvtab_tc0",
                    "__TRAPTAB_CPU0",
                    "__INTTAB_CPU0",
                    "__HVTAB_CPU0",
                    "__ISTACK0",
                    "__init_array_start",
                    "__init_array_end",
                ):
                    assert sym in cleaned, f"{spec['path']}: missing required RAM-HIL vector/init symbol {sym}"
            for sym in (
                "_SMALL_DATA_",
                "_SMALL_DATA2_",
                "_SMALL_DATA3_",
                "_SMALL_DATA4_",
                "__SBSS_BEGIN",
                "__SBSS_END",
                "__SBSS3_BEGIN",
                "__SBSS3_END",
                "__SBSS4_BEGIN",
                "__SBSS4_END",
            ):
                assert sym in cleaned, f"{spec['path']}: missing required symbol {sym}"
        elif spec["arch"] == "rh850":
            assert re.search(r"\.eiint_table\s*:\s*ALIGN\s*\(\s*512\s*\)", cleaned), (
                f"{spec['path']}: missing 512-byte-aligned .eiint_table section"
            )
            assert "__EIINT_TABLE" in cleaned, (
                f"{spec['path']}: missing __EIINT_TABLE base symbol"
            )
            if spec["ram_only"]:
                assert re.search(
                    r"PROVIDE\s*\(\s*__tp\s*=\s*ORIGIN\s*\(\s*CLUSTER_RAM\s*\)\s*\)\s*;",
                    cleaned,
                ), f"{spec['path']}: missing PROVIDE(__tp = ORIGIN(CLUSTER_RAM));"
                assert re.search(
                    r"PROVIDE\s*\(\s*__ep\s*=\s*ORIGIN\s*\(\s*LOCAL_RAM\s*\)\s*\)\s*;",
                    cleaned,
                ), f"{spec['path']}: missing PROVIDE(__ep = ORIGIN(LOCAL_RAM));"
                assert re.search(
                    r"\.shared_data\s*:\s*ALIGN\s*\(\s*4\s*\)\s*\{[^}]*"
                    r"__SHARED_DATA_BEGIN\s*=\s*\.;[^}]*\*\(\.shared_data\s+\.shared_data\.\*\)[^}]*"
                    r"__SHARED_DATA_END\s*=\s*\.;[^}]*\}\s*>\s*CLUSTER_RAM\b(?!\s+AT\s*>)",
                    cleaned,
                    re.S,
                ), f"{spec['path']}: missing RAM-resident .shared_data section mapped to CLUSTER_RAM"
                assert re.search(
                    r"__SHARED_DATA_LMA\s*=\s*LOADADDR\s*\(\s*\.shared_data\s*\)\s*;",
                    cleaned,
                ), f"{spec['path']}: missing __SHARED_DATA_LMA = LOADADDR(.shared_data);"
                assert re.search(
                    r"^\s*__LRAM_BEGIN\s*=\s*__BSS_BEGIN\s*;",
                    cleaned,
                    re.M,
                ), (
                    f"{spec['path']}: RAM-HIL __LRAM_BEGIN must start at __BSS_BEGIN "
                    "to preserve .hil_mailbox and .data during rh850_crt0.s ECC zeroing"
                )
            assert re.search(
                r"\.shared_data\s*:\s*ALIGN\s*\(\s*4\s*\)\s*\{[^}]*"
                r"__SHARED_DATA_BEGIN\s*=\s*\.;[^}]*\*\(\.shared_data\s+\.shared_data\.\*\)[^}]*"
                r"__SHARED_DATA_END\s*=\s*\.;[^}]*\}\s*>\s*CLUSTER_RAM\b"
                r"(?:\s+AT\s*>\s*CFLASH\b)?\s*"
                r"__SHARED_DATA_LMA\s*=\s*LOADADDR\s*\(\s*\.shared_data\s*\)\s*;",
                cleaned,
                re.S,
            ), f"{spec['path']}: missing .shared_data section mapped to CLUSTER_RAM"
            assert re.search(
                r"\.shared_bss\s*\(\s*NOLOAD\s*\)\s*:\s*ALIGN\s*\(\s*4\s*\)\s*\{[^}]*"
                r"__SHARED_BSS_BEGIN\s*=\s*\.;[^}]*\*\(\.shared_bss\s+\.shared_bss\.\*\)[^}]*"
                r"__SHARED_BSS_END\s*=\s*\.;[^}]*\}\s*>\s*CLUSTER_RAM\b",
                cleaned,
                re.S,
            ), f"{spec['path']}: missing .shared_bss (NOLOAD) section mapped to CLUSTER_RAM"
            assert noinit_m.group(2) == "CLUSTER_RAM", (
                f"{spec['path']}: RH850 .noinit must be placed in CLUSTER_RAM, not {noinit_m.group(2)}"
            )
            shared_noinit_m = re.search(
                r"\.shared_noinit\s*\(\s*NOLOAD\s*\)\s*:\s*ALIGN\s*\([^)]*\)\s*\{([^}]*)\}\s*>\s*([A-Za-z0-9_]+)",
                cleaned,
                re.S,
            )
            assert shared_noinit_m is not None, (
                f"{spec['path']}: missing .shared_noinit (NOLOAD) section"
            )
            assert "*(.shared_noinit .shared_noinit.*)" in shared_noinit_m.group(1), (
                f"{spec['path']}: .shared_noinit must collect *(.shared_noinit .shared_noinit.*)"
            )
            assert shared_noinit_m.group(2) == "CLUSTER_RAM", (
                f"{spec['path']}: RH850 .shared_noinit must be placed in CLUSTER_RAM, not {shared_noinit_m.group(2)}"
            )
            assert re.search(
                r"^\s*__CRAM_NOINIT_BEGIN\s*=\s*__NOINIT_BEGIN\s*;",
                cleaned,
                re.M,
            ), f"{spec['path']}: missing __CRAM_NOINIT_BEGIN = __NOINIT_BEGIN;"
            assert re.search(
                r"^\s*__CRAM_NOINIT_END\s*=\s*__AUTOSAR_NOINIT_ASIL_D_END\s*;",
                cleaned,
                re.M,
            ), f"{spec['path']}: missing __CRAM_NOINIT_END = __AUTOSAR_NOINIT_ASIL_D_END;"
            shared_bss_m = re.search(
                r"\.shared_bss\s*\(\s*NOLOAD\s*\)\s*:\s*ALIGN\s*\([^)]*\)\s*\{([^}]*)\}",
                cleaned,
                re.S,
            )
            if shared_bss_m is not None:
                assert ".noinit" not in shared_bss_m.group(1), (
                    f"{spec['path']}: .shared_bss must not include .noinit"
                )
                assert ".shared_noinit" not in shared_bss_m.group(1), (
                    f"{spec['path']}: .shared_bss must not include .shared_noinit"
                )

    # 2. Verify shared TriCore startup include and all 5 TriCore startup assemblies.
    tc_inc = root / "bsp/common/tricore_startup.inc"
    assert tc_inc.is_file(), "Missing bsp/common/tricore_startup.inc"
    tc_inc_txt = tc_inc.read_text(encoding="utf-8")
    for required in (
        ".macro tricore_init_core_regs",
        ".macro tricore_init_csa",
        ".macro tricore_run_copy_table",
        ".macro tricore_run_clear_table",
        "disable",
        "hi:__STACK_BEGIN",
        "mov.a a10, d1",
        "hi:_SMALL_DATA_",
        "mov.a a0, d1",
        "hi:_SMALL_DATA2_",
        "mov.a a1, d1",
        "hi:_SMALL_DATA3_",
        "mov.a a8, d1",
        "hi:_SMALL_DATA4_",
        "mov.a a9, d1",
        "hi:__CSA_BEGIN",
        "hi:__CSA_END",
        "mtcr 0xFE00",
        "mtcr 0xFE38",
        "mtcr 0xFE3C",
        "hi:__copy_table",
        "hi:__clear_table",
        "isync",
    ):
        assert required in tc_inc_txt, f"bsp/common/tricore_startup.inc missing: {required}"

    for rel_path, _cpu, needs_copy, entry_sym, has_debug_halt in TRICORE_STARTUPS:
        src = (root / rel_path).read_text(encoding="utf-8")
        assert '.include "bsp/common/tricore_startup.inc"' in src, (
            f"{rel_path}: must include bsp/common/tricore_startup.inc"
        )
        assert "tricore_init_core_regs" in src, f"{rel_path}: missing tricore_init_core_regs"
        assert "tricore_init_csa" in src, f"{rel_path}: missing tricore_init_csa"
        assert "tricore_run_clear_table" in src, f"{rel_path}: missing tricore_run_clear_table"
        if needs_copy:
            assert "tricore_run_copy_table" in src, f"{rel_path}: missing tricore_run_copy_table"
        else:
            assert "tricore_run_copy_table" not in src, (
                f"{rel_path}: RAM-HIL startup must not invoke tricore_run_copy_table"
            )
        assert f"call {entry_sym}" in src, f"{rel_path}: missing call {entry_sym}"
        if rel_path in ("bsp/tricore-tc3xx/start.s", "bsp/tricore-tc4xx/start.s"):
            assert '.include "bsp/common/tricore_traptab.inc"' in src, (
                f"{rel_path}: must include bsp/common/tricore_traptab.inc"
            )
            assert '.include "bsp/common/tricore_inttab.inc"' in src, (
                f"{rel_path}: must include bsp/common/tricore_inttab.inc"
            )
            for req in (
                "mfcr d15, 0xFE1C",
                "tricore_set_isp",
                "tricore_run_init_array",
                "call _rustauto_watchdog_init",
                "call _rustauto_secondary_watchdog_init",
                "tricore_early_safety_bringup",
                "call _rustauto_clock_init",
                "call _rustauto_release_secondary_cores",
                ".weak _rustauto_watchdog_init",
                ".weak _rustauto_secondary_watchdog_init",
                ".weak _rustauto_sram_ecc_init",
                ".weak _rustauto_mbist_init",
                ".weak _rustauto_cache_init",
                ".weak _rustauto_safety_bringup_failed",
                ".weak _rustauto_clock_init",
                ".weak _rustauto_clock_init_failed",
                ".weak _rustauto_release_secondary_cores",
                ".weak rust_main_core1",
                ".weak rust_main_core5",
            ):
                assert req in src, f"{rel_path}: missing multi-core Flash startup contract {req}"
            assert re.search(
                r"^_rustauto_clock_init_failed:\s*\n\s*j\s+_halt\b", src, re.M
            ), f"{rel_path}: _rustauto_clock_init_failed default weak stub must jump to _halt"
            assert re.search(
                r"^_rustauto_safety_bringup_failed:\s*\n\s*j\s+_halt\b", src, re.M
            ), f"{rel_path}: _rustauto_safety_bringup_failed default weak stub must jump to _halt"
            core0_block = src[src.index(".Lcore0:") : src.index(".Lcore1:")]
            assert (
                core0_block.index("call _rustauto_watchdog_init")
                < core0_block.index("tricore_early_safety_bringup")
                < core0_block.index("call _rustauto_clock_init")
                < core0_block.index("tricore_run_copy_table")
                < core0_block.index("tricore_run_clear_table")
                < core0_block.index("tricore_run_init_array")
                < core0_block.index("call _rustauto_release_secondary_cores")
                < core0_block.index("call rust_main")
            ), f"{rel_path}: .Lcore0 startup order violated"
            core_bounds = [
                (1, ".Lcore1:", ".Lcore2:"),
                (2, ".Lcore2:", ".Lcore3:"),
                (3, ".Lcore3:", ".Lcore4:"),
                (4, ".Lcore4:", ".Lcore5:"),
                (5, ".Lcore5:", "_halt:"),
            ]
            for core_idx, start_lbl, end_lbl in core_bounds:
                block = src[src.index(start_lbl) : src.index(end_lbl)]
                mov_pat = f"mov d4, {core_idx}"
                call_wdt = "call _rustauto_secondary_watchdog_init"
                call_main = f"call rust_main_core{core_idx}"
                assert mov_pat in block, (
                    f"{rel_path}: {start_lbl} must load core ID {core_idx} into d4"
                )
                assert call_wdt in block, (
                    f"{rel_path}: {start_lbl} must call _rustauto_secondary_watchdog_init"
                )
                assert block.index(mov_pat) < block.index(call_wdt) < block.index(call_main), (
                    f"{rel_path}: {start_lbl} must call _rustauto_secondary_watchdog_init "
                    f"with core ID {core_idx} before {call_main}"
                )
            for core in range(6):
                if "tc4xx" in rel_path:
                    assert (
                        f"tricore_init_vectors_tc4xx __TRAPTAB_CPU{core}, __INTTAB_CPU{core}, __HVTAB_CPU{core}"
                        in src
                    ), f"{rel_path}: missing per-core TC4xx vector init for CPU{core}"
                else:
                    assert (
                        f"tricore_init_vectors_tc3xx __TRAPTAB_CPU{core}, __INTTAB_CPU{core}"
                        in src
                    ), f"{rel_path}: missing per-core TC3xx vector init for CPU{core}"
            if "tc4xx" in rel_path:
                assert ".set TRICORE_TC18, 1" in src, (
                    f"{rel_path}: missing .set TRICORE_TC18, 1 before tricore_traptab.inc"
                )
                assert "tricore_init_vectors_tc4xx" in src, (
                    f"{rel_path}: missing TC4xx BHV vector setup"
                )
            else:
                assert "tricore_init_vectors_tc3xx" in src, (
                    f"{rel_path}: missing TC3xx BTV/BIV vector setup"
                )
        elif rel_path == "bsp/tricore-tc3xx/start_qemu.s":
            assert '.include "bsp/common/tricore_traptab.inc"' in src, (
                f"{rel_path}: must include bsp/common/tricore_traptab.inc"
            )
            for req in (
                "tricore_set_isp __ISTACK0",
                "tricore_init_vectors_tc3xx",
                "tricore_run_init_array",
            ):
                assert req in src, f"{rel_path}: missing TC3xx QEMU startup contract {req}"
            assert src.index("tricore_run_init_array") < src.index("call rust_main"), (
                f"{rel_path}: tricore_run_init_array must run before call rust_main"
            )
        elif rel_path == "bsp/tricore-tc4xx/start_ram.s":
            assert ".set TRICORE_TC18, 1" in src, (
                f"{rel_path}: missing .set TRICORE_TC18, 1 before tricore_traptab.inc"
            )
            assert '.include "bsp/common/tricore_traptab.inc"' in src, (
                f"{rel_path}: must include bsp/common/tricore_traptab.inc"
            )
            for req in (
                "tricore_set_isp __ISTACK0",
                "tricore_init_vectors_tc4xx",
                "tricore_run_init_array",
            ):
                assert req in src, f"{rel_path}: missing TC4xx RAM-HIL startup contract {req}"
            assert src.index("tricore_run_init_array") < src.index("call rust_main"), (
                f"{rel_path}: tricore_run_init_array must run before call rust_main"
            )
        else:
            assert '.include "bsp/common/tricore_traptab.inc"' not in src, (
                f"{rel_path}: standalone CRT0 startup must not include tricore_traptab.inc"
            )
            assert '.include "bsp/common/tricore_inttab.inc"' not in src, (
                f"{rel_path}: RAM-HIL/QEMU/CRT0 startup must not include tricore_inttab.inc"
            )
            if rel_path == "bsp/tricore-tc3xx/start_qemu.s":
                assert "tricore_run_init_array" in src, (
                    f"{rel_path}: missing tricore_run_init_array"
                )
                assert (
                    src.index("tricore_run_clear_table")
                    < src.index("tricore_run_init_array")
                    < src.index("call rust_main")
                ), (
                    f"{rel_path}: tricore_run_init_array must run after tricore_run_clear_table "
                    "and before rust_main"
                )
        if has_debug_halt:
            assert re.search(r"^_halt:\s*\n\s*debug\s*\n\s*j\s+_halt\b", src, re.M), (
                f"{rel_path}: _halt must execute debug before j _halt"
            )
        for forbidden in ("0xD000", "0x0040", "0x005E", "0x007E", "0x0060", "0x0080"):
            assert forbidden not in src, f"{rel_path}: hardcoded CSA constant {forbidden} found"

    # 2b. Verify shared TriCore weak trap vector table include (8-class .traptab_tc0 + TC1.8 .hvtab_tc0).
    tc_trap_inc = root / "bsp/common/tricore_traptab.inc"
    assert tc_trap_inc.is_file(), "Missing bsp/common/tricore_traptab.inc"
    tc_trap_txt = tc_trap_inc.read_text(encoding="utf-8")
    for req in (
        '.section .traptab_tc0,"ax",@progbits',
        '.section .hvtab_tc0,"ax",@progbits',
        ".p2align 8",
        ".p2align 5",
        ".ifdef TRICORE_TC18",
    ):
        assert req in tc_trap_txt, f"bsp/common/tricore_traptab.inc missing: {req}"
    for def_sym, halt_lbl in (
        ("_default_trap_handler", ".L_default_trap_halt"),
        ("_default_hv_trap_handler", ".L_default_hv_trap_halt"),
    ):
        assert re.search(rf"^\s*\.weak\s+{re.escape(def_sym)}\b", tc_trap_txt, re.M), (
            f"tricore_traptab.inc: {def_sym} must be .weak"
        )
        assert not re.search(rf"^\s*\.globl\s+{re.escape(def_sym)}\b", tc_trap_txt, re.M), (
            f"tricore_traptab.inc: {def_sym} must not be .globl"
        )
        body_m = re.search(
            rf"^{re.escape(def_sym)}:\s*\n(.*?)^{re.escape(halt_lbl)}:\s*\n\s*debug\s*\n\s*j\s+{re.escape(halt_lbl)}\b",
            tc_trap_txt,
            re.M | re.S,
        )
        assert body_m is not None, (
            f"tricore_traptab.inc: {def_sym} must capture diagnostic registers and emit debug before j {halt_lbl}"
        )
        body = body_m.group(1)
        for req_cap in (
            "hi:_rustauto_last_trap",
            "lo:_rustauto_last_trap",
            "st.w [a12]0, d14",
            "st.w [a12]4, d15",
            "mov.d d12, a11",
            "mfcr d12, 0xFE00",
            "mfcr d12, 0xFE04",
            "mfcr d12, 0x9010",
            "mfcr d12, 0x901C",
            "mfcr d12, 0x9018",
            "mfcr d12, 0x9200",
            "mfcr d12, 0x9210",
            "mfcr d12, 0xFE1C",
        ):
            assert req_cap in body, (
                f"tricore_traptab.inc: {def_sym} missing capture instruction `{req_cap}`"
            )
        assert not re.search(r"^\s*(?:svlcx|call)\b", body, re.M), (
            f"tricore_traptab.inc: {def_sym} must not allocate CSA frames (svlcx/call)"
        )
    assert re.search(r"^\s*\.weak\s+_rustauto_last_trap\b", tc_trap_txt, re.M), (
        "tricore_traptab.inc: missing .weak _rustauto_last_trap reservation"
    )
    assert ".space 44" in tc_trap_txt, (
        "tricore_traptab.inc: _rustauto_last_trap must reserve 44 bytes"
    )
    for handlers, default_target in (
        (TRICORE_TRAP_HANDLERS, "_default_trap_handler"),
        (TRICORE_HV_TRAP_HANDLERS, "_default_hv_trap_handler"),
    ):
        for idx, handler in enumerate(handlers):
            assert re.search(rf"^\s*\.weak\s+{re.escape(handler)}\b", tc_trap_txt, re.M), (
                f"tricore_traptab.inc: missing .weak {handler}"
            )
            assert not re.search(rf"^\s*\.globl\s+{re.escape(handler)}\b", tc_trap_txt, re.M), (
                f"tricore_traptab.inc: {handler} must not be .globl"
            )
            assert re.search(rf"^\s*j\s+{re.escape(handler)}\b", tc_trap_txt, re.M), (
                f"tricore_traptab.inc: missing vector slot j {handler}"
            )
            assert re.search(rf"^{re.escape(handler)}:\s*$", tc_trap_txt, re.M), (
                f"tricore_traptab.inc: missing default label {handler}:"
            )
            stub_pat = (
                rf"^{re.escape(handler)}:\s*\n"
                rf"\s*mov\s+d14,\s*{idx}\s*\n"
                rf"\s*j\s+{re.escape(default_target)}\b"
            )
            assert re.search(stub_pat, tc_trap_txt, re.M), (
                f"tricore_traptab.inc: {handler} must load class {idx} into d14 "
                f"and jump directly to {default_target}"
            )

    # 2b-ii. Verify shared TriCore default weak interrupt vector table include (.inttab_tc0).
    tc_int_inc = root / "bsp/common/tricore_inttab.inc"
    assert tc_int_inc.is_file(), "Missing bsp/common/tricore_inttab.inc"
    tc_int_txt = tc_int_inc.read_text(encoding="utf-8")
    for req in (
        '.section .inttab_tc0,"ax",@progbits',
        ".p2align 13",
        ".p2align 5",
        ".weak _default_int_handler",
        "_tricore_int_tc0_prio",
    ):
        assert req in tc_int_txt, f"bsp/common/tricore_inttab.inc missing: {req}"
    assert not re.search(r"^\s*\.globl\s+_default_int_handler\b", tc_int_txt, re.M), (
        "tricore_inttab.inc: _default_int_handler must not be .globl"
    )
    assert re.search(
        r"^_default_int_handler:\s*\n\s*debug\s*\n\s*j\s+_default_int_handler\b",
        tc_int_txt,
        re.M,
    ), "tricore_inttab.inc: _default_int_handler must emit debug before j _default_int_handler"

    # 2c. Verify TriCore debug scripts (TRACE32, VS Code launch.json, GDB .gdbinit).
    tc_debug_expectations = (
        ("bsp/tricore-tc3xx", ("_default_trap_handler",)),
        ("bsp/tricore-tc4xx", ("_default_trap_handler", "_default_hv_trap_handler")),
    )
    for bsp_dir, req_trap_syms in tc_debug_expectations:
        cmm_txt = (root / bsp_dir / "debug.cmm").read_text(encoding="utf-8")
        launch_cfg = json.loads((root / bsp_dir / "launch.json").read_text(encoding="utf-8"))
        setup_texts = [
            cmd.get("text", "")
            for cfg in launch_cfg.get("configurations", [])
            for cmd in cfg.get("setupCommands", [])
        ]
        gdb_txt = (root / bsp_dir / ".gdbinit").read_text(encoding="utf-8")
        for sym in req_trap_syms:
            assert f"Break.Set {sym} /Program" in cmm_txt, (
                f"{bsp_dir}/debug.cmm: missing automatic breakpoint for {sym}"
            )
            assert f"break {sym}" in setup_texts, (
                f"{bsp_dir}/launch.json: missing setupCommands breakpoint for {sym}"
            )
            assert re.search(rf"^\s*break\s+{re.escape(sym)}\b", gdb_txt, re.M), (
                f"{bsp_dir}/.gdbinit: missing automatic breakpoint for {sym}"
            )
        assert 'ELSE IF "&mode_lc"=="ram"' in cmm_txt, (
            f"{bsp_dir}/debug.cmm: must explicitly branch on ram mode"
        )
        assert "PRINT %ERROR" in cmm_txt and "ENDDO FALSE()" in cmm_txt, (
            f"{bsp_dir}/debug.cmm: must abort with an error on unrecognized mode"
        )
        assert "DIALOG.YESNO" in cmm_txt and "UCB" in cmm_txt, (
            f"{bsp_dir}/debug.cmm: must guard FLASH.ReProgram with a UCB confirmation prompt"
        )
        regs_match = re.search(
            r"^define\s+rustauto-regs\b(.*?)^end\b", gdb_txt, re.M | re.S
        )
        assert regs_match is not None, f"{bsp_dir}/.gdbinit: missing rustauto-regs helper"
        regs_body = regs_match.group(1)
        for reg in ("d14", "d15"):
            assert re.search(rf"\b{reg}\b", regs_body), (
                f"{bsp_dir}/.gdbinit: rustauto-regs missing {reg}"
            )
        rtt_match = re.search(
            r"^define\s+rustauto-rtt\s*$(.*?)^end\b", gdb_txt, re.M | re.S
        )
        assert rtt_match is not None, f"{bsp_dir}/.gdbinit: missing rustauto-rtt helper"
        assert "_SEGGER_RTT" in rtt_match.group(1), (
            f"{bsp_dir}/.gdbinit: rustauto-rtt missing _SEGGER_RTT"
        )

    # 2d. Verify RH850 debug scripts (TRACE32, VS Code launch.json, GDB .gdbinit).
    rh_bsp = root / "bsp/rh850-u2x"
    rh_cmm_txt = (rh_bsp / "debug.cmm").read_text(encoding="utf-8")
    assert "Break.Set _default_exception_handler /Program" in rh_cmm_txt, (
        "bsp/rh850-u2x/debug.cmm: missing automatic breakpoint for _default_exception_handler"
    )
    assert "sYmbol.EXIST(_rust_main)" in rh_cmm_txt and "Break.Set _rust_main /Program" in rh_cmm_txt, (
        "bsp/rh850-u2x/debug.cmm: missing RH850_CCRH _rust_main entry breakpoint fallback"
    )
    assert 'ELSE IF "&mode_lc"=="ram"' in rh_cmm_txt, (
        "bsp/rh850-u2x/debug.cmm: must explicitly branch on ram mode"
    )
    assert "PRINT %ERROR" in rh_cmm_txt and "ENDDO FALSE()" in rh_cmm_txt, (
        "bsp/rh850-u2x/debug.cmm: must abort with an error on unrecognized mode"
    )
    assert "DIALOG.YESNO" in rh_cmm_txt and "Code Flash" in rh_cmm_txt, (
        "bsp/rh850-u2x/debug.cmm: must guard FLASH.ReProgram with a Code Flash confirmation prompt"
    )
    rh_launch_cfg = json.loads((rh_bsp / "launch.json").read_text(encoding="utf-8"))
    rh_setup_texts = [
        cmd.get("text", "")
        for cfg in rh_launch_cfg.get("configurations", [])
        for cmd in cfg.get("setupCommands", [])
    ]
    assert "break _default_exception_handler" in rh_setup_texts, (
        "bsp/rh850-u2x/launch.json: missing setupCommands breakpoint for _default_exception_handler"
    )
    rh_gdb_txt = (rh_bsp / ".gdbinit").read_text(encoding="utf-8")
    assert re.search(r"^\s*break\s+_default_exception_handler\b", rh_gdb_txt, re.M), (
        "bsp/rh850-u2x/.gdbinit: missing automatic breakpoint for _default_exception_handler"
    )
    rh_regs_match = re.search(
        r"^define\s+rustauto-regs\b(.*?)^end\b", rh_gdb_txt, re.M | re.S
    )
    assert rh_regs_match is not None, "bsp/rh850-u2x/.gdbinit: missing rustauto-regs helper"
    rh_regs_body = rh_regs_match.group(1)
    for reg in ("r10", "eiic", "feic", "eipc", "fepc"):
        assert re.search(rf"\b{reg}\b", rh_regs_body), (
            f"bsp/rh850-u2x/.gdbinit: rustauto-regs missing {reg}"
        )
    rh_rtt_match = re.search(
        r"^define\s+rustauto-rtt\s*$(.*?)^end\b", rh_gdb_txt, re.M | re.S
    )
    assert rh_rtt_match is not None and "_SEGGER_RTT" in rh_rtt_match.group(1), (
        "bsp/rh850-u2x/.gdbinit: missing rustauto-rtt helper"
    )

    # 3. Verify shared RH850 32-slot vector table include and all 3 RH850 startup assemblies.
    rh_inc = root / "bsp/common/rh850_vectors.inc"
    assert rh_inc.is_file(), "Missing bsp/common/rh850_vectors.inc"
    rh_inc_txt = rh_inc.read_text(encoding="utf-8")
    assert re.search(r"jr\s+_start\s*/\*\s*0x000\s+RESET\s*\*/", rh_inc_txt), (
        "rh850_vectors.inc: missing 0x000 RESET slot"
    )
    assert re.search(r"jr\s+_hvtrap_handler\s*/\*\s*0x020\s+HVTRAP\s*\*/", rh_inc_txt), (
        "rh850_vectors.inc: offset 0x020 must be labeled HVTRAP and branch to _hvtrap_handler"
    )
    assert not re.search(r"0x020\s+R\.F\.U\.", rh_inc_txt), (
        "rh850_vectors.inc: offset 0x020 must not be labeled R.F.U."
    )
    assert re.search(r"^\s*\.weak\s+_default_exception_handler\b", rh_inc_txt, re.M), (
        "rh850_vectors.inc: _default_exception_handler must be .weak"
    )
    assert not re.search(r"^\s*\.globl\s+_default_exception_handler\b", rh_inc_txt, re.M), (
        "rh850_vectors.inc: _default_exception_handler must not be .globl"
    )
    assert len(RH850_NON_RESET_HANDLERS) == 31
    for slot_idx, handler in enumerate(RH850_NON_RESET_HANDLERS, start=1):
        assert re.search(rf"^\s*\.weak\s+{re.escape(handler)}\b", rh_inc_txt, re.M), (
            f"rh850_vectors.inc: missing .weak {handler}"
        )
        assert not re.search(rf"^\s*\.globl\s+{re.escape(handler)}\b", rh_inc_txt, re.M), (
            f"rh850_vectors.inc: {handler} must not be .globl"
        )
        assert re.search(rf"^\s*jr\s+{re.escape(handler)}\b", rh_inc_txt, re.M), (
            f"rh850_vectors.inc: missing vector slot jr {handler}"
        )
        assert re.search(rf"^{re.escape(handler)}:\s*$", rh_inc_txt, re.M), (
            f"rh850_vectors.inc: missing default label {handler}:"
        )
        stub_pat = (
            rf"^{re.escape(handler)}:\s*\n"
            rf"\s*mov\s+{slot_idx},\s*r10\s*\n"
            rf"\s*jr\s+_default_exception_handler\b"
        )
        assert re.search(stub_pat, rh_inc_txt, re.M), (
            f"rh850_vectors.inc: {handler} must load slot ID {slot_idx} into r10 "
            "and branch to _default_exception_handler"
        )
    for req in (
        '.section .eiint_table,"a",@progbits',
        ".p2align 9",
        ".weak _default_eiint_handler",
        "_eiint_ch\\ch\\()_handler",
    ):
        assert req in rh_inc_txt, f"bsp/common/rh850_vectors.inc missing: {req}"
    rh_def_m = re.search(
        r"^_default_exception_handler:\s*\n(.*?)^\.L_default_exception_halt:\s*\n\s*halt\s*\n\s*jr\s+\.L_default_exception_halt\b",
        rh_inc_txt,
        re.M | re.S,
    )
    assert rh_def_m is not None, (
        "rh850_vectors.inc: _default_exception_handler must capture diagnostic registers and keep a safe halt loop"
    )
    rh_def_body = rh_def_m.group(1)
    for req_cap in (
        "_rustauto_last_exception",
        "st.w r10, 0[r11]",
        "stsr 14, r12, 0",
        "stsr 13, r12, 0",
        "stsr 2, r12, 0",
        "stsr 0, r12, 0",
        "stsr 5, r12, 0",
        "stsr 6, r12, 2",
        "stsr 8, r12, 2",
        "stsr 0, r12, 2",
    ):
        assert req_cap in rh_def_body, (
            f"rh850_vectors.inc: _default_exception_handler missing capture instruction `{req_cap}`"
        )
    assert re.search(r"^\s*\.weak\s+_rustauto_last_exception\b", rh_inc_txt, re.M), (
        "rh850_vectors.inc: missing .weak _rustauto_last_exception reservation"
    )
    assert ".space 36" in rh_inc_txt, (
        "rh850_vectors.inc: _rustauto_last_exception must reserve 36 bytes"
    )

    # 3b. Verify shared RH850 startup include and all 3 RH850 startup assemblies.
    rh_startup_inc = root / "bsp/common/rh850_startup.inc"
    assert rh_startup_inc.is_file(), "Missing bsp/common/rh850_startup.inc"
    rh_startup_txt = rh_startup_inc.read_text(encoding="utf-8")
    assert "mov __EIINT_TABLE, r6" in rh_startup_txt, (
        "bsp/common/rh850_startup.inc must load __EIINT_TABLE into r6 for INTBP"
    )
    assert "ldsr r6, 4, 1" in rh_startup_txt, (
        "bsp/common/rh850_startup.inc must write r6 to INTBP (SR4, 1)"
    )
    assert "ldsr r0, 4, 1" not in rh_startup_txt, (
        "bsp/common/rh850_startup.inc must not zero INTBP (SR4, 1)"
    )
    for required in (
        ".macro rh850_init_lockstep_regs",
        ".macro rh850_zero_local_ram_ecc",
        ".macro rh850_zero_range",
        ".macro rh850_zero_cluster_ram_ecc",
        ".macro rh850_zero_cluster1_ram_ecc",
        ".macro rh850_init_base_regs",
        ".macro rh850_copy_data",
        ".macro rh850_copy_autosar_data",
        ".macro rh850_zero_autosar_bss",
        ".macro rh850_init_shared_ram",
        ".macro rh850_run_init_array",
        "mov r0, r1",
        "mov r0, r31",
        "ldsr r0, 18, 2",
        "__LRAM_BEGIN",
        "__LRAM_END",
        "mov __STACK_BEGIN, r3",
        "mov __gp, r4",
        "mov __tp, r5",
        "mov __ep, r30",
        "__DATA_LMA",
        "__DATA_BEGIN",
        "__DATA_END",
        "__SHARED_DATA_LMA",
        "__SHARED_DATA_BEGIN",
        "__SHARED_DATA_END",
        "__SHARED_BSS_BEGIN",
        "__SHARED_BSS_END",
        "__AUTOSAR_DATA_QM_LMA",
        "__AUTOSAR_DATA_ASIL_D_LMA",
        "__AUTOSAR_BSS_QM_BEGIN",
        "__AUTOSAR_BSS_ASIL_D_END",
        "__init_array_start",
        "__init_array_end",
        "jarl [r6], r31",
    ):
        assert required in rh_startup_txt, f"bsp/common/rh850_startup.inc missing: {required}"

    shared_macro_m = re.search(
        r"^\.macro\s+rh850_init_shared_ram\b(.*?)^\.endm\b",
        rh_startup_txt,
        re.M | re.S,
    )
    assert shared_macro_m is not None, "bsp/common/rh850_startup.inc: missing rh850_init_shared_ram macro"
    shared_macro = shared_macro_m.group(1)
    assert "rh850_copy_autosar_data" in shared_macro, (
        "bsp/common/rh850_startup.inc: rh850_init_shared_ram must invoke rh850_copy_autosar_data"
    )
    assert "rh850_zero_autosar_bss" in shared_macro, (
        "bsp/common/rh850_startup.inc: rh850_init_shared_ram must invoke rh850_zero_autosar_bss"
    )

    # Verify Cluster RAM ECC zeroing gates on RESF (0xFF980800) with explicit retention-safe allowlist
    # (only SWRESF/WDTA0RF bits 0..1; any other bit such as PORF/LVD/DeepSTOP fails safe to full ECC zeroing).
    cram_macro_m = re.search(
        r"^\.macro\s+rh850_zero_cluster_ram_ecc\b(.*?)^\.endm\b",
        rh_startup_txt,
        re.M | re.S,
    )
    assert cram_macro_m is not None, "bsp/common/rh850_startup.inc: missing rh850_zero_cluster_ram_ecc macro"
    cram_macro = cram_macro_m.group(1)
    for req in (
        "RESFC.PORFC",
        "mov 0xFF980800, r6",
        "ld.w 0[r6], r6",
        "cmp 0, r6",
        "mov 0xFFFFFFFC, r7",
        "and r7, r6",
        "rh850_zero_range __CRAM_BEGIN, __CRAM_NOINIT_BEGIN",
        "rh850_zero_range __CRAM_NOINIT_END, __CRAM_END",
        "rh850_zero_range __CRAM_BEGIN, __CRAM_END",
        "syncm",
    ):
        assert req in cram_macro, (
            f"bsp/common/rh850_startup.inc: rh850_zero_cluster_ram_ecc missing `{req}`"
        )

    cram1_macro_m = re.search(
        r"^\.macro\s+rh850_zero_cluster1_ram_ecc\b(.*?)^\.endm\b",
        rh_startup_txt,
        re.M | re.S,
    )
    assert cram1_macro_m is not None, "bsp/common/rh850_startup.inc: missing rh850_zero_cluster1_ram_ecc macro"
    cram1_macro = cram1_macro_m.group(1)
    for req in (
        "mov 0xFF980800, r6",
        "ld.w 0[r6], r6",
        "cmp 0, r6",
        "mov 0xFFFFFFFC, r7",
        "and r7, r6",
        "rh850_zero_range __CRAM1_BEGIN, __CLUSTER1_NOINIT_BEGIN",
        "rh850_zero_range __CLUSTER1_NOINIT_END, __CRAM1_END",
        "rh850_zero_range __CRAM1_BEGIN, __CRAM1_END",
        "syncm",
    ):
        assert req in cram1_macro, (
            f"bsp/common/rh850_startup.inc: rh850_zero_cluster1_ram_ecc missing `{req}`"
        )

    for rel_path, _cpu, entry_sym, has_lram_ecc in RH850_STARTUPS:
        src = (root / rel_path).read_text(encoding="utf-8")
        assert '.include "bsp/common/rh850_vectors.inc"' in src, (
            f"{rel_path}: must include bsp/common/rh850_vectors.inc"
        )
        assert ".section .vectortable" not in src, f"{rel_path}: duplicated .vectortable section"
        assert ".globl _default_exception_handler" not in src, (
            f"{rel_path}: non-weak _default_exception_handler"
        )
        assert f"jarl {entry_sym}, r31" in src, f"{rel_path}: missing jarl {entry_sym}, r31"
        if has_lram_ecc:
            assert '.include "bsp/common/rh850_startup.inc"' in src, (
                f"{rel_path}: must include bsp/common/rh850_startup.inc"
            )
            for req_macro in (
                "rh850_init_lockstep_regs",
                "rh850_zero_local_ram_ecc",
                "rh850_init_base_regs",
                "rh850_copy_data",
                "rh850_init_shared_ram",
            ):
                assert req_macro in src, f"{rel_path}: missing shared startup macro {req_macro}"
        else:
            assert '.include "bsp/common/rh850_startup.inc"' in src, (
                f"{rel_path}: must include bsp/common/rh850_startup.inc"
            )
            assert "mov r0, r1" in src and "mov r0, r31" in src, (
                f"{rel_path}: lockstep-safe GPR initialization missing"
            )
            assert "__BSS_BEGIN" in src and "__BSS_END" in src, (
                f"{rel_path}: missing RAM-HIL .bss zeroing"
            )
            assert "__SHARED_BSS_BEGIN" in src and "__SHARED_BSS_END" in src, (
                f"{rel_path}: missing RAM-HIL .shared_bss zeroing"
            )
            assert "rh850_zero_autosar_bss" in src, (
                f"{rel_path}: missing RAM-HIL .autosar_bss_* zeroing via rh850_zero_autosar_bss"
            )
            assert "mov __EIINT_TABLE, r6" in src and "ldsr r6, 4, 1" in src, (
                f"{rel_path}: RAM-HIL startup must load __EIINT_TABLE into INTBP (SR4, 1)"
            )
            assert "ldsr r0, 4, 1" not in src, (
                f"{rel_path}: RAM-HIL startup must not zero INTBP (SR4, 1)"
            )
            assert "rh850_init_base_regs" in src, (
                f"{rel_path}: RAM-HIL startup must initialize all base regs via rh850_init_base_regs"
            )
            assert src.index("rh850_zero_autosar_bss") < src.index("rh850_init_base_regs"), (
                f"{rel_path}: rh850_zero_autosar_bss must run before rh850_init_base_regs"
            )
            assert "rh850_run_init_array" in src, (
                f"{rel_path}: RAM-HIL startup must invoke rh850_run_init_array"
            )
            assert src.index("rh850_init_base_regs") < src.index("rh850_run_init_array"), (
                f"{rel_path}: rh850_init_base_regs must run before rh850_run_init_array"
            )
            assert src.index("rh850_run_init_array") < src.index(f"jarl {entry_sym}, r31"), (
                f"{rel_path}: rh850_run_init_array must run before jarl {entry_sym}, r31"
            )
            assert re.search(
                r"\.ifdef\s+RH850_CCRH\s*\n\s*jarl\s+_rust_main,\s*r31\s*\n\.else\s*\n\s*jarl\s+rust_main,\s*r31\s*\n\.endif",
                src,
            ), f"{rel_path}: missing .ifdef RH850_CCRH branch for _rust_main vs rust_main"
            assert re.search(
                r"\.globl\s+_halt\s*\n\.ifdef\s+RH850_CCRH\s*\n\s*\.globl\s+__halt\s*\n__halt:\s*\n\.endif\s*\n_halt:",
                src,
            ), f"{rel_path}: missing .ifdef RH850_CCRH export of __halt alongside _halt"

        if rel_path == "bsp/rh850-u2x/start.s":
            for req in (
                "stsr 0, r6, 2",
                "rh850_run_init_array",
                "jarl _rustauto_watchdog_init, r31",
                "jarl _rustauto_clock_init, r31",
                "rh850_zero_cluster_ram_ecc",
                "jarl _rustauto_safety_init, r31",
                "jarl _rustauto_release_secondary_cores, r31",
                ".weak _rustauto_watchdog_init",
                ".weak _rustauto_clock_init",
                ".weak _rustauto_clock_init_failed",
                ".weak __rustauto_clock_init_failed",
                ".weak _rustauto_safety_init",
                ".weak __rustauto_safety_init",
                ".weak _rustauto_safety_init_failed",
                ".weak __rustauto_safety_init_failed",
                ".weak _rustauto_release_secondary_cores",
                ".weak rust_main_pe1",
                ".weak rust_main_pe3",
            ):
                assert req in src, f"{rel_path}: missing RH850 multi-PE/CC-RH startup contract {req}"
            assert re.search(
                r"^_rustauto_clock_init_failed:\s*\n\s*jr\s+_halt\b", src, re.M
            ), f"{rel_path}: _rustauto_clock_init_failed default weak stub must branch to _halt"
            assert re.search(
                r"^__rustauto_clock_init_failed:\s*\n\s*jr\s+_halt\b", src, re.M
            ), f"{rel_path}: __rustauto_clock_init_failed default weak stub must branch to _halt"
            assert re.search(
                r"^_rustauto_safety_init_failed:\s*\n\s*jr\s+_halt\b", src, re.M
            ), f"{rel_path}: _rustauto_safety_init_failed default weak stub must branch to _halt"
            assert re.search(
                r"^__rustauto_safety_init_failed:\s*\n\s*jr\s+_halt\b", src, re.M
            ), f"{rel_path}: __rustauto_safety_init_failed default weak stub must branch to _halt"
            assert (
                src.index("rh850_init_lockstep_regs")
                < src.index("rh850_zero_local_ram_ecc")
                < src.index("rh850_init_base_regs")
                < src.index("stsr 0, r6, 2")
            ), f"{rel_path}: PEID dispatch must occur after lockstep-safe register, ECC, and base init"

            pe0_block = src[src.index(".Lpe0:") : src.index(".Lpe1:")]
            assert (
                pe0_block.index("jarl _rustauto_watchdog_init, r31")
                < pe0_block.index("rh850_zero_cluster_ram_ecc")
                < pe0_block.index("jarl _rustauto_clock_init, r31")
                < pe0_block.index("rh850_copy_data")
                < pe0_block.index("rh850_init_shared_ram")
                < pe0_block.index("jarl _rustauto_safety_init, r31")
                < pe0_block.index("rh850_run_init_array")
                < pe0_block.index("jarl _rustauto_release_secondary_cores, r31")
                < pe0_block.index("jarl rust_main, r31")
            ), f"{rel_path}: .Lpe0 startup order violated"

            pe_bounds = [
                (".Lpe1:", ".Lpe2:"),
                (".Lpe2:", ".Lpe3:"),
                (".Lpe3:", "_halt:"),
            ]
            for start_lbl, end_lbl in pe_bounds:
                block = src[src.index(start_lbl) : src.index(end_lbl)]
                assert "rh850_copy_data" in block, (
                    f"{rel_path}: secondary core {start_lbl} must copy local .data via rh850_copy_data"
                )
                assert "rh850_init_shared_ram" not in block, (
                    f"{rel_path}: secondary core {start_lbl} must not initialize shared Cluster RAM"
                )
                assert "rh850_run_init_array" not in block, (
                    f"{rel_path}: secondary core {start_lbl} must not run .init_array"
                )
        elif rel_path == "runtime/c/crt/rh850_crt0.s":
            assert "rh850_run_init_array" not in src, (
                f"{rel_path}: standalone CRT must not run .init_array in assembly "
                "(__rustauto_crt_start iterates __init_array_start..__init_array_end)"
            )
            assert "rh850_zero_cluster_ram_ecc" in src, (
                f"{rel_path}: standalone CRT must zero Cluster RAM ECC via rh850_zero_cluster_ram_ecc"
            )
            assert (
                src.index("rh850_init_lockstep_regs")
                < src.index("rh850_zero_local_ram_ecc")
                < src.index("rh850_init_base_regs")
                < src.index("rh850_zero_cluster_ram_ecc")
                < src.index("rh850_copy_data")
                < src.index("rh850_init_shared_ram")
                < src.index("jarl __rustauto_crt_start, r31")
            ), f"{rel_path}: standalone CRT startup order violated"

    # 4. Verify scripts/build-c-runtime.py passes the shared assembly include directory.
    build_crt_txt = (root / "scripts/build-c-runtime.py").read_text(encoding="utf-8")
    assert "BSP_COMMON_DIR" in build_crt_txt and '"-I"' in build_crt_txt, (
        "scripts/build-c-runtime.py must pass -I with BSP_COMMON_DIR when assembling crt0"
    )

    # 5. Verify rustauto-atomic64 places LOCKS in .shared_bss on RH850 and
    #    runtime/c/src/rustauto_lock.h defines RH850 shared section macros.
    atomic64_src = root / "crates/rustauto-atomic64/src/lib.rs"
    assert atomic64_src.is_file(), "Missing crates/rustauto-atomic64/src/lib.rs"
    atomic64_txt = atomic64_src.read_text(encoding="utf-8")
    assert re.search(
        r'#\[cfg_attr\(target_arch\s*=\s*"rh850",\s*unsafe\(link_section\s*=\s*"\.shared_bss"\)\)\]\s*'
        r"static\s+LOCKS\s*:",
        atomic64_txt,
    ), "crates/rustauto-atomic64/src/lib.rs must place LOCKS in .shared_bss on target_arch = \"rh850\""

    lock_hdr = root / "runtime/c/src/rustauto_lock.h"
    assert lock_hdr.is_file(), "Missing runtime/c/src/rustauto_lock.h"
    lock_hdr_txt = lock_hdr.read_text(encoding="utf-8")
    assert re.search(
        r'#if\s+defined\(__RH850__\)\s*'
        r'#define\s+RUSTAUTO_SHARED_BSS\s+__attribute__\(\(section\("\.shared_bss"\)\)\)\s*'
        r'#define\s+RUSTAUTO_SHARED_DATA\s+__attribute__\(\(section\("\.shared_data"\)\)\)',
        lock_hdr_txt,
    ), "runtime/c/src/rustauto_lock.h must define RUSTAUTO_SHARED_BSS and RUSTAUTO_SHARED_DATA under __RH850__"

    # 6. Verify generated BSP linker scripts match shared templates under bsp/common/ld/.
    gen_script = ROOT / "scripts/gen-bsp-linker-scripts.py"
    assert gen_script.is_file(), "Missing scripts/gen-bsp-linker-scripts.py"
    gen_proc = subprocess.run(
        [sys.executable, str(gen_script), "--check", "--root", str(root)],
        cwd=ROOT,
        text=True,
        capture_output=True,
        check=False,
    )
    assert gen_proc.returncode == 0, (
        "Generated BSP linker script template parity check failed:\n"
        f"{gen_proc.stderr or gen_proc.stdout}"
    )

    # 7. Verify generated BSP .gdbinit scripts match shared templates under bsp/common/gdb/.
    gdb_gen_script = ROOT / "scripts/gen-bsp-gdbinit.py"
    assert gdb_gen_script.is_file(), "Missing scripts/gen-bsp-gdbinit.py"
    gdb_gen_proc = subprocess.run(
        [sys.executable, str(gdb_gen_script), "--check", "--root", str(root)],
        cwd=ROOT,
        text=True,
        capture_output=True,
        check=False,
    )
    assert gdb_gen_proc.returncode == 0, (
        "Generated BSP GDB init template parity check failed:\n"
        f"{gdb_gen_proc.stderr or gdb_gen_proc.stdout}"
    )


def run_self_test() -> None:
    """Verify static parity checks pass on the repo and reject mutated regressions."""
    with tempfile.TemporaryDirectory(prefix="rustauto-startup-parity-selftest-") as td:
        tmp_root = Path(td)
        for rel in (
            "bsp",
            "crates/rustauto-atomic64/src/lib.rs",
            "runtime/c/crt",
            "runtime/c/ld",
            "runtime/c/src/rustauto_lock.h",
            "scripts/build-c-runtime.py",
        ):
            src = ROOT / rel
            dst = tmp_root / rel
            if src.is_dir():
                shutil.copytree(src, dst)
            else:
                dst.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(src, dst)

        verify_static_contracts(tmp_root)

        mutations = [
            (
                "drop_provide",
                "bsp/tricore-tc3xx/memory.x",
                "PROVIDE(__CSA_SIZE   = 8K);",
                "__CSA_SIZE   = 8K;",
            ),
            (
                "hardcode_csa",
                "runtime/c/crt/tricore_crt0.s",
                "tricore_init_csa",
                "movh d1, 0xD000",
            ),
            (
                "drop_sbss3_clear",
                "bsp/tricore-tc4xx/ram-hil.x",
                "LONG(0 + ADDR(.sbss3)); LONG(SIZEOF(.sbss3));",
                "",
            ),
            (
                "non_weak_default_handler",
                "bsp/common/rh850_vectors.inc",
                ".weak _default_exception_handler",
                ".globl _default_exception_handler",
            ),
            (
                "hvtrap_rfu_mismatch",
                "bsp/common/rh850_vectors.inc",
                "jr _hvtrap_handler\t\t/* 0x020 HVTRAP */",
                "jr _default_exception_handler\t/* 0x020 R.F.U. */",
            ),
            (
                "ram_hil_flash_leak",
                "bsp/rh850-u2x/ram-hil-u2b.x",
                "CLUSTER_RAM (rwx) : ORIGIN = 0xFE000000, LENGTH = 256K",
                "CFLASH (rx) : ORIGIN = 0x00000000, LENGTH = 6M\n  CLUSTER_RAM (rwx) : ORIGIN = 0xFE000000, LENGTH = 256K",
            ),
            (
                "non_weak_tricore_default_trap",
                "bsp/common/tricore_traptab.inc",
                ".weak _default_trap_handler",
                ".globl _default_trap_handler",
            ),
            (
                "drop_tc4xx_clock_hook",
                "bsp/tricore-tc4xx/start.s",
                "call _rustauto_clock_init",
                "",
            ),
            (
                "drop_tc3xx_clock_fail_halt",
                "bsp/tricore-tc3xx/start.s",
                "_rustauto_clock_init_failed:\n\tj _halt",
                "_rustauto_clock_init_failed:\n\tret",
            ),
            (
                "drop_rh850_clock_fail_halt",
                "bsp/rh850-u2x/start.s",
                "_rustauto_clock_init_failed:\n\tjr _halt",
                "_rustauto_clock_init_failed:\n\tjmp [r31]",
            ),
            (
                "drop_tc3xx_secondary_wdt_core1",
                "bsp/tricore-tc3xx/start.s",
                "mov d4, 1\n\tcall _rustauto_secondary_watchdog_init",
                "",
            ),
            (
                "drop_tc4xx_weak_secondary_wdt",
                "bsp/tricore-tc4xx/start.s",
                ".weak _rustauto_secondary_watchdog_init",
                "",
            ),
            (
                "drop_tc3xx_clock_fail_hook",
                "bsp/tricore-tc3xx/start.s",
                ".weak _rustauto_clock_init_failed",
                "",
            ),
            (
                "drop_rh850_clock_fail_hook",
                "bsp/rh850-u2x/start.s",
                ".weak _rustauto_clock_init_failed",
                "",
            ),
            (
                "drop_rh850_init_array",
                "bsp/rh850-u2x/start.s",
                "rh850_run_init_array",
                "",
            ),
            (
                "drop_rh850_pe1_copy_data",
                "bsp/rh850-u2x/start.s",
                ".Lpe1:\n\trh850_copy_data",
                ".Lpe1:",
            ),
            (
                "drop_rh850_crt0_cluster_ram_ecc",
                "runtime/c/crt/rh850_crt0.s",
                "rh850_zero_cluster_ram_ecc",
                "",
            ),
            (
                "drop_rh850_crt0_shared_ram",
                "runtime/c/crt/rh850_crt0.s",
                "rh850_init_shared_ram",
                "",
            ),
            (
                "add_rh850_crt0_init_array",
                "runtime/c/crt/rh850_crt0.s",
                "jarl __rustauto_crt_start, r31",
                "rh850_run_init_array\n\tjarl __rustauto_crt_start, r31",
            ),
            (
                "collapse_tricore_trap_stub",
                "bsp/common/tricore_traptab.inc",
                "_trap_class4_bus:\n\tmov d14, 4\n\tj _default_trap_handler",
                "_trap_class4_bus:\n\tj _default_trap_handler",
            ),
            (
                "inject_tricore_trap_stub_debug",
                "bsp/common/tricore_traptab.inc",
                "_trap_class4_bus:\n\tmov d14, 4\n\tj _default_trap_handler",
                "_trap_class4_bus:\n\tmov d14, 4\n\tdebug\n\tj _default_trap_handler",
            ),
            (
                "inject_tricore_hv_trap_stub_debug",
                "bsp/common/tricore_traptab.inc",
                "_hv_trap_class4:\n\tmov d14, 4\n\tj _default_hv_trap_handler",
                "_hv_trap_class4:\n\tmov d14, 4\n\tdebug\n\tj _default_hv_trap_handler",
            ),
            (
                "drop_tc3xx_halt_debug",
                "bsp/tricore-tc3xx/start.s",
                "_halt:\n\tdebug\n\tj _halt",
                "_halt:\n\tj _halt",
            ),
            (
                "drop_tc4xx_hv_gdb_break",
                "bsp/tricore-tc4xx/.gdbinit",
                "break _default_hv_trap_handler",
                "",
            ),
            (
                "drop_tc3xx_gdb_d14",
                "bsp/tricore-tc3xx/.gdbinit",
                "info registers d2 d14 d15 ",
                "info registers d2 d15 ",
            ),
            (
                "drop_tc4xx_ram_hv_vectors",
                "bsp/tricore-tc4xx/start_ram.s",
                "tricore_init_vectors_tc4xx",
                "",
            ),
            (
                "linker_template_drift",
                "bsp/tricore-tc4xx/aurix-tc4dx-illd.ld",
                "/* TASKING/iLLD startup clear & copy tables */",
                "/* manual edit without regenerating from template */",
            ),
            (
                "gdbinit_template_drift",
                "bsp/tricore-tc3xx/.gdbinit",
                "set print pretty on",
                "set print pretty off",
            ),
            (
                "drop_rh850_ram_hil_shared_data",
                "bsp/rh850-u2x/ram-hil-u2b.x",
                "  .shared_data : ALIGN(4)",
                "  .other_data : ALIGN(4)",
            ),
            (
                "drop_rh850_ram_hil_shared_bss",
                "bsp/rh850-u2x/ram-hil-u2b.x",
                "  .shared_bss (NOLOAD) : ALIGN(4)",
                "  .other_bss (NOLOAD) : ALIGN(4)",
            ),
            (
                "drop_atomic64_rh850_shared_bss",
                "crates/rustauto-atomic64/src/lib.rs",
                '#[cfg_attr(target_arch = "rh850", unsafe(link_section = ".shared_bss"))]\n',
                "",
            ),
            (
                "leak_noinit_into_clear_table",
                "bsp/tricore-tc3xx/memory.x",
                "LONG(0 + ADDR(.bss));   LONG(SIZEOF(.bss));",
                "LONG(0 + ADDR(.bss));   LONG(SIZEOF(.bss));\n    LONG(0 + ADDR(.noinit)); LONG(SIZEOF(.noinit));",
            ),
            (
                "rh850_noinit_in_local_ram",
                "bsp/rh850-u2x/memory.x",
                "  .noinit (NOLOAD) : ALIGN(4)\n  {\n    __NOINIT_BEGIN = .;\n    *(.noinit .noinit.*)\n    . = ALIGN(4);\n    __NOINIT_END = .;\n  } > CLUSTER_RAM",
                "  .noinit (NOLOAD) : ALIGN(4)\n  {\n    __NOINIT_BEGIN = .;\n    *(.noinit .noinit.*)\n    . = ALIGN(4);\n    __NOINIT_END = .;\n  } > LOCAL_RAM",
            ),
            (
                "drop_rh850_shared_noinit",
                "bsp/rh850-u2x/memory.x",
                "  .shared_noinit (NOLOAD) : ALIGN(4)\n  {\n    __SHARED_NOINIT_BEGIN = .;\n    *(.shared_noinit .shared_noinit.*)\n    . = ALIGN(4);\n    __SHARED_NOINIT_END = .;\n  } > CLUSTER_RAM",
                "",
            ),
            (
                "drop_rh850_ram_hil_base_regs",
                "bsp/rh850-u2x/start_ram.s",
                "\trh850_init_base_regs",
                "\tmov __STACK_BEGIN, r3\n\tmov __gp, r4",
            ),
            (
                "drop_rh850_ram_hil_ccrh_entry",
                "bsp/rh850-u2x/start_ram.s",
                ".ifdef RH850_CCRH\n\tjarl _rust_main, r31\n.else\n\tjarl rust_main, r31\n.endif",
                "\tjarl rust_main, r31",
            ),
            (
                "drop_rh850_ram_hil_ccrh_halt",
                "bsp/rh850-u2x/start_ram.s",
                ".ifdef RH850_CCRH\n\t.globl __halt\n__halt:\n.endif\n",
                "",
            ),
            (
                "drop_rh850_ram_hil_tp",
                "bsp/rh850-u2x/ram-hil-u2b-std.x",
                "PROVIDE(__tp = ORIGIN(CLUSTER_RAM));\n",
                "",
            ),
            (
                "rh850_ram_hil_lram_clobbers_mailbox",
                "bsp/rh850-u2x/ram-hil-u2b-std.x",
                "__LRAM_BEGIN = __BSS_BEGIN;",
                "__LRAM_BEGIN = ORIGIN(LOCAL_RAM);",
            ),
            (
                "drop_tricore_ram_hil_copy_table",
                "bsp/tricore-tc4xx/ram-hil-std.x",
                "  .copy_sec : ALIGN(4)\n  {\n    __copy_table = .;\n    LONG(-1); LONG(-1); LONG(-1);\n  } > DSPR0_DATA\n",
                "",
            ),
            (
                "drop_rh850_cram_noinit_symbols",
                "bsp/rh850-u2x/memory.x",
                "  __CRAM_NOINIT_BEGIN = __NOINIT_BEGIN;\n  __CRAM_NOINIT_END   = __AUTOSAR_NOINIT_ASIL_D_END;\n",
                "",
            ),
            (
                "drop_rh850_autosar_data_copy",
                "bsp/common/rh850_startup.inc",
                "\trh850_copy_autosar_data\n",
                "",
            ),
            (
                "drop_rh850_ram_hil_autosar_bss_zero",
                "bsp/rh850-u2x/start_ram.s",
                "\trh850_zero_autosar_bss\n",
                "",
            ),
            (
                "drop_rh850_cluster_ram_resf_gate",
                "bsp/common/rh850_startup.inc",
                "\tmov 0xFF980800, r6\n\tld.w 0[r6], r6\n\tcmp 0, r6\n\tbe .Lcram_ecc_cold_\\@\n\tmov 0xFFFFFFFC, r7\n\tand r7, r6\n\tcmp 0, r6\n\tbne .Lcram_ecc_cold_\\@",
                "",
            ),
            (
                "drop_rh850_cluster_ram_noinit_split",
                "bsp/common/rh850_startup.inc",
                "\trh850_zero_range __CRAM_BEGIN, __CRAM_NOINIT_BEGIN\n\trh850_zero_range __CRAM_NOINIT_END, __CRAM_END",
                "\trh850_zero_range __CRAM_BEGIN, __CRAM_END",
            ),
            (
                "drop_rh850_cluster1_ram_noinit_split",
                "bsp/common/rh850_startup.inc",
                "\trh850_zero_range __CRAM1_BEGIN, __CLUSTER1_NOINIT_BEGIN\n\trh850_zero_range __CLUSTER1_NOINIT_END, __CRAM1_END",
                "\trh850_zero_range __CRAM1_BEGIN, __CRAM1_END",
            ),
        ]

        for name, rel_file, old, new in mutations:
            target = tmp_root / rel_file
            orig = target.read_text(encoding="utf-8")
            assert old in orig, f"Self-test setup error: {old!r} not found in {rel_file}"
            target.write_text(orig.replace(old, new, 1), encoding="utf-8")
            try:
                verify_static_contracts(tmp_root)
            except AssertionError:
                pass
            else:
                raise AssertionError(f"Self-test failed to reject mutation: {name}")
            finally:
                target.write_text(orig, encoding="utf-8")


def _parse_elf32_checked(path: Path) -> elf32_util.Elf32:
    try:
        elf = elf32_util.parse_elf32(path)
        elf.program_headers()
        elf.section_headers()
        return elf
    except ValueError as exc:
        raise AssertionError(str(exc)) from exc


def _sections_by_name(elf: elf32_util.Elf32) -> dict[str, elf32_util.SectionHeader]:
    return {sh.name: sh for sh in elf.section_headers() if sh.name}


def _run(cmd: list[str], *, capture: bool = False) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, cwd=ROOT, text=True, capture_output=capture, check=True)


def _extract_clear_table(elf: elf32_util.Elf32) -> dict[int, int]:
    blob = elf.section_bytes(".clear_sec")
    out: dict[int, int] = {}
    terminated = False
    for off in range(0, len(blob), 8):
        dst, length = struct.unpack_from("<II", blob, off)
        if dst == 0xFFFFFFFF and length == 0xFFFFFFFF:
            terminated = True
            break
        if length == 0 and dst in out:
            continue
        out[dst] = length
    assert terminated, "__clear_table missing (-1, -1) terminator"
    return out


def _extract_copy_table(elf: elf32_util.Elf32) -> dict[int, tuple[int, int]]:
    blob = elf.section_bytes(".copy_sec")
    out: dict[int, tuple[int, int]] = {}
    terminated = False
    for off in range(0, len(blob), 12):
        src, dst, length = struct.unpack_from("<III", blob, off)
        if src == 0xFFFFFFFF and dst == 0xFFFFFFFF and length == 0xFFFFFFFF:
            terminated = True
            break
        if length == 0 and dst in out:
            continue
        out[dst] = (src, length)
    assert terminated, "__copy_table missing (-1, -1, -1) terminator"
    return out


def verify_linked_elfs(llvm_mc: str, lld: str, llvm_objdump: str) -> None:
    """Assemble and link fixtures across all 12 linker scripts and 8 startups."""
    mc_inc = ["-I", str(ROOT), "-I", str(ROOT / "bsp" / "common")]

    tc_fixture_asm = """
\t.section .text,"ax",@progbits
\t.globl rust_main
\t.globl __rustauto_crt_start
\t.p2align 1
rust_main:
__rustauto_crt_start:
\tmov d2, 0
\tret

\t.section .pspr,"ax",@progbits
\t.globl pspr_hot_fn
\t.p2align 2
pspr_hot_fn:
\tmov d2, 1
\tret

\t.section .sdata,"aw",@progbits
\t.p2align 2
\t.long 0x11223344
\t.section .sbss,"aw",@nobits
\t.p2align 2
\t.space 4
\t.section .sdata3,"aw",@progbits
\t.p2align 2
\t.long 0x55667788
\t.section .sbss3,"aw",@nobits
\t.p2align 2
\t.space 4
\t.section .sdata4,"aw",@progbits
\t.p2align 2
\t.long 0x99AABBCC
\t.section .sbss4,"aw",@nobits
\t.p2align 2
\t.space 4
\t.section .data,"aw",@progbits
\t.p2align 2
\t.long 0x10203040
\t.section .bss,"aw",@nobits
\t.p2align 2
\t.space 4
\t.section .noinit,"aw",@nobits
\t.p2align 2
\t.globl noclear_probe
noclear_probe:
\t.space 4
\t.section .rodata,"a",@progbits
\t.p2align 2
\t.long __init_array_start
\t.long __init_array_end
\t.long __fini_array_start
\t.long __fini_array_end
\t.long __eh_frame_hdr_start
\t.long __eh_frame_hdr_end
\t.long __eh_frame_start
\t.long __eh_frame_end
\t.long __HEAP_BEGIN
\t.long __HEAP_END
\t.section .init_array,"aw",@init_array
\t.p2align 2
\t.long rust_main
\t.section .fini_array,"aw",@fini_array
\t.p2align 2
\t.long rust_main
\t.section .gcc_except_table,"a",@progbits
\t.p2align 2
\t.long 0x11223344
\t.section .eh_frame,"a",@progbits
\t.p2align 2
\t.long 12
\t.long 0
\t.byte 1, 0, 1, 1, 0, 0, 0, 0
\t.section __llvm_prf_cnts,"aw",@progbits
\t.p2align 3
\t.long 0, 0
\t.section __llvm_prf_bits,"aw",@progbits
\t.p2align 3
\t.long 0, 0
"""

    rh_fixture_asm = """
\t.section .text,"ax",@progbits
\t.globl rust_main
\t.globl __rustauto_crt_start
\t.p2align 2
rust_main:
__rustauto_crt_start:
\tmov 0, r10
\tjmp [r31]

\t.section .data,"aw",@progbits
\t.p2align 2
\t.long 0x12345678
\t.section .bss,"aw",@nobits
\t.p2align 2
\t.space 4
\t.section .noinit,"aw",@nobits
\t.p2align 2
\t.globl rh850_noinit_probe
rh850_noinit_probe:
\t.space 4
\t.section .shared_noinit,"aw",@nobits
\t.p2align 2
\t.globl rh850_shared_noinit_probe
rh850_shared_noinit_probe:
\t.space 4
\t.section .rodata,"a",@progbits
\t.p2align 2
\t.long __init_array_start
\t.long __init_array_end
\t.long __fini_array_start
\t.long __fini_array_end
\t.long __eh_frame_hdr_start
\t.long __eh_frame_hdr_end
\t.long __eh_frame_start
\t.long __eh_frame_end
\t.long __HEAP_BEGIN
\t.long __HEAP_END
\t.section .init_array,"aw",@init_array
\t.p2align 2
\t.long rust_main
\t.section .fini_array,"aw",@fini_array
\t.p2align 2
\t.long rust_main
\t.section .gcc_except_table,"a",@progbits
\t.p2align 2
\t.long 0x11223344
\t.section .eh_frame,"a",@progbits
\t.p2align 2
\t.long 12
\t.long 0
\t.byte 1, 0, 1, 1, 0, 0, 0, 0
\t.section __llvm_prf_cnts,"aw",@progbits
\t.p2align 3
\t.long 0, 0
\t.section __llvm_prf_bits,"aw",@progbits
\t.p2align 3
\t.long 0, 0
\t.section .shared_data,"aw",@progbits
\t.globl _shared_data_probe
\t.p2align 2
_shared_data_probe:
\t.long 0xCAFEBABE
\t.section .shared_bss,"aw",@nobits
\t.globl _shared_bss_probe
\t.p2align 2
_shared_bss_probe:
\t.zero 64
"""

    rh_ccrh_refs_asm = (
        '\t.section .rodata.ccrh,"a",@progbits\n\t.p2align 2\n'
        + "".join(
            f"\t.long {alias}\n\t.long {alias[1:]}\n" for alias in RH850_CCRH_ALIASES
        )
    )

    rh_override_slots_asm = """
\t.section .text,"ax",@progbits
\t.globl _hvtrap_handler
\t.globl _trap0_handler
\t.globl _eiint0_handler
\t.globl _eiint15_handler
\t.p2align 2
_hvtrap_handler:
\teiret
\t.p2align 2
_trap0_handler:
\teiret
\t.p2align 2
_eiint0_handler:
\teiret
\t.p2align 2
_eiint15_handler:
\teiret
"""

    rh_override_default_asm = """
\t.section .text,"ax",@progbits
\t.globl _default_exception_handler
\t.p2align 2
_default_exception_handler:
\thalt
\tjr _default_exception_handler
"""

    with tempfile.TemporaryDirectory(prefix="rustauto-startup-parity-") as td:
        work = Path(td)

        # Assemble shared fixtures.
        tc_fix_s = work / "tc_fix.s"
        tc_fix_s.write_text(tc_fixture_asm, encoding="utf-8")
        tc_fix_objs = {}
        for cpu in ("tc37x", "tc4dx"):
            obj = work / f"tc_fix_{cpu}.o"
            _run([llvm_mc, "-triple=tricore-unknown-none-eabi", f"-mcpu={cpu}", "-filetype=obj", str(tc_fix_s), "-o", str(obj)])
            tc_fix_objs[cpu] = obj

        rh_fix_s = work / "rh_fix.s"
        rh_fix_s.write_text(rh_fixture_asm, encoding="utf-8")
        rh_fix_o = work / "rh_fix.o"
        _run([llvm_mc, "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=obj", str(rh_fix_s), "-o", str(rh_fix_o)])

        rh_ccrh_s = work / "rh_ccrh_refs.s"
        rh_ccrh_s.write_text(rh_ccrh_refs_asm, encoding="utf-8")
        rh_ccrh_o = work / "rh_ccrh_refs.o"
        _run([llvm_mc, "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=obj", str(rh_ccrh_s), "-o", str(rh_ccrh_o)])

        rh_ovr_slots_s = work / "rh_ovr_slots.s"
        rh_ovr_slots_s.write_text(rh_override_slots_asm, encoding="utf-8")
        rh_ovr_slots_o = work / "rh_ovr_slots.o"
        _run([llvm_mc, "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=obj", str(rh_ovr_slots_s), "-o", str(rh_ovr_slots_o)])

        rh_ovr_def_s = work / "rh_ovr_def.s"
        rh_ovr_def_s.write_text(rh_override_default_asm, encoding="utf-8")
        rh_ovr_def_o = work / "rh_ovr_def.o"
        _run([llvm_mc, "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=obj", str(rh_ovr_def_s), "-o", str(rh_ovr_def_o)])

        # Assemble all 5 TriCore and 3 RH850 startup files and check relocations / weak bindings.
        start_objs: dict[str, Path] = {}
        for rel_path, cpu, needs_copy, _entry, _dbg in TRICORE_STARTUPS:
            obj = work / (rel_path.replace("/", "_") + ".o")
            _run([llvm_mc, "-triple=tricore-unknown-none-eabi", f"-mcpu={cpu}", *mc_inc, "-filetype=obj", str(ROOT / rel_path), "-o", str(obj)])
            parsed_obj = _parse_elf32_checked(obj)
            req_relocs = [
                "__STACK_BEGIN",
                "_SMALL_DATA_",
                "_SMALL_DATA2_",
                "_SMALL_DATA3_",
                "_SMALL_DATA4_",
                "__CSA_BEGIN",
                "__CSA_END",
                "__clear_table",
            ]
            if needs_copy:
                req_relocs.append("__copy_table")
            if rel_path in (
                "bsp/tricore-tc3xx/start.s",
                "bsp/tricore-tc3xx/start_qemu.s",
                "bsp/tricore-tc4xx/start.s",
                "bsp/tricore-tc4xx/start_ram.s",
            ):
                req_relocs.extend(
                    [
                        "__ISTACK0",
                        "__TRAPTAB_CPU0",
                        "__INTTAB_CPU0",
                        "__init_array_start",
                        "__init_array_end",
                    ]
                )
            if rel_path in ("bsp/tricore-tc4xx/start.s", "bsp/tricore-tc4xx/start_ram.s"):
                req_relocs.append("__HVTAB_CPU0")
            reloc_syms = parsed_obj.relocation_symbols()
            missing = [s for s in req_relocs if s not in reloc_syms]
            assert not missing, f"{rel_path}: missing relocations {missing}"
            if rel_path in ("bsp/tricore-tc3xx/start.s", "bsp/tricore-tc4xx/start.s"):
                sym_binds = parsed_obj.symbol_bindings()
                for sym in (
                    "_rustauto_watchdog_init",
                    "_rustauto_secondary_watchdog_init",
                    "_rustauto_clock_init",
                    "_rustauto_clock_init_failed",
                    "_rustauto_release_secondary_cores",
                ):
                    assert sym_binds.get(sym) == elf32_util.STB_WEAK, (
                        f"{rel_path}: expected STB_WEAK for {sym}, got {sym_binds.get(sym)}"
                    )
            start_objs[rel_path] = obj

        for rel_path, cpu, _entry, has_lram_ecc in RH850_STARTUPS:
            obj = work / (rel_path.replace("/", "_") + ".o")
            _run([llvm_mc, "-triple=rh850-unknown-none-eabi", f"-mcpu={cpu}", *mc_inc, "-filetype=obj", str(ROOT / rel_path), "-o", str(obj)])
            parsed_obj = _parse_elf32_checked(obj)
            sym_binds = parsed_obj.symbol_bindings()
            for sym in ("_default_exception_handler", *RH850_NON_RESET_HANDLERS):
                assert sym_binds.get(sym) == elf32_util.STB_WEAK, (
                    f"{rel_path}: expected STB_WEAK for {sym}, got {sym_binds.get(sym)}"
                )
            if has_lram_ecc:
                req_relocs = [
                    "__LRAM_BEGIN",
                    "__LRAM_END",
                    "__STACK_BEGIN",
                    "__gp",
                    "__tp",
                    "__ep",
                    "__DATA_LMA",
                    "__DATA_BEGIN",
                    "__DATA_END",
                    "__SHARED_DATA_LMA",
                    "__SHARED_DATA_BEGIN",
                    "__SHARED_DATA_END",
                    "__SHARED_BSS_BEGIN",
                    "__SHARED_BSS_END",
                ]
                if rel_path == "bsp/rh850-u2x/start.s":
                    req_relocs.extend(["__init_array_start", "__init_array_end"])
                reloc_syms = parsed_obj.relocation_symbols()
                missing = [s for s in req_relocs if s not in reloc_syms]
                assert not missing, f"{rel_path}: missing relocations {missing}"
                if rel_path == "runtime/c/crt/rh850_crt0.s":
                    for forbidden_sym in ("__init_array_start", "__init_array_end"):
                        assert forbidden_sym not in reloc_syms, (
                            f"{rel_path}: standalone CRT must not reference {forbidden_sym} in assembly"
                        )
            else:
                reloc_syms = parsed_obj.relocation_symbols()
                for req_sym in (
                    "__STACK_BEGIN",
                    "__gp",
                    "__tp",
                    "__ep",
                    "__init_array_start",
                    "__init_array_end",
                ):
                    assert req_sym in reloc_syms, f"{rel_path}: missing relocation {req_sym}"
            start_objs[rel_path] = obj

        # Link all 12 linker scripts with defaults and with --defsym overrides.
        checked_tc_disasm: set[str] = set()
        checked_rh_disasm: set[str] = set()
        for idx, spec in enumerate(LINKER_SCRIPT_SPECS):
            ld_path = ROOT / spec["path"]
            start_o = start_objs[spec["start"]]
            fix_o = tc_fix_objs[spec["cpu"]] if spec["arch"] == "tricore" else rh_fix_o

            for mode_name, size_map in (("default", spec["defaults"]), ("override", spec["overrides"])):
                elf_path = work / f"case_{idx}_{mode_name}.elf"
                cmd = [lld, "-flavor", "gnu"]
                if mode_name == "override":
                    for sym, val in size_map.items():
                        cmd.append(f"--defsym={sym}={val}")
                cmd.extend(["-T", str(ld_path), str(start_o), str(fix_o)])
                if spec.get("has_ccrh_aliases"):
                    cmd.append(str(rh_ccrh_o))
                cmd.extend(["-o", str(elf_path)])
                _run(cmd)

                elf = _parse_elf32_checked(elf_path)
                secs = _sections_by_name(elf)
                syms = elf.symbols()
                for sym, expected_sz in size_map.items():
                    sec_name = spec["sections"][sym]
                    assert sec_name in secs, f"{spec['path']} ({mode_name}): missing section {sec_name}"
                    got_sz = secs[sec_name].sh_size
                    assert got_sz == expected_sz, (
                        f"{spec['path']} ({mode_name}): {sec_name} size {got_sz} != expected {expected_sz} ({sym})"
                    )

                assert secs[".heap"].sh_type == SHT_NOBITS, (
                    f"{spec['path']} ({mode_name}): .heap must be SHT_NOBITS"
                )
                assert syms.get("__HEAP_BEGIN", 0) != 0, (
                    f"{spec['path']} ({mode_name}): __HEAP_BEGIN must be non-zero"
                )
                assert syms["__HEAP_END"] - syms["__HEAP_BEGIN"] == size_map["__HEAP_SIZE"], (
                    f"{spec['path']} ({mode_name}): __HEAP_END - __HEAP_BEGIN mismatch"
                )

                if mode_name == "default":
                    for req_sec in (".init_array", ".fini_array", ".gcc_except_table", ".eh_frame"):
                        assert req_sec in secs and secs[req_sec].sh_size > 0, (
                            f"{spec['path']}: missing or empty {req_sec} section"
                        )
                    assert syms["__init_array_start"] < syms["__init_array_end"], (
                        f"{spec['path']}: empty __init_array_start..__init_array_end range"
                    )
                    assert syms["__fini_array_start"] < syms["__fini_array_end"], (
                        f"{spec['path']}: empty __fini_array_start..__fini_array_end range"
                    )
                    assert syms.get("__eh_frame_start", 0) != 0, (
                        f"{spec['path']}: __eh_frame_start must be non-zero"
                    )
                    assert syms["__eh_frame_start"] < syms["__eh_frame_end"], (
                        f"{spec['path']}: empty __eh_frame_start..__eh_frame_end range"
                    )
                    assert syms["__eh_frame_hdr_start"] <= syms["__eh_frame_hdr_end"], (
                        f"{spec['path']}: invalid __eh_frame_hdr_start..__eh_frame_hdr_end range"
                    )
                    eh_bytes = elf.section_bytes(".eh_frame")
                    assert len(eh_bytes) >= 4 and eh_bytes[-4:] == b"\x00\x00\x00\x00", (
                        f"{spec['path']}: .eh_frame missing trailing LONG(0) terminator"
                    )
                    if not spec["ram_only"]:
                        for cov_sec in ("__llvm_prf_cnts", "__llvm_prf_bits"):
                            assert cov_sec in secs, f"{spec['path']}: missing {cov_sec}"
                            assert secs[cov_sec].sh_type == SHT_NOBITS, (
                                f"{spec['path']}: {cov_sec} must have type SHT_NOBITS (NOLOAD)"
                            )
                    if spec.get("has_ccrh_aliases"):
                        for alias in RH850_CCRH_ALIASES:
                            base = alias[1:]
                            assert alias in syms and base in syms and syms[alias] == syms[base], (
                                f"{spec['path']}: CC-RH alias {alias} != {base}"
                            )

                if spec["ram_only"]:
                    for ph in elf.program_headers():
                        if ph.p_type != elf32_util.PT_LOAD or ph.p_memsz == 0:
                            continue
                        assert elf32_util.in_ram(ph.p_vaddr, ph.p_memsz, spec["ram_ranges"]), (
                            f"{spec['path']}: PT_LOAD VMA 0x{ph.p_vaddr:08x}+{ph.p_memsz} outside RAM"
                        )
                        if ph.p_filesz > 0:
                            assert elf32_util.in_ram(ph.p_paddr, ph.p_filesz, spec["ram_ranges"]), (
                                f"{spec['path']}: PT_LOAD LMA 0x{ph.p_paddr:08x}+{ph.p_filesz} outside RAM"
                            )

                if spec["arch"] == "tricore" and mode_name == "default":
                    if spec["start"] in (
                        "bsp/tricore-tc3xx/start.s",
                        "bsp/tricore-tc3xx/start_qemu.s",
                        "bsp/tricore-tc4xx/start.s",
                        "bsp/tricore-tc4xx/start_ram.s",
                    ):
                        syms = elf.symbols()
                        assert ".traptab_tc0" in secs, f"{spec['path']}: missing .traptab_tc0 section"
                        tt = secs[".traptab_tc0"]
                        assert tt.sh_size >= 256 and tt.sh_addr % 256 == 0, (
                            f"{spec['path']}: .traptab_tc0 invalid size/alignment: "
                            f"addr=0x{tt.sh_addr:08x} size={tt.sh_size}"
                        )
                        assert syms["__TRAPTAB_CPU0"] != syms["_start"], (
                            f"{spec['path']}: __TRAPTAB_CPU0 must not alias _start"
                        )
                        if spec["path"] in (
                            "bsp/tricore-tc3xx/memory.x",
                            "bsp/tricore-tc4xx/memory.x",
                        ):
                            assert syms["_start"] == 0x80000000, (
                                f"{spec['path']}: _start (0x{syms['_start']:08x}) must map to PFLASH origin 0x80000000"
                            )
                            assert elf.e_entry == 0x80000000, (
                                f"{spec['path']}: e_entry (0x{elf.e_entry:08x}) must map to PFLASH origin 0x80000000"
                            )
                        trap_addrs = {h: syms[h] for h in TRICORE_TRAP_HANDLERS}
                        assert len(set(trap_addrs.values())) == len(TRICORE_TRAP_HANDLERS), (
                            f"{spec['path']}: standard trap class stubs must have unique addresses: {trap_addrs}"
                        )
                        for h, addr in trap_addrs.items():
                            assert tt.sh_addr <= addr < tt.sh_addr + tt.sh_size, (
                                f"{spec['path']}: {h} (0x{addr:08x}) outside .traptab_tc0"
                            )
                        if spec["start"] in ("bsp/tricore-tc4xx/start.s", "bsp/tricore-tc4xx/start_ram.s"):
                            assert ".hvtab_tc0" in secs, f"{spec['path']}: missing .hvtab_tc0 section"
                            hv = secs[".hvtab_tc0"]
                            assert hv.sh_size >= 256 and hv.sh_addr % 256 == 0, (
                                f"{spec['path']}: .hvtab_tc0 invalid size/alignment: "
                                f"addr=0x{hv.sh_addr:08x} size={hv.sh_size}"
                            )
                            assert syms["__HVTAB_CPU0"] != syms["_start"], (
                                f"{spec['path']}: __HVTAB_CPU0 must not alias _start"
                            )
                            hv_addrs = {h: syms[h] for h in TRICORE_HV_TRAP_HANDLERS}
                            assert len(set(hv_addrs.values())) == len(TRICORE_HV_TRAP_HANDLERS), (
                                f"{spec['path']}: HV trap class stubs must have unique addresses: {hv_addrs}"
                            )
                            for h, addr in hv_addrs.items():
                                assert hv.sh_addr <= addr < hv.sh_addr + hv.sh_size, (
                                    f"{spec['path']}: {h} (0x{addr:08x}) outside .hvtab_tc0"
                                )
                    if spec.get("has_clear_table"):
                        clear_tbl = _extract_clear_table(elf)
                        clear_secs = [".bss", ".sbss", ".sbss3", ".sbss4"]
                        if not spec["ram_only"]:
                            clear_secs.extend(["__llvm_prf_cnts", "__llvm_prf_bits"])
                        for bss_sec in clear_secs:
                            s = secs[bss_sec]
                            assert clear_tbl.get(s.sh_addr) == s.sh_size, (
                                f"{spec['path']}: __clear_table mismatch for {bss_sec}"
                            )
                        if ".mailbox" in secs:
                            assert secs[".mailbox"].sh_addr not in clear_tbl, (
                                f"{spec['path']}: .mailbox must not be cleared by __clear_table"
                            )
                        assert ".noinit" in secs, f"{spec['path']}: missing .noinit section"
                        noinit_sec = secs[".noinit"]
                        assert noinit_sec.sh_type == SHT_NOBITS, (
                            f"{spec['path']}: .noinit must have type SHT_NOBITS (NOLOAD)"
                        )
                        noinit_end = noinit_sec.sh_addr + noinit_sec.sh_size
                        for clr_dst, clr_len in clear_tbl.items():
                            assert not (clr_dst < noinit_end and noinit_sec.sh_addr < clr_dst + clr_len), (
                                f"{spec['path']}: .noinit (0x{noinit_sec.sh_addr:08x}+{noinit_sec.sh_size}) "
                                f"must not be cleared by __clear_table entry (0x{clr_dst:08x}+{clr_len})"
                            )
                    if spec.get("has_copy_table"):
                        copy_tbl = _extract_copy_table(elf)
                        expected_copy = [".data", ".sdata", ".sdata3", ".sdata4"]
                        if spec.get("has_pspr_code"):
                            expected_copy.append(".pspr_code")
                        for c_sec in expected_copy:
                            s = secs[c_sec]
                            assert s.sh_addr in copy_tbl and copy_tbl[s.sh_addr][1] == s.sh_size, (
                                f"{spec['path']}: __copy_table mismatch for {c_sec}"
                            )
                    elif spec["ram_only"]:
                        assert ".copy_sec" in secs, f"{spec['path']}: missing .copy_sec section"
                        assert syms.get("__copy_table") == secs[".copy_sec"].sh_addr, (
                            f"{spec['path']}: __copy_table symbol must match .copy_sec address"
                        )
                        assert _extract_copy_table(elf) == {}, (
                            f"{spec['path']}: RAM-HIL __copy_table must be empty and terminated"
                        )

                    if spec["start"] not in checked_tc_disasm:
                        dis = _run([llvm_objdump, "-d", f"--mcpu={spec['cpu']}", str(elf_path)], capture=True).stdout
                        for label, pat in (
                            ("disable", r"\bdisable\b"),
                            ("mov.a a0", r"\bmov\.a\s+a0,"),
                            ("mov.a a1", r"\bmov\.a\s+a1,"),
                            ("mov.a a8", r"\bmov\.a\s+a8,"),
                            ("mov.a a9", r"\bmov\.a\s+a9,"),
                            ("mov.a a10", r"\bmov\.a\s+a10,"),
                            ("mtcr PCXI", r"\bmtcr\s+(-512|0xfe00|65024)\b"),
                            ("mtcr FCX", r"\bmtcr\s+(-456|0xfe38|65080)\b"),
                            ("mtcr LCX", r"\bmtcr\s+(-452|0xfe3c|65084)\b"),
                            ("isync", r"\bisync\b"),
                        ):
                            assert re.search(pat, dis, re.I), f"{spec['start']}: disassembly missing {label}"
                        if spec["start"] in (
                            "bsp/tricore-tc3xx/start.s",
                            "bsp/tricore-tc3xx/start_qemu.s",
                            "bsp/tricore-tc4xx/start.s",
                            "bsp/tricore-tc4xx/start_ram.s",
                        ):
                            assert re.search(r"\bdebug\b", dis, re.I), (
                                f"{spec['start']}: disassembly missing debug halt instruction"
                            )
                            for cls_idx in range(8):
                                assert re.search(rf"\bmov\s+d14,\s*{cls_idx}\b", dis, re.I), (
                                    f"{spec['start']}: disassembly missing trap class load mov d14, {cls_idx}"
                                )
                        checked_tc_disasm.add(spec["start"])

                if spec["arch"] == "rh850" and mode_name == "default":
                    assert ".shared_data" in secs, f"{spec['path']}: missing .shared_data section"
                    assert secs[".shared_data"].sh_type == 1, (
                        f"{spec['path']}: .shared_data must be SHT_PROGBITS"
                    )
                    assert syms["__SHARED_DATA_BEGIN"] < syms["__SHARED_DATA_END"], (
                        f"{spec['path']}: empty __SHARED_DATA_BEGIN..__SHARED_DATA_END range"
                    )
                    data_probe_addr = syms["_shared_data_probe"]
                    assert 0xFE000000 <= data_probe_addr < 0xFE060000, (
                        f"{spec['path']}: _shared_data_probe @ 0x{data_probe_addr:08x} must lie in CLUSTER_RAM (>= 0xFE000000)"
                    )
                    assert ".shared_bss" in secs, f"{spec['path']}: missing .shared_bss section"
                    assert secs[".shared_bss"].sh_type == SHT_NOBITS, (
                        f"{spec['path']}: .shared_bss must be SHT_NOBITS"
                    )
                    assert syms["__SHARED_BSS_BEGIN"] < syms["__SHARED_BSS_END"], (
                        f"{spec['path']}: empty __SHARED_BSS_BEGIN..__SHARED_BSS_END range"
                    )
                    probe_addr = syms["_shared_bss_probe"]
                    assert 0xFE000000 <= probe_addr < 0xFE060000, (
                        f"{spec['path']}: _shared_bss_probe @ 0x{probe_addr:08x} must lie in CLUSTER_RAM (>= 0xFE000000)"
                    )
                    for noinit_name in (".noinit", ".shared_noinit"):
                        assert noinit_name in secs, f"{spec['path']}: missing {noinit_name} section"
                        nsec = secs[noinit_name]
                        assert nsec.sh_type == SHT_NOBITS, (
                            f"{spec['path']}: {noinit_name} must have type SHT_NOBITS (NOLOAD)"
                        )
                        assert 0xFE000000 <= nsec.sh_addr < 0xFE060000, (
                            f"{spec['path']}: {noinit_name} (0x{nsec.sh_addr:08x}) must be in CLUSTER_RAM"
                        )
                        if "__SHARED_BSS_BEGIN" in syms and "__SHARED_BSS_END" in syms:
                            sb_beg = syms["__SHARED_BSS_BEGIN"]
                            sb_end = syms["__SHARED_BSS_END"]
                            assert not (sb_beg < nsec.sh_addr + nsec.sh_size and nsec.sh_addr < sb_end), (
                                f"{spec['path']}: {noinit_name} overlaps __SHARED_BSS_BEGIN..__SHARED_BSS_END"
                            )
                    if spec["start"] not in checked_rh_disasm:
                        dis = _run([llvm_objdump, "-d", f"--mcpu={spec['cpu']}", str(elf_path)], capture=True).stdout
                        base_pats = [
                            ("lockstep mov r0, r1", r"\bmov\s+r0,\s*r1\b"),
                            ("lockstep mov r0, r31", r"\bmov\s+r0,\s*r31\b"),
                            ("stack pointer r3", r"\bmov\s+-?(?:0x[0-9a-f]+|\d+),\s*r3\b"),
                            ("gp r4", r"\bmov\s+-?(?:0x[0-9a-f]+|\d+),\s*r4\b"),
                            ("tp r5", r"\bmov\s+-?(?:0x[0-9a-f]+|\d+),\s*r5\b"),
                            ("ep r30", r"\bmov\s+-?(?:0x[0-9a-f]+|\d+),\s*r30\b"),
                        ]
                        if spec["start"] == "bsp/rh850-u2x/start.s":
                            base_pats.append(("PEID read", r"\bstsr\s+0,\s*r6,\s*2\b"))
                        if spec["start"] in ("bsp/rh850-u2x/start.s", "bsp/rh850-u2x/start_ram.s"):
                            base_pats.append(("init_array indirect call", r"\bjarl\s+\[r6\],\s*r31\b"))
                        syms_rh = elf.symbols()
                        vt_rh = secs[".vectortable"]
                        rh_addrs = {h: syms_rh[h] for h in RH850_NON_RESET_HANDLERS}
                        assert len(set(rh_addrs.values())) == len(RH850_NON_RESET_HANDLERS), (
                            f"{spec['path']}: RH850 vector stubs must have unique addresses"
                        )
                        for h, addr in rh_addrs.items():
                            assert vt_rh.sh_addr <= addr < vt_rh.sh_addr + vt_rh.sh_size, (
                                f"{spec['path']}: {h} (0x{addr:08x}) outside .vectortable"
                            )
                        for label, pat in base_pats:
                            assert re.search(pat, dis, re.I), f"{spec['start']}: disassembly missing {label}"
                        if spec["start"] == "runtime/c/crt/rh850_crt0.s":
                            assert not re.search(r"\bjarl\s+\[r6\],\s*r31\b", dis, re.I), (
                                f"{spec['start']}: standalone CRT disassembly must not contain .init_array call"
                            )
                        checked_rh_disasm.add(spec["start"])

        assert len(checked_tc_disasm) == len(TRICORE_STARTUPS), (
            f"Expected to verify disassembly of all {len(TRICORE_STARTUPS)} TriCore startups, got {len(checked_tc_disasm)}"
        )
        assert len(checked_rh_disasm) == len(RH850_STARTUPS), (
            f"Expected to verify disassembly of all {len(RH850_STARTUPS)} RH850 startups, got {len(checked_rh_disasm)}"
        )

        # Verify weak vector overrides on all 3 RH850 startups.
        rh_cases = [
            ("bsp/rh850-u2x/start.s", "bsp/rh850-u2x/memory.x"),
            ("bsp/rh850-u2x/start_ram.s", "bsp/rh850-u2x/ram-hil-u2b.x"),
            ("runtime/c/crt/rh850_crt0.s", "runtime/c/ld/rh850_default.ld"),
        ]
        for idx, (start_rel, ld_rel) in enumerate(rh_cases):
            start_o = start_objs[start_rel]
            ld_path = ROOT / ld_rel

            # 1) Override specific slots (_hvtrap_handler, _trap0_handler, _eiint0_handler, _eiint15_handler).
            ovr_slots_elf = work / f"rh_ovr_slots_{idx}.elf"
            _run([lld, "-flavor", "gnu", "-T", str(ld_path), str(start_o), str(rh_fix_o), str(rh_ovr_slots_o), "-o", str(ovr_slots_elf)])
            elf_s = _parse_elf32_checked(ovr_slots_elf)
            secs_s = _sections_by_name(elf_s)
            syms_s = elf_s.symbols()
            text_sec = secs_s[".text"]
            for h in ("_hvtrap_handler", "_trap0_handler", "_eiint0_handler", "_eiint15_handler"):
                addr = syms_s[h]
                assert text_sec.sh_addr <= addr < text_sec.sh_addr + text_sec.sh_size, (
                    f"{start_rel}: overridden {h} (0x{addr:08x}) did not resolve to user .text handler"
                )
            # Non-overridden slot stays in .vectortable default trampoline.
            vt_sec = secs_s[".vectortable"]
            syserr_addr = syms_s["_syserr_handler"]
            assert vt_sec.sh_addr <= syserr_addr < vt_sec.sh_addr + vt_sec.sh_size, (
                f"{start_rel}: non-overridden _syserr_handler unexpectedly moved out of .vectortable"
            )

            # 2) Override _default_exception_handler alone.
            ovr_def_elf = work / f"rh_ovr_def_{idx}.elf"
            _run([lld, "-flavor", "gnu", "-T", str(ld_path), str(start_o), str(rh_fix_o), str(rh_ovr_def_o), "-o", str(ovr_def_elf)])
            elf_d = _parse_elf32_checked(ovr_def_elf)
            secs_d = _sections_by_name(elf_d)
            syms_d = elf_d.symbols()
            text_sec_d = secs_d[".text"]
            def_addr = syms_d["_default_exception_handler"]
            assert text_sec_d.sh_addr <= def_addr < text_sec_d.sh_addr + text_sec_d.sh_size, (
                f"{start_rel}: overridden _default_exception_handler did not resolve to user .text handler"
            )

        # Verify weak trap class overrides on TC3xx and TC4xx Flash startups.
        tc_ovr_slot_asm = """
\t.section .text,"ax",@progbits
\t.globl _trap_class6_syscall
\t.p2align 1
_trap_class6_syscall:
\trfe
"""
        tc_ovr_def_asm = """
\t.section .text,"ax",@progbits
\t.globl _default_trap_handler
\t.p2align 1
_default_trap_handler:
\tj _default_trap_handler
"""
        tc_ovr_slot_s = work / "tc_ovr_slot.s"
        tc_ovr_slot_s.write_text(tc_ovr_slot_asm, encoding="utf-8")
        tc_ovr_def_s = work / "tc_ovr_def.s"
        tc_ovr_def_s.write_text(tc_ovr_def_asm, encoding="utf-8")

        tc_cases = [
            ("bsp/tricore-tc3xx/start.s", "bsp/tricore-tc3xx/memory.x", "tc37x"),
            ("bsp/tricore-tc4xx/start.s", "bsp/tricore-tc4xx/memory.x", "tc4dx"),
        ]
        for idx, (start_rel, ld_rel, cpu) in enumerate(tc_cases):
            start_o = start_objs[start_rel]
            ld_path = ROOT / ld_rel
            fix_o = tc_fix_objs[cpu]
            slot_o = work / f"tc_ovr_slot_{cpu}.o"
            def_o = work / f"tc_ovr_def_{cpu}.o"
            _run([llvm_mc, "-triple=tricore-unknown-none-eabi", f"-mcpu={cpu}", "-filetype=obj", str(tc_ovr_slot_s), "-o", str(slot_o)])
            _run([llvm_mc, "-triple=tricore-unknown-none-eabi", f"-mcpu={cpu}", "-filetype=obj", str(tc_ovr_def_s), "-o", str(def_o)])

            # 1) Override a single trap class (_trap_class6_syscall) while leaving other 7 classes in .traptab_tc0.
            ovr_slot_elf = work / f"tc_ovr_slot_{idx}.elf"
            _run([lld, "-flavor", "gnu", "-T", str(ld_path), str(start_o), str(fix_o), str(slot_o), "-o", str(ovr_slot_elf)])
            elf_s = _parse_elf32_checked(ovr_slot_elf)
            secs_s = _sections_by_name(elf_s)
            syms_s = elf_s.symbols()
            text_sec = secs_s[".text"]
            tt_sec = secs_s[".traptab_tc0"]
            sys_addr = syms_s["_trap_class6_syscall"]
            assert text_sec.sh_addr <= sys_addr < text_sec.sh_addr + text_sec.sh_size, (
                f"{start_rel}: overridden _trap_class6_syscall did not resolve to user .text handler"
            )
            for other in TRICORE_TRAP_HANDLERS:
                if other == "_trap_class6_syscall":
                    continue
                oaddr = syms_s[other]
                assert tt_sec.sh_addr <= oaddr < tt_sec.sh_addr + tt_sec.sh_size, (
                    f"{start_rel}: non-overridden {other} unexpectedly moved out of .traptab_tc0"
                )

            # 2) Override _default_trap_handler alone.
            ovr_def_elf = work / f"tc_ovr_def_{idx}.elf"
            _run([lld, "-flavor", "gnu", "-T", str(ld_path), str(start_o), str(fix_o), str(def_o), "-o", str(ovr_def_elf)])
            elf_d = _parse_elf32_checked(ovr_def_elf)
            secs_d = _sections_by_name(elf_d)
            syms_d = elf_d.symbols()
            text_sec_d = secs_d[".text"]
            def_addr = syms_d["_default_trap_handler"]
            assert text_sec_d.sh_addr <= def_addr < text_sec_d.sh_addr + text_sec_d.sh_size, (
                f"{start_rel}: overridden _default_trap_handler did not resolve to user .text handler"
            )

        # Verify sysroot crt0.o + std RAM-HIL linker scripts and RH850 CC-RH start_ram.s.
        rh_ram_ranges = ((0xFDE00000, 0xFDE10000), (0xFE000000, 0xFE040000))
        tc_ram_std_ranges = ((0x70010000, 0x70031000), (0x70100000, 0x70110000))

        # 1) runtime/c/crt/rh850_crt0.s + bsp/rh850-u2x/ram-hil-u2b-std.x
        rh_crt_ram_elf = work / "rh850_crt0_ram_hil_std.elf"
        _run(
            [
                lld,
                "-flavor",
                "gnu",
                "-T",
                str(ROOT / "bsp/rh850-u2x/ram-hil-u2b-std.x"),
                str(start_objs["runtime/c/crt/rh850_crt0.s"]),
                str(rh_fix_o),
                "-o",
                str(rh_crt_ram_elf),
            ]
        )
        elf_rh_crt = _parse_elf32_checked(rh_crt_ram_elf)
        syms_rh_crt = elf_rh_crt.symbols()
        for ph in elf_rh_crt.program_headers():
            if ph.p_type != elf32_util.PT_LOAD or ph.p_memsz == 0:
                continue
            assert elf32_util.in_ram(ph.p_vaddr, ph.p_memsz, rh_ram_ranges), (
                f"rh850_crt0.s + ram-hil-u2b-std.x: PT_LOAD VMA 0x{ph.p_vaddr:08x}+{ph.p_memsz} outside RAM"
            )
            if ph.p_filesz > 0:
                assert elf32_util.in_ram(ph.p_paddr, ph.p_filesz, rh_ram_ranges), (
                    f"rh850_crt0.s + ram-hil-u2b-std.x: PT_LOAD LMA 0x{ph.p_paddr:08x}+{ph.p_filesz} outside RAM"
                )
        assert syms_rh_crt["__tp"] == 0xFE000000, "ram-hil-u2b-std.x: __tp must equal ORIGIN(CLUSTER_RAM)"
        assert syms_rh_crt["__ep"] == 0xFDE00000, "ram-hil-u2b-std.x: __ep must equal ORIGIN(LOCAL_RAM)"
        assert syms_rh_crt["__SHARED_DATA_LMA"] == syms_rh_crt["__SHARED_DATA_BEGIN"], (
            "ram-hil-u2b-std.x: .shared_data must be RAM-resident (__SHARED_DATA_LMA == __SHARED_DATA_BEGIN)"
        )
        assert syms_rh_crt["__SHARED_DATA_BEGIN"] < syms_rh_crt["__SHARED_DATA_END"], (
            "ram-hil-u2b-std.x: empty __SHARED_DATA_BEGIN..__SHARED_DATA_END range"
        )
        assert 0xFE000000 <= syms_rh_crt["_shared_data_probe"] < 0xFE040000, (
            "ram-hil-u2b-std.x: _shared_data_probe must reside in CLUSTER_RAM"
        )
        assert syms_rh_crt["__MAILBOX_BEGIN"] < syms_rh_crt["__MAILBOX_END"] <= syms_rh_crt["__LRAM_BEGIN"], (
            "ram-hil-u2b-std.x: .hil_mailbox must lie strictly before __LRAM_BEGIN"
        )
        assert syms_rh_crt["__DATA_BEGIN"] < syms_rh_crt["__DATA_END"] <= syms_rh_crt["__LRAM_BEGIN"], (
            "ram-hil-u2b-std.x: .data must lie strictly before __LRAM_BEGIN"
        )
        assert syms_rh_crt["__LRAM_BEGIN"] <= syms_rh_crt["__BSS_BEGIN"] < syms_rh_crt["__BSS_END"] <= syms_rh_crt["__LRAM_END"], (
            "ram-hil-u2b-std.x: .bss must lie within __LRAM_BEGIN..__LRAM_END"
        )

        # 2) runtime/c/crt/tricore_crt0.s + bsp/tricore-tc4xx/ram-hil-std.x
        tc_crt_tc4dx_o = work / "tricore_crt0_tc4dx.o"
        _run(
            [
                llvm_mc,
                "-triple=tricore-unknown-none-eabi",
                "-mcpu=tc4dx",
                *mc_inc,
                "-filetype=obj",
                str(ROOT / "runtime/c/crt/tricore_crt0.s"),
                "-o",
                str(tc_crt_tc4dx_o),
            ]
        )
        tc_crt_ram_elf = work / "tricore_crt0_ram_hil_std.elf"
        _run(
            [
                lld,
                "-flavor",
                "gnu",
                "-T",
                str(ROOT / "bsp/tricore-tc4xx/ram-hil-std.x"),
                str(tc_crt_tc4dx_o),
                str(tc_fix_objs["tc4dx"]),
                "-o",
                str(tc_crt_ram_elf),
            ]
        )
        elf_tc_crt = _parse_elf32_checked(tc_crt_ram_elf)
        secs_tc_crt = _sections_by_name(elf_tc_crt)
        syms_tc_crt = elf_tc_crt.symbols()
        for ph in elf_tc_crt.program_headers():
            if ph.p_type != elf32_util.PT_LOAD or ph.p_memsz == 0:
                continue
            assert elf32_util.in_ram(ph.p_vaddr, ph.p_memsz, tc_ram_std_ranges), (
                f"tricore_crt0.s + ram-hil-std.x: PT_LOAD VMA 0x{ph.p_vaddr:08x}+{ph.p_memsz} outside RAM"
            )
            if ph.p_filesz > 0:
                assert elf32_util.in_ram(ph.p_paddr, ph.p_filesz, tc_ram_std_ranges), (
                    f"tricore_crt0.s + ram-hil-std.x: PT_LOAD LMA 0x{ph.p_paddr:08x}+{ph.p_filesz} outside RAM"
                )
        assert ".copy_sec" in secs_tc_crt, "tricore_crt0.s + ram-hil-std.x: missing .copy_sec"
        assert syms_tc_crt.get("__copy_table") == secs_tc_crt[".copy_sec"].sh_addr, (
            "tricore_crt0.s + ram-hil-std.x: __copy_table must match .copy_sec address"
        )
        assert _extract_copy_table(elf_tc_crt) == {}, (
            "tricore_crt0.s + ram-hil-std.x: __copy_table must be empty and terminated"
        )
        tc_crt_clear = _extract_clear_table(elf_tc_crt)
        for bss_sec in (".bss", ".sbss", ".sbss3", ".sbss4"):
            s = secs_tc_crt[bss_sec]
            assert tc_crt_clear.get(s.sh_addr) == s.sh_size, (
                f"tricore_crt0.s + ram-hil-std.x: __clear_table mismatch for {bss_sec}"
            )
        if ".mailbox" in secs_tc_crt:
            assert secs_tc_crt[".mailbox"].sh_addr not in tc_crt_clear, (
                "tricore_crt0.s + ram-hil-std.x: .mailbox must not be cleared by __clear_table"
            )

        # 3) bsp/rh850-u2x/start_ram.s (-defsym=RH850_CCRH=1) + bsp/rh850-u2x/ram-hil-u2b.x
        rh_ram_ccrh_o = work / "rh850_start_ram_ccrh.o"
        _run(
            [
                llvm_mc,
                "-triple=rh850-unknown-none-eabi",
                "-mcpu=rh850g4mh",
                "-defsym=RH850_CCRH=1",
                *mc_inc,
                "-filetype=obj",
                str(ROOT / "bsp/rh850-u2x/start_ram.s"),
                "-o",
                str(rh_ram_ccrh_o),
            ]
        )
        parsed_ccrh_obj = _parse_elf32_checked(rh_ram_ccrh_o)
        ccrh_relocs = parsed_ccrh_obj.relocation_symbols()
        for req_sym in ("_rust_main", "__STACK_BEGIN", "__gp", "__tp", "__ep"):
            assert req_sym in ccrh_relocs, (
                f"start_ram.s (RH850_CCRH=1): missing relocation {req_sym}"
            )
        assert "rust_main" not in ccrh_relocs, (
            "start_ram.s (RH850_CCRH=1): must call _rust_main, not rust_main"
        )
        rh_ccrh_ram_fix_s = work / "rh_ccrh_ram_fix.s"
        rh_ccrh_ram_fix_s.write_text(
            '\t.section .text,"ax",@progbits\n'
            "\t.globl _rust_main\n"
            "\t.p2align 2\n"
            "_rust_main:\n"
            "\tmov 0, r10\n"
            "\tjmp [r31]\n"
            '\t.section .rodata,"a",@progbits\n'
            "\t.p2align 2\n"
            "\t.long __halt\n",
            encoding="utf-8",
        )
        rh_ccrh_ram_fix_o = work / "rh_ccrh_ram_fix.o"
        _run(
            [
                llvm_mc,
                "-triple=rh850-unknown-none-eabi",
                "-mcpu=rh850g4mh",
                "-filetype=obj",
                str(rh_ccrh_ram_fix_s),
                "-o",
                str(rh_ccrh_ram_fix_o),
            ]
        )
        rh_ccrh_ram_elf = work / "rh850_start_ram_ccrh.elf"
        _run(
            [
                lld,
                "-flavor",
                "gnu",
                "-T",
                str(ROOT / "bsp/rh850-u2x/ram-hil-u2b.x"),
                str(rh_ram_ccrh_o),
                str(rh_ccrh_ram_fix_o),
                "-o",
                str(rh_ccrh_ram_elf),
            ]
        )
        elf_rh_ccrh = _parse_elf32_checked(rh_ccrh_ram_elf)
        syms_rh_ccrh = elf_rh_ccrh.symbols()
        for ph in elf_rh_ccrh.program_headers():
            if ph.p_type != elf32_util.PT_LOAD or ph.p_memsz == 0:
                continue
            assert elf32_util.in_ram(ph.p_vaddr, ph.p_memsz, rh_ram_ranges), (
                f"start_ram.s (RH850_CCRH=1) + ram-hil-u2b.x: PT_LOAD VMA 0x{ph.p_vaddr:08x}+{ph.p_memsz} outside RAM"
            )
            if ph.p_filesz > 0:
                assert elf32_util.in_ram(ph.p_paddr, ph.p_filesz, rh_ram_ranges), (
                    f"start_ram.s (RH850_CCRH=1) + ram-hil-u2b.x: PT_LOAD LMA 0x{ph.p_paddr:08x}+{ph.p_filesz} outside RAM"
                )
        for req_sym in ("_rust_main", "__halt", "_halt", "__tp", "__ep"):
            assert req_sym in syms_rh_ccrh, (
                f"start_ram.s (RH850_CCRH=1) + ram-hil-u2b.x: missing symbol {req_sym}"
            )
        assert syms_rh_ccrh["__halt"] == syms_rh_ccrh["_halt"], (
            "start_ram.s (RH850_CCRH=1): __halt must alias _halt"
        )
        assert syms_rh_ccrh["__tp"] == 0xFE000000, "ram-hil-u2b.x: __tp must equal ORIGIN(CLUSTER_RAM)"
        assert syms_rh_ccrh["__ep"] == 0xFDE00000, "ram-hil-u2b.x: __ep must equal ORIGIN(LOCAL_RAM)"
        ccrh_dis = _run([llvm_objdump, "-d", "--mcpu=rh850g4mh", str(rh_ccrh_ram_elf)], capture=True).stdout
        for label, pat in (
            ("stack pointer r3", r"\bmov\s+-?(?:0x[0-9a-f]+|\d+),\s*r3\b"),
            ("gp r4", r"\bmov\s+-?(?:0x[0-9a-f]+|\d+),\s*r4\b"),
            ("tp r5", r"\bmov\s+-?(?:0x[0-9a-f]+|\d+),\s*r5\b"),
            ("ep r30", r"\bmov\s+-?(?:0x[0-9a-f]+|\d+),\s*r30\b"),
        ):
            assert re.search(pat, ccrh_dis, re.I), (
                f"start_ram.s (RH850_CCRH=1): disassembly missing {label}"
            )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--static-only",
        action="store_true",
        help="Run static contract checks and mutation self-tests without invoking target LLVM tools.",
    )
    args = parser.parse_args(argv)

    verify_static_contracts(ROOT)
    run_self_test()
    print("[startup-parity] Static contract checks + mutation self-tests PASS (12 linker scripts, 8 startups)")

    if args.static_only:
        return 0

    llvm_mc = os.environ.get("LLVM_MC", str(ROOT / "build/llvm-rustc/bin/llvm-mc"))
    lld = os.environ.get("LLD", str(ROOT / "build/llvm-rustc/bin/lld"))
    llvm_objdump = os.environ.get("LLVM_OBJDUMP", str(ROOT / "build/llvm-rustc/bin/llvm-objdump"))
    for tool in (llvm_mc, lld, llvm_objdump):
        if not os.path.isfile(tool):
            print(f"ERROR: required target tool not found: {tool}", file=sys.stderr)
            return 1

    verify_linked_elfs(llvm_mc, lld, llvm_objdump)
    print(
        "[startup-parity] Linked ELF, --defsym override, weak vector override, SDA/CSA disasm, "
        "and clear/copy table checks PASS"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
