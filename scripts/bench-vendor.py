#!/usr/bin/env python3
"""Apples-to-apples Vendor Baseline Benchmark Suite (TriCore TC1.8 & RH850 G4MH).

Compares:
  - TriCore TC1.8 (live AURIX TC4D9XP silicon, CCNT/ICNT/IPC + .text bytes):
      Infineon AURIX GCC (-O2, -Os) vs RustAuto Clang (-O2, -Oz) vs RustAuto rustc (-O2, -Oz)
  - RH850 G4MH (host object .text/.rodata + per-function bytes):
      Renesas CC-RH (-Odefault, -Ospeed, -Osize) vs RustAuto Clang (-O2, -Oz) vs RustAuto rustc (-O2, -Oz)
"""

import argparse
import os
import shutil
import struct
import subprocess
import sys
from pathlib import Path

from hil_common import (
    DSPR0_RANGE_VENDOR,
    MAILBOX_ADDR,
    WinIdeaSession,
    add_winidea_args,
    parse_elf32,
)

ROOT = Path(__file__).resolve().parent.parent
BUILD_DIR = ROOT / "build" / "bench-vendor"

KERNELS = ("bench_coremark", "bench_crc32", "bench_fir", "bench_dfpu")
DEFAULT_AURIX_GCC = "/mnt/data/BSPs/Infineon/aurixgcc_03-2026/bin/tricore-elf-gcc"
DEFAULT_CCRH = "/usr/local/Renesas/CC-RH/V2.08.00/bin/ccrh"


def find_tool(override: str | None, default_path: str, name: str) -> str | None:
    if override:
        return override if os.path.isfile(override) and os.access(override, os.X_OK) else None
    if os.path.isfile(default_path) and os.access(default_path, os.X_OK):
        return default_path
    return shutil.which(name)


def run(cmd: list[str], allow_fail: bool = False) -> subprocess.CompletedProcess:
    proc = subprocess.run(cmd, cwd=ROOT, text=True, capture_output=True)
    if proc.returncode != 0 and not allow_fail:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd)}\n"
            f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    return proc


def obj_text_and_funcs(path: Path) -> tuple[int, int, dict[str, int]]:
    elf = parse_elf32(
        path,
        check_ram=False,
        dspr0_range=DSPR0_RANGE_VENDOR,
        include_sections=True,
    )
    secs = elf.section_sizes
    sym_sizes = elf.symbol_sizes
    text_sz = sum(sz for name, sz in secs.items() if name == ".text" or name.startswith(".text."))
    ro_sz = sum(
        sz for name, sz in secs.items() if name == ".rodata" or name.startswith(".rodata.")
    )
    funcs = {k: sym_sizes.get(k, 0) for k in KERNELS}
    # CC-RH emits leading underscore on C symbols (_bench_coremark) in some ABIs.
    for k in KERNELS:
        if funcs[k] == 0 and f"_{k}" in sym_sizes:
            funcs[k] = sym_sizes[f"_{k}"]
    if text_sz == 0:
        text_sz = sum(funcs.values())
    return text_sz, ro_sz, funcs


def run_tricore_hil(
    elfs: list[tuple[str, Path]],
    workspace: str,
    winidea: str,
    host: str,
    port: int,
    launch: bool,
    reboot_flash: bool,
    timeout_ms: int,
) -> dict[str, dict[str, int]]:
    results: dict[str, dict[str, int]] = {}
    fields = (
        "magic",
        "coremark_crc",
        "coremark_ccnt",
        "coremark_icnt",
        "crc32_crc",
        "crc32_ccnt",
        "crc32_icnt",
        "fir_crc",
        "fir_ccnt",
        "fir_icnt",
        "dfpu_crc",
        "dfpu_ccnt",
        "dfpu_icnt",
        "cctrl_active",
        "reserved0",
        "reserved1",
    )

    with WinIdeaSession(
        workspace=workspace,
        winidea=winidea,
        host=host,
        port=port,
        launch=launch,
    ) as session:
        for label, elf_path in elfs:
            elf = parse_elf32(
                elf_path,
                check_ram=True,
                dspr0_range=DSPR0_RANGE_VENDOR,
                symbols=("_halt",),
            )
            halt_addr = elf.symbols["_halt"]
            session.halt_cpu0(reset=True)
            session.write_segments(elf.segments)
            session.zero_mailbox(64)
            session.set_entry(elf.entry)

            stopped = session.run_to_halt(halt_addr, timeout_ms, allow_fallback=False)
            pc_post = session.read_register("PC")
            if not stopped or pc_post != halt_addr:
                raise RuntimeError(
                    f"{label}: failed to stop at _halt=0x{halt_addr:08x} "
                    f"(stopped={stopped}, PC=0x{pc_post:08x})"
                )

            raw = session.read_memory(MAILBOX_ADDR, 64)
            got = dict(zip(fields, struct.unpack("<16I", raw)))
            if got["magic"] != 0xBE4C04D9:
                raise RuntimeError(f"{label}: bad mailbox magic 0x{got['magic']:08x}")
            results[label] = got
            total_cc = (
                got["coremark_ccnt"] + got["crc32_ccnt"] + got["fir_ccnt"] + got["dfpu_ccnt"]
            )
            print(
                f"  [TC4D9XP PASS] {label:22s} total={total_cc:>8d} cyc "
                f"(coremark={got['coremark_ccnt']}, crc32={got['crc32_ccnt']}, "
                f"fir={got['fir_ccnt']}, dfpu={got['dfpu_ccnt']})"
            )

        if reboot_flash:
            session.reboot_flash()
        return results


