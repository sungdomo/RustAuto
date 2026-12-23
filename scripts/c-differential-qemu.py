#!/usr/bin/env python3
"""Differential C torture harness: host x86_64 vs TriCore Clang+QEMU & RH850 Clang+LLD."""

import glob
import os
import re
import struct
import subprocess
import sys
import tempfile
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
CLANG = os.path.join(ROOT, "build", "llvm-rustc", "bin", "clang")
LLD = os.path.join(ROOT, "build", "llvm-rustc", "bin", "lld")
LLVM_MC = os.path.join(ROOT, "build", "llvm-rustc", "bin", "llvm-mc")
DWARFDUMP = "llvm-dwarfdump-22" if subprocess.call(["which", "llvm-dwarfdump-22"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) == 0 else "llvm-dwarfdump"


def find_symbol(elf_path: str, sym_name: str) -> int:
    data = open(elf_path, "rb").read()
    _e_entry, _e_phoff, e_shoff = struct.unpack_from("<III", data, 24)
    _ephes, _ephn, e_shentsize, e_shnum, _ = struct.unpack_from("<HHHHH", data, 42)
    for i in range(e_shnum):
        off = e_shoff + i * e_shentsize
        _, sh_type, _, _, sh_offset, sh_size, sh_link, _, _, sh_es = struct.unpack_from("<IIIIIIIIII", data, off)
        if sh_type == 2 and sh_es == 16 and sh_link < e_shnum:
            str_off = e_shoff + sh_link * e_shentsize
            st_off, st_sz = struct.unpack_from("<II", data, str_off + 16)
            strtab = data[st_off : st_off + st_sz]
            for j in range(0, sh_size, 16):
                st_name, st_val = struct.unpack_from("<II", data, sh_offset + j)
                end = strtab.find(b"\0", st_name)
                if strtab[st_name:end].decode("ascii", errors="ignore") == sym_name:
                    return st_val
    raise RuntimeError(f"Symbol {sym_name} not found in {elf_path}")


def parse_d2_at_pc(log: str, target_pc: int):
    prefix = f"PC: {target_pc:08x}"
    in_target = False
    found = None
    for line in log.splitlines(keepends=True):
        if not line.endswith("\n"):
            break
        t = line.strip()
        if t.startswith("PC:"):
            in_target = t.startswith(prefix) and (len(t) == len(prefix) or t[len(prefix)].isspace())
            continue
        if in_target and t.startswith("GPR D00:"):
            cols = t[len("GPR D00:") :].split()
            if len(cols) >= 4 and all(len(c) == 8 for c in cols[:4]):
                found = int(cols[2], 16)
    return found


def run_qemu_tricore(elf_path: str, halt_pc: int, timeout_s: float = 5.0) -> int:
    with tempfile.NamedTemporaryFile(prefix="rustauto-cdiff-", suffix=".log", delete=False) as tf:
        log_path = tf.name
    try:
        proc = subprocess.Popen(
            [
                "qemu-system-tricore", "-M", "tricore_testboard", "-cpu", "tc37x",
                "-nographic", "-monitor", "none", "-serial", "none",
                "-d", "cpu", "-D", log_path, "-kernel", elf_path,
            ],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        t0 = time.monotonic()
        val = None
        while time.monotonic() - t0 < timeout_s:
            if os.path.exists(log_path):
                txt = open(log_path, errors="ignore").read()
                val = parse_d2_at_pc(txt, halt_pc)
                if val is not None:
                    break
            time.sleep(0.02)
        proc.kill()
        proc.wait()
        if val is None and os.path.exists(log_path):
            val = parse_d2_at_pc(open(log_path, errors="ignore").read(), halt_pc)
        if val is None:
            raise RuntimeError(f"QEMU timeout waiting for PC=0x{halt_pc:08x} on {elf_path}")
        return val
    finally:
        if os.path.exists(log_path):
            os.unlink(log_path)


def main():
    tests = sorted(glob.glob(os.path.join(ROOT, "tests", "clang", "torture", "*.c")))
    if not tests:
        raise SystemExit("No torture tests found")
    opts = ["-O0", "-O2", "-Oz"]

    with tempfile.TemporaryDirectory(prefix="rustauto-cdiff-work-") as td:
        tc_start = os.path.join(td, "tc_start.o")
        rh_start = os.path.join(td, "rh_start.o")
        subprocess.check_call([LLVM_MC, "-triple=tricore-unknown-none-eabi", "-mcpu=tc37x", "-filetype=obj",
                               os.path.join(ROOT, "bsp/tricore-tc3xx/start_qemu.s"), "-o", tc_start])
        subprocess.check_call([LLVM_MC, "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=obj",
                               os.path.join(ROOT, "bsp/rh850-u2x/start.s"), "-o", rh_start])

        host_driver = os.path.join(td, "driver.c")
        open(host_driver, "w").write(
            '#include <stdio.h>\nextern unsigned rust_main(void);\n'
            'int main(void){ printf("%u\\n", rust_main()); return 0; }\n'
        )

        passed = 0
        for src in tests:
            name = os.path.basename(src)
            host_bin = os.path.join(td, f"{name}.host")
            subprocess.check_call(["cc", "-O2", "-Wall", "-Werror", src, host_driver, "-o", host_bin])
            expected = int(subprocess.check_output([host_bin], text=True).strip())

            for opt in opts:
                # TriCore compile + link + live QEMU differential check
                tc_obj = os.path.join(td, f"{name}.tc.{opt[1:]}.o")
                tc_elf = os.path.join(td, f"{name}.tc.{opt[1:]}.elf")
                subprocess.check_call([
                    CLANG, "--target=tricore-unknown-none-eabi", "-mcpu=tc37x",
                    "-ffreestanding", "-fno-builtin", opt, "-g", "-c", src, "-o", tc_obj,
                ])
                tc_builtins = os.path.join(
                    ROOT, "build/sysroot/tricore-tc162-unknown-none-eabi/libcompiler_builtins.rlib"
                )
                subprocess.check_call([
                    LLD, "-flavor", "gnu", "--gc-sections",
                    "-T", os.path.join(ROOT, "bsp/tricore-tc3xx/qemu-testboard.x"),
                    tc_start, tc_obj, tc_builtins, "-o", tc_elf,
                ])
                halt_pc = find_symbol(tc_elf, "_halt")
                got = run_qemu_tricore(tc_elf, halt_pc)
                if got != expected:
                    raise SystemExit(
                        f"MISMATCH {name} {opt}: TriCore QEMU d2={got} (0x{got:x}) != host={expected} (0x{expected:x})"
                    )

                # RH850 compile + link + DWARF check
                rh_obj = os.path.join(td, f"{name}.rh.{opt[1:]}.o")
                rh_elf = os.path.join(td, f"{name}.rh.{opt[1:]}.elf")
                subprocess.check_call([
                    CLANG, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh",
                    "-ffreestanding", "-fno-builtin", opt, "-g", "-c", src, "-o", rh_obj,
                ])
                rh_builtins = os.path.join(
                    ROOT, "build/sysroot/rh850-g4mh-unknown-none-eabi/libcompiler_builtins.rlib"
                )
                subprocess.check_call([
                    LLD, "-flavor", "gnu", "--gc-sections",
                    "-T", os.path.join(ROOT, "bsp/rh850-u2x/memory.x"),
                    rh_start, rh_obj, rh_builtins, "-o", rh_elf,
                ])
                subprocess.check_call([DWARFDUMP, "--verify", rh_elf], stdout=subprocess.DEVNULL)
                passed += 1
                print(f"  [PASS] {name:24s} {opt}  host=tc37x={expected} (0x{expected:x})  rh850=ELF+DWARF OK")

        print(f"Differential C torture suite PASSED: {passed}/{passed} runs (TriCore QEMU + RH850 ELF/DWARF).")


if __name__ == "__main__":
    main()
