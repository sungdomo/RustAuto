#!/usr/bin/env python3
"""Table-driven standalone turnkey C11 & C++17 multilib verification suite."""

from __future__ import annotations

import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "build/clang-standalone"
SRC = "tests/clang/standalone"
TC_BIN = Path(os.environ.get("TOOLCHAIN_BIN", "build/toolchain/bin"))
LLVM_OBJDUMP = os.environ.get("LLVM_OBJDUMP", "build/llvm-rustc/bin/llvm-objdump")
LLVM_NM = os.environ.get("LLVM_NM", "build/llvm-rustc/bin/llvm-nm")
LLVM_DWARFDUMP = os.environ.get("LLVM_DWARFDUMP", "llvm-dwarfdump")

HOST_BUILDS = [
    (["cc", "-O2", "-Wall", "-Werror", f"{SRC}/standalone_c_app.c", "-lm", "-o", "build/clang-standalone/host_c"]),
    (["c++", "-std=c++17", "-O2", "-Wall", "-Werror", f"{SRC}/standalone_cpp_app.cpp", "-lm", "-o", "build/clang-standalone/host_cpp"]),
    (["c++", "-std=c++17", "-O2", "-Wall", "-Werror", f"{SRC}/standalone_cpp_full_app.cpp", "-lm", "-o", "build/clang-standalone/host_cpp_full"]),
    (["c++", "-std=c++17", "-O2", "-Wall", "-Werror", f"{SRC}/cpp_exceptions_test.cpp", "-o", "build/clang-standalone/host_cpp_exc"]),
]

