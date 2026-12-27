#!/usr/bin/env python3
"""AURIX iLLD / TASKING ABI, Intrinsics & Linker-Script Interop Test Suite.

1. Validates scripts/lsl-to-ld.py --self-test (TASKING .lsl -> GNU .ld + ld.lld link).
2. Compiles tests/illd-interop/illd_probe.c + illd_main.c with RustAuto Clang
   (TC1.6.2 QEMU tc37x + TC1.8 RAM-only HIL tc4dx) and verifies:
   - iLLD SFR bitfield union, IfxCpu_IntrinsicsRustAuto.h (__mfcr, __ldmst,
     __imaskldmst, __swap, __cmpAndSwap, __swapmskw, __extru, __extr, __ins,
     __insn, __satb/__satbu/__sath/__sathu, __crc32, __disable_and_save/__restore),
     A0/A1/A8/A9 SDA qualifiers, TASKING EABI corner cases (fnptr, Pair, MixedPI,
     Big sret, varargs).
   - Links with aurix-tc4dx-illd.ld (ld.lld), checks __A0_MEM..__A9_MEM,
     __CSA0_END, __USTACK0, __clear_table, __copy_table symbols.
   - Runs live on QEMU tc37x (asserting d2 == 0x3ff).
   - With --hil, runs live on physical AURIX TC4D9XP silicon (RAM-only).
   - When tricore-elf-ld is installed, verifies AURIX GCC + RustAuto Clang link.
"""

from __future__ import annotations

import argparse
import importlib.util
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
BUILD_DIR = ROOT / "build" / "illd-interop"
TEST_DIR = ROOT / "tests" / "illd-interop"
CLANG = ROOT / "build" / "toolchain" / "bin" / "clang"
LLVM_MC = ROOT / "build" / "llvm-rustc" / "bin" / "llvm-mc"
LLD = ROOT / "build" / "llvm-rustc" / "bin" / "lld"
LLVM_NM = ROOT / "build" / "llvm-rustc" / "bin" / "llvm-nm"
LLVM_OBJDUMP = ROOT / "build" / "llvm-rustc" / "bin" / "llvm-objdump"
DEFAULT_AURIX_LD = "/mnt/data/BSPs/Infineon/aurixgcc_03-2026/bin/tricore-elf-ld"


def run(cmd: list[str]) -> subprocess.CompletedProcess:
    proc = subprocess.run(cmd, cwd=ROOT, text=True, capture_output=True)
    if proc.returncode != 0:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd)}\n"
            f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    return proc


def load_qemu_helper():
    spec = importlib.util.spec_from_file_location("cd", ROOT / "scripts" / "c-differential-qemu.py")
    mod = importlib.util.module_from_spec(spec)
    assert spec and spec.loader
    spec.loader.exec_module(mod)
    return mod


