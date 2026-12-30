#!/usr/bin/env python3
"""Differential C/C++17 torture harness: host vs TriCore QEMU & RH850/TC49x/FXU ELF+DWARF."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import glob
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

_SCRIPTS_DIR = os.path.dirname(os.path.abspath(__file__))
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

from elf32_util import find_symbol, read_elf32_flags  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
CLANG = os.path.join(ROOT, "build", "llvm-rustc", "bin", "clang")
LLD = os.path.join(ROOT, "build", "llvm-rustc", "bin", "lld")
LLVM_MC = os.path.join(ROOT, "build", "llvm-rustc", "bin", "llvm-mc")


def get_dwarfdump() -> str:
    import cli_util

    return cli_util.resolve_dwarfdump()


MAX_TRACE_LOG_BYTES = 32 * 1024 * 1024
TRACE_READ_CHUNK_BYTES = 64 * 1024


class TraceStreamParser:
    """Stateful streaming line parser for QEMU `-d cpu` TriCore trace logs."""

    def __init__(self, target_pc: int) -> None:
        self._prefix = f"PC: {target_pc:08x}"
        self._prefix_len = len(self._prefix)
        self._in_target = False
        self._carry = ""
        self.d2_value: int | None = None

    def feed(self, chunk: str) -> int | None:
        if not chunk:
            return self.d2_value
        if self._carry:
            chunk = self._carry + chunk
            self._carry = ""
        last_nl = chunk.rfind("\n")
        if last_nl == -1:
            self._carry = chunk
            return self.d2_value
        complete = chunk[:last_nl]
        self._carry = chunk[last_nl + 1 :]

        prefix = self._prefix
        in_target = self._in_target
        if not in_target and prefix not in complete:
            return self.d2_value

        prefix_len = self._prefix_len
        d2_value = self.d2_value
        for line in complete.split("\n"):
            t = line.strip()
            if t.startswith("PC:"):
                in_target = t.startswith(prefix) and (
                    len(t) == prefix_len or t[prefix_len].isspace()
                )
                continue
            if in_target and t.startswith("GPR D00:"):
                cols = t[8:].split()
                if len(cols) >= 4 and all(len(c) == 8 for c in cols[:4]):
                    try:
                        d2_value = int(cols[2], 16)
                    except ValueError:
                        pass
        self._in_target = in_target
        self.d2_value = d2_value
        return d2_value


class TraceLogTailer:
    """Managed incremental reader for a growing QEMU `-d cpu` trace file."""

    def __init__(
        self,
        log_path: str,
        target_pc: int,
        max_bytes: int = MAX_TRACE_LOG_BYTES,
        chunk_size: int = TRACE_READ_CHUNK_BYTES,
    ) -> None:
        self.log_path = log_path
        self.max_bytes = max_bytes
        self.chunk_size = chunk_size
        self.parser = TraceStreamParser(target_pc)
        self.bytes_read = 0
        self._fh = None

    def __enter__(self) -> "TraceLogTailer":
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        self.close()

    def close(self) -> None:
        if self._fh is not None:
            try:
                self._fh.close()
            finally:
                self._fh = None

    def drain(self) -> int | None:
        if self._fh is None:
            try:
                self._fh = open(self.log_path, "rb")
            except FileNotFoundError:
                return self.parser.d2_value
        while self.bytes_read < self.max_bytes:
            to_read = min(self.chunk_size, self.max_bytes - self.bytes_read)
            raw = self._fh.read(to_read)
            if not raw:
                break
            self.bytes_read += len(raw)
            self.parser.feed(raw.decode("utf-8", errors="ignore"))
            if self.parser.d2_value is not None:
                break
        return self.parser.d2_value


def parse_d2_at_pc(log: str, target_pc: int):
    parser = TraceStreamParser(target_pc)
    return parser.feed(log)


def find_qemu_rh850() -> str | None:
    """Locate qemu-system-rh850 via env overrides, PATH, or ~/bin/qemu-system-rh850."""
    for env_key in ("QEMU_RH850", "RUSTAUTO_QEMU_RH850_BIN"):
        val = os.environ.get(env_key, "").strip()
        if val and os.path.isfile(val) and os.access(val, os.X_OK):
            return val
    found = shutil.which("qemu-system-rh850")
    if found:
        return found
    home_bin = Path.home() / "bin" / "qemu-system-rh850"
    if home_bin.is_file() and os.access(home_bin, os.X_OK):
        return str(home_bin)
    return None


class Rh850TraceStreamParser:
    """Stateful streaming line parser for QEMU `-d cpu` RH850 trace logs."""

    def __init__(self, target_pc: int) -> None:
        self._prefix = f"pc=0x{target_pc:08x}"
        self._prefix_len = len(self._prefix)
        self._in_target = False
        self._carry = ""
        self.r10_value: int | None = None

    def feed(self, chunk: str) -> int | None:
        if not chunk:
            return self.r10_value
        if self._carry:
            chunk = self._carry + chunk
            self._carry = ""
        last_nl = chunk.rfind("\n")
        if last_nl == -1:
            self._carry = chunk
            return self.r10_value
        complete = chunk[:last_nl]
        self._carry = chunk[last_nl + 1 :]

        prefix = self._prefix
        in_target = self._in_target
        if not in_target and prefix not in complete:
            return self.r10_value

        prefix_len = self._prefix_len
        r10_value = self.r10_value
        for line in complete.split("\n"):
            t = line.strip()
            if t.startswith("pc="):
                in_target = t.startswith(prefix) and (
                    len(t) == prefix_len or t[prefix_len].isspace()
                )
                continue
            if in_target and "r10=0x" in t:
                pos = t.find("r10=0x") + 6
                if pos + 8 <= len(t):
                    try:
                        r10_value = int(t[pos : pos + 8], 16)
                    except ValueError:
                        pass
        self._in_target = in_target
        self.r10_value = r10_value
        return r10_value


class Rh850TraceLogTailer:
    """Managed incremental reader for a growing RH850 QEMU `-d cpu` trace file."""

    def __init__(
        self,
        log_path: str,
        target_pc: int,
        max_bytes: int = MAX_TRACE_LOG_BYTES,
        chunk_size: int = TRACE_READ_CHUNK_BYTES,
    ) -> None:
        self.log_path = log_path
        self.max_bytes = max_bytes
        self.chunk_size = chunk_size
        self.parser = Rh850TraceStreamParser(target_pc)
        self.bytes_read = 0
        self._fh = None

    def __enter__(self) -> "Rh850TraceLogTailer":
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        self.close()

    def close(self) -> None:
        if self._fh is not None:
            try:
                self._fh.close()
            finally:
                self._fh = None

    def drain(self) -> int | None:
        if self._fh is None:
            try:
                self._fh = open(self.log_path, "rb")
            except FileNotFoundError:
                return self.parser.r10_value
        while self.bytes_read < self.max_bytes:
            to_read = min(self.chunk_size, self.max_bytes - self.bytes_read)
            raw = self._fh.read(to_read)
            if not raw:
                break
            self.bytes_read += len(raw)
            self.parser.feed(raw.decode("utf-8", errors="ignore"))
            if self.parser.r10_value is not None:
                break
        return self.parser.r10_value


def parse_r10_at_pc(log: str, target_pc: int) -> int | None:
    parser = Rh850TraceStreamParser(target_pc)
    return parser.feed(log)


def run_qemu_rh850(
    elf_path: str,
    halt_pc: int,
    timeout_s: float = 10.0,
    machine: str = "rh850-u2b",
    cpu: str = "g4mh2",
    qemu_bin: str | None = None,
) -> int:
    exe = qemu_bin or find_qemu_rh850()
    if not exe:
        raise RuntimeError("qemu-system-rh850 not found (set QEMU_RH850 or install in ~/bin)")
    with tempfile.NamedTemporaryFile(prefix="rustauto-rh850-", suffix=".log", delete=False) as tf:
        log_path = tf.name
    proc = None
    try:
        proc = subprocess.Popen(
            [
                exe,
                "-M",
                machine,
                "-cpu",
                cpu,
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
        with Rh850TraceLogTailer(log_path, halt_pc, max_bytes=MAX_TRACE_LOG_BYTES) as tailer:
            t0 = time.monotonic()
            val = None
            while time.monotonic() - t0 < timeout_s:
                val = tailer.drain()
                if val is not None or tailer.bytes_read >= MAX_TRACE_LOG_BYTES:
                    break
                if proc.poll() is not None:
                    val = tailer.drain()
                    break
                time.sleep(0.02)
            if proc.poll() is None:
                proc.kill()
            proc.wait()
            if val is None:
                val = tailer.drain()
        if val is None:
            raise RuntimeError(f"RH850 QEMU timeout waiting for PC=0x{halt_pc:08x} on {elf_path}")
        return val
    finally:
        if proc is not None and proc.poll() is None:
            proc.kill()
            proc.wait()
        if os.path.exists(log_path):
            os.unlink(log_path)


def run_qemu_tricore(elf_path: str, halt_pc: int, timeout_s: float = 10.0) -> int:
    with tempfile.NamedTemporaryFile(prefix="rustauto-cdiff-", suffix=".log", delete=False) as tf:
        log_path = tf.name
    proc = None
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
        with TraceLogTailer(log_path, halt_pc, max_bytes=MAX_TRACE_LOG_BYTES) as tailer:
            t0 = time.monotonic()
            val = None
            while time.monotonic() - t0 < timeout_s:
                val = tailer.drain()
                if val is not None or tailer.bytes_read >= MAX_TRACE_LOG_BYTES:
                    break
                if proc.poll() is not None:
                    val = tailer.drain()
                    break
                time.sleep(0.02)
            if proc.poll() is None:
                proc.kill()
            proc.wait()
            if val is None:
                val = tailer.drain()
        if val is None:
            raise RuntimeError(f"QEMU timeout waiting for PC=0x{halt_pc:08x} on {elf_path}")
        return val
    finally:
        if proc is not None and proc.poll() is None:
            proc.kill()
            proc.wait()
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
    dwarfdump: str | None = None,
    host_cc_bin: str = "cc",
    host_cxx_bin: str = "c++",
    clang_bin: str = CLANG,
    lld_bin: str = LLD,
) -> tuple[str, list[str], int]:
    dwarfdump_bin = dwarfdump or get_dwarfdump()
    name = os.path.basename(src)
    is_cpp = name.endswith(".cpp")
    lang_flags = (
        ["-x", "c++", "-std=c++17", "-ffreestanding", "-fno-exceptions", "-fno-rtti", "-fno-builtin"]
        if is_cpp
        else ["-ffreestanding", "-fno-builtin"]
    )
    host_cc = [host_cxx_bin, "-std=c++17"] if is_cpp else [host_cc_bin]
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
            [clang_bin, "--target=tricore-unknown-none-eabi", "-mcpu=tc37x"]
            + lang_flags
            + [opt, "-g", "-c", src, "-o", tc_obj]
        )
        subprocess.check_call(
            [lld_bin, "-flavor", "gnu", "--gc-sections", "-T", tc_lds, tc_start, tc_obj, tc_libc, tc_rt, "-o", tc_elf]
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
            [clang_bin, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh"]
            + lang_flags
            + [opt, "-g", "-c", src, "-o", rh_obj]
        )
        subprocess.check_call(
            [lld_bin, "-flavor", "gnu", "--gc-sections", "-T", rh_lds, rh_start, rh_obj, rh_libc, rh_rt, "-o", rh_elf]
        )
        subprocess.check_call([dwarfdump_bin, "--verify", rh_elf], stdout=subprocess.DEVNULL)
        qemu_rh850 = find_qemu_rh850()
        if qemu_rh850 is not None and opt == "-O2":
            rh_halt = find_symbol(rh_elf, "_halt")
            rh_got = run_qemu_rh850(rh_elf, rh_halt, qemu_bin=qemu_rh850)
            if rh_got != expected:
                raise RuntimeError(
                    f"MISMATCH {name} {opt}: RH850 QEMU r10={rh_got} (0x{rh_got:x}) != "
                    f"host={expected} (0x{expected:x})"
                )
            rh_tag = "rh850=QEMU+DWARF OK"
        else:
            rh_tag = "rh850=ELF+DWARF OK"
        passed += 1
        lines.append(
            f"  [PASS] {name:30s} {opt}  host=tc37x={expected} (0x{expected:x})  {rh_tag}"
        )

    # Secondary ISA checks: TriCore TC1.8/DFPU (tc49x) & RH850 G4MH FXU SIMD at -O2
    tc49_lds = os.path.join(ROOT, "bsp/tricore-tc4xx/memory.x")
    tc49_obj = os.path.join(td, f"{name}.tc49.O2.o")
    tc49_elf = os.path.join(td, f"{name}.tc49.O2.elf")
    subprocess.check_call(
        [clang_bin, "--target=tricore-unknown-none-eabi", "-mcpu=tc49x"]
        + lang_flags
        + ["-O2", "-g", "-c", src, "-o", tc49_obj]
    )
    tc49_flags = read_elf32_flags(tc49_obj)
    if (tc49_flags & 0x80000) == 0:
        raise RuntimeError(f"{name}: tc49x e_flags 0x{tc49_flags:x} missing TC1.8 bit 0x80000")
    subprocess.check_call(
        [
            lld_bin, "-flavor", "gnu", "--gc-sections", "-T", tc49_lds,
            tc49_start, tc49_obj, tc49_libc, tc49_rt, "-o", tc49_elf,
        ]
    )
    subprocess.check_call([dwarfdump_bin, "--verify", tc49_elf], stdout=subprocess.DEVNULL)

    fxu_obj = os.path.join(td, f"{name}.fxu.O2.o")
    fxu_elf = os.path.join(td, f"{name}.fxu.O2.elf")
    subprocess.check_call(
        [clang_bin, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh-fxu"]
        + lang_flags
        + ["-O2", "-g", "-c", src, "-o", fxu_obj]
    )
    fxu_flags = read_elf32_flags(fxu_obj)
    if fxu_flags != 0x301505:
        raise RuntimeError(f"{name}: rh850g4mh-fxu e_flags 0x{fxu_flags:x} != 0x301505")
    subprocess.check_call(
        [
            lld_bin, "-flavor", "gnu", "--gc-sections", "-T", rh_lds,
            rh_start, fxu_obj, fxu_libc, fxu_rt, "-o", fxu_elf,
        ]
    )
    subprocess.check_call([dwarfdump_bin, "--verify", fxu_elf], stdout=subprocess.DEVNULL)
    lines.append(
        f"  [PASS] {name:30s} -O2  tc49x=0x{tc49_flags:x}+ELF+DWARF  rh850-fxu=0x{fxu_flags:x}+ELF+DWARF"
    )
    return name, lines, passed


def main(argv: list[str] | None = None) -> int:
    import cli_util

    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args(argv)

    clang_bin = os.environ.get("CLANG", CLANG)
    lld_bin = os.environ.get("LLD", LLD)
    llvm_mc_bin = os.environ.get("LLVM_MC", LLVM_MC)
    dwarfdump_bin = get_dwarfdump()
    host_cc_bin = os.environ.get("HOST_CC", "cc")
    host_cxx_bin = os.environ.get("HOST_CXX", "c++")

    cli_util.require_tools(
        [
            cli_util.ToolSpec("clang", clang_bin, "Run 'make build-llvm' (or set CLANG)."),
            cli_util.ToolSpec("lld", lld_bin, "Run 'make build-llvm' (or set LLD)."),
            cli_util.ToolSpec("llvm-mc", llvm_mc_bin, "Run 'make build-llvm' (or set LLVM_MC)."),
            cli_util.ToolSpec("llvm-dwarfdump", dwarfdump_bin, "Install LLVM 22 tools or set LLVM_DWARFDUMP."),
            cli_util.ToolSpec("qemu-system-tricore", "qemu-system-tricore", "Install qemu-system-misc."),
            cli_util.ToolSpec("cc", host_cc_bin, "Install a host C compiler or set HOST_CC."),
            cli_util.ToolSpec("c++", host_cxx_bin, "Install a host C++ compiler or set HOST_CXX."),
        ],
        root=Path(ROOT),
    )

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
        mc_inc = ["-I", ROOT, "-I", os.path.join(ROOT, "bsp", "common")]
        subprocess.check_call(
            [
                llvm_mc_bin,
                "-triple=tricore-unknown-none-eabi",
                "-mcpu=tc37x",
                *mc_inc,
                "-filetype=obj",
                os.path.join(ROOT, "bsp/tricore-tc3xx/start_qemu.s"),
                "-o",
                tc_start,
            ]
        )
        subprocess.check_call(
            [
                llvm_mc_bin,
                "-triple=tricore-unknown-none-eabi",
                "-mcpu=tc49x",
                *mc_inc,
                "-filetype=obj",
                os.path.join(ROOT, "bsp/tricore-tc4xx/start.s"),
                "-o",
                tc49_start,
            ]
        )
        subprocess.check_call(
            [
                llvm_mc_bin,
                "-triple=rh850-unknown-none-eabi",
                "-mcpu=rh850g4mh",
                *mc_inc,
                "-filetype=obj",
                os.path.join(ROOT, "bsp/rh850-u2x/start.s"),
                "-o",
                rh_start,
            ]
        )

        host_driver_c = os.path.join(td, "driver.c")
        with open(host_driver_c, "w", encoding="utf-8") as fh:
            fh.write(
                '#include <stdio.h>\nextern unsigned rust_main(void);\n'
                'int main(void){ printf("%u\\n", rust_main()); return 0; }\n'
            )
        host_driver_cpp = os.path.join(td, "driver.cpp")
        with open(host_driver_cpp, "w", encoding="utf-8") as fh:
            fh.write(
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
                    dwarfdump_bin,
                    host_cc_bin,
                    host_cxx_bin,
                    clang_bin,
                    lld_bin,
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
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
