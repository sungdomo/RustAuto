#!/usr/bin/env python3
"""Differential C/C++17 torture harness: host vs TriCore QEMU & RH850/TC49x/FXU ELF+DWARF."""

from concurrent.futures import ThreadPoolExecutor
import glob
import os
import struct
import subprocess
import tempfile
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
CLANG = os.path.join(ROOT, "build", "llvm-rustc", "bin", "clang")
LLD = os.path.join(ROOT, "build", "llvm-rustc", "bin", "lld")
LLVM_MC = os.path.join(ROOT, "build", "llvm-rustc", "bin", "llvm-mc")
DWARFDUMP = (
    "llvm-dwarfdump-22"
    if subprocess.call(
        ["which", "llvm-dwarfdump-22"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    == 0
    else "llvm-dwarfdump"
)


def find_symbol(elf_path: str, sym_name: str) -> int:
    data = open(elf_path, "rb").read()
    _e_entry, _e_phoff, e_shoff = struct.unpack_from("<III", data, 24)
    _ephes, _ephn, e_shentsize, e_shnum, _ = struct.unpack_from("<HHHHH", data, 42)
    for i in range(e_shnum):
        off = e_shoff + i * e_shentsize
        _, sh_type, _, _, sh_offset, sh_size, sh_link, _, _, sh_es = struct.unpack_from(
            "<IIIIIIIIII", data, off
        )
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


def read_elf32_flags(elf_path: str) -> int:
    with open(elf_path, "rb") as f:
        hdr = f.read(52)
    return struct.unpack_from("<I", hdr, 36)[0]


def parse_d2_at_pc(log: str, target_pc: int):
    prefix = f"PC: {target_pc:08x}"
    in_target = False
    found = None
    for line in log.splitlines(keepends=True):
        if not line.endswith("\n"):
            break
        t = line.strip()
        if t.startswith("PC:"):
            in_target = t.startswith(prefix) and (
                len(t) == len(prefix) or t[len(prefix)].isspace()
            )
            continue
        if in_target and t.startswith("GPR D00:"):
            cols = t[len("GPR D00:") :].split()
            if len(cols) >= 4 and all(len(c) == 8 for c in cols[:4]):
                found = int(cols[2], 16)
    return found


def run_qemu_tricore(elf_path: str, halt_pc: int, timeout_s: float = 10.0) -> int:
    with tempfile.NamedTemporaryFile(prefix="rustauto-cdiff-", suffix=".log", delete=False) as tf:
        log_path = tf.name
    try:
        proc = subprocess.Popen(
            [
                "qemu-system-tricore",
                "-M",
                "tricore_testboard",
                "-cpu",
                "tc37x",
                "-nographic",
                "-monitor",
                "none",
                "-serial",
                "none",
                "-d",
                "cpu",
                "-D",
                log_path,
                "-kernel",
                elf_path,
            ],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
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


def run_single_test(
    src: str,
    td: str,
    tc_start: str,
    tc49_start: str,
    rh_start: str,
    host_driver_c: str,
    host_driver_cpp: str,
    opts: list[str],
) -> tuple[str, list[str], int]:
    name = os.path.basename(src)
    is_cpp = name.endswith(".cpp")
    lang_flags = (
        ["-x", "c++", "-std=c++17", "-ffreestanding", "-fno-exceptions", "-fno-rtti", "-fno-builtin"]
        if is_cpp
        else ["-ffreestanding", "-fno-builtin"]
    )
    host_cc = ["c++", "-std=c++17"] if is_cpp else ["cc"]
    host_driver = host_driver_cpp if is_cpp else host_driver_c
    host_bin = os.path.join(td, f"{name}.host")
    subprocess.check_call(
        host_cc + ["-O2", "-Wall", "-Werror", src, host_driver, "-o", host_bin]
    )
    expected = int(subprocess.check_output([host_bin], text=True).strip())

    tc_rt = os.path.join(
        ROOT, "build/llvm-rustc/lib/clang-runtimes/tricore/tc162/lib/libclang_rt.builtins.a"
    )
    tc_libc = os.path.join(
        ROOT, "build/llvm-rustc/lib/clang-runtimes/tricore/tc162/lib/libc.a"
    )
    tc49_rt = os.path.join(
        ROOT, "build/llvm-rustc/lib/clang-runtimes/tricore/tc18/lib/libclang_rt.builtins.a"
    )
    tc49_libc = os.path.join(
        ROOT, "build/llvm-rustc/lib/clang-runtimes/tricore/tc18/lib/libc.a"
    )
    rh_rt = os.path.join(
        ROOT, "build/llvm-rustc/lib/clang-runtimes/rh850/g4mh/lib/libclang_rt.builtins.a"
    )
    rh_libc = os.path.join(
        ROOT, "build/llvm-rustc/lib/clang-runtimes/rh850/g4mh/lib/libc.a"
    )
    fxu_rt = os.path.join(
        ROOT, "build/llvm-rustc/lib/clang-runtimes/rh850/g4mh-fxu/lib/libclang_rt.builtins.a"
    )
    fxu_libc = os.path.join(
        ROOT, "build/llvm-rustc/lib/clang-runtimes/rh850/g4mh-fxu/lib/libc.a"
    )
    tc_lds = os.path.join(ROOT, "bsp/tricore-tc3xx/qemu-testboard.x")
    rh_lds = os.path.join(ROOT, "bsp/rh850-u2x/memory.x")

    lines = []
    passed = 0
    for opt in opts:
        tc_obj = os.path.join(td, f"{name}.tc.{opt[1:]}.o")
        tc_elf = os.path.join(td, f"{name}.tc.{opt[1:]}.elf")
        subprocess.check_call(
            [CLANG, "--target=tricore-unknown-none-eabi", "-mcpu=tc37x"]
            + lang_flags
            + [opt, "-g", "-c", src, "-o", tc_obj]
        )
        subprocess.check_call(
            [LLD, "-flavor", "gnu", "--gc-sections", "-T", tc_lds, tc_start, tc_obj, tc_libc, tc_rt, "-o", tc_elf]
        )
        halt_pc = find_symbol(tc_elf, "_halt")
        got = run_qemu_tricore(tc_elf, halt_pc)
        if got != expected:
            raise RuntimeError(
                f"MISMATCH {name} {opt}: TriCore QEMU d2={got} (0x{got:x}) != host={expected} (0x{expected:x})"
            )

        rh_obj = os.path.join(td, f"{name}.rh.{opt[1:]}.o")
        rh_elf = os.path.join(td, f"{name}.rh.{opt[1:]}.elf")
        subprocess.check_call(
            [CLANG, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh"]
            + lang_flags
            + [opt, "-g", "-c", src, "-o", rh_obj]
        )
        subprocess.check_call(
            [LLD, "-flavor", "gnu", "--gc-sections", "-T", rh_lds, rh_start, rh_obj, rh_libc, rh_rt, "-o", rh_elf]
        )
        subprocess.check_call([DWARFDUMP, "--verify", rh_elf], stdout=subprocess.DEVNULL)
        passed += 1
        lines.append(
            f"  [PASS] {name:30s} {opt}  host=tc37x={expected} (0x{expected:x})  rh850=ELF+DWARF OK"
        )

    # Secondary ISA checks: TriCore TC1.8/DFPU (tc49x) & RH850 G4MH FXU SIMD at -O2
    tc49_lds = os.path.join(ROOT, "bsp/tricore-tc4xx/memory.x")
    tc49_obj = os.path.join(td, f"{name}.tc49.O2.o")
    tc49_elf = os.path.join(td, f"{name}.tc49.O2.elf")
    subprocess.check_call(
        [CLANG, "--target=tricore-unknown-none-eabi", "-mcpu=tc49x"]
        + lang_flags
        + ["-O2", "-g", "-c", src, "-o", tc49_obj]
    )
    tc49_flags = read_elf32_flags(tc49_obj)
    if (tc49_flags & 0x80000) == 0:
        raise RuntimeError(f"{name}: tc49x e_flags 0x{tc49_flags:x} missing TC1.8 bit 0x80000")
    subprocess.check_call(
        [
            LLD, "-flavor", "gnu", "--gc-sections", "-T", tc49_lds,
            tc49_start, tc49_obj, tc49_libc, tc49_rt, "-o", tc49_elf,
        ]
    )
    subprocess.check_call([DWARFDUMP, "--verify", tc49_elf], stdout=subprocess.DEVNULL)

    fxu_obj = os.path.join(td, f"{name}.fxu.O2.o")
    fxu_elf = os.path.join(td, f"{name}.fxu.O2.elf")
    subprocess.check_call(
        [CLANG, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh-fxu"]
        + lang_flags
        + ["-O2", "-g", "-c", src, "-o", fxu_obj]
    )
    fxu_flags = read_elf32_flags(fxu_obj)
    if fxu_flags != 0x301505:
        raise RuntimeError(f"{name}: rh850g4mh-fxu e_flags 0x{fxu_flags:x} != 0x301505")
    subprocess.check_call(
        [
            LLD, "-flavor", "gnu", "--gc-sections", "-T", rh_lds,
            rh_start, fxu_obj, fxu_libc, fxu_rt, "-o", fxu_elf,
        ]
    )
    subprocess.check_call([DWARFDUMP, "--verify", fxu_elf], stdout=subprocess.DEVNULL)
    lines.append(
        f"  [PASS] {name:30s} -O2  tc49x=0x{tc49_flags:x}+ELF+DWARF  rh850-fxu=0x{fxu_flags:x}+ELF+DWARF"
    )
    return name, lines, passed


def main():
    torture_dir = os.path.join(ROOT, "tests", "clang", "torture")
    tests = sorted(
        glob.glob(os.path.join(torture_dir, "*.c"))
        + glob.glob(os.path.join(torture_dir, "*.cpp"))
    )
    if not tests:
        raise SystemExit("No torture tests found")
    opts = ["-O0", "-O2", "-Oz"]
    workers = min(8, os.cpu_count() or 4)

    with tempfile.TemporaryDirectory(prefix="rustauto-cdiff-work-") as td:
        tc_start = os.path.join(td, "tc_start.o")
        tc49_start = os.path.join(td, "tc49_start.o")
        rh_start = os.path.join(td, "rh_start.o")
        subprocess.check_call(
            [
                LLVM_MC,
                "-triple=tricore-unknown-none-eabi",
                "-mcpu=tc37x",
                "-filetype=obj",
                os.path.join(ROOT, "bsp/tricore-tc3xx/start_qemu.s"),
                "-o",
                tc_start,
            ]
        )
        subprocess.check_call(
            [
                LLVM_MC,
                "-triple=tricore-unknown-none-eabi",
                "-mcpu=tc49x",
                "-filetype=obj",
                os.path.join(ROOT, "bsp/tricore-tc4xx/start.s"),
                "-o",
                tc49_start,
            ]
        )
        subprocess.check_call(
            [
                LLVM_MC,
                "-triple=rh850-unknown-none-eabi",
                "-mcpu=rh850g4mh",
                "-filetype=obj",
                os.path.join(ROOT, "bsp/rh850-u2x/start.s"),
                "-o",
                rh_start,
            ]
        )

        host_driver_c = os.path.join(td, "driver.c")
        open(host_driver_c, "w").write(
            '#include <stdio.h>\nextern unsigned rust_main(void);\n'
            'int main(void){ printf("%u\\n", rust_main()); return 0; }\n'
        )
        host_driver_cpp = os.path.join(td, "driver.cpp")
        open(host_driver_cpp, "w").write(
            '#include <stdio.h>\nextern "C" unsigned rust_main(void);\n'
            'int main(void){ printf("%u\\n", rust_main()); return 0; }\n'
        )

        t0 = time.monotonic()
        with ThreadPoolExecutor(max_workers=workers) as pool:
            futs = [
                pool.submit(
                    run_single_test,
                    src,
                    td,
                    tc_start,
                    tc49_start,
                    rh_start,
                    host_driver_c,
                    host_driver_cpp,
                    opts,
                )
                for src in tests
            ]
            results = sorted((f.result() for f in futs), key=lambda r: r[0])

        total_passed = 0
        for _name, lines, cnt in results:
            for line in lines:
                print(line)
            total_passed += cnt
        dt = time.monotonic() - t0
        print(
            f"Differential C/C++17 torture suite PASSED: {total_passed}/{total_passed} "
            f"differential runs ({len(tests)} tests x {len(opts)} opts + tc49x/fxu -O2 checks) "
            f"in {dt:.1f}s."
        )


if __name__ == "__main__":
    main()
