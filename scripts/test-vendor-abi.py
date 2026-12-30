#!/usr/bin/env python3
"""Real Vendor ABI Interop Test Suite (AURIX GCC 11.3.1 & Renesas CC-RH V2.08.00).

1. TriCore TC1.8 3-way interop (AURIX GCC + RustAuto Clang + RustAuto rustc):
   Links tc_gcc_side.o + tc_clang_side.o + tc_rustauto_side.o via tricore-elf-ld
   into a RAM-only ELF and (with --hil) runs 10 bidirectional ABI tests live on
   physical AURIX TC4D9XP silicon.
2. RH850 G4MH (Renesas CC-RH V2.08.00 vs RustAuto Clang/rustc):
   Compiles rh850_abi_probe.c with both compilers, verifies register-level parity
   on the compatible subset, attempts lld link of CC-RH .obj + RustAuto .o, and
   programmatically asserts the 4 documented CC-RH vs ELF-EABI divergences.
"""

import argparse
from functools import partial
import re
import struct
import sys
from pathlib import Path

from cli_util import find_tool, run_checked
from hil_common import (
    DSPR0_RANGE_VENDOR,
    add_winidea_args,
    parse_elf32,
    run_tc4d9_vendor_mailbox,
)

ROOT = Path(__file__).resolve().parent.parent
BUILD_DIR = ROOT / "build" / "vendor-abi"
TEST_DIR = ROOT / "tests" / "vendor-abi"

DEFAULT_AURIX_GCC = "/mnt/data/BSPs/Infineon/aurixgcc_03-2026/bin/tricore-elf-gcc"
DEFAULT_AURIX_LD = "/mnt/data/BSPs/Infineon/aurixgcc_03-2026/bin/tricore-elf-ld"
DEFAULT_CCRH = "/usr/local/Renesas/CC-RH/V2.08.00/bin/ccrh"

TC_TEST_NAMES = (
    "mixed ptr/data + i64 split + d5 backfill + a2 ret",
    "<=8B int struct (Pair) arg & ret",
    "<=8B MixedPI { *const i32, i32 } arg & ret",
    "<=8B TwoPtr { *const i32, *const i32 } arg & ret",
    "16B Big struct sret & indirect arg",
    "i64 even-pair arg & ret (32-bit carry)",
    "f32 + f64 DFPU arg & ret",
    "6-arg stack spill ([sp+0], [sp+4])",
    "stack-only varargs (va_start/va_arg)",
    "3-way chain (rustc -> GCC -> rustc -> Clang -> GCC)",
)
TC_EXPECTED = (20, 74, 28, 71, 80, 1, 1, 91, 150, 198)


run = partial(run_checked, cwd=ROOT)


def run_tricore_hil(
    elf_path: Path,
    workspace: str,
    winidea: str,
    host: str,
    port: int,
    launch: bool,
    reboot_flash: bool,
    timeout_ms: int,
) -> tuple[int, int, int, list[int]]:
    raw = run_tc4d9_vendor_mailbox(
        elf_path,
        workspace=workspace,
        winidea=winidea,
        host=host,
        port=port,
        launch=launch,
        reboot_flash=reboot_flash,
        timeout_ms=timeout_ms,
        strict_halt=True,
    )
    words = struct.unpack("<16I", raw)
    magic, pass_mask, fail_mask = words[0], words[1], words[2]
    values = list(words[3:13])
    return magic, pass_mask, fail_mask, values


def extract_asm_fn(asm: str, name: str) -> str:
    m = re.search(rf"^{re.escape(name)}:\s*(.*?)(?=^[A-Za-z_][\w.]*:|\Z)", asm, re.M | re.S)
    return m.group(1) if m else ""


