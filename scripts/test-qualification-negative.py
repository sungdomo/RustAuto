#!/usr/bin/env python3
"""Fail-closed ISO 26262-8 negative qualification suite for RustAuto.

Verifies that host safety gates, static analyzers, rustc, and rust-lld reject
invalid flags, malformed source, bad inline assembly, undefined symbols, and
linker memory overflows without emitting corrupt output artifacts.
"""

from __future__ import annotations

import argparse
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, dataclass
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
from typing import TypeVar

SCRIPT_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPT_DIR.parent

if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402

DEFAULT_TC18_TARGET = "tricore-tc18-unknown-none-eabi"
DEFAULT_RH850_TARGET = "rh850-g4mh-unknown-none-eabi"
LLVM_PROF_RAW_MAGIC_32 = 0xFF6C70726F667281

_T = TypeVar("_T")


def _run_tasks(tasks: list[Callable[[], _T]], jobs: int) -> list[_T]:
    if jobs == 1 or len(tasks) <= 1:
        return [task() for task in tasks]
    with ThreadPoolExecutor(max_workers=min(jobs, len(tasks))) as pool:
        futs = [pool.submit(task) for task in tasks]
        return [fut.result() for fut in futs]


@dataclass
class CaseResult:
    case_id: str
    category: str
    description: str
    passed: bool
    returncode: int
    detail: str


def _ensure_host_bins(prefix: Path | None) -> dict[str, Path]:
    names = ("rustauto-safety-check", "rustauto-stack-analyzer", "cargo-rustauto-cov")
    resolved: dict[str, Path] = {}
    missing: list[str] = []
    for name in names:
        candidates: list[Path] = []
        if prefix is not None:
            candidates.append(prefix / "bin" / name)
        candidates.append(ROOT_DIR / "target" / "release" / name)
        candidates.append(ROOT_DIR / "target" / "debug" / name)
        p = cli_util.find_binary(name, candidates=candidates, required=False)
        if p is not None:
            resolved[name] = p
        else:
            missing.append(name)

    if missing and prefix is None:
        cargo = shutil.which("cargo")
        if cargo is None:
            alt = Path.home() / ".cargo" / "bin" / "cargo"
            cargo = str(alt) if alt.is_file() else None
        if cargo is not None:
            cmd = [
                cargo,
                "build",
                "--offline",
                "-p",
                "rustauto-targets",
                "-p",
                "rustauto-stack-analyzer",
                "-p",
                "cargo-rustauto-cov",
            ]
            subprocess.run(cmd, cwd=ROOT_DIR, check=True)
            for name in list(missing):
                p = cli_util.find_binary(
                    name,
                    candidates=[
                        ROOT_DIR / "target" / "release" / name,
                        ROOT_DIR / "target" / "debug" / name,
                    ],
                    required=False,
                )
                if p is not None:
                    resolved[name] = p
                    missing.remove(name)

    if missing:
        raise RuntimeError(
            f"Missing required host qualification binaries: {', '.join(missing)}"
        )
    return resolved


def _expect_fail(
    case_id: str,
    category: str,
    description: str,
    cmd: list[str],
    *,
    env: dict[str, str] | None = None,
    cwd: Path | None = None,
    forbid_output: Path | None = None,
    forbid_substr: str | None = None,
    expected_returncode: int | None = None,
) -> CaseResult:
    proc = cli_util.run_captured(cmd, env=env, cwd=cwd)
    combined = (proc.stderr + "\n" + proc.stdout).strip()
    if proc.returncode == 0:
        return CaseResult(
            case_id=case_id,
            category=category,
            description=description,
            passed=False,
            returncode=proc.returncode,
            detail="Expected non-zero exit code, got 0",
        )
    if expected_returncode is not None and proc.returncode != expected_returncode:
        return CaseResult(
            case_id=case_id,
            category=category,
            description=description,
            passed=False,
            returncode=proc.returncode,
            detail=(
                f"Expected exit code {expected_returncode}, got {proc.returncode}: "
                f"{combined[:240]}"
            ),
        )
    if forbid_output is not None and forbid_output.exists():
        return CaseResult(
            case_id=case_id,
            category=category,
            description=description,
            passed=False,
            returncode=proc.returncode,
            detail=f"Forbidden output artifact was emitted: {forbid_output}",
        )
    if forbid_substr and forbid_substr in combined:
        return CaseResult(
            case_id=case_id,
            category=category,
            description=description,
            passed=False,
            returncode=proc.returncode,
            detail=f"Output contained forbidden text '{forbid_substr}': {combined[:240]}",
        )
    summary = combined.splitlines()[0][:200] if combined else "rejected"
    return CaseResult(
        case_id=case_id,
        category=category,
        description=description,
        passed=True,
        returncode=proc.returncode,
        detail=summary,
    )