def run_hil(elf_path: Path, workspace: str, winidea: str, host: str, port: int, launch: bool,
            reboot_flash: bool, timeout_ms: int) -> tuple[int, int, int, int]:
    elf = parse_elf32(
        elf_path,
        check_ram=True,
        dspr0_range=DSPR0_RANGE_VENDOR,
        symbols=("_halt",),
    )
    halt_addr = elf.symbols.get("_halt")
    if halt_addr is None:
        try:
            out_nm = run([str(LLVM_NM), str(elf_path)]).stdout
            for line in out_nm.splitlines():
                parts = line.strip().split()
                if len(parts) >= 3 and parts[2] == "_halt":
                    halt_addr = int(parts[0], 16)
                    break
        except Exception:
            pass

    with WinIdeaSession(
        workspace=workspace,
        winidea=winidea,
        host=host,
        port=port,
        launch=launch,
    ) as session:
        session.halt_cpu0(reset=True)
        session.write_segments(elf.segments, zero_bss=True)
        session.zero_mailbox(32)
        session.set_entry(elf.entry)
        session.run_to_halt(
            halt_addr,
            timeout_ms,
            fallback_wait_ms=min(timeout_ms, 500),
            fallback_sleep_s=0.5,
            log_note=False,
        )
        raw = session.read_memory(MAILBOX_ADDR, 16)
        magic, got, exp, ok = struct.unpack("<IIII", raw)
        if reboot_flash:
            session.reboot_flash()
        return magic, got, exp, ok


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--hil", action="store_true", help="Execute live on TC4D9XP")
    add_winidea_args(ap, default_timeout_ms=5000, include_reboot_flash=True)
    args = ap.parse_args()

    BUILD_DIR.mkdir(parents=True, exist_ok=True)

    # 1. TASKING LSL -> GNU ld translator self-test
    run([sys.executable, str(ROOT / "scripts" / "lsl-to-ld.py"), "--self-test"])
    print("[illd-interop] lsl-to-ld.py --self-test PASS")

    # 2. Verify iLLD/TASKING linker script link on tc4dx (PFLASH layout)
    probe_tc4 = BUILD_DIR / "illd_probe_tc4.o"
    drv_tc4 = BUILD_DIR / "illd_drv_tc4.o"
    main_tc4 = BUILD_DIR / "illd_main_tc4.o"
    start_tc4 = BUILD_DIR / "start_tc4.o"
    illd_tc4_elf = BUILD_DIR / "illd_tc4_pflash.elf"
    run([
        str(CLANG), "--target=tricore-unknown-none-eabi", "-mcpu=tc4dx",
        "-std=c11", "-O2", "-ffreestanding", "-fno-builtin", "-Wall", "-Werror",
        "-I", str(ROOT / "runtime" / "c" / "include"),
        "-c", str(TEST_DIR / "illd_probe.c"), "-o", str(probe_tc4),
    ])
    run([
        str(CLANG), "--target=tricore-unknown-none-eabi", "-mcpu=tc4dx",
        "-std=c11", "-O2", "-ffreestanding", "-fno-builtin", "-Wall", "-Werror",
        "-I", str(ROOT / "runtime" / "c" / "include"),
        "-c", str(TEST_DIR / "illd_driver_sim.c"), "-o", str(drv_tc4),
    ])
    run([
        str(CLANG), "--target=tricore-unknown-none-eabi", "-mcpu=tc4dx",
        "-std=c11", "-O2", "-ffreestanding", "-fno-builtin", "-Wall", "-Werror",
        "-c", str(TEST_DIR / "illd_main.c"), "-o", str(main_tc4),
    ])
    mc_inc = ["-I", str(ROOT), "-I", str(ROOT / "bsp" / "common")]
    run([
        str(LLVM_MC), "-triple=tricore-unknown-none-eabi", "-mcpu=tc4dx",
        *mc_inc, "-filetype=obj", str(ROOT / "bsp" / "tricore-tc4xx" / "start_ram.s"),
        "-o", str(start_tc4),
    ])
    run([
        str(LLD), "-flavor", "gnu", "-T",
        str(ROOT / "bsp" / "tricore-tc4xx" / "aurix-tc4dx-illd.ld"),
        str(start_tc4), str(probe_tc4), str(drv_tc4), str(main_tc4),
        "-o", str(illd_tc4_elf),
    ])
    syms = run([str(LLVM_NM), str(illd_tc4_elf)]).stdout
    for required in ("__A0_MEM", "__A1_MEM", "__A8_MEM", "__A9_MEM",
                     "__CSA0_END", "__USTACK0", "__clear_table", "__copy_table"):
        assert required in syms, f"Missing iLLD linker symbol: {required}"
    print("[illd-interop] aurix-tc4dx-illd.ld PFLASH link + iLLD symbol checks PASS")

    # 3. Verify __TRICORE_CORE__ predefined macro values
    macro_tc3 = run([
        str(CLANG), "--target=tricore-unknown-none-eabi", "-mcpu=tc37x",
        "-dM", "-E", "-",
    ]) if False else subprocess.run(
        [str(CLANG), "--target=tricore-unknown-none-eabi", "-mcpu=tc37x", "-dM", "-E", "-"],
        input="", text=True, capture_output=True, check=True
    ).stdout
    macro_tc4 = subprocess.run(
        [str(CLANG), "--target=tricore-unknown-none-eabi", "-mcpu=tc4dx", "-dM", "-E", "-"],
        input="", text=True, capture_output=True, check=True
    ).stdout
    assert "#define __TRICORE_CORE__ 0x162" in macro_tc3, "Missing __TRICORE_CORE__ 0x162"
    assert "#define __TRICORE_CORE__ 0x180" in macro_tc4, "Missing __TRICORE_CORE__ 0x180"
    print("[illd-interop] __TRICORE_CORE__ (0x162 / 0x180) PASS")

    # 4. Run on QEMU tc37x (always runs in CI)
    probe_tc3 = BUILD_DIR / "illd_probe_tc3.o"
    drv_tc3 = BUILD_DIR / "illd_drv_tc3.o"
    main_tc3 = BUILD_DIR / "illd_main_tc3.o"
    start_tc3 = BUILD_DIR / "start_tc3.o"
    qemu_elf = BUILD_DIR / "illd_tc3_qemu.elf"
    run([
        str(CLANG), "--target=tricore-unknown-none-eabi", "-mcpu=tc37x",
        "-std=c11", "-O2", "-ffreestanding", "-fno-builtin", "-Wall", "-Werror",
        "-I", str(ROOT / "runtime" / "c" / "include"),
        "-c", str(TEST_DIR / "illd_probe.c"), "-o", str(probe_tc3),
    ])
    run([
        str(CLANG), "--target=tricore-unknown-none-eabi", "-mcpu=tc37x",
        "-std=c11", "-O2", "-ffreestanding", "-fno-builtin", "-Wall", "-Werror",
        "-I", str(ROOT / "runtime" / "c" / "include"),
        "-c", str(TEST_DIR / "illd_driver_sim.c"), "-o", str(drv_tc3),
    ])
    run([
        str(CLANG), "--target=tricore-unknown-none-eabi", "-mcpu=tc37x",
        "-std=c11", "-O2", "-ffreestanding", "-fno-builtin", "-Wall", "-Werror",
        "-c", str(TEST_DIR / "illd_main.c"), "-o", str(main_tc3),
    ])
    run([
        str(LLVM_MC), "-triple=tricore-unknown-none-eabi", "-mcpu=tc37x",
        *mc_inc, "-filetype=obj", str(ROOT / "bsp" / "tricore-tc3xx" / "start_qemu.s"),
        "-o", str(start_tc3),
    ])
    run([
        str(LLD), "-flavor", "gnu", "-T",
        str(ROOT / "bsp" / "tricore-tc3xx" / "qemu-testboard.x"),
        str(start_tc3), str(probe_tc3), str(drv_tc3), str(main_tc3), "-o", str(qemu_elf),
    ])
    qm = load_qemu_helper()
    got = qm.run_qemu_tricore(str(qemu_elf), qm.find_symbol(str(qemu_elf), "_halt"))
    assert got == 0x3FF, f"iLLD QEMU tc37x mismatch: got=0x{got:x} expected=0x3ff"
    print(f"[illd-interop] QEMU tc37x PASS (10/10 bits, mask=0x{got:03x})")

    # 4b. Verify __near (.zdata/.zbss) R_TRICORE_18ABS + tricore_default.ld + QEMU tc37x
    near_obj = BUILD_DIR / "near_zdata_qemu.o"
    crt0_obj = BUILD_DIR / "tricore_crt0.o"
    near_elf = BUILD_DIR / "near_zdata_qemu.elf"
    run([
        str(CLANG), "--target=tricore-unknown-none-eabi", "-mcpu=tc37x",
        "-std=c11", "-O2", "-ffreestanding", "-fno-builtin", "-Wall", "-Werror",
        "-I", str(ROOT / "runtime" / "c" / "include"),
        "-c", str(TEST_DIR / "near_zdata_qemu.c"), "-o", str(near_obj),
    ])
    relocs = " ".join(run([str(LLVM_OBJDUMP), "-r", str(near_obj)]).stdout.split())
    assert "R_TRICORE_18ABS g_near_init" in relocs, f"Missing R_TRICORE_18ABS for g_near_init:\n{relocs}"
    assert "R_TRICORE_18ABS g_near_bss" in relocs, f"Missing R_TRICORE_18ABS for g_near_bss:\n{relocs}"
    run([
        str(LLVM_MC), "-triple=tricore-unknown-none-eabi", "-mcpu=tc37x",
        *mc_inc, "-filetype=obj", str(ROOT / "runtime" / "c" / "crt" / "tricore_crt0.s"),
        "-o", str(crt0_obj),
    ])
    run([
        str(LLD), "-flavor", "gnu", "-T",
        str(ROOT / "runtime" / "c" / "ld" / "tricore_default.ld"),
        str(crt0_obj), str(near_obj), "-o", str(near_elf),
    ])
    got_near = qm.run_qemu_tricore(str(near_elf), qm.find_symbol(str(near_elf), "_halt"))
    assert got_near == 0x7, f"__near QEMU tc37x mismatch: got=0x{got_near:x} expected=0x7"
    print(f"[illd-interop] __near (.zdata/.zbss R_TRICORE_18ABS) QEMU tc37x PASS (mask=0x{got_near:x})")

    # 5. Optional bidirectional AURIX GCC <-> RustAuto LLD link checks (KB-008)
    aurix_ld = DEFAULT_AURIX_LD if os.path.isfile(DEFAULT_AURIX_LD) else shutil.which("tricore-elf-ld")
    aurix_gcc = str(Path(aurix_ld).parent / "tricore-elf-gcc") if aurix_ld else None
    if aurix_ld:
        # 5a. RustAuto .o (with __a0 and __a1 SDA enabled!) -> tricore-elf-ld
        probe_tc4_a0a1 = BUILD_DIR / "illd_probe_tc4_a0a1.o"
        gcc_link_elf = BUILD_DIR / "illd_tc4_gcc_ld.elf"
        run([
            str(CLANG), "--target=tricore-unknown-none-eabi", "-mcpu=tc4dx",
            "-std=c11", "-O2", "-ffreestanding", "-fno-builtin", "-Wall", "-Werror",
            "-D__a8=", "-D__a9=",
            "-I", str(ROOT / "runtime" / "c" / "include"),
            "-c", str(TEST_DIR / "illd_probe.c"), "-o", str(probe_tc4_a0a1),
        ])
        run([
            aurix_ld, "--mcpu=tc18", "-T",
            str(ROOT / "bsp" / "tricore-tc4xx" / "ram-hil.x"),
            str(start_tc4), str(probe_tc4_a0a1), str(drv_tc4), str(main_tc4),
            "-o", str(gcc_link_elf),
        ])
        print("[illd-interop] Step 5a: RustAuto (A0/A1/LO2/18ABS) -> tricore-elf-ld --mcpu=tc18 PASS")

        # 5b. AURIX GCC .o (-msmall-data=8: 16SM/HIADJ/LO2/RELAX) -> RustAuto ld.lld
        if aurix_gcc and os.path.isfile(aurix_gcc):
            gcc_src = BUILD_DIR / "gcc_vendor_helper.c"
            gcc_obj = BUILD_DIR / "gcc_vendor_helper.o"
            bidir_elf = BUILD_DIR / "illd_tc4_bidir_lld.elf"
            gcc_src.write_text(
                "__attribute__((section(\".sdata\"))) volatile int g_gcc_sda = 7;\n"
                "int gcc_vendor_fn(int x) { return g_gcc_sda + x * 3; }\n",
                encoding="utf-8",
            )
            run([
                aurix_gcc, "-mcpu=tc4DAx", "-O2", "-msmall-data=8",
                "-ffreestanding", "-fno-builtin", "-c", str(gcc_src), "-o", str(gcc_obj),
            ])
            run([
                str(LLD), "-flavor", "gnu", "-T",
                str(ROOT / "bsp" / "tricore-tc4xx" / "ram-hil.x"),
                str(start_tc4), str(probe_tc4), str(drv_tc4), str(main_tc4),
                str(gcc_obj), "-o", str(bidir_elf),
            ])
            print("[illd-interop] Step 5b: AURIX GCC (16SM/HIADJ/LO2/RELAX) -> RustAuto ld.lld PASS")

    # 6. Build RAM-only TC4D9XP HIL ELF (and optionally execute live on silicon)
    hil_main_tc4 = BUILD_DIR / "illd_hil_main_tc4.o"
    hil_elf = BUILD_DIR / "illd_tc4d9_hil.elf"
    hil_wrap = BUILD_DIR / "illd_hil_wrap.s"
    base_ram_s = (ROOT / "bsp" / "tricore-tc4xx" / "start_ram.s").read_text(encoding="utf-8")
    hil_wrap.write_text(
        base_ram_s.replace("call rust_main", "call illd_hil_main", 1),
        encoding="utf-8",
    )
    run([
        str(LLVM_MC), "-triple=tricore-unknown-none-eabi", "-mcpu=tc4dx",
        *mc_inc, "-filetype=obj", str(hil_wrap), "-o", str(hil_main_tc4),
    ])
    run([
        str(LLD), "-flavor", "gnu", "-T",
        str(ROOT / "bsp" / "tricore-tc4xx" / "ram-hil.x"),
        str(hil_main_tc4), str(probe_tc4), str(drv_tc4), str(main_tc4), "-o", str(hil_elf),
    ])
    parse_elf32(hil_elf, check_ram=True, dspr0_range=DSPR0_RANGE_VENDOR)
    if args.hil:
        magic, got_h, exp_h, ok_h = run_hil(
            hil_elf, args.workspace, args.winidea, args.host, args.port,
            args.launch, args.reboot_flash, args.timeout_ms,
        )
        assert magic == 0x111D4D90 and got_h == 0x3FF and exp_h == 0x3FF and ok_h == 1, (
            f"iLLD TC4D9XP HIL failed: magic=0x{magic:08x} got=0x{got_h:x} exp=0x{exp_h:x} ok={ok_h}"
        )
        print(f"[illd-interop] LIVE TC4D9XP SILICON PASS (10/10, magic=0x{magic:08x}, mask=0x{got_h:03x})")
    else:
        print(f"[illd-interop] Built RAM-only HIL ELF cleanly: {hil_elf}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