CROSS_CASES: list[tuple[str, str, list[str], str, str, bool]] = [
    ("c_tc37.elf", "clang", ["--target=tricore-unknown-none-eabi", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c_app.c", "0x100000", False),
    ("c_tc49.elf", "clang", ["--target=tricore-unknown-none-eabi", "-mcpu=tc49x", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c_app.c", "0x80000", False),
    ("c_rh850g3m.elf", "clang", ["--target=rh850-unknown-none-eabi", "-mcpu=rh850g3m", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c_app.c", "0x101501", False),
    ("c_rh850.elf", "clang", ["--target=rh850-unknown-none-eabi", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c_app.c", "0x301501", False),
    ("c_rh850fxu.elf", "clang", ["--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh-fxu", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c_app.c", "0x301505", False),
    ("mc_tc37.elf", "clang", ["--target=tricore-unknown-none-eabi", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/multicore_runtime_test.c", "0x100000", False),
    ("mc_rh850.elf", "clang", ["--target=rh850-unknown-none-eabi", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/multicore_runtime_test.c", "0x301501", False),
    ("cpp_tc37.elf", "clang++", ["--target=tricore-unknown-none-eabi", "-std=c++17", "-fno-exceptions", "-fno-rtti", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/standalone_cpp_app.cpp", "0x100000", False),
    ("cpp_rh850.elf", "clang++", ["--target=rh850-unknown-none-eabi", "-std=c++17", "-fno-exceptions", "-fno-rtti", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/standalone_cpp_app.cpp", "0x301501", False),
    ("cpp_full_tc37.elf", "clang++", ["--target=tricore-unknown-none-eabi", "-std=c++17", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/standalone_cpp_full_app.cpp", "0x100000", False),
    ("cpp_full_rh850.elf", "clang++", ["--target=rh850-unknown-none-eabi", "-std=c++17", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/standalone_cpp_full_app.cpp", "0x301501", False),
    ("cpp_exc_tc37.elf", "clang++", ["--target=tricore-unknown-none-eabi", "-std=c++17", "-fexceptions", "-frtti", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/cpp_exceptions_test.cpp", "0x100000", True),
    ("cpp_exc_tc49.elf", "clang++", ["--target=tricore-unknown-none-eabi", "-mcpu=tc49x", "-std=c++17", "-fexceptions", "-frtti", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/cpp_exceptions_test.cpp", "0x80000", False),
    ("cpp_exc_rh850g3m.elf", "clang++", ["--target=rh850-unknown-none-eabi", "-mcpu=rh850g3m", "-std=c++17", "-fexceptions", "-frtti", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/cpp_exceptions_test.cpp", "0x101501", False),
    ("cpp_exc_rh850.elf", "clang++", ["--target=rh850-unknown-none-eabi", "-std=c++17", "-fexceptions", "-frtti", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/cpp_exceptions_test.cpp", "0x301501", True),
]

RUNTIME_CHECKS = [
    ("tc49x", "build/toolchain/lib/clang-runtimes/tricore/tc18/lib/libm.a", r"add\.df|mul\.df|sub\.df"),
    ("tc37x", "build/toolchain/lib/clang-runtimes/tricore/tc162/lib/libc.a", r"swap\.w"),
    ("tc37x", "build/toolchain/lib/clang-runtimes/tricore/tc162/lib/libc++.a", r"swap\.w"),
    ("rh850g3m", "build/toolchain/lib/clang-runtimes/rh850/g3m/lib/libc.a", r"ldl\.w"),
    ("rh850g4mh", "build/toolchain/lib/clang-runtimes/rh850/g4mh/lib/libc++.a", r"ldl\.w"),
]


def _run(cmd: list[str], *, capture: bool = False) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, cwd=ROOT, text=True, capture_output=capture, check=True)


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)
    for cmd in HOST_BUILDS:
        _run(cmd)

    for name, tool, flags, src, eflags, check_eh in CROSS_CASES:
        elf = f"build/clang-standalone/{name}"
        _run([str(TC_BIN / tool), *flags, src, "-o", elf])
        hdr = _run(["readelf", "-h", elf], capture=True).stdout
        if eflags not in hdr:
            print(f"ERROR: expected {eflags} in {elf}", file=sys.stderr)
            return 1
        if check_eh:
            secs = _run(["readelf", "-S", elf], capture=True).stdout
            for sec in (".eh_frame", ".eh_frame_hdr", ".gcc_except_table"):
                if sec not in secs:
                    print(f"ERROR: missing section {sec} in {elf}", file=sys.stderr)
                    return 1
        _run([LLVM_DWARFDUMP, "--verify", elf])

    for cpu, archive, pat in RUNTIME_CHECKS:
        dis = _run([LLVM_OBJDUMP, "-d", f"--mcpu={cpu}", archive], capture=True).stdout
        if re.search(pat, dis) is None:
            print(f"ERROR: missing /{pat}/ in {archive}", file=sys.stderr)
            return 1
    for archive in (
        "build/toolchain/lib/clang-runtimes/tricore/tc162/lib/libc.a",
        "build/toolchain/lib/clang-runtimes/rh850/g3m/lib/libc.a",
    ):
        syms = _run([LLVM_NM, "-u", archive], capture=True).stdout
        if "__atomic_" in syms:
            print(f"ERROR: unexpected unresolved __atomic_ symbol in {archive}", file=sys.stderr)
            return 1

    _run([
        "python3", "scripts/run-qemu-check.py",
        "build/clang-standalone/c_tc37.elf=@exit:build/clang-standalone/host_c:Standalone turnkey C11",
        "build/clang-standalone/cpp_tc37.elf=@exit:build/clang-standalone/host_cpp:Standalone turnkey C++17",
        "build/clang-standalone/cpp_full_tc37.elf=@exit:build/clang-standalone/host_cpp_full:Standalone turnkey full C++17 (RTTI+EH+setjmp+STL+math)",
        "build/clang-standalone/mc_tc37.elf=72:Standalone multi-core lock + per-core errno",
        "build/clang-standalone/cpp_exc_tc37.elf=@exit:build/clang-standalone/host_cpp_exc:Standalone C++17 exception unwinding (.eh_frame + CSA)",
    ])
    print("Standalone turnkey C11 & C++17 multilib compiler tests passed for TriCore and RH850.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