def run_host_cases(
    bins: dict[str, Path], tmp: Path, *, jobs: int | None = None
) -> list[CaseResult]:
    worker_jobs = cli_util.default_jobs() if jobs is None else jobs
    safety = str(bins["rustauto-safety-check"])
    stack = str(bins["rustauto-stack-analyzer"])
    cov = str(bins["cargo-rustauto-cov"])
    qkit = str(SCRIPT_DIR / "run-qkit.py")
    dummy_rs = tmp / "dummy.rs"
    dummy_rs.write_text("#![no_std]\npub fn f() -> u32 { 1 }\n", encoding="utf-8")
    dummy_cpp = tmp / "dummy.cpp"
    dummy_cpp.write_text("int f() { return 1; }\n", encoding="utf-8")
    dummy_c = tmp / "dummy.c"
    dummy_c.write_text("int f(void) { return 1; }\n", encoding="utf-8")
    bad_elf = tmp / "corrupt.elf"
    bad_elf.write_bytes(b"NOT_AN_ELF_FILE")
    bad_profraw = tmp / "corrupt.profraw"
    bad_profraw.write_bytes(b"\x00\x01\x02\x03")

    trunc_profraw = tmp / "truncated_v10.profraw"
    trunc_profraw.write_bytes(struct.pack("<QQQ", LLVM_PROF_RAW_MAGIC_32, 10, 0))

    bad_ver_profraw = tmp / "bad_version.profraw"
    bad_ver_profraw.write_bytes(
        struct.pack("<QQ", LLVM_PROF_RAW_MAGIC_32, 99) + b"\x00" * (128 - 16)
    )

    rsp_unwind = tmp / "hidden_unwind.rsp"
    rsp_unwind.write_text(
        f"--target\n{DEFAULT_TC18_TARGET}\n"
        "--crate-type=lib\n"
        "-C\npanic=unwind\n"
        "-C\nopt-level=2\n"
        "-C\noverflow-checks=yes\n"
        "--remap-path-prefix=/a=/src\n"
        "-Z\nemit-stack-sizes\n"
        f"{dummy_rs}\n",
        encoding="utf-8",
    )

    rsp_cyc_a = tmp / "cyc_a.rsp"
    rsp_cyc_b = tmp / "cyc_b.rsp"
    rsp_cyc_a.write_text(f"@{rsp_cyc_b}\n", encoding="utf-8")
    rsp_cyc_b.write_text(f"@{rsp_cyc_a}\n", encoding="utf-8")

    rsp_clang = tmp / "hidden_clang_o3.rsp"
    rsp_clang.write_text(
        "--target=tricore-unknown-none-eabi -mcpu=tc49x -O3 -fexceptions "
        f"-fno-rtti -fstack-size-section -ffile-prefix-map=/a=/src -c {dummy_cpp}\n",
        encoding="utf-8",
    )

    bad_sa_cfg = tmp / "bad_sa_config.json"
    bad_sa_cfg.write_text("{not-valid-json", encoding="utf-8")

    specs: list[tuple[tuple[object, ...], dict[str, object]]] = [
        (
            (
                "NEG-SC-01",
                "safety-check",
                "Reject -C panic=unwind on tricore-tc18-unknown-none-eabi",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_TC18_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "panic=unwind",
                    "-C",
                    "opt-level=2",
                    "-C",
                    "overflow-checks=yes",
                    "--remap-path-prefix=/a=/src",
                    "-Z",
                    "emit-stack-sizes",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-02",
                "safety-check",
                "Reject missing overflow-checks in release profile",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_TC18_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "opt-level=2",
                    "--remap-path-prefix=/a=/src",
                    "-Z",
                    "emit-stack-sizes",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-03",
                "safety-check",
                "Reject missing --remap-path-prefix in release profile",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_TC18_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "opt-level=2",
                    "-C",
                    "overflow-checks=yes",
                    "-Z",
                    "emit-stack-sizes",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-04",
                "safety-check",
                "Reject missing -Z emit-stack-sizes in release profile",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_TC18_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "opt-level=2",
                    "-C",
                    "overflow-checks=yes",
                    "--remap-path-prefix=/a=/src",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-05A",
                "safety-check",
                "Reject unverified opt-level=3 for rustc",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_TC18_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "opt-level=3",
                    "-C",
                    "overflow-checks=yes",
                    "--remap-path-prefix=/a=/src",
                    "-Z",
                    "emit-stack-sizes",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-05B",
                "safety-check",
                "Reject unverified -O3 for clang",
                [
                    safety,
                    "clang",
                    "--target=tricore-unknown-none-eabi",
                    "-mcpu=tc49x",
                    "-O3",
                    "-fstack-size-section",
                    "-ffile-prefix-map=/a=/src",
                    "-c",
                    str(dummy_c),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-05C",
                "safety-check",
                "Reject unverified bare -O for clang",
                [
                    safety,
                    "clang",
                    "--target=tricore-unknown-none-eabi",
                    "-mcpu=tc49x",
                    "-O",
                    "-fstack-size-section",
                    "-ffile-prefix-map=/a=/src",
                    "-c",
                    str(dummy_c),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-06A",
                "safety-check",
                "Reject C++ -fexceptions on tricore-unknown-none-eabi",
                [
                    safety,
                    "clang++",
                    "--target=tricore-unknown-none-eabi",
                    "-mcpu=tc49x",
                    "-O2",
                    "-fexceptions",
                    "-fno-rtti",
                    "-fstack-size-section",
                    "-ffile-prefix-map=/a=/src",
                    "-c",
                    str(dummy_cpp),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-06B",
                "safety-check",
                "Reject C++ -frtti on tricore-unknown-none-eabi",
                [
                    safety,
                    "clang++",
                    "--target=tricore-unknown-none-eabi",
                    "-mcpu=tc49x",
                    "-O2",
                    "-fno-exceptions",
                    "-frtti",
                    "-fstack-size-section",
                    "-ffile-prefix-map=/a=/src",
                    "-c",
                    str(dummy_cpp),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-07",
                "safety-check",
                "Reject RH850 release build without RUSTAUTO_ACK_HOST_ONLY_TARGET=1",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_RH850_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "opt-level=2",
                    "-C",
                    "overflow-checks=yes",
                    "--remap-path-prefix=/a=/src",
                    "-Z",
                    "emit-stack-sizes",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-08",
                "safety-check",
                "Reject malformed -Z stack-protector=bogus",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_TC18_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "opt-level=2",
                    "-C",
                    "overflow-checks=yes",
                    "--remap-path-prefix=/a=/src",
                    "-Z",
                    "emit-stack-sizes",
                    "-Z",
                    "stack-protector=bogus",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SA-01",
                "stack-analyzer",
                "Reject missing ELF path",
                [stack, str(tmp / "does_not_exist.elf")],
            ),
            {"forbid_substr": "panicked at"},
        ),
        (
            (
                "NEG-SA-02",
                "stack-analyzer",
                "Reject corrupt/truncated non-ELF file without panicking",
                [stack, str(bad_elf)],
            ),
            {"forbid_substr": "panicked at"},
        ),
        (
            (
                "NEG-COV-01",
                "coverage",
                "Reject out-of-range --min-mcdc 101 threshold",
                [cov, "--min-mcdc", "101", "--elf", str(bad_elf)],
            ),
            {"forbid_substr": "panicked at"},
        ),
        (
            (
                "NEG-COV-02",
                "coverage",
                "Reject corrupt .profraw input",
                [
                    cov,
                    "--elf",
                    str(bad_elf),
                    "--profraw",
                    str(bad_profraw),
                    "--out-dir",
                    str(tmp / "cov_out"),
                ],
            ),
            {"forbid_substr": "panicked at"},
        ),
        (
            (
                "NEG-SC-09",
                "safety-check",
                "Reject conflicting duplicate -C panic=abort -C panic=unwind",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_TC18_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "panic=abort",
                    "-C",
                    "panic=unwind",
                    "-C",
                    "opt-level=2",
                    "-C",
                    "overflow-checks=yes",
                    "--remap-path-prefix=/a=/src",
                    "-Z",
                    "emit-stack-sizes",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-10",
                "safety-check",
                "Reject conflicting duplicate -C opt-level=2 -C opt-level=3",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_TC18_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "panic=abort",
                    "-C",
                    "opt-level=2",
                    "-C",
                    "opt-level=3",
                    "-C",
                    "overflow-checks=yes",
                    "--remap-path-prefix=/a=/src",
                    "-Z",
                    "emit-stack-sizes",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-11",
                "safety-check",
                "Reject conflicting duplicate -C overflow-checks=yes -C overflow-checks=no",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_TC18_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "panic=abort",
                    "-C",
                    "opt-level=2",
                    "-C",
                    "overflow-checks=yes",
                    "-C",
                    "overflow-checks=no",
                    "--remap-path-prefix=/a=/src",
                    "-Z",
                    "emit-stack-sizes",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-12",
                "safety-check",
                "Expand rustc @response-file and reject hidden -C panic=unwind",
                [safety, "rustc", f"@{rsp_unwind}"],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-13",
                "safety-check",
                "Reject cyclic @response-file references",
                [safety, "rustc", f"@{rsp_cyc_a}"],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-14",
                "safety-check",
                "Expand clang++ @response-file and reject hidden -O3 / -fexceptions",
                [safety, "clang++", f"@{rsp_clang}"],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-15",
                "safety-check",
                "Enforce RUSTAUTO_SAFETY_PROFILE=release precedence over -C opt-level=0",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_TC18_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "panic=abort",
                    "-C",
                    "opt-level=0",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})},
        ),
        (
            (
                "NEG-SC-16",
                "safety-check",
                "Reject invalid RUSTAUTO_SAFETY_PROFILE=bogus",
                [
                    safety,
                    "rustc",
                    "--target",
                    DEFAULT_TC18_TARGET,
                    "--crate-type=lib",
                    "-C",
                    "panic=abort",
                    "-C",
                    "opt-level=2",
                    str(dummy_rs),
                ],
            ),
            {"env": cli_util.clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "bogus"})},
        ),
        (
            (
                "NEG-SA-03",
                "stack-analyzer",
                "Reject malformed JSON --config without panicking",
                [stack, str(bad_elf), "--config", str(bad_sa_cfg)],
            ),
            {"forbid_substr": "panicked at"},
        ),
        (
            (
                "NEG-SA-04",
                "stack-analyzer",
                "Reject malformed --isr spec without panicking",
                [stack, str(bad_elf), "--isr", "not_a_valid_isr_spec"],
            ),
            {"forbid_substr": "panicked at"},
        ),
        (
            (
                "NEG-COV-03",
                "coverage",
                "Reject truncated LLVM Raw Profile v10 header (24 bytes)",
                [
                    cov,
                    "--elf",
                    str(bad_elf),
                    "--profraw",
                    str(trunc_profraw),
                    "--out-dir",
                    str(tmp / "cov_trunc"),
                ],
            ),
            {"forbid_substr": "panicked at"},
        ),
        (
            (
                "NEG-COV-04",
                "coverage",
                "Reject corrupted Raw Profile version (99)",
                [
                    cov,
                    "--elf",
                    str(bad_elf),
                    "--profraw",
                    str(bad_ver_profraw),
                    "--out-dir",
                    str(tmp / "cov_badver"),
                ],
            ),
            {"forbid_substr": "panicked at"},
        ),
        (
            (
                "NEG-COV-05",
                "coverage",
                "Reject missing --profraw path without panicking",
                [
                    cov,
                    "--elf",
                    str(bad_elf),
                    "--profraw",
                    str(tmp / "missing.profraw"),
                    "--out-dir",
                    str(tmp / "cov_missing"),
                ],
            ),
            {"forbid_substr": "panicked at"},
        ),
        (
            (
                "NEG-QKIT-01",
                "qkit",
                "Reject unqualified --opt-levels 3 in run-qkit.py without emitting TQR",
                [
                    sys.executable,
                    qkit,
                    "--out-dir",
                    str(tmp / "qkit_opt3"),
                    "--opt-levels",
                    "3",
                ],
            ),
            {
                "expected_returncode": 2,
                "forbid_output": tmp / "qkit_opt3" / "TQR.json",
                "forbid_substr": "Traceback",
            },
        ),
        (
            (
                "NEG-QKIT-02",
                "qkit",
                "Reject unqualified --opt-levels 3 --with-clang in run-qkit.py without emitting TQR",
                [
                    sys.executable,
                    qkit,
                    "--out-dir",
                    str(tmp / "qkit_opt3_clang"),
                    "--opt-levels",
                    "3",
                    "--with-clang",
                ],
            ),
            {
                "expected_returncode": 2,
                "forbid_output": tmp / "qkit_opt3_clang" / "TQR.json",
                "forbid_substr": "Traceback",
            },
        ),
        (
            (
                "NEG-QKIT-03",
                "qkit",
                "Reject unqualified --target x86_64-unknown-linux-gnu in run-qkit.py without emitting TQR",
                [
                    sys.executable,
                    qkit,
                    "--out-dir",
                    str(tmp / "qkit_bad_target"),
                    "--target",
                    "x86_64-unknown-linux-gnu",
                ],
            ),
            {
                "expected_returncode": 2,
                "forbid_output": tmp / "qkit_bad_target" / "TQR.json",
                "forbid_substr": "Traceback",
            },
        ),
        (
            (
                "NEG-QKIT-04",
                "qkit",
                "Reject duplicate --opt-levels 2,2 in run-qkit.py without FileExistsError",
                [
                    sys.executable,
                    qkit,
                    "--out-dir",
                    str(tmp / "qkit_dup_opt"),
                    "--opt-levels",
                    "2,2",
                ],
            ),
            {
                "expected_returncode": 2,
                "forbid_output": tmp / "qkit_dup_opt" / "TQR.json",
                "forbid_substr": "FileExistsError",
            },
        ),
    ]
    tasks: list[Callable[[], CaseResult]] = [
        (lambda a=pos, kw=kwargs: _expect_fail(*a, **kw))  # type: ignore[arg-type]
        for pos, kwargs in specs
    ]
    return _run_tasks(tasks, worker_jobs)