def fmt_delta(val: int, ref: int | None) -> str:
    if ref is None or ref == 0:
        return "baseline"
    pct = (val - ref) * 100.0 / ref
    return f"{pct:+.1f}%"


def main() -> int:
    ap = argparse.ArgumentParser(description="Vendor baseline benchmark comparison")
    ap.add_argument("--aurix-gcc", default=None)
    ap.add_argument("--ccrh", default=None)
    ap.add_argument("--skip-hil", action="store_true")
    add_winidea_args(ap, default_timeout_ms=10000, include_reboot_flash=True)
    ap.add_argument("--out", default=str(ROOT / "qualification" / "BENCHMARKS.md"))
    args = ap.parse_args()

    BUILD_DIR.mkdir(parents=True, exist_ok=True)

    clang = str(ROOT / "build" / "toolchain" / "bin" / "clang")
    rustc = str(ROOT / "build" / "toolchain" / "bin" / "rustc")
    lld = str(ROOT / "build" / "llvm-rustc" / "bin" / "lld")
    llvm_mc = str(ROOT / "build" / "llvm-rustc" / "bin" / "llvm-mc")
    aurix_gcc = find_tool(args.aurix_gcc, DEFAULT_AURIX_GCC, "tricore-elf-gcc")
    ccrh = find_tool(args.ccrh, DEFAULT_CCRH, "ccrh")

    print(f"RustAuto clang : {clang}")
    print(f"RustAuto rustc : {rustc}")
    print(f"AURIX GCC      : {aurix_gcc or 'NOT FOUND (skipping)'}")
    print(f"Renesas CC-RH  : {ccrh or 'NOT FOUND (skipping)'}")

    bench_c = str(ROOT / "benchmarks" / "vendor_bench.c")
    bench_rs = str(ROOT / "benchmarks" / "vendor_bench.rs")
    bench_h_dir = str(ROOT / "benchmarks")
    tc_harness_c = str(ROOT / "benchmarks" / "tc4d9_bench_harness.c")
    tc_start_s = str(ROOT / "bsp" / "tricore-tc4xx" / "start_ram.s")
    tc_ld = str(ROOT / "bsp" / "tricore-tc4xx" / "ram-hil.x")

    # ------------------------------------------------------------------
    # Build TriCore TC1.8 benchmark ELFs sharing identical harness/startup
    # ------------------------------------------------------------------
    tc_start_o = BUILD_DIR / "tc_start_ram.o"
    tc_harness_o = BUILD_DIR / "tc_harness.o"
    run([llvm_mc, "-triple=tricore-unknown-none-eabi", "-mcpu=tc4dx", "-I", str(ROOT), "-I", str(ROOT / "bsp" / "common"), "-filetype=obj", tc_start_s, "-o", str(tc_start_o)])
    run([clang, "--target=tricore-unknown-none-eabi", "-mcpu=tc49x", "-std=c11", "-O2", "-ffreestanding", "-I", bench_h_dir, "-c", tc_harness_c, "-o", str(tc_harness_o)])

    tricore_ld = find_tool(
        None,
        "/mnt/data/BSPs/Infineon/aurixgcc_03-2026/bin/tricore-elf-ld",
        "tricore-elf-ld",
    )
    tc_specs: list[tuple[str, Path, list[str], bool]] = []
    if aurix_gcc:
        for opt in ("-O2", "-Os"):
            obj = BUILD_DIR / f"tc_aurix_gcc_{opt[1:]}.o"
            tc_specs.append(
                (
                    f"AURIX GCC {opt}",
                    obj,
                    [aurix_gcc, "-mcpu=tc4DAx", "-std=c11", opt, "-ffreestanding", "-fno-builtin", "-I", bench_h_dir, "-c", bench_c, "-o", str(obj)],
                    True,
                )
            )
    for opt in ("-O2", "-Oz"):
        obj = BUILD_DIR / f"tc_rustauto_clang_{opt[1:]}.o"
        tc_specs.append(
            (
                f"RustAuto Clang {opt}",
                obj,
                [clang, "--target=tricore-unknown-none-eabi", "-mcpu=tc49x", "-std=c11", opt, "-ffreestanding", "-fno-builtin", "-I", bench_h_dir, "-c", bench_c, "-o", str(obj)],
                False,
            )
        )
    for opt, rflag in (("-O2", "2"), ("-Oz", "z")):
        obj = BUILD_DIR / f"tc_rustauto_rustc_{opt[1:]}.o"
        tc_specs.append(
            (
                f"RustAuto rustc {opt}",
                obj,
                [rustc, "--target", "tricore-tc18-unknown-none-eabi", "--edition", "2024", "-C", f"opt-level={rflag}", "-C", "panic=abort", "--emit=obj", bench_rs, "-o", str(obj)],
                False,
            )
        )

    tc_elfs: list[tuple[str, Path]] = []
    tc_obj_sizes: dict[str, tuple[int, int, dict[str, int]]] = {}
    for label, obj, cmd, use_gcc_ld in tc_specs:
        run(cmd)
        tc_obj_sizes[label] = obj_text_and_funcs(obj)
        elf = obj.with_suffix(".elf")
        if use_gcc_ld and tricore_ld:
            run([tricore_ld, "--mcpu=tc18", "-T", tc_ld, str(tc_start_o), str(tc_harness_o), str(obj), "-o", str(elf)])
        else:
            run([lld, "-flavor", "gnu", "-T", tc_ld, str(tc_start_o), str(tc_harness_o), str(obj), "-o", str(elf)])
        parse_elf32(elf, check_ram=True, dspr0_range=DSPR0_RANGE_VENDOR)  # enforces strict RAM-only PT_LOAD
        tc_elfs.append((label, elf))
        txt, ro, _funcs = tc_obj_sizes[label]
        print(f"  [TC1.8 ELF OK] {label:22s} .text={txt:5d} B  .rodata={ro:4d} B")

    tc_hil: dict[str, dict[str, int]] = {}
    if not args.skip_hil:
        print("Running TriCore TC1.8 benchmarks live on AURIX TC4D9XP silicon...")
        tc_hil = run_tricore_hil(
            tc_elfs,
            args.workspace,
            args.winidea,
            args.host,
            args.port,
            args.launch,
            args.reboot_flash,
            args.timeout_ms,
        )
        # Verify bit-exact checksum parity across all compilers & languages.
        ref_label = tc_elfs[0][0]
        ref_crcs = {k: tc_hil[ref_label][f"{k.removeprefix('bench_')}_crc"] for k in KERNELS}
        print(f"Reference checksums ({ref_label}): " + ", ".join(f"{k}=0x{v:08x}" for k, v in ref_crcs.items()))
        for label, got in tc_hil.items():
            for k in KERNELS:
                key = f"{k.removeprefix('bench_')}_crc"
                if got[key] != ref_crcs[k]:
                    raise RuntimeError(
                        f"CHECKSUM MISMATCH on {label} {k}: got=0x{got[key]:08x} != ref=0x{ref_crcs[k]:08x}"
                    )
        print("ALL TriCore TC1.8 benchmark checksums match bit-for-bit across all builds!")

    # ------------------------------------------------------------------
    # Build RH850 G4MH benchmark objects (host size & per-function)
    # ------------------------------------------------------------------
    rh_specs: list[tuple[str, Path, list[str]]] = []
    if ccrh:
        ccrh_inc = str(Path(ccrh).resolve().parent.parent / "inc")
        for opt in ("-Odefault", "-Ospeed", "-Osize"):
            obj = BUILD_DIR / f"rh_ccrh_{opt[1:]}.obj"
            rh_specs.append(
                (
                    f"Renesas CC-RH {opt}",
                    obj,
                    [ccrh, "-Xcpu=g4mh", "-Xdbl_size=8", "-lang=c99", "-c", opt, f"-I{ccrh_inc}", f"-I{bench_h_dir}", f"-o{obj}", bench_c],
                )
            )
    for opt in ("-O2", "-Oz"):
        obj = BUILD_DIR / f"rh_rustauto_clang_{opt[1:]}.o"
        rh_specs.append(
            (
                f"RustAuto Clang {opt}",
                obj,
                [clang, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-std=c11", opt, "-ffreestanding", "-fno-builtin", "-I", bench_h_dir, "-c", bench_c, "-o", str(obj)],
            )
        )
    for opt, rflag in (("-O2", "2"), ("-Oz", "z")):
        obj = BUILD_DIR / f"rh_rustauto_rustc_{opt[1:]}.o"
        rh_specs.append(
            (
                f"RustAuto rustc {opt}",
                obj,
                [rustc, "--target", "rh850-g4mh-unknown-none-eabi", "--edition", "2024", "-C", f"opt-level={rflag}", "-C", "panic=abort", "--emit=obj", bench_rs, "-o", str(obj)],
            )
        )

    rh_obj_sizes: dict[str, tuple[int, int, dict[str, int]]] = {}
    for label, obj, cmd in rh_specs:
        run(cmd)
        rh_obj_sizes[label] = obj_text_and_funcs(obj)
        txt, ro, funcs = rh_obj_sizes[label]
        print(f"  [G4MH OBJ OK]  {label:22s} .text={txt:5d} B  .rodata={ro:4d} B  funcs={funcs}")

    # ------------------------------------------------------------------
    # Emit Markdown report
    # ------------------------------------------------------------------
    gcc_ver = (
        run([aurix_gcc, "--version"]).stdout.splitlines()[0] if aurix_gcc else "not installed"
    )
    if ccrh:
        ccrh_p = run([ccrh, "-v"], allow_fail=True)
        ccrh_lines = (ccrh_p.stdout + "\n" + ccrh_p.stderr).strip().splitlines()
        ccrh_ver = ccrh_lines[0].strip() if ccrh_lines else "CC-RH"
    else:
        ccrh_ver = "not installed"

    lines = [
        "# RustAuto Vendor Baseline Benchmarks (`KB-003`)",
        "",
        "Apples-to-apples code-size and live-silicon cycle/IPC comparison generated by",
        "`scripts/bench-vendor.py` using identical freestanding C11 (`benchmarks/vendor_bench.c`)",
        "and 1:1 `#![no_std]` Rust (`benchmarks/vendor_bench.rs`) kernels.",
        "",
        "## Toolchains Compared",
        "",
        f"- **Infineon AURIX GCC**: `{gcc_ver}` (`-mcpu=tc4DAx -std=c11 -ffreestanding -fno-builtin`)",
        f"- **Renesas CC-RH**: `{ccrh_ver}` (`-Xcpu=g4mh -Xdbl_size=8`)",
        "- **RustAuto Clang**: LLVM `22.1.8` (`-mcpu=tc49x` / `-mcpu=rh850g4mh`, `-std=c11 -ffreestanding -fno-builtin`)",
        "- **RustAuto rustc**: `rustc 1.100.1` + LLVM `22.1.8` (`tricore-tc18-unknown-none-eabi` / `rh850-g4mh-unknown-none-eabi`)",
        "",
        "## 1. TriCore TC1.8 (Live AURIX TC4D9XP Silicon, RAM-Only `PSPR0`/`DSPR0`)",
        "",
    ]

    if tc_hil:
        tc_ref_cyc = None
        tc_ref_txt = None
        for label, _ in tc_elfs:
            if label == "AURIX GCC -O2":
                g = tc_hil[label]
                tc_ref_cyc = (
                    g["coremark_ccnt"] + g["crc32_ccnt"] + g["fir_ccnt"] + g["dfpu_ccnt"]
                )
                tc_ref_txt = tc_obj_sizes[label][0]
                break

        lines += [
            "All 6 builds share the exact same `start_ram.s`, `tc4d9_bench_harness.c`, and",
            "`ram-hil.x` layout, executed live via `iC7mini-198684` + `winIDEA` with hardware",
            "`CCTRL.CE=1` `CCNT` (`0xFC04`) / `ICNT` (`0xFC08`) counters. All 4 kernel checksums",
            "matched bit-for-bit across every build.",
            "",
            "| Compiler / Flags | `.text` (B) | vs GCC `-O2` | CoreMark (cyc) | CRC32 (cyc) | FIR (cyc) | DFPU (cyc) | Total (cyc) | vs GCC `-O2` | IPC |",
            "| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |",
        ]
        for label, _ in tc_elfs:
            txt, _ro, _f = tc_obj_sizes[label]
            g = tc_hil[label]
            tot_c = g["coremark_ccnt"] + g["crc32_ccnt"] + g["fir_ccnt"] + g["dfpu_ccnt"]
            tot_i = g["coremark_icnt"] + g["crc32_icnt"] + g["fir_icnt"] + g["dfpu_icnt"]
            ipc = tot_i / tot_c if tot_c else 0.0
            lines.append(
                f"| **{label}** | `{txt}` | {fmt_delta(txt, tc_ref_txt)} | "
                f"`{g['coremark_ccnt']:,}` | `{g['crc32_ccnt']:,}` | `{g['fir_ccnt']:,}` | "
                f"`{g['dfpu_ccnt']:,}` | **`{tot_c:,}`** | {fmt_delta(tot_c, tc_ref_cyc)} | "
                f"`{ipc:.2f}` |"
            )

        ref_label = tc_elfs[0][0]
        rg = tc_hil[ref_label]
        lines += [
            "",
            f"Verified checksums (all 6 builds identical): "
            f"`coremark=0x{rg['coremark_crc']:08x}`, `crc32=0x{rg['crc32_crc']:08x}`, "
            f"`fir=0x{rg['fir_crc']:08x}`, `dfpu=0x{rg['dfpu_crc']:08x}`.",
            "",
        ]
    else:
        lines += [
            "| Compiler / Flags | `.text` (B) | `.rodata` (B) | `coremark` (B) | `crc32` (B) | `fir` (B) | `dfpu` (B) |",
            "| :--- | :---: | :---: | :---: | :---: | :---: | :---: |",
        ]
        for label, _ in tc_elfs:
            txt, ro, funcs = tc_obj_sizes[label]
            lines.append(
                f"| **{label}** | `{txt}` | `{ro}` | `{funcs['bench_coremark']}` | "
                f"`{funcs['bench_crc32']}` | `{funcs['bench_fir']}` | `{funcs['bench_dfpu']}` |"
            )
        lines.append("")

    lines += [
        "## 2. RH850 G4MH (Object Code Size — Hardware Execution Awaits Debug Probe)",
        "",
        "| Compiler / Flags | `.text` (B) | vs CC-RH `-Ospeed` | `.rodata` (B) | `coremark` (B) | `crc32` (B) | `fir` (B) | `dfpu` (B) |",
        "| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |",
    ]
    rh_ref_txt = rh_obj_sizes["Renesas CC-RH -Ospeed"][0] if "Renesas CC-RH -Ospeed" in rh_obj_sizes else None
    for label, _obj, _cmd in rh_specs:
        txt, ro, funcs = rh_obj_sizes[label]
        lines.append(
            f"| **{label}** | `{txt}` | {fmt_delta(txt, rh_ref_txt)} | `{ro}` | "
            f"`{funcs['bench_coremark']}` | `{funcs['bench_crc32']}` | "
            f"`{funcs['bench_fir']}` | `{funcs['bench_dfpu']}` |"
        )

    lines += [
        "",
        "## Notes",
        "",
        "- Both AURIX GCC and RustAuto Clang compile `benchmarks/vendor_bench.c` with",
        "  `-ffreestanding -fno-builtin` so neither substitutes library calls.",
        "- Live RH850/U2B24E cycle counts (`TSCOUNTL`/`TSCOUNTH`) remain pending an RH850",
        "  debug probe (`KB-001`, `KB-003`).",
        "- Reproduce: `make bench-vendor-hil` (live TC4D9XP) or `make bench-vendor` (host size-only).",
        "",
    ]

    report = "\n".join(lines)
    Path(args.out).write_text(report)
    print("\n" + report)
    print(f"Wrote benchmark report to {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
