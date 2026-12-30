#!/usr/bin/env python3
"""Table-driven standalone turnkey C11 & C++17 multilib verification suite."""

from __future__ import annotations

import argparse
from collections.abc import Callable, Sequence
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import subprocess
import sys
from typing import TypeVar

import cli_util

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "build/clang-standalone"
SRC = "tests/clang/standalone"

HOST_BUILDS = [
    (["{cc}", "-O2", "-Wall", "-Werror", f"{SRC}/standalone_c_app.c", "-lm", "-o", "build/clang-standalone/host_c"]),
    (["{cxx}", "-std=c++17", "-O2", "-Wall", "-Werror", f"{SRC}/standalone_cpp_app.cpp", "-lm", "-o", "build/clang-standalone/host_cpp"]),
    (["{cxx}", "-std=c++17", "-O2", "-Wall", "-Werror", f"{SRC}/standalone_cpp_full_app.cpp", "-lm", "-o", "build/clang-standalone/host_cpp_full"]),
    (["{cxx}", "-std=c++17", "-O2", "-Wall", "-Werror", f"{SRC}/cpp_exceptions_test.cpp", "-o", "build/clang-standalone/host_cpp_exc"]),
    (["{cc}", "-O2", "-Wall", "-Werror", f"{SRC}/standalone_c11_parity_app.c", "-lm", "-o", "build/clang-standalone/host_c11_parity"]),
    (["{cxx}", "-std=c++17", "-fno-exceptions", "-O2", "-Wall", "-Werror", f"{SRC}/standalone_cpp17_stl_app.cpp", "-lm", "-o", "build/clang-standalone/host_cpp17_stl_noexc"]),
    (["{cxx}", "-std=c++17", "-fexceptions", "-O2", "-Wall", "-Werror", f"{SRC}/standalone_cpp17_stl_app.cpp", "-lm", "-o", "build/clang-standalone/host_cpp17_stl_exc"]),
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
    ("c_rh850g3m_ccrh.elf", "clang", ["--target=rh850-unknown-none-ccrh", "-mcpu=rh850g3m", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c_app.c", "0x101501", False),
    ("c_rh850_ccrh.elf", "clang", ["--target=rh850-unknown-none-ccrh", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c_app.c", "0x301501", False),
    ("c_rh850_mabi_ccrh.elf", "clang", ["--target=rh850-unknown-none-eabi", "-mabi=ccrh", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c_app.c", "0x301501", False),
    ("c_rh850fxu_ccrh.elf", "clang", ["--target=rh850-unknown-none-ccrh", "-mcpu=rh850g4mh-fxu", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c_app.c", "0x301505", False),
    ("cpp_full_rh850_ccrh.elf", "clang++", ["--target=rh850-unknown-none-ccrh", "-std=c++17", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/standalone_cpp_full_app.cpp", "0x301501", False),
    ("cpp_exc_rh850_ccrh.elf", "clang++", ["--target=rh850-unknown-none-ccrh", "-std=c++17", "-fexceptions", "-frtti", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/cpp_exceptions_test.cpp", "0x301501", True),
    ("c11_parity_tc37.elf", "clang", ["--target=tricore-unknown-none-eabi", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c11_parity_app.c", "0x100000", False),
    ("c11_parity_tc49.elf", "clang", ["--target=tricore-unknown-none-eabi", "-mcpu=tc49x", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c11_parity_app.c", "0x80000", False),
    ("c11_parity_rh850.elf", "clang", ["--target=rh850-unknown-none-eabi", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c11_parity_app.c", "0x301501", False),
    ("c11_parity_rh850_ccrh.elf", "clang", ["--target=rh850-unknown-none-ccrh", "-O2", "-g", "-Wall", "-Werror", "-lm"], f"{SRC}/standalone_c11_parity_app.c", "0x301501", False),
    ("cpp17_stl_noexc_tc37.elf", "clang++", ["--target=tricore-unknown-none-eabi", "-std=c++17", "-fno-exceptions", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/standalone_cpp17_stl_app.cpp", "0x100000", False),
    ("cpp17_stl_exc_tc37.elf", "clang++", ["--target=tricore-unknown-none-eabi", "-std=c++17", "-fexceptions", "-frtti", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/standalone_cpp17_stl_app.cpp", "0x100000", True),
    ("cpp17_stl_noexc_rh850.elf", "clang++", ["--target=rh850-unknown-none-eabi", "-std=c++17", "-fno-exceptions", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/standalone_cpp17_stl_app.cpp", "0x301501", False),
    ("cpp17_stl_exc_rh850.elf", "clang++", ["--target=rh850-unknown-none-eabi", "-std=c++17", "-fexceptions", "-frtti", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/standalone_cpp17_stl_app.cpp", "0x301501", True),
    ("ssp_trap_tc37.elf", "clang", ["--target=tricore-unknown-none-eabi", "-fstack-protector-strong", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/stack_protector_trap.c", "0x100000", False),
    ("ssp_trap_tc49.elf", "clang", ["--target=tricore-unknown-none-eabi", "-mcpu=tc49x", "-fstack-protector-strong", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/stack_protector_trap.c", "0x80000", False),
    ("ssp_trap_rh850.elf", "clang", ["--target=rh850-unknown-none-eabi", "-fstack-protector-strong", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/stack_protector_trap.c", "0x301501", False),
    ("ssp_trap_rh850_ccrh.elf", "clang", ["--target=rh850-unknown-none-ccrh", "-fstack-protector-strong", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/stack_protector_trap.c", "0x301501", False),
    ("ssp_override_tc37.elf", "clang", ["--target=tricore-unknown-none-eabi", "-fstack-protector-strong", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/stack_protector_override.c", "0x100000", False),
    ("ssp_override_tc49.elf", "clang", ["--target=tricore-unknown-none-eabi", "-mcpu=tc49x", "-fstack-protector-strong", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/stack_protector_override.c", "0x80000", False),
    ("ssp_override_rh850.elf", "clang", ["--target=rh850-unknown-none-eabi", "-fstack-protector-strong", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/stack_protector_override.c", "0x301501", False),
    ("ssp_override_rh850_ccrh.elf", "clang", ["--target=rh850-unknown-none-ccrh", "-fstack-protector-strong", "-O2", "-g", "-Wall", "-Werror"], f"{SRC}/stack_protector_override.c", "0x301501", False),
]

RUNTIME_CHECKS = [
    ("tc49x", "lib/clang-runtimes/tricore/tc18/lib/libm.a", r"add\.df|mul\.df|sub\.df"),
    ("tc37x", "lib/clang-runtimes/tricore/tc162/lib/libc.a", r"swap\.w"),
    ("tc37x", "lib/clang-runtimes/tricore/tc162/lib/libc++.a", r"swap\.w"),
    ("rh850g3m", "lib/clang-runtimes/rh850/g3m/lib/libc.a", r"ldl\.w"),
    ("rh850g4mh", "lib/clang-runtimes/rh850/g4mh/lib/libc++.a", r"ldl\.w"),
    ("rh850g3m", "lib/clang-runtimes/rh850/g3m-ccrh/lib/libc.a", r"ldl\.w"),
    ("rh850g4mh", "lib/clang-runtimes/rh850/g4mh-ccrh/lib/libc++.a", r"ldl\.w"),
]

ATOMIC_FREE_ARCHIVES = (
    "lib/clang-runtimes/tricore/tc162/lib/libc.a",
    "lib/clang-runtimes/rh850/g3m/lib/libc.a",
    "lib/clang-runtimes/rh850/g3m-ccrh/lib/libc.a",
)


T = TypeVar("T")


class _TaskResult:
    __slots__ = ("ok", "stdout", "stderr", "exit_code")

    def __init__(self, ok: bool, stdout: str = "", stderr: str = "", exit_code: int = 0) -> None:
        self.ok = ok
        self.stdout = stdout
        self.stderr = stderr
        self.exit_code = exit_code


def runtime_archive_path(tc_bin: Path, rel_path: str) -> Path:
    """Resolve a runtime archive path relative to the parent of ``TOOLCHAIN_BIN``."""
    return tc_bin.parent / rel_path


def _run_captured(cmd: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, cwd=ROOT, text=True, capture_output=True, check=False)


def _emit_result(res: _TaskResult) -> None:
    if res.stdout:
        sys.stdout.write(res.stdout)
    if res.stderr:
        sys.stderr.write(res.stderr)


def _safe_invoke(worker: Callable[[T], _TaskResult], item: T) -> _TaskResult:
    try:
        return worker(item)
    except OSError as exc:
        return _TaskResult(ok=False, stderr=f"ERROR: {exc}\n", exit_code=1)


def _run_batch(
    items: Sequence[T],
    worker: Callable[[T], _TaskResult],
    jobs: int,
) -> int:
    if not items:
        return 0
    if jobs == 1 or len(items) == 1:
        for item in items:
            res = _safe_invoke(worker, item)
            _emit_result(res)
            if not res.ok:
                return res.exit_code or 1
        return 0

    workers = min(jobs, len(items))
    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = [pool.submit(_safe_invoke, worker, item) for item in items]
        for idx, fut in enumerate(futures):
            res = fut.result()
            _emit_result(res)
            if not res.ok:
                for pending in futures[idx + 1 :]:
                    pending.cancel()
                return res.exit_code or 1
    return 0


def _run_host_build(cmd_template: list[str], host_cc: str, host_cxx: str) -> _TaskResult:
    cmd = [tok.format(cc=host_cc, cxx=host_cxx) for tok in cmd_template]
    proc = _run_captured(cmd)
    return _TaskResult(
        ok=proc.returncode == 0,
        stdout=proc.stdout,
        stderr=proc.stderr,
        exit_code=proc.returncode,
    )


def _run_cross_case(
    case: tuple[str, str, list[str], str, str, bool],
    tc_bin: Path,
    llvm_dwarfdump: str,
) -> _TaskResult:
    name, tool, flags, src, eflags, check_eh = case
    elf = f"build/clang-standalone/{name}"
    stdout_parts: list[str] = []
    stderr_parts: list[str] = []

    comp = _run_captured([str(tc_bin / tool), *flags, src, "-o", elf])
    if comp.stdout:
        stdout_parts.append(comp.stdout)
    if comp.stderr:
        stderr_parts.append(comp.stderr)
    if comp.returncode != 0:
        return _TaskResult(False, "".join(stdout_parts), "".join(stderr_parts), comp.returncode)

    hdr = _run_captured(["readelf", "-h", elf])
    if hdr.returncode != 0:
        if hdr.stdout:
            stdout_parts.append(hdr.stdout)
        if hdr.stderr:
            stderr_parts.append(hdr.stderr)
        return _TaskResult(False, "".join(stdout_parts), "".join(stderr_parts), hdr.returncode)
    if eflags not in hdr.stdout:
        stderr_parts.append(f"ERROR: expected {eflags} in {elf}\n")
        return _TaskResult(False, "".join(stdout_parts), "".join(stderr_parts), 1)

    if check_eh:
        secs = _run_captured(["readelf", "-S", elf])
        if secs.returncode != 0:
            if secs.stdout:
                stdout_parts.append(secs.stdout)
            if secs.stderr:
                stderr_parts.append(secs.stderr)
            return _TaskResult(False, "".join(stdout_parts), "".join(stderr_parts), secs.returncode)
        for sec in (".eh_frame", ".eh_frame_hdr", ".gcc_except_table"):
            if sec not in secs.stdout:
                stderr_parts.append(f"ERROR: missing section {sec} in {elf}\n")
                return _TaskResult(False, "".join(stdout_parts), "".join(stderr_parts), 1)

    dd = _run_captured([llvm_dwarfdump, "--verify", elf])
    if dd.stdout:
        stdout_parts.append(dd.stdout)
    if dd.stderr:
        stderr_parts.append(dd.stderr)
    if dd.returncode != 0:
        return _TaskResult(False, "".join(stdout_parts), "".join(stderr_parts), dd.returncode)

    if any(flag.startswith("--target=rh850") for flag in flags):
        chk = _run_captured(
            [sys.executable, "scripts/elf32_util.py", "check-rh850-shared-ram", elf]
        )
        if chk.stdout:
            stdout_parts.append(chk.stdout)
        if chk.stderr:
            stderr_parts.append(chk.stderr)
        if chk.returncode != 0:
            return _TaskResult(False, "".join(stdout_parts), "".join(stderr_parts), chk.returncode)

    return _TaskResult(True, "".join(stdout_parts), "".join(stderr_parts), 0)


def _run_runtime_check(
    check: tuple[str, str, str],
    tc_bin: Path,
    llvm_objdump: str,
) -> _TaskResult:
    cpu, rel_archive, pat = check
    archive = str(runtime_archive_path(tc_bin, rel_archive))
    proc = _run_captured([llvm_objdump, "-d", f"--mcpu={cpu}", archive])
    if proc.returncode != 0:
        return _TaskResult(False, proc.stdout, proc.stderr, proc.returncode)
    if re.search(pat, proc.stdout) is None:
        return _TaskResult(False, "", f"ERROR: missing /{pat}/ in {archive}\n", 1)
    return _TaskResult(True, "", "", 0)


def _run_atomic_free_check(
    rel_archive: str,
    tc_bin: Path,
    llvm_nm: str,
) -> _TaskResult:
    archive = str(runtime_archive_path(tc_bin, rel_archive))
    proc = _run_captured([llvm_nm, "-u", archive])
    if proc.returncode != 0:
        return _TaskResult(False, proc.stdout, proc.stderr, proc.returncode)
    if "__atomic_" in proc.stdout:
        return _TaskResult(
            False,
            "",
            f"ERROR: unexpected unresolved __atomic_ symbol in {archive}\n",
            1,
        )
    return _TaskResult(True, "", "", 0)


def main(argv: list[str] | None = None) -> int:
    default_jobs = cli_util.default_jobs()
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog=(
            "Environment variables: TOOLCHAIN_BIN (default: build/toolchain/bin), "
            "LLVM_OBJDUMP (default: build/llvm-rustc/bin/llvm-objdump), "
            "LLVM_NM (default: build/llvm-rustc/bin/llvm-nm), "
            "LLVM_DWARFDUMP (default: llvm-dwarfdump-22 or llvm-dwarfdump), "
            "HOST_CC (default: cc), HOST_CXX (default: c++)."
        ),
    )
    parser.add_argument(
        "-j",
        "--jobs",
        type=cli_util.positive_int,
        default=default_jobs,
        help=f"Maximum concurrent worker threads (default: {default_jobs})",
    )
    args = parser.parse_args(argv)

    tc_bin = Path(os.environ.get("TOOLCHAIN_BIN", "build/toolchain/bin"))
    llvm_objdump = os.environ.get("LLVM_OBJDUMP", "build/llvm-rustc/bin/llvm-objdump")
    llvm_nm = os.environ.get("LLVM_NM", "build/llvm-rustc/bin/llvm-nm")
    llvm_dwarfdump = cli_util.resolve_dwarfdump()
    host_cc = os.environ.get("HOST_CC", "cc")
    host_cxx = os.environ.get("HOST_CXX", "c++")

    cli_util.require_tools(
        [
            cli_util.ToolSpec("clang", tc_bin / "clang", "Run 'make install-toolchain' or set TOOLCHAIN_BIN."),
            cli_util.ToolSpec("clang++", tc_bin / "clang++", "Run 'make install-toolchain' or set TOOLCHAIN_BIN."),
            cli_util.ToolSpec("llvm-objdump", llvm_objdump, "Run 'make build-llvm' or set LLVM_OBJDUMP."),
            cli_util.ToolSpec("llvm-nm", llvm_nm, "Run 'make build-llvm' or set LLVM_NM."),
            cli_util.ToolSpec("llvm-dwarfdump", llvm_dwarfdump, "Install LLVM 22 tools or set LLVM_DWARFDUMP."),
            cli_util.ToolSpec("cc", host_cc, "Install a host C compiler or set HOST_CC."),
            cli_util.ToolSpec("c++", host_cxx, "Install a host C++ compiler or set HOST_CXX."),
            cli_util.ToolSpec("readelf", "readelf", "Install binutils (readelf)."),
        ],
        root=ROOT,
    )

    OUT.mkdir(parents=True, exist_ok=True)
    rc = _run_batch(HOST_BUILDS, lambda cmd: _run_host_build(cmd, host_cc, host_cxx), args.jobs)
    if rc != 0:
        return rc

    rc = _run_batch(
        CROSS_CASES,
        lambda case: _run_cross_case(case, tc_bin, llvm_dwarfdump),
        args.jobs,
    )
    if rc != 0:
        return rc

    rc = _run_batch(
        RUNTIME_CHECKS,
        lambda check: _run_runtime_check(check, tc_bin, llvm_objdump),
        args.jobs,
    )
    if rc != 0:
        return rc

    rc = _run_batch(
        ATOMIC_FREE_ARCHIVES,
        lambda rel: _run_atomic_free_check(rel, tc_bin, llvm_nm),
        args.jobs,
    )
    if rc != 0:
        return rc

    utc_env = {**os.environ, "TZ": "UTC"}
    qemu_proc = subprocess.run(
        [
            sys.executable,
            "scripts/run-qemu-check.py",
            "--jobs",
            str(args.jobs),
            "build/clang-standalone/c_tc37.elf=@exit:build/clang-standalone/host_c:Standalone turnkey C11",
            "build/clang-standalone/cpp_tc37.elf=@exit:build/clang-standalone/host_cpp:Standalone turnkey C++17",
            "build/clang-standalone/cpp_full_tc37.elf=@exit:build/clang-standalone/host_cpp_full:Standalone turnkey full C++17 (RTTI+EH+setjmp+STL+math)",
            "build/clang-standalone/mc_tc37.elf=72:Standalone multi-core lock + per-core errno",
            "build/clang-standalone/cpp_exc_tc37.elf=@exit:build/clang-standalone/host_cpp_exc:Standalone C++17 exception unwinding (.eh_frame + CSA)",
            "build/clang-standalone/c11_parity_tc37.elf=@exit:build/clang-standalone/host_c11_parity:Standalone C11 parity (FMA, math, strto*, sscanf, time/fenv/wchar)",
            "build/clang-standalone/cpp17_stl_noexc_tc37.elf=@exit:build/clang-standalone/host_cpp17_stl_noexc:Standalone C++17 STL (-fno-exceptions)",
            "build/clang-standalone/cpp17_stl_exc_tc37.elf=@exit:build/clang-standalone/host_cpp17_stl_exc:Standalone C++17 STL (-fexceptions)",
            "build/clang-standalone/ssp_trap_tc37.elf=134:Standalone C11 stack-protector overflow trap (__stack_chk_fail -> abort)",
            "build/clang-standalone/ssp_override_tc37.elf=77:Standalone C11 stack-protector strong __stack_chk_fail override",
        ],
        cwd=ROOT,
        env=utc_env,
        text=True,
        check=False,
    )
    if qemu_proc.returncode != 0:
        return qemu_proc.returncode

    print("Standalone turnkey C11 & C++17 multilib compiler tests passed for TriCore and RH850.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