def _run_adv_stack_and_mcdc(
    bins: dict[str, Path], prefix: Path | None, tmp: Path, *, jobs: int | None = None
) -> list[CaseResult]:
    worker_jobs = cli_util.default_jobs() if jobs is None else jobs
    def _llvm_candidates(tool_name: str) -> list[Path]:
        cands: list[Path] = []
        if prefix is not None:
            cands.append(prefix / "bin" / tool_name)
        cands.append(ROOT_DIR / "build" / "toolchain" / "bin" / tool_name)
        cands.append(ROOT_DIR / "build" / "llvm-rustc" / "bin" / tool_name)
        return cands

    clang = cli_util.find_binary("clang", candidates=_llvm_candidates("clang"), required=False)
    llvm_mc = cli_util.find_binary("llvm-mc", candidates=_llvm_candidates("llvm-mc"), required=False)
    lld = cli_util.find_binary("lld", candidates=_llvm_candidates("lld"), required=False)
    llvm_nm = cli_util.find_binary("llvm-nm", candidates=_llvm_candidates("llvm-nm"), required=False)
    qemu_bin = shutil.which("qemu-system-tricore")
    if clang is None or llvm_mc is None or lld is None:
        return [
            CaseResult(
                "NEG-ADV-SETUP",
                "stack-analyzer",
                "Locate clang, llvm-mc, and lld for adversarial ELF tests",
                False,
                1,
                f"clang={clang}, llvm-mc={llvm_mc}, lld={lld}",
            )
        ]

    stack = str(bins["rustauto-stack-analyzer"])
    cov = str(bins["cargo-rustauto-cov"])

    tc4_ld = ROOT_DIR / "bsp" / "tricore-tc4xx" / "ram-hil.x"
    tc4_start = tmp / "tc4_start_ram.o"
    cli_util.run_captured(
        [
            str(llvm_mc),
            "-triple=tricore-unknown-none-eabi",
            "-mcpu=tc4dx",
            "-I",
            str(ROOT_DIR),
            "-I",
            str(ROOT_DIR / "bsp" / "common"),
            "-filetype=obj",
            str(ROOT_DIR / "bsp" / "tricore-tc4xx" / "start_ram.s"),
            "-o",
            str(tc4_start),
        ]
    )

    def run_sa_indirect_and_csa() -> list[CaseResult]:
        sub = tmp / "adv_sa_indirect"
        sub.mkdir(parents=True, exist_ok=True)
        # Build stack_test.c + no_stack_size.c ELF for indirect-call & CSA budget tests.
        st_obj = sub / "tc_stack.o"
        ns_obj = sub / "tc_nosize.o"
        st_elf = sub / "tc_stack.elf"
        cli_util.run_captured(
            [
                str(clang),
                "--target=tricore-unknown-none-eabi",
                "-mcpu=tc49x",
                "-O2",
                "-g",
                "-ffreestanding",
                "-fno-builtin",
                "-fstack-size-section",
                "-c",
                str(ROOT_DIR / "tests" / "stack-analyzer" / "stack_test.c"),
                "-o",
                str(st_obj),
            ],
            cwd=sub,
        )
        cli_util.run_captured(
            [
                str(clang),
                "--target=tricore-unknown-none-eabi",
                "-mcpu=tc49x",
                "-O2",
                "-g",
                "-ffreestanding",
                "-fno-builtin",
                "-c",
                str(ROOT_DIR / "tests" / "stack-analyzer" / "no_stack_size.c"),
                "-o",
                str(ns_obj),
            ],
            cwd=sub,
        )
        cli_util.run_captured(
            [
                str(lld),
                "-flavor",
                "gnu",
                "-T",
                str(tc4_ld),
                str(tc4_start),
                str(st_obj),
                str(ns_obj),
                "-o",
                str(st_elf),
            ],
            cwd=sub,
        )
        return [
            _expect_fail(
                "NEG-SA-05",
                "stack-analyzer",
                "Reject unannotated indirect call in --strict mode",
                [stack, str(st_elf), "--entry", "rust_main", "--isr", "isr_low:2", "--strict"],
                cwd=sub,
                forbid_substr="panicked at",
            ),
            _expect_fail(
                "NEG-SA-07",
                "stack-analyzer",
                "Reject TriCore CSA usage exceeding --max-csa 1",
                [
                    stack,
                    str(st_elf),
                    "--config",
                    str(ROOT_DIR / "tests" / "stack-analyzer" / "config_tc.json"),
                    "--max-csa",
                    "1",
                ],
                cwd=sub,
                forbid_substr="panicked at",
            ),
        ]

    def run_sa_recursion() -> list[CaseResult]:
        sub = tmp / "adv_sa_rec"
        sub.mkdir(parents=True, exist_ok=True)
        # Self-recursive function ELF for unannotated cycle rejection.
        rec_c = sub / "rec_cycle.c"
        rec_c.write_text(
            "#include <stdint.h>\n"
            "uint32_t rec_cycle(uint32_t n) {\n"
            "  if (n == 0u) return 1u;\n"
            "  return n + rec_cycle(n - 1u);\n"
            "}\n"
            "uint32_t rust_main(void) { return rec_cycle(5u); }\n",
            encoding="utf-8",
        )
        rec_obj = sub / "rec_cycle.o"
        rec_elf = sub / "rec_cycle.elf"
        cli_util.run_captured(
            [
                str(clang),
                "--target=tricore-unknown-none-eabi",
                "-mcpu=tc49x",
                "-O0",
                "-g",
                "-ffreestanding",
                "-fno-builtin",
                "-fstack-size-section",
                "-c",
                str(rec_c),
                "-o",
                str(rec_obj),
            ],
            cwd=sub,
        )
        cli_util.run_captured(
            [
                str(lld),
                "-flavor",
                "gnu",
                "-T",
                str(tc4_ld),
                str(tc4_start),
                str(rec_obj),
                "-o",
                str(rec_elf),
            ],
            cwd=sub,
        )
        return [
            _expect_fail(
                "NEG-SA-06",
                "stack-analyzer",
                "Reject unannotated recursion cycle in --strict mode",
                [stack, str(rec_elf), "--entry", "rust_main", "--strict"],
                cwd=sub,
                forbid_substr="panicked at",
            )
        ]

    def run_mcdc_neg() -> list[CaseResult]:
        # 5-condition MC/DC negative test (missing independence vector + corrupt bitmap).
        if qemu_bin is None or llvm_nm is None:
            return [
                CaseResult(
                    "NEG-COV-06",
                    "coverage",
                    "5-condition MC/DC missing vector rejected (requires QEMU)",
                    False,
                    1,
                    f"qemu={qemu_bin}, llvm_nm={llvm_nm}",
                )
            ]

        import importlib.util

        sub = tmp / "adv_mcdc"
        sub.mkdir(parents=True, exist_ok=True)
        mcdc_spec = importlib.util.spec_from_file_location(
            "test_mcdc_neg", ROOT_DIR / "scripts" / "test-mcdc.py"
        )
        assert mcdc_spec is not None and mcdc_spec.loader is not None
        mcdc_mod = importlib.util.module_from_spec(mcdc_spec)
        mcdc_spec.loader.exec_module(mcdc_mod)

        mcdc5_c = sub / "mcdc5.c"
        mcdc5_c.write_text(
            "int decision5(int a, int b, int c, int d, int e) {\n"
            "  if ((a && b) || (c && d) || e) return 1;\n"
            "  return 0;\n"
            "}\n",
            encoding="utf-8",
        )
        mcdc5_o = sub / "mcdc5.o"
        cli_util.run_captured(
            [
                str(clang),
                "--target=tricore-unknown-none-eabi",
                "-mcpu=tc37x",
                "-std=c11",
                "-O0",
                "-g",
                "-ffreestanding",
                "-fno-builtin",
                "-fprofile-instr-generate",
                "-fcoverage-mapping",
                "-fcoverage-mcdc",
                "-c",
                str(mcdc5_c),
                "-o",
                str(mcdc5_o),
            ],
            cwd=sub,
        )
        tc3_start = ROOT_DIR / "build" / "bsp" / "tricore_start_qemu.o"
        if not tc3_start.is_file():
            tc3_start = sub / "tc3_start_qemu.o"
            cli_util.run_captured(
                [
                    str(llvm_mc),
                    "-triple=tricore-unknown-none-eabi",
                    "-mcpu=tc37x",
                    "-I",
                    str(ROOT_DIR),
                    "-I",
                    str(ROOT_DIR / "bsp" / "common"),
                    "-filetype=obj",
                    str(ROOT_DIR / "bsp" / "tricore-tc3xx" / "start_qemu.s"),
                    "-o",
                    str(tc3_start),
                ],
                cwd=sub,
            )
        tc3_ld = ROOT_DIR / "bsp" / "tricore-tc3xx" / "qemu-testboard.x"
        rt_lib = (
            ROOT_DIR / "build" / "toolchain" / "lib" / "clang-runtimes" / "tricore" / "tc162" / "lib"
        )
        if not (rt_lib / "libclang_rt.profile.a").is_file():
            rt_lib = (
                ROOT_DIR
                / "build"
                / "llvm-rustc"
                / "lib"
                / "clang-runtimes"
                / "tricore"
                / "tc162"
                / "lib"
            )

        def build_and_dump_5(
            tag: str, vectors: list[tuple[int, int, int, int, int]]
        ) -> tuple[Path, Path]:
            tag_dir = sub / tag
            tag_dir.mkdir(parents=True, exist_ok=True)
            calls = "".join(
                f"  r += decision5({a}, {b}, {c}, {d}, {e});\n" for a, b, c, d, e in vectors
            )
            drv_c = tag_dir / f"drv5_{tag}.c"
            drv_c.write_text(
                "#include <stdint.h>\n"
                '#include "rustauto_profile.h"\n'
                "extern int decision5(int, int, int, int, int);\n"
                "char g_prof_buf[4096] __attribute__((aligned(8)));\n"
                "uint32_t rust_main(void) {\n"
                "  __llvm_profile_reset_counters();\n"
                "  int r = 0;\n"
                f"{calls}"
                "  uint32_t sz = (uint32_t)__llvm_profile_get_size_for_buffer();\n"
                "  if (sz > sizeof(g_prof_buf)) return 0u;\n"
                "  int rc = __llvm_profile_write_buffer(g_prof_buf);\n"
                "  return (rc == 0 && r >= 0) ? sz : 0u;\n"
                "}\n",
                encoding="utf-8",
            )
            drv_o = tag_dir / f"drv5_{tag}.o"
            elf = tag_dir / f"mcdc5_{tag}.elf"
            profraw = tag_dir / f"mcdc5_{tag}.profraw"
            cli_util.run_captured(
                [
                    str(clang),
                    "--target=tricore-unknown-none-eabi",
                    "-mcpu=tc37x",
                    "-std=c11",
                    "-O2",
                    "-ffreestanding",
                    "-fno-builtin",
                    "-I",
                    str(ROOT_DIR / "runtime" / "c" / "include"),
                    "-c",
                    str(drv_c),
                    "-o",
                    str(drv_o),
                ],
                cwd=tag_dir,
            )
            cli_util.run_captured(
                [
                    str(lld),
                    "-flavor",
                    "gnu",
                    "-T",
                    str(tc3_ld),
                    str(tc3_start),
                    str(drv_o),
                    str(mcdc5_o),
                    str(rt_lib / "libclang_rt.profile.a"),
                    str(rt_lib / "libc.a"),
                    str(rt_lib / "libclang_rt.builtins.a"),
                    "-o",
                    str(elf),
                ],
                cwd=tag_dir,
            )
            mcdc_mod.dump_qemu_profile(elf, profraw)
            return elf, profraw

        # Full 6 independence vectors for (a && b) || (c && d) || e
        full_vecs = [
            (1, 1, 0, 0, 0),  # T via a&&b
            (0, 1, 0, 0, 0),  # F (proves a)
            (1, 0, 0, 0, 0),  # F (proves b)
            (0, 0, 1, 1, 0),  # T via c&&d
            (0, 0, 0, 1, 0),  # F (proves c)
            (0, 0, 1, 0, 0),  # F (proves d)
            (0, 0, 0, 0, 1),  # T via e
            (0, 0, 0, 0, 0),  # F (proves e)
        ]
        partial_vecs = full_vecs[:-2] + [(0, 0, 0, 0, 0)]  # missing e=1 true-only vector

        mcdc_results: list[CaseResult] = []
        elf_full, pr_full = build_and_dump_5("full", full_vecs)
        full_proc = cli_util.run_captured(
            [
                cov,
                "--elf",
                str(elf_full),
                "--profraw",
                str(pr_full),
                "--min-mcdc",
                "100.0",
                "--out-dir",
                str(sub / "cov5_full"),
            ]
        )
        if full_proc.returncode != 0:
            mcdc_results.append(
                CaseResult(
                    "NEG-COV-06",
                    "coverage",
                    "5-condition MC/DC baseline (full vectors) must achieve 100%",
                    False,
                    full_proc.returncode,
                    (full_proc.stderr + "\n" + full_proc.stdout).strip()[:240],
                )
            )
        else:
            elf_part, pr_part = build_and_dump_5("partial", partial_vecs)
            mcdc_results.append(
                _expect_fail(
                    "NEG-COV-06",
                    "coverage",
                    "Reject 5-condition MC/DC missing independence vector (< 100%)",
                    [
                        cov,
                        "--elf",
                        str(elf_part),
                        "--profraw",
                        str(pr_part),
                        "--min-mcdc",
                        "100.0",
                        "--out-dir",
                        str(sub / "cov5_part"),
                    ],
                    forbid_substr="panicked at",
                )
            )

        # Truncated bitmap payload with valid 128-byte v10 header length
        corrupt_bm = sub / "corrupt_bitmap.profraw"
        raw_full = pr_full.read_bytes()
        corrupt_bm.write_bytes(raw_full[: max(128, len(raw_full) - 8)])
        mcdc_results.append(
            _expect_fail(
                "NEG-COV-07",
                "coverage",
                "Reject .profraw with truncated bitmap payload",
                [
                    cov,
                    "--elf",
                    str(elf_full),
                    "--profraw",
                    str(corrupt_bm),
                    "--min-mcdc",
                    "100.0",
                    "--out-dir",
                    str(sub / "cov5_corrupt"),
                ],
                forbid_substr="panicked at",
            )
        )
        return mcdc_results

    branch_results = _run_tasks(
        [run_sa_indirect_and_csa, run_sa_recursion, run_mcdc_neg], worker_jobs
    )
    results: list[CaseResult] = []
    for chunk in branch_results:
        results.extend(chunk)
    return results