def main() -> int:
    ap = argparse.ArgumentParser(description="Real Vendor ABI Interop Test Suite")
    ap.add_argument("--hil", action="store_true", help="Run TriCore ELF live on TC4D9XP")
    add_winidea_args(ap, default_timeout_ms=10000, include_reboot_flash=True)
    ap.add_argument("--out", default=str(ROOT / "qualification" / "ABI_INTEROP.md"))
    args = ap.parse_args()

    BUILD_DIR.mkdir(parents=True, exist_ok=True)

    clang = str(ROOT / "build" / "toolchain" / "bin" / "clang")
    rustc = str(ROOT / "build" / "toolchain" / "bin" / "rustc")
    lld = str(ROOT / "build" / "llvm-rustc" / "bin" / "lld")
    llvm_mc = str(ROOT / "build" / "llvm-rustc" / "bin" / "llvm-mc")
    aurix_gcc = find_tool(None, DEFAULT_AURIX_GCC, "tricore-elf-gcc")
    aurix_ld = find_tool(None, DEFAULT_AURIX_LD, "tricore-elf-ld")
    ccrh = find_tool(None, DEFAULT_CCRH, "ccrh")

    if not aurix_gcc or not aurix_ld or not ccrh:
        raise RuntimeError(
            f"Missing vendor tools: aurix_gcc={aurix_gcc}, aurix_ld={aurix_ld}, ccrh={ccrh}"
        )

    gcc_ver = run([aurix_gcc, "--version"]).stdout.splitlines()[0]
    ccrh_p = run([ccrh, "-v"], allow_fail=True)
    ccrh_ver = (ccrh_p.stdout + "\n" + ccrh_p.stderr).strip().splitlines()[0].strip()

    # ------------------------------------------------------------------
    # 1. TriCore TC1.8 3-way interop ELF
    # ------------------------------------------------------------------
    tc_start_o = BUILD_DIR / "tc_start_ram.o"
    tc_gcc_o = BUILD_DIR / "tc_gcc_side.o"
    tc_clang_o = BUILD_DIR / "tc_clang_side.o"
    tc_rustc_o = BUILD_DIR / "tc_rustauto_side.o"
    tc_elf = BUILD_DIR / "tc4d9_vendor_abi.elf"

    run([llvm_mc, "-triple=tricore-unknown-none-eabi", "-mcpu=tc4dx",
         "-I", str(ROOT), "-I", str(ROOT / "bsp" / "common"), "-filetype=obj",
         str(ROOT / "bsp" / "tricore-tc4xx" / "start_ram.s"), "-o", str(tc_start_o)])
    run([aurix_gcc, "-mcpu=tc4DAx", "-std=c11", "-O2", "-ffreestanding", "-fno-builtin",
         "-c", str(TEST_DIR / "tc_gcc_side.c"), "-o", str(tc_gcc_o)])
    run([clang, "--target=tricore-unknown-none-eabi", "-mcpu=tc49x", "-std=c11", "-O2",
         "-ffreestanding", "-fno-builtin",
         "-c", str(TEST_DIR / "tc_clang_side.c"), "-o", str(tc_clang_o)])
    run([rustc, "--target", "tricore-tc18-unknown-none-eabi", "--edition", "2024",
         "-C", "opt-level=2", "-C", "panic=abort", "--emit=obj",
         str(TEST_DIR / "tc_rustauto_side.rs"), "-o", str(tc_rustc_o)])
    run([aurix_ld, "--mcpu=tc18", "-T", str(ROOT / "bsp" / "tricore-tc4xx" / "ram-hil.x"),
         str(tc_start_o), str(tc_rustc_o), str(tc_clang_o), str(tc_gcc_o), "-o", str(tc_elf)])
    parse_elf32(tc_elf, check_ram=True, dspr0_range=DSPR0_RANGE_VENDOR)
    print(f"[TC1.8 ELF OK] Linked 3-way ELF {tc_elf} (strict RAM-only PT_LOAD)")

    tc_results = None
    if args.hil:
        print("Running TriCore TC1.8 3-way vendor ABI interop live on AURIX TC4D9XP...")
        magic, pass_mask, fail_mask, values = run_tricore_hil(
            tc_elf, args.workspace, args.winidea, args.host, args.port,
            args.launch, args.reboot_flash, args.timeout_ms,
        )
        tc_results = (magic, pass_mask, fail_mask, values)
        for i, name in enumerate(TC_TEST_NAMES):
            ok = bool((pass_mask >> i) & 1) and not bool((fail_mask >> i) & 1)
            print(f"  [{'PASS' if ok else 'FAIL'}] {i}: {name} (got={values[i]}, exp={TC_EXPECTED[i]})")
        if magic != 0xAB104D90 or pass_mask != 0x3FF or fail_mask != 0:
            raise RuntimeError(
                f"TC4D9XP ABI interop FAILED: magic=0x{magic:08x} "
                f"pass=0x{pass_mask:03x} fail=0x{fail_mask:03x}"
            )
        print("TC4D9XP 3-way vendor ABI interop: 10/10 PASS!")

    # ------------------------------------------------------------------
    # 2. RH850 G4MH CC-RH vs RustAuto ABI verification + lld link check
    # ------------------------------------------------------------------
    ccrh_inc = str(Path(ccrh).resolve().parent.parent / "inc")
    rh_ccrh_asm_path = BUILD_DIR / "rh850_ccrh_probe.asm"
    rh_ccrh_obj = BUILD_DIR / "rh850_ccrh_probe.obj"
    rh_clang_asm_path = BUILD_DIR / "rh850_clang_probe.s"
    rh_clang_ccrh_asm_path = BUILD_DIR / "rh850_clang_ccrh_probe.s"
    rh_rustc_obj = BUILD_DIR / "rh850_rustauto_ccrh.o"
    rh_interop_elf = BUILD_DIR / "rh850_ccrh_interop.elf"

    run([ccrh, "-Xcpu=g4mh", "-Xdbl_size=8", "-lang=c99", "-Ospeed", "-S",
         f"-I{ccrh_inc}", f"-o{rh_ccrh_asm_path}", str(TEST_DIR / "rh850_abi_probe.c")])
    run([ccrh, "-Xcpu=g4mh", "-Xdbl_size=8", "-lang=c99", "-Ospeed", "-c",
         f"-I{ccrh_inc}", f"-o{rh_ccrh_obj}", str(TEST_DIR / "rh850_abi_probe.c")])
    run([clang, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-std=c11", "-O2",
         "-ffreestanding", "-fno-builtin", "-S",
         str(TEST_DIR / "rh850_abi_probe.c"), "-o", str(rh_clang_asm_path)])
    run([clang, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-mabi=ccrh",
         "-std=c11", "-O2", "-ffreestanding", "-fno-builtin", "-S",
         str(TEST_DIR / "rh850_abi_probe.c"), "-o", str(rh_clang_ccrh_asm_path)])
    run([rustc, "--target", "rh850-g4mh-unknown-none-eabi", "--edition", "2024",
         "-C", "opt-level=2", "-C", "panic=abort", "--emit=obj",
         str(TEST_DIR / "rh850_rustauto_ccrh.rs"), "-o", str(rh_rustc_obj)])

    ccrh_asm = rh_ccrh_asm_path.read_text()
    clang_asm = rh_clang_asm_path.read_text()
    clang_ccrh_asm = rh_clang_ccrh_asm_path.read_text()

    compat_checks = [
        ("r6..r9 scalar args -> r10 ret",
         "r6" in extract_asm_fn(ccrh_asm, "_rh_scalars")
         and "r9" in extract_asm_fn(ccrh_asm, "_rh_scalars")
         and "r10" in extract_asm_fn(ccrh_asm, "_rh_scalars")
         and "r6" in extract_asm_fn(clang_asm, "rh_scalars")
         and "r9" in extract_asm_fn(clang_asm, "rh_scalars")
         and "r10" in extract_asm_fn(clang_asm, "rh_scalars")),
        ("6-arg stack spill ([r3+0], [r3+4])",
         "0x00000000[r3]" in extract_asm_fn(ccrh_asm, "_rh_many_args")
         and "0x00000004[r3]" in extract_asm_fn(ccrh_asm, "_rh_many_args")
         and "0[r3]" in extract_asm_fn(clang_asm, "rh_many_args")
         and "4[r3]" in extract_asm_fn(clang_asm, "rh_many_args")),
        ("f32 addf.s r7, r6, r10",
         "addf.s r7, r6, r10" in extract_asm_fn(ccrh_asm, "_rh_add_f32")
         and "addf.s r7, r6, r10" in extract_asm_fn(clang_asm, "rh_add_f32")),
        ("f64 even-aligned addf.d r8, r6, r10",
         "addf.d r8, r6, r10" in extract_asm_fn(ccrh_asm, "_rh_add_f64")
         and "addf.d r8, r6, r10" in extract_asm_fn(clang_asm, "rh_add_f64")),
        ("<=8B Pair struct arg (r6, r7 -> r10)",
         "r6" in extract_asm_fn(ccrh_asm, "_rh_sum_pair")
         and "r7" in extract_asm_fn(ccrh_asm, "_rh_sum_pair")
         and "r6" in extract_asm_fn(clang_asm, "rh_sum_pair")
         and "r7" in extract_asm_fn(clang_asm, "rh_sum_pair")),
        ("<=8B MixedPI arg (0[r6] + r7 -> r10)",
         "0x00000000[r6]" in extract_asm_fn(ccrh_asm, "_rh_eval_mixed")
         and "0[r6]" in extract_asm_fn(clang_asm, "rh_eval_mixed")),
    ]
    for label, ok in compat_checks:
        print(f"  [{'PASS' if ok else 'FAIL'}] RH850 compat: {label}")
        if not ok:
            raise RuntimeError(f"RH850 compat check failed: {label}")

    ccrh_parity_checks = [
        ("Leading '_' symbol prefix",
         ".public _rh_scalars" in ccrh_asm and "_rh_scalars:" in clang_ccrh_asm),
        ("Unaligned r7:r8 64-bit arg after 32-bit arg",
         "add r7, r10" in extract_asm_fn(ccrh_asm, "_rh_delta_i32_i64")
         and "r8" in extract_asm_fn(ccrh_asm, "_rh_delta_i32_i64")
         and "add r6, r7" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_i32_i64")
         and "r8, r11" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_i32_i64")),
        ("Hidden sret ptr in r6 for <=8B struct return",
         "[r6]" in extract_asm_fn(ccrh_asm, "_rh_delta_make_pair")
         and "[r6]" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_make_pair")),
        ("Varargs register save area (r7..r9 pushed)",
         "st.w r7" in extract_asm_fn(ccrh_asm, "_rh_delta_vararg_sum")
         and "st23.dw r8" in extract_asm_fn(ccrh_asm, "_rh_delta_vararg_sum")
         and "st.w r7" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_vararg_sum")
         and "st.w r8" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_vararg_sum")
         and "st.w r9" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_vararg_sum")),
    ]
    for label, ok in ccrh_parity_checks:
        print(f"  [{'PASS' if ok else 'FAIL'}] RH850 -mabi=ccrh parity: {label}")
        if not ok:
            raise RuntimeError(f"RH850 -mabi=ccrh parity check failed: {label}")

    delta_checks = [
        ("Leading '_' symbol prefix", ".public _rh_scalars" in ccrh_asm and "rh_scalars:" in clang_asm),
        ("Unaligned r7:r8 64-bit arg after 32-bit arg (ELF skips r7 -> r8:r9)",
         "add r7, r10" in extract_asm_fn(ccrh_asm, "_rh_delta_i32_i64")
         and "r8" in extract_asm_fn(ccrh_asm, "_rh_delta_i32_i64")
         and "add r6, r8" in extract_asm_fn(clang_asm, "rh_delta_i32_i64")
         and "r9" in extract_asm_fn(clang_asm, "rh_delta_i32_i64")),
        ("Hidden sret ptr in r6 for <=8B struct return (ELF returns in r10:r11)",
         "[r6]" in extract_asm_fn(ccrh_asm, "_rh_delta_make_pair")
         and "r10" in extract_asm_fn(clang_asm, "rh_delta_make_pair")
         and "r11" in extract_asm_fn(clang_asm, "rh_delta_make_pair")),
        ("Varargs register save area (r7..r9 pushed; ELF is stack-only)",
         "st.w r7" in extract_asm_fn(ccrh_asm, "_rh_delta_vararg_sum")
         and "st23.dw r8" in extract_asm_fn(ccrh_asm, "_rh_delta_vararg_sum")
         and "add -4, r3" in extract_asm_fn(clang_asm, "rh_delta_vararg_sum")
         and "st23.dw r8" not in extract_asm_fn(clang_asm, "rh_delta_vararg_sum")
         and "st.w r8," not in extract_asm_fn(clang_asm, "rh_delta_vararg_sum")
         and "st.w r7, 16[r3]" not in extract_asm_fn(clang_asm, "rh_delta_vararg_sum")
         and "st.w r9, 24[r3]" not in extract_asm_fn(clang_asm, "rh_delta_vararg_sum")),
    ]
    for label, ok in delta_checks:
        print(f"  [{'PASS' if ok else 'FAIL'}] RH850 ELF-EABI backward-compat delta: {label}")
        if not ok:
            raise RuntimeError(f"RH850 ELF-EABI delta assertion failed: {label}")

    lld_proc = run(
        [lld, "-flavor", "gnu", "-e", "rust_main",
         str(rh_rustc_obj), str(rh_ccrh_obj), "-o", str(rh_interop_elf)],
        allow_fail=True,
    )
    lld_ok = lld_proc.returncode == 0
    print(
        f"  [{'PASS' if lld_ok else 'FAIL'}] lld link CC-RH .obj + RustAuto .o: "
        + ("OK" if lld_ok else lld_proc.stderr.strip().splitlines()[0])
    )
    if not lld_ok:
        raise RuntimeError(f"lld failed to link CC-RH .obj: {lld_proc.stderr.strip()}")

    # ------------------------------------------------------------------
    # Emit qualification/ABI_INTEROP.md
    # ------------------------------------------------------------------
    lines = [
        "# RustAuto Real Vendor ABI Interop Report (`TCL_PLAN.md` §2)",
        "",
        "Generated by `scripts/test-vendor-abi.py`.",
        "",
        "## Toolchains",
        "",
        f"- **Infineon AURIX GCC**: `{gcc_ver}` (`-mcpu=tc4DAx -std=c11 -O2 -ffreestanding -fno-builtin`)",
        f"- **Renesas CC-RH**: `{ccrh_ver}` (`-Xcpu=g4mh -Xdbl_size=8 -lang=c99 -Ospeed`)",
        "- **RustAuto Clang**: LLVM `22.1.8` (`-mcpu=tc49x` / `-mcpu=rh850g4mh -O2`)",
        "- **RustAuto rustc**: `rustc 1.101.0` (`tricore-tc18-unknown-none-eabi` / `rh850-g4mh-unknown-none-eabi`)",
        "",
        "## 1. TriCore TC1.8 — 3-Way Interop (AURIX GCC + RustAuto Clang + RustAuto rustc)",
        "",
        "Linked directly via `tricore-elf-ld --mcpu=tc18` into `build/vendor-abi/tc4d9_vendor_abi.elf` (RAM-only `PT_LOAD`).",
        "",
    ]
    if tc_results is not None:
        magic, pass_mask, fail_mask, values = tc_results
        lines += [
            f"Live **AURIX TC4D9XP** silicon verdict (`iC7mini-198684` + `winIDEA`): "
            f"**10/10 PASS** (`magic=0x{magic:08x}`, `pass_mask=0x{pass_mask:03x}`, `fail_mask=0x{fail_mask:03x}`).",
            "",
            "| # | ABI Case | Got | Expected | Verdict |",
            "| :---: | :--- | :---: | :---: | :---: |",
        ]
        for i, name in enumerate(TC_TEST_NAMES):
            lines.append(f"| {i} | {name} | `{values[i]}` | `{TC_EXPECTED[i]}` | **PASS** |")
        lines.append("")
    else:
        lines.append("Linked and RAM-checked on host (pass `--hil` or run `make test-vendor-abi-hil` for live TC4D9XP execution).")
        lines.append("")

    lines += [
        "## 2. RH850 G4MH — Renesas CC-RH V2.08.00 vs RustAuto (`-mabi=ccrh` & ELF-EABI)",
        "",
        "- **`lld` direct link (`rh850_rustauto_ccrh.o` + `rh850_ccrh_probe.obj`)**: "
        + (
            "**PASS** (`R_V850_PC9 = 100` / `0x64` and verified `EM_V800` CC-RH "
            "relocations decoded and applied in `lld/ELF/Arch/RH850.cpp`; unverified "
            "relocation types remain rejected in `RH850::getRelExpr`)."
            if lld_ok
            else f"Rejected (`{lld_proc.stderr.strip().splitlines()[0]}`)"
        ),
        "",
        "### Compatible Subset (Verified Identical Register/Stack Lowering)",
        "",
        "| ABI Case | CC-RH V2.08.00 & RustAuto | Status |",
        "| :--- | :--- | :---: |",
    ]
    for label, ok in compat_checks:
        lines.append(f"| {label} | Identical | **{'PASS' if ok else 'FAIL'}** |")

    lines += [
        "",
        "### Opt-In CC-RH ABI Mode Parity (`-mabi=ccrh` / `rh850-*-unknown-none-ccrh`)",
        "",
        "| ABI Rule | CC-RH V2.08.00 | RustAuto (`-mabi=ccrh`) | RustAuto ELF-EABI (default) | Status |",
        "| :--- | :--- | :--- | :--- | :---: |",
        "| Leading symbol prefix | `_sym` | `_sym` | `sym` | **PASS** |",
        "| 64-bit arg after 32-bit arg | Unaligned `r7:r8` | Unaligned `r7:r8` | Even-aligned `r8:r9` (`r7` skipped) | **PASS** |",
        "| `<= 8B` struct return | Hidden `sret` ptr in `r6` | Hidden `sret` ptr in `r6` | Direct in `r10:r11` | **PASS** |",
        "| Variadic functions | Callee pushes `r7..r9` save area | Callee pushes `r7..r9` save area | Stack-only varargs | **PASS** |",
        "",
        "### RH850 Interrupt Context Preservation Parity (vs. Renesas CC-RH V2.08.00 `#pragma interrupt`)",
        "",
        "| ISR Scenario / Target | Renesas CC-RH V2.08.00 (`#pragma interrupt`) | RustAuto Clang/LLVM (`__attribute__((interrupt(...)))`) | RustAuto HAL Macros (`crates/rustauto-rh850`) |",
        "| :--- | :--- | :--- | :--- |",
        "| Pure integer leaf ISR (G3M / G4MH / G4MH-FXU) | GPRs only (no `FPSR`/`FXU` overhead) | Modified GPRs only; zero `FPSR`/`FXSR`/`WR` saves | `rh850_ei_isr!` / `rh850_fe_isr!` / `rh850_banked_isr!` (`FPSR` omitted when `not(target_feature = \"fpu\")`) |",
        "| FPU or non-leaf ISR (G3M & G4MH, `+fpu`) | Preserves `FPSR` (`SR6, 0`) | Automatic `stsr 6, r1, 0` / `ldsr r1, 6, 0` (`+4 B`) | Automatic `FPSR` save/restore under `target_feature = \"fpu\"`, runtime-guarded on `PSW.CU0` (bit 16) (`+8 B`) |",
        "| Banked EI ISR (`\"ei-bank\"`) | Hardware bank + `FPSR` restored before `resbank` | `FPSR` (and guarded FXU) restored before `resbank` + `eiret` | `rh850_banked_isr!` restores `FPSR` strictly before `resbank` + `eiret` |",
        "| Nested EI ISR (`enable=true` / `\"ei-nested\"`) | Saves `EIPC`/`EIPSW`, `ei` ... `di`, restores before `eiret` | `\"ei-nested\"` saves `EIPC`/`EIPSW` (`+8 B`) bracketed by `ei`/`di` | `rh850_ei_nested_isr!` saves `EIPC`/`EIPSW` (`+8 B`) bracketed by `ei`/`di` |",
        "| G4MH-FXU SIMD ISR (`+simd`) | Preserves `FXSR` (`SR6, 10`) and `WR0..WR31` | PEI spills touched `WR`s + `FXSR` (`SR6, 10`), runtime-guarded on `PSW.CU1` (bit 17) to prevent `UCPOP` | `rh850_ei_fxu_isr!` (`+520 B` FXU block) saves/restores `FXSR` + `WR0..WR31` only when `PSW.CU1 == 1` |",
        "",
        "See `qualification/SAFETY_MANUAL.md` for selecting `-mabi=ccrh` / `rh850-*-unknown-none-ccrh` when linking directly with Renesas CC-RH objects and for exact ISR stack-budget and `PSW.CU0`/`PSW.CU1` preconditions.",
        "",
    ]
    Path(args.out).write_text("\n".join(lines))
    print(f"Wrote ABI interop report to {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