def run_compiler_cases(
    prefix: Path | None, tmp: Path, *, jobs: int | None = None
) -> list[CaseResult]:
    worker_jobs = cli_util.default_jobs() if jobs is None else jobs
    rustc = cli_util.find_rustc(ROOT_DIR, prefix, prefer_stage1=True, required=False)
    tc18_sys = cli_util.find_sysroot(
        ROOT_DIR,
        DEFAULT_TC18_TARGET,
        prefix,
        prefer_build_sysroot=True,
        required=False,
    )
    rh850_sys = cli_util.find_sysroot(
        ROOT_DIR,
        DEFAULT_RH850_TARGET,
        prefix,
        prefer_build_sysroot=True,
        required=False,
    )
    if rustc is None or tc18_sys is None or rh850_sys is None:
        return [
            CaseResult(
                case_id="NEG-SETUP",
                category="compiler",
                description="Locate stage-1 rustc and TriCore/RH850 sysroots",
                passed=False,
                returncode=1,
                detail=(
                    f"rustc={rustc}, tc18_sysroot={tc18_sys}, rh850_sysroot={rh850_sys}"
                ),
            )
        ]

    def rustc_args(target: str, sysroot: Path, src: Path, out: Path) -> list[str]:
        return [
            str(rustc),
            "--target",
            target,
            "--edition=2024",
            "--crate-type=lib",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=2",
            "--emit=obj",
            "--extern",
            f"core={sysroot / 'libcore.rlib'}",
            "--extern",
            f"compiler_builtins={sysroot / 'libcompiler_builtins.rlib'}",
            str(src),
            "-o",
            str(out),
        ]

    syntax_rs = tmp / "bad_syntax.rs"
    syntax_rs.write_text("#![no_std]\npub fn broken( {\n", encoding="utf-8")
    syntax_o = tmp / "bad_syntax.o"

    type_rs = tmp / "bad_type.rs"
    type_rs.write_text(
        "#![no_std]\npub fn mismatch(x: u32) -> u32 { x == 1 }\n", encoding="utf-8"
    )
    type_o = tmp / "bad_type.o"

    asm_tc_rs = tmp / "bad_asm_tc.rs"
    asm_tc_rs.write_text(
        "#![no_std]\n"
        '#[unsafe(no_mangle)] pub extern "C" fn bad() {\n'
        '    unsafe { core::arch::asm!("bogus_tricore_op"); }\n'
        "}\n",
        encoding="utf-8",
    )
    asm_tc_o = tmp / "bad_asm_tc.o"

    asm_rh_rs = tmp / "bad_asm_rh.rs"
    asm_rh_rs.write_text(
        "#![no_std]\n"
        '#[unsafe(no_mangle)] pub extern "C" fn bad() {\n'
        '    unsafe { core::arch::asm!("bogus_rh850_op"); }\n'
        "}\n",
        encoding="utf-8",
    )
    asm_rh_o = tmp / "bad_asm_rh.o"

    undef_rs = tmp / "undef_sym.rs"
    undef_rs.write_text(
        "#![no_std]\n"
        "#![no_main]\n"
        'unsafe extern "C" { fn definitely_missing_symbol() -> u32; }\n'
        "#[panic_handler]\n"
        "fn panic(_: &core::panic::PanicInfo<'_>) -> ! { loop {} }\n"
        '#[unsafe(no_mangle)] pub extern "C" fn _start() -> u32 {\n'
        "    unsafe { definitely_missing_symbol() }\n"
        "}\n",
        encoding="utf-8",
    )
    undef_elf = tmp / "undef_sym.elf"
    tiny_ld = tmp / "tiny_ram.x"
    tiny_ld.write_text(
        "MEMORY { RAM (rwx) : ORIGIN = 0x70000000, LENGTH = 64 }\n"
        "ENTRY(_start)\n"
        "SECTIONS {\n"
        "  .text : { *(.text*) } > RAM\n"
        "  .bss (NOLOAD) : { *(.bss*) } > RAM\n"
        "}\n",
        encoding="utf-8",
    )

    overflow_rs = tmp / "ram_overflow.rs"
    overflow_rs.write_text(
        "#![no_std]\n"
        "#![no_main]\n"
        "#[panic_handler]\n"
        "fn panic(_: &core::panic::PanicInfo<'_>) -> ! { loop {} }\n"
        '#[unsafe(no_mangle)] pub static mut BIG_BUF: [u8; 4096] = [0; 4096];\n'
        '#[unsafe(no_mangle)] pub extern "C" fn _start() -> u32 {\n'
        "    unsafe { core::ptr::addr_of!(BIG_BUF) as usize as u32 }\n"
        "}\n",
        encoding="utf-8",
    )
    overflow_elf = tmp / "ram_overflow.elf"

    compiler_specs = [
        (
            "NEG-RC-01",
            "compiler",
            "Reject malformed Rust syntax on tricore-tc18-unknown-none-eabi",
            rustc_args(DEFAULT_TC18_TARGET, tc18_sys, syntax_rs, syntax_o),
            syntax_o,
        ),
        (
            "NEG-RC-02",
            "compiler",
            "Reject Rust type mismatch on tricore-tc18-unknown-none-eabi",
            rustc_args(DEFAULT_TC18_TARGET, tc18_sys, type_rs, type_o),
            type_o,
        ),
        (
            "NEG-ASM-01",
            "compiler",
            "Reject invalid inline asm mnemonic on tricore-tc18-unknown-none-eabi",
            rustc_args(DEFAULT_TC18_TARGET, tc18_sys, asm_tc_rs, asm_tc_o),
            asm_tc_o,
        ),
        (
            "NEG-ASM-02",
            "compiler",
            "Reject invalid inline asm mnemonic on rh850-g4mh-unknown-none-eabi",
            rustc_args(DEFAULT_RH850_TARGET, rh850_sys, asm_rh_rs, asm_rh_o),
            asm_rh_o,
        ),
        (
            "NEG-LD-01",
            "linker",
            "Reject undefined symbol during rust-lld linking",
            [
                str(rustc),
                "--target",
                DEFAULT_TC18_TARGET,
                "--edition=2024",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=2",
                "--extern",
                f"core={tc18_sys / 'libcore.rlib'}",
                "--extern",
                f"compiler_builtins={tc18_sys / 'libcompiler_builtins.rlib'}",
                "-C",
                f"link-arg=-T{tiny_ld}",
                str(undef_rs),
                "-o",
                str(undef_elf),
            ],
            undef_elf,
        ),
        (
            "NEG-LD-02",
            "linker",
            "Reject MEMORY region overflow during rust-lld linking",
            [
                str(rustc),
                "--target",
                DEFAULT_TC18_TARGET,
                "--edition=2024",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=2",
                "--extern",
                f"core={tc18_sys / 'libcore.rlib'}",
                "--extern",
                f"compiler_builtins={tc18_sys / 'libcompiler_builtins.rlib'}",
                "-C",
                f"link-arg=-T{tiny_ld}",
                str(overflow_rs),
                "-o",
                str(overflow_elf),
            ],
            overflow_elf,
        ),
    ]

    def run_compiler_spec(
        case_id: str, category: str, description: str, cmd: list[str], forbid_output: Path
    ) -> CaseResult:
        case_dir = tmp / f"compiler_{case_id}"
        case_dir.mkdir(parents=True, exist_ok=True)
        return _expect_fail(
            case_id,
            category,
            description,
            cmd,
            cwd=case_dir,
            forbid_output=forbid_output,
        )

    tasks: list[Callable[[], CaseResult]] = [
        (lambda cid=cid, cat=cat, desc=desc, cmd=cmd, fo=fo: run_compiler_spec(cid, cat, desc, cmd, fo))
        for cid, cat, desc, cmd, fo in compiler_specs
    ]
    return _run_tasks(tasks, worker_jobs)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    default_jobs = cli_util.default_jobs()
    parser = argparse.ArgumentParser(
        description="Run ISO 26262-8 fail-closed negative qualification tests."
    )
    parser.add_argument(
        "--host-only",
        action="store_true",
        help="Run only host safety-check, stack-analyzer, and coverage tests.",
    )
    parser.add_argument(
        "--prefix",
        type=Path,
        default=None,
        help="Optional installed toolchain prefix to test.",
    )
    parser.add_argument(
        "--json",
        type=Path,
        default=None,
        help="Write structured JSON test report to this path.",
    )
    parser.add_argument(
        "-j",
        "--jobs",
        type=cli_util.positive_int,
        default=default_jobs,
        help=f"Maximum concurrent test workers (default: {default_jobs}).",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    prefix = args.prefix.resolve() if args.prefix else None
    try:
        bins = _ensure_host_bins(prefix)
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    with tempfile.TemporaryDirectory(prefix="rustauto-qual-neg-") as td:
        tmp = Path(td)
        results = run_host_cases(bins, tmp, jobs=args.jobs)
        if not args.host_only:
            results.extend(run_compiler_cases(prefix, tmp, jobs=args.jobs))
            results.extend(_run_adv_stack_and_mcdc(bins, prefix, tmp, jobs=args.jobs))

    passed_count = sum(1 for r in results if r.passed)
    failed_count = len(results) - passed_count
    verdict = "PASS" if failed_count == 0 else "FAIL"

    report = {
        "schema_version": "1.0",
        "standard": "ISO 26262-8:2018 Clause 11",
        "mode": "host-only" if args.host_only else "full",
        "verdict": verdict,
        "total": len(results),
        "passed": passed_count,
        "failed": failed_count,
        "cases": [asdict(r) for r in results],
    }

    if args.json is not None:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(
            json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )

    for r in results:
        tag = "PASS" if r.passed else "FAIL"
        print(f"[qual-neg] {tag} {r.case_id} ({r.category}): {r.description}")
        if not r.passed:
            print(f"           detail: {r.detail}", file=sys.stderr)

    print(
        f"[qual-neg] Summary: {passed_count}/{len(results)} passed ({verdict})"
    )
    return 0 if failed_count == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
