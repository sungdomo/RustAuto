#!/usr/bin/env python3
"""Customer Qualification Kit (QKit) runner for RustAuto (ISO 26262-8 Clause 11).

Validates an installed RustAuto toolchain prefix in the customer's exact build
environment and emits deterministic Tool Qualification Reports (`TQR.json` and
`TQR.md`).
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import contextlib
from datetime import datetime, timezone
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402
from elf32_util import (  # noqa: E402
    EM_TRICORE,
    ET_REL,
    Elf32SectionSpec,
    build_elf32,
    find_symbol,
    read_elf32_section_headers,
)
from qemu_util import find_qemu_rh850, run_qemu_rh850, run_qemu_tricore  # noqa: E402

_default_jobs = cli_util.default_jobs
_positive_int = cli_util.positive_int

QEMU_NOSTD_SRC = """#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    loop {}
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let a = black_box(19u32);
    let b = black_box(23u32);
    black_box(a.wrapping_add(b))
}
"""
QEMU_NOSTD_EXPECTED = 42

SCHEMA_VERSION = "1.0"
STANDARD_REF = "ISO 26262-8:2018 Clause 11"

CANONICAL_NOSTD_SRC = """#![no_std]

#[unsafe(no_mangle)]
pub extern "C" fn safety_compute(a: u32, b: u32, mode: bool) -> u32 {
    let base = a.wrapping_add(b);
    if mode {
        base ^ 0xA5A5_5A5A
    } else {
        base.wrapping_mul(3)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn check_bounds(x: i32, lo: i32, hi: i32) -> bool {
    x >= lo && x <= hi
}
"""

CANONICAL_C11_SRC = """unsigned int safety_compute_c(unsigned int a, unsigned int b, _Bool mode) {
    unsigned int base = a + b;
    if (mode) {
        return base ^ 0xA5A55A5Au;
    }
    return base * 3u;
}

_Bool check_bounds_c(int x, int lo, int hi) {
    return (x >= lo) && (x <= hi);
}
"""

CANONICAL_CXX17_SRC = """namespace qkit {

constexpr unsigned int kMask = 0xA5A55A5Au;

inline unsigned int mix(unsigned int a, unsigned int b, bool mode) noexcept {
    const unsigned int base = a + b;
    return mode ? (base ^ kMask) : (base * 3u);
}

}  // namespace qkit

extern "C" unsigned int safety_compute_cxx(unsigned int a, unsigned int b, bool mode) {
    return qkit::mix(a, b, mode);
}

extern "C" bool check_bounds_cxx(int x, int lo, int hi) {
    return (x >= lo) && (x <= hi);
}
"""

# Mapping from RustAuto target triples (and Clang target triples) to the
# active standalone C11/C++17 multilib profile (see qualification/QUALIFICATION_REPORT.md).
_CLANG_MULTILIB_PROFILES: dict[str, tuple[str, str, str, str | None]] = {
    "tricore-tc162-unknown-none-eabi": (
        "tricore/tc162",
        "tricore-unknown-none-eabi",
        "tc37x",
        None,
    ),
    "tricore-tc18-unknown-none-eabi": (
        "tricore/tc18",
        "tricore-unknown-none-eabi",
        "tc49x",
        None,
    ),
    "tricore-unknown-none-eabi": (
        "tricore/tc162",
        "tricore-unknown-none-eabi",
        "tc37x",
        None,
    ),
    "tricore": (
        "tricore/tc162",
        "tricore-unknown-none-eabi",
        "tc37x",
        None,
    ),
    "rh850-g3m-unknown-none-eabi": (
        "rh850/g3m",
        "rh850-unknown-none-eabi",
        "rh850g3m",
        None,
    ),
    "rh850-g4mh-unknown-none-eabi": (
        "rh850/g4mh",
        "rh850-unknown-none-eabi",
        "rh850g4mh",
        None,
    ),
    "rh850-g3m-unknown-none-ccrh": (
        "rh850/g3m-ccrh",
        "rh850-unknown-none-ccrh",
        "rh850g3m",
        "ccrh",
    ),
    "rh850-g4mh-unknown-none-ccrh": (
        "rh850/g4mh-ccrh",
        "rh850-unknown-none-ccrh",
        "rh850g4mh",
        "ccrh",
    ),
    "rh850-unknown-none-eabi": (
        "rh850/g4mh",
        "rh850-unknown-none-eabi",
        "rh850g4mh",
        None,
    ),
    "rh850-unknown-none-ccrh": (
        "rh850/g4mh-ccrh",
        "rh850-unknown-none-ccrh",
        "rh850g4mh",
        "ccrh",
    ),
    "rh850": (
        "rh850/g4mh",
        "rh850-unknown-none-eabi",
        "rh850g4mh",
        None,
    ),
}

_QUALIFIED_RUSTC_TARGETS = frozenset(
    {
        "tricore-tc162-unknown-none-eabi",
        "tricore-tc18-unknown-none-eabi",
        "rh850-g3m-unknown-none-eabi",
        "rh850-g4mh-unknown-none-eabi",
        "rh850-g3m-unknown-none-ccrh",
        "rh850-g4mh-unknown-none-ccrh",
    }
)
_QUALIFIED_CLANG_TARGETS = frozenset(_CLANG_MULTILIB_PROFILES.keys())
_ALLOWED_OPT_LEVELS = frozenset({"0", "2", "z"})
_ALLOWED_CLANG_OPT_FLAGS = frozenset({"-O0", "-O2", "-Oz"})


def _is_rh850_target(target: str) -> bool:
    return target == "rh850" or target.startswith("rh850-")


def _resolve_clang_multilib(target: str) -> tuple[str, str, str, str | None] | None:
    if target in _CLANG_MULTILIB_PROFILES:
        return _CLANG_MULTILIB_PROFILES[target]
    if target.startswith("tricore-tc162-"):
        return _CLANG_MULTILIB_PROFILES["tricore-tc162-unknown-none-eabi"]
    if target.startswith("tricore-tc18-"):
        return _CLANG_MULTILIB_PROFILES["tricore-tc18-unknown-none-eabi"]
    if target.startswith("rh850-g3m-"):
        return (
            _CLANG_MULTILIB_PROFILES["rh850-g3m-unknown-none-ccrh"]
            if target.endswith("-ccrh")
            else _CLANG_MULTILIB_PROFILES["rh850-g3m-unknown-none-eabi"]
        )
    if target.startswith("rh850-g4mh-"):
        return (
            _CLANG_MULTILIB_PROFILES["rh850-g4mh-unknown-none-ccrh"]
            if target.endswith("-ccrh")
            else _CLANG_MULTILIB_PROFILES["rh850-g4mh-unknown-none-eabi"]
        )
    return None


def _validate_opt_levels(opt_levels: list[str]) -> list[str]:
    allowed_opts = ", ".join(sorted(_ALLOWED_OPT_LEVELS))
    allowed_clang = ", ".join(sorted(_ALLOWED_CLANG_OPT_FLAGS))
    if not opt_levels:
        raise ValueError(
            "opt_levels must contain at least one level; "
            f"allowed optimization levels: {allowed_opts}"
        )
    validated: list[str] = []
    seen: set[str] = set()
    for opt in opt_levels:
        if not opt:
            raise ValueError(
                "empty optimization level entry in opt_levels; "
                f"allowed optimization levels: {allowed_opts}"
            )
        if opt in seen:
            raise ValueError(
                f"duplicate optimization level '{opt}'; each optimization level may appear "
                f"only once (allowed optimization levels: {allowed_opts})"
            )
        if opt not in _ALLOWED_OPT_LEVELS:
            raise ValueError(
                f"unqualified optimization level '{opt}'; "
                f"allowed optimization levels: {allowed_opts}"
            )
        clang_flag = f"-O{opt}"
        if clang_flag not in _ALLOWED_CLANG_OPT_FLAGS:
            raise ValueError(
                f"unqualified Clang optimization flag '{clang_flag}'; "
                f"allowed Clang flags: {allowed_clang}"
            )
        seen.add(opt)
        validated.append(opt)
    return validated


def _validate_qkit_inputs(
    target: str,
    opt_levels: list[str],
    *,
    with_clang: bool = False,
) -> list[str]:
    if target not in _QUALIFIED_RUSTC_TARGETS:
        allowed_targets = ", ".join(sorted(_QUALIFIED_RUSTC_TARGETS))
        raise ValueError(
            f"unqualified target '{target}'; allowed targets: {allowed_targets}"
        )
    if with_clang and _resolve_clang_multilib(target) is None:
        allowed_clang_targets = ", ".join(sorted(_QUALIFIED_CLANG_TARGETS))
        raise ValueError(
            f"unsupported Clang multilib profile for target '{target}'; "
            f"allowed Clang targets: {allowed_clang_targets}"
        )
    return _validate_opt_levels(opt_levels)


def _is_qualified_manifest_target(compiler_kind: str, target: str) -> bool:
    if "-rustauto-" in target:
        return False
    if compiler_kind == "rustc":
        return target in _QUALIFIED_RUSTC_TARGETS
    return target in _QUALIFIED_CLANG_TARGETS


def _validate_manifest_opt_outs(target: str, active_opt_outs: list[str]) -> str | None:
    allowed = {"RUSTAUTO_ACK_HOST_ONLY_TARGET=1"} if _is_rh850_target(target) else set()
    disallowed = sorted(o for o in active_opt_outs if o not in allowed)
    if disallowed:
        return f"unapproved active_opt_outs outside qualified envelope: {', '.join(disallowed)}"
    return None


_ALLOWED_RUSTC_FLAGS = frozenset(
    {
        "-C panic=abort",
        "-C opt-level=0",
        "-C opt-level=2",
        "-C opt-level=z",
        "-C overflow-checks=yes",
        "-C debuginfo=enabled",
        "-Z emit-stack-sizes",
        "-Z stack-protector=basic",
        "-Z stack-protector=strong",
        "-Z stack-protector=all",
    }
)
_ALLOWED_CLANG_FLAGS = frozenset(
    {
        "-O0",
        "-O2",
        "-Oz",
        "-fno-exceptions",
        "-fno-rtti",
        "-fstack-size-section",
        "-fstack-protector",
        "-fstack-protector-strong",
        "-fstack-protector-all",
        "-g",
    }
)


def _is_valid_prefix_map(flag: str, prefix: str) -> bool:
    if not flag.startswith(prefix):
        return False
    mapping = flag[len(prefix) :]
    if "=" not in mapping:
        return False
    src, dst = mapping.split("=", 1)
    return bool(src) and bool(dst)


def _validate_manifest_flags(compiler_kind: str, validated_flags: list[str]) -> str | None:
    if compiler_kind == "rustc":
        for flag in validated_flags:
            if flag.startswith("@"):
                return f"disallowed response-file flag in manifest: {flag}"
            if flag in _ALLOWED_RUSTC_FLAGS:
                continue
            if _is_valid_prefix_map(flag, "--remap-path-prefix="):
                continue
            if any(c.isspace() for c in flag) and flag.startswith("-C opt-level="):
                return f"disallowed optimization level in manifest: {flag}"
            return f"disallowed or forbidden flag in manifest: {flag}"
    else:
        for flag in validated_flags:
            if flag.startswith("@"):
                return f"disallowed response-file flag in manifest: {flag}"
            if flag in _ALLOWED_CLANG_FLAGS:
                continue
            if _is_valid_prefix_map(flag, "-ffile-prefix-map="):
                continue
            if flag == "-O" or flag.startswith("-O"):
                return f"disallowed optimization level in manifest: {flag}"
            return f"disallowed or forbidden flag in manifest: {flag}"
    return None


def _expand_validated_flag(flag: str, *, for_compile: bool = False, work_dir: Path | None = None) -> list[str]:
    if flag == "-C debuginfo=enabled":
        return ["-C", "debuginfo=2"]
    if flag.startswith("-C ") or flag.startswith("-Z "):
        parts = flag.split(" ", 1)
        return [parts[0], parts[1].strip()]
    if for_compile and work_dir is not None:
        if flag.startswith("--remap-path-prefix="):
            return [f"--remap-path-prefix={work_dir}=/src"]
        if flag.startswith("-ffile-prefix-map="):
            return [f"-ffile-prefix-map={work_dir}=/src"]
    return [flag]


@contextlib.contextmanager
def _acquire_slot(sem: threading.Semaphore | None):
    if sem is None:
        yield
        return
    sem.acquire()
    try:
        yield
    finally:
        sem.release()


def _sha256_file(path: Path, *, sem: threading.Semaphore | None = None) -> str:
    with _acquire_slot(sem):
        return cli_util.sha256_file(path)


def _timestamp_utc(epoch: int | None) -> str:
    if epoch is not None:
        return datetime.fromtimestamp(epoch, tz=timezone.utc).strftime(
            "%Y-%m-%dT%H:%M:%SZ"
        )
    env_epoch = os.environ.get("SOURCE_DATE_EPOCH")
    if env_epoch and env_epoch.isdigit():
        return datetime.fromtimestamp(int(env_epoch), tz=timezone.utc).strftime(
            "%Y-%m-%dT%H:%M:%SZ"
        )
    return datetime.now(tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def _collect_binaries(
    prefix: Path,
    *,
    jobs: int = 1,
    sem: threading.Semaphore | None = None,
) -> list[dict[str, str]]:
    bin_dir = prefix / "bin"
    if not bin_dir.is_dir():
        return []
    executables = [
        item
        for item in sorted(bin_dir.iterdir(), key=lambda p: p.name)
        if item.is_file() and os.access(item, os.X_OK)
    ]
    if not executables:
        return []

    def _hash_entry(item: Path) -> dict[str, str]:
        return {
            "name": item.name,
            "sha256": _sha256_file(item, sem=sem),
        }

    if jobs == 1 or len(executables) <= 1:
        return [_hash_entry(item) for item in executables]

    with ThreadPoolExecutor(max_workers=min(jobs, len(executables))) as pool:
        return list(pool.map(_hash_entry, executables))


def _run(
    cmd: list[str],
    *,
    env: dict[str, str] | None = None,
    cwd: Path | None = None,
    sem: threading.Semaphore | None = None,
) -> subprocess.CompletedProcess[str]:
    with _acquire_slot(sem):
        return cli_util.run_captured(cmd, env=env, cwd=cwd)


def _clean_safety_env(extra: dict[str, str] | None = None) -> dict[str, str]:
    return cli_util.clean_safety_env(extra)


def _gate_self_test(
    prefix: Path,
    skip_compile: bool,
    *,
    sem: threading.Semaphore | None = None,
) -> dict:
    self_test_bin = prefix / "bin" / "rustauto-self-test"
    if not self_test_bin.is_file() or not os.access(self_test_bin, os.X_OK):
        return {
            "id": "QKIT-SELF-TEST",
            "name": "Toolchain self-test and MANIFEST.sha256 verification",
            "status": "FAIL",
            "detail": f"missing executable: {self_test_bin}",
        }
    cmd = [str(self_test_bin), "--prefix", str(prefix), "--json"]
    if skip_compile:
        cmd.append("--skip-compile-check")
    proc = _run(cmd, sem=sem)
    try:
        doc = json.loads(proc.stdout)
    except json.JSONDecodeError:
        doc = None

    if isinstance(doc, dict):
        doc_passed = doc.get("passed")
        doc_exit_code = doc.get("exit_code")
        exit_code_ok = (
            isinstance(doc_exit_code, int)
            and not isinstance(doc_exit_code, bool)
            and doc_exit_code == 0
        )
        checks = doc.get("checks")
        if isinstance(checks, list):
            pass_n = sum(
                1 for c in checks if isinstance(c, dict) and c.get("status") == "pass"
            )
            fail_n = sum(
                1 for c in checks if isinstance(c, dict) and c.get("status") == "fail"
            )
            skip_n = sum(
                1 for c in checks if isinstance(c, dict) and c.get("status") == "skipped"
            )
            checks_summary = (
                f"checks={len(checks)} (pass={pass_n}, fail={fail_n}, skipped={skip_n})"
            )
        else:
            checks_summary = "checks=missing"
        passed = proc.returncode == 0 and doc_passed is True and exit_code_ok
        detail = (
            f"exit={proc.returncode}, passed={doc_passed}, "
            f"report_exit_code={doc_exit_code}, {checks_summary}"
        )
    else:
        passed = False
        detail = (proc.stderr.strip() or proc.stdout.strip() or "invalid JSON output")[:240]
    return {
        "id": "QKIT-SELF-TEST",
        "name": "Toolchain self-test and MANIFEST.sha256 verification",
        "status": "PASS" if passed else "FAIL",
        "detail": detail,
    }


def _gate_safety_check(
    prefix: Path,
    target: str,
    *,
    jobs: int = 1,
    sem: threading.Semaphore | None = None,
) -> dict:
    sc_bin = prefix / "bin" / "rustauto-safety-check"
    if not sc_bin.is_file() or not os.access(sc_bin, os.X_OK):
        return {
            "id": "QKIT-SAFETY-CHECK",
            "name": "rustauto-safety-check enforcement and audit manifest",
            "status": "FAIL",
            "detail": f"missing executable: {sc_bin}",
        }

    with tempfile.TemporaryDirectory(prefix="rustauto-qkit-sc-") as td:
        tmp = Path(td)
        dummy_rs = tmp / "probe.rs"
        dummy_rs.write_text(CANONICAL_NOSTD_SRC, encoding="utf-8")
        manifest_path = tmp / "audit-manifest.json"

        # Use a harmless wrapper target script named `rustc` so this gate checks
        # enforcement and manifest emission deterministically without compiling
        # (and avoids multicall-binary basename checks on coreutils `true`).
        mock_rustc = tmp / "rustc"
        _write_exec(mock_rustc, f"#!{sys.executable}\nimport sys\nsys.exit(0)\n")
        pos_env = cli_util.clean_safety_env(
            {
                "RUSTAUTO_SAFETY_PROFILE": "release",
                "RUSTAUTO_AUDIT_MANIFEST": str(manifest_path),
                "RUSTAUTO_AUDIT_CACHE": "0",
            }
        )
        if target.startswith("rh850-"):
            pos_env["RUSTAUTO_ACK_HOST_ONLY_TARGET"] = "1"

        pos_cmd = [
            str(sc_bin),
            str(mock_rustc),
            "--target",
            target,
            "--crate-type=lib",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=2",
            "-C",
            "overflow-checks=yes",
            "--remap-path-prefix=/src=/src",
            "-Z",
            "emit-stack-sizes",
            str(dummy_rs),
        ]
        neg_unwind_cmd = [
            str(sc_bin),
            str(mock_rustc),
            "--target",
            target,
            "--crate-type=lib",
            "-C",
            "panic=unwind",
            "-C",
            "opt-level=2",
            "-C",
            "overflow-checks=yes",
            "--remap-path-prefix=/src=/src",
            "-Z",
            "emit-stack-sizes",
            str(dummy_rs),
        ]
        neg_overflow_cmd = [
            str(sc_bin),
            str(mock_rustc),
            "--target",
            target,
            "--crate-type=lib",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=2",
            "--remap-path-prefix=/src=/src",
            "-Z",
            "emit-stack-sizes",
            str(dummy_rs),
        ]
        neg_env = _clean_safety_env({"RUSTAUTO_SAFETY_PROFILE": "release"})
        if target.startswith("rh850-"):
            neg_env["RUSTAUTO_ACK_HOST_ONLY_TARGET"] = "1"

        def _check_safety_results(
            pos: subprocess.CompletedProcess[str],
            neg_unwind: subprocess.CompletedProcess[str],
            neg_overflow: subprocess.CompletedProcess[str],
        ) -> dict | None:
            if pos.returncode != 0 or not manifest_path.is_file():
                return {
                    "id": "QKIT-SAFETY-CHECK",
                    "name": "rustauto-safety-check enforcement and audit manifest",
                    "status": "FAIL",
                    "detail": (
                        f"positive check failed (exit={pos.returncode}, "
                        f"manifest_exists={manifest_path.is_file()}): "
                        f"{pos.stderr.strip()[:160]}"
                    ),
                }
            try:
                json.loads(manifest_path.read_text(encoding="utf-8"))
            except json.JSONDecodeError as exc:
                return {
                    "id": "QKIT-SAFETY-CHECK",
                    "name": "rustauto-safety-check enforcement and audit manifest",
                    "status": "FAIL",
                    "detail": f"invalid audit manifest JSON: {exc}",
                }
            if neg_unwind.returncode == 0:
                return {
                    "id": "QKIT-SAFETY-CHECK",
                    "name": "rustauto-safety-check enforcement and audit manifest",
                    "status": "FAIL",
                    "detail": "negative check failed: -C panic=unwind was accepted",
                }
            if "panic=unwind" not in neg_unwind.stderr:
                return {
                    "id": "QKIT-SAFETY-CHECK",
                    "name": "rustauto-safety-check enforcement and audit manifest",
                    "status": "FAIL",
                    "detail": (
                        "negative check failed: -C panic=unwind rejection diagnostic "
                        f"did not mention 'panic=unwind': {neg_unwind.stderr.strip()[:160]}"
                    ),
                }
            if neg_overflow.returncode == 0:
                return {
                    "id": "QKIT-SAFETY-CHECK",
                    "name": "rustauto-safety-check enforcement and audit manifest",
                    "status": "FAIL",
                    "detail": "negative check failed: missing overflow-checks was accepted",
                }
            if "overflow-checks" not in neg_overflow.stderr:
                return {
                    "id": "QKIT-SAFETY-CHECK",
                    "name": "rustauto-safety-check enforcement and audit manifest",
                    "status": "FAIL",
                    "detail": (
                        "negative check failed: missing overflow-checks rejection diagnostic "
                        f"did not mention 'overflow-checks': {neg_overflow.stderr.strip()[:160]}"
                    ),
                }
            return None

        if jobs == 1:
            pos = _run(pos_cmd, env=pos_env, sem=sem)
            if pos.returncode != 0 or not manifest_path.is_file():
                return {
                    "id": "QKIT-SAFETY-CHECK",
                    "name": "rustauto-safety-check enforcement and audit manifest",
                    "status": "FAIL",
                    "detail": (
                        f"positive check failed (exit={pos.returncode}, "
                        f"manifest_exists={manifest_path.is_file()}): "
                        f"{pos.stderr.strip()[:160]}"
                    ),
                }
            try:
                json.loads(manifest_path.read_text(encoding="utf-8"))
            except json.JSONDecodeError as exc:
                return {
                    "id": "QKIT-SAFETY-CHECK",
                    "name": "rustauto-safety-check enforcement and audit manifest",
                    "status": "FAIL",
                    "detail": f"invalid audit manifest JSON: {exc}",
                }
            neg_unwind = _run(neg_unwind_cmd, env=neg_env, sem=sem)
            neg_overflow = _run(neg_overflow_cmd, env=neg_env, sem=sem)
            err = _check_safety_results(pos, neg_unwind, neg_overflow)
            if err is not None:
                return err
        else:
            with ThreadPoolExecutor(max_workers=min(jobs, 3)) as pool:
                pos_fut = pool.submit(_run, pos_cmd, env=pos_env, sem=sem)
                unwind_fut = pool.submit(_run, neg_unwind_cmd, env=neg_env, sem=sem)
                overflow_fut = pool.submit(_run, neg_overflow_cmd, env=neg_env, sem=sem)
                pos = pos_fut.result()
                neg_unwind = unwind_fut.result()
                neg_overflow = overflow_fut.result()
            err = _check_safety_results(pos, neg_unwind, neg_overflow)
            if err is not None:
                return err

    return {
        "id": "QKIT-SAFETY-CHECK",
        "name": "rustauto-safety-check enforcement and audit manifest",
        "status": "PASS",
        "detail": "positive manifest verified; unwind and missing overflow-checks rejected",
    }


def _gate_repro_compile(
    prefix: Path,
    target: str,
    opt_levels: list[str],
    *,
    jobs: int = 1,
    sem: threading.Semaphore | None = None,
) -> dict:
    gate_name = "Reproducible multi-opt compile, .stack_sizes, and syntax reject"
    try:
        opt_levels = _validate_qkit_inputs(target, opt_levels, with_clang=False)
    except ValueError as exc:
        return {
            "id": "QKIT-REPRO-COMPILE",
            "name": gate_name,
            "status": "FAIL",
            "detail": str(exc),
        }
    rustc = prefix / "bin" / "rustc"
    sysroot = prefix / "lib" / "rustlib" / target / "lib"
    if not rustc.is_file() or not os.access(rustc, os.X_OK):
        return {
            "id": "QKIT-REPRO-COMPILE",
            "name": gate_name,
            "status": "FAIL",
            "detail": f"missing executable: {rustc}",
        }
    if not (sysroot / "libcore.rlib").is_file():
        return {
            "id": "QKIT-REPRO-COMPILE",
            "name": gate_name,
            "status": "FAIL",
            "detail": f"missing sysroot libcore.rlib under {sysroot}",
        }

    digests: dict[str, str] = {}
    with tempfile.TemporaryDirectory(prefix="rustauto-qkit-cmp-") as td:
        base = Path(td)
        def _compile_opt_run(opt: str, run_idx: str) -> tuple[str | None, dict | None]:
            work = Path(tempfile.mkdtemp(prefix=f"opt_{opt}_{run_idx}_", dir=base))
            src = work / "qkit_sample.rs"
            out = work / "qkit_sample.o"
            src.write_text(CANONICAL_NOSTD_SRC, encoding="utf-8")
            cmd = [
                str(rustc),
                "--target",
                target,
                "--edition=2024",
                "--crate-type=lib",
                "-C",
                "panic=abort",
                "-C",
                f"opt-level={opt}",
                "-C",
                "overflow-checks=yes",
                f"--remap-path-prefix={work}=/src",
                "-Z",
                "emit-stack-sizes",
                "--emit=obj",
                "--extern",
                f"core={sysroot / 'libcore.rlib'}",
                "--extern",
                f"compiler_builtins={sysroot / 'libcompiler_builtins.rlib'}",
                str(src),
                "-o",
                str(out),
            ]
            proc = _run(cmd, cwd=work, sem=sem)
            if proc.returncode != 0 or not out.is_file():
                return None, {
                    "id": "QKIT-REPRO-COMPILE",
                    "name": gate_name,
                    "status": "FAIL",
                    "detail": (
                        f"-O{opt} ({run_idx}) failed (exit={proc.returncode}): "
                        f"{proc.stderr.strip()[:160]}"
                    ),
                }
            sections = read_elf32_section_headers(out)
            if not any(s.name == ".stack_sizes" for s in sections):
                return None, {
                    "id": "QKIT-REPRO-COMPILE",
                    "name": gate_name,
                    "status": "FAIL",
                    "detail": f"-O{opt} ({run_idx}) output missing .stack_sizes section",
                }
            return _sha256_file(out, sem=sem), None

        def _compile_bad() -> dict | None:
            bad_src = base / "bad.rs"
            bad_out = base / "bad.o"
            bad_src.write_text("#![no_std]\npub fn broken( {\n", encoding="utf-8")
            bad_proc = _run(
                [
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
                    str(bad_src),
                    "-o",
                    str(bad_out),
                ],
                sem=sem,
            )
            if bad_proc.returncode == 0 or bad_out.exists():
                return {
                    "id": "QKIT-REPRO-COMPILE",
                    "name": gate_name,
                    "status": "FAIL",
                    "detail": "malformed source was not rejected cleanly",
                }
            return None

        if jobs == 1:
            for opt in opt_levels:
                hashes: list[str] = []
                for run_idx in ("run_a", "run_b"):
                    digest, err = _compile_opt_run(opt, run_idx)
                    if err is not None:
                        return err
                    assert digest is not None
                    hashes.append(digest)
                if hashes[0] != hashes[1]:
                    return {
                        "id": "QKIT-REPRO-COMPILE",
                        "name": gate_name,
                        "status": "FAIL",
                        "detail": (
                            f"-O{opt} non-reproducible output ({hashes[0]} != {hashes[1]})"
                        ),
                    }
                digests[f"O{opt}"] = hashes[0]

            bad_err = _compile_bad()
            if bad_err is not None:
                return bad_err
        else:
            total_tasks = 2 * len(opt_levels) + 1
            with ThreadPoolExecutor(max_workers=min(jobs, total_tasks)) as pool:
                opt_futures: list[tuple[str, object, object]] = [
                    (
                        opt,
                        pool.submit(_compile_opt_run, opt, "run_a"),
                        pool.submit(_compile_opt_run, opt, "run_b"),
                    )
                    for opt in opt_levels
                ]
                bad_future = pool.submit(_compile_bad)
                opt_results = [
                    (opt, fut_a.result(), fut_b.result())
                    for opt, fut_a, fut_b in opt_futures
                ]
                bad_err = bad_future.result()

            for opt, (hash_a, err_a), (hash_b, err_b) in opt_results:
                if err_a is not None:
                    return err_a
                if err_b is not None:
                    return err_b
                assert hash_a is not None and hash_b is not None
                if hash_a != hash_b:
                    return {
                        "id": "QKIT-REPRO-COMPILE",
                        "name": gate_name,
                        "status": "FAIL",
                        "detail": (
                            f"-O{opt} non-reproducible output ({hash_a} != {hash_b})"
                        ),
                    }
                digests[f"O{opt}"] = hash_a

            if bad_err is not None:
                return bad_err

    return {
        "id": "QKIT-REPRO-COMPILE",
        "name": gate_name,
        "status": "PASS",
        "detail": ", ".join(f"{k}={v[:12]}" for k, v in digests.items()),
        "artifact_sha256": digests,
    }


def _gate_safety_check_clang(
    prefix: Path,
    target: str,
    *,
    jobs: int = 1,
    sem: threading.Semaphore | None = None,
) -> dict:
    gate_id = "QKIT-SAFETY-CHECK-CLANG"
    gate_name = "rustauto-safety-check Clang/Clang++ enforcement and audit manifest"
    sc_bin = prefix / "bin" / "rustauto-safety-check"
    if not sc_bin.is_file() or not os.access(sc_bin, os.X_OK):
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"missing executable: {sc_bin}",
        }
    clang_bin = prefix / "bin" / "clang"
    if not clang_bin.is_file() or not os.access(clang_bin, os.X_OK):
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"missing executable: {clang_bin}",
        }
    profile = _resolve_clang_multilib(target)
    if profile is None:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"unsupported Clang target profile for --target={target}",
        }
    _multilib_dir, clang_triple, _cpu, _abi = profile

    with tempfile.TemporaryDirectory(prefix="rustauto-qkit-sc-clang-") as td:
        tmp = Path(td)
        probe_c = tmp / "probe.c"
        probe_cxx = tmp / "probe.cpp"
        probe_c.write_text(CANONICAL_C11_SRC, encoding="utf-8")
        probe_cxx.write_text(CANONICAL_CXX17_SRC, encoding="utf-8")
        c_manifest = tmp / "clang-c-audit.json"
        cxx_manifest = tmp / "clang-cxx-audit.json"

        mock_clang = tmp / "clang"
        mock_clangxx = tmp / "clang++"
        wrapper_src = f"#!{sys.executable}\nimport sys\nsys.exit(0)\n"
        _write_exec(mock_clang, wrapper_src)
        _write_exec(mock_clangxx, wrapper_src)

        base_env: dict[str, str] = {
            "RUSTAUTO_SAFETY_PROFILE": "release",
            "RUSTAUTO_AUDIT_CACHE": "0",
        }
        if _is_rh850_target(target) or _is_rh850_target(clang_triple):
            base_env["RUSTAUTO_ACK_HOST_ONLY_TARGET"] = "1"

        pos_c_env = _clean_safety_env({**base_env, "RUSTAUTO_AUDIT_MANIFEST": str(c_manifest)})
        pos_cxx_env = _clean_safety_env(
            {**base_env, "RUSTAUTO_AUDIT_MANIFEST": str(cxx_manifest)}
        )
        neg_env = _clean_safety_env(base_env)

        pos_c_cmd = [
            str(sc_bin),
            str(mock_clang),
            f"--target={clang_triple}",
            "-std=c11",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/src=/src",
            "-c",
            str(probe_c),
        ]
        pos_cxx_cmd = [
            str(sc_bin),
            str(mock_clangxx),
            f"--target={clang_triple}",
            "-std=c++17",
            "-O2",
            "-fno-exceptions",
            "-fno-rtti",
            "-fstack-size-section",
            "-ffile-prefix-map=/src=/src",
            "-c",
            str(probe_cxx),
        ]
        neg_exc_cmd = [
            str(sc_bin),
            str(mock_clangxx),
            f"--target={clang_triple}",
            "-std=c++17",
            "-O2",
            "-fexceptions",
            "-fno-rtti",
            "-fstack-size-section",
            "-ffile-prefix-map=/src=/src",
            "-c",
            str(probe_cxx),
        ]
        neg_rtti_cmd = [
            str(sc_bin),
            str(mock_clangxx),
            f"--target={clang_triple}",
            "-std=c++17",
            "-O2",
            "-fno-exceptions",
            "-frtti",
            "-fstack-size-section",
            "-ffile-prefix-map=/src=/src",
            "-c",
            str(probe_cxx),
        ]
        neg_opt_cmd = [
            str(sc_bin),
            str(mock_clang),
            f"--target={clang_triple}",
            "-std=c11",
            "-O3",
            "-fstack-size-section",
            "-ffile-prefix-map=/src=/src",
            "-c",
            str(probe_c),
        ]
        neg_stack_cmd = [
            str(sc_bin),
            str(mock_clang),
            f"--target={clang_triple}",
            "-std=c11",
            "-O2",
            "-ffile-prefix-map=/src=/src",
            "-c",
            str(probe_c),
        ]

        def _fail(detail: str) -> dict:
            return {
                "id": gate_id,
                "name": gate_name,
                "status": "FAIL",
                "detail": detail,
            }

        def _check_positive(
            label: str, proc: subprocess.CompletedProcess[str], manifest_file: Path
        ) -> dict | None:
            if proc.returncode != 0 or not manifest_file.is_file():
                return _fail(
                    f"positive {label} check failed (exit={proc.returncode}, "
                    f"manifest_exists={manifest_file.is_file()}): {proc.stderr.strip()[:160]}"
                )
            try:
                json.loads(manifest_file.read_text(encoding="utf-8"))
            except json.JSONDecodeError as exc:
                return _fail(f"invalid {label} audit manifest JSON: {exc}")
            return None

        def _check_negative(
            label: str, proc: subprocess.CompletedProcess[str], tokens: tuple[str, ...]
        ) -> dict | None:
            if proc.returncode == 0:
                return _fail(f"negative check failed: {label} was accepted")
            stderr_lower = proc.stderr.lower()
            if not any(tok.lower() in stderr_lower for tok in tokens):
                return _fail(
                    f"negative check failed: {label} rejection diagnostic did not mention "
                    f"{tokens[0]!r}: {proc.stderr.strip()[:160]}"
                )
            return None

        checks = [
            ("pos_c", pos_c_cmd, pos_c_env),
            ("pos_cxx", pos_cxx_cmd, pos_cxx_env),
            ("neg_exc", neg_exc_cmd, neg_env),
            ("neg_rtti", neg_rtti_cmd, neg_env),
            ("neg_opt", neg_opt_cmd, neg_env),
            ("neg_stack", neg_stack_cmd, neg_env),
        ]
        results: dict[str, subprocess.CompletedProcess[str]] = {}
        if jobs == 1:
            for key, cmd, env in checks:
                results[key] = _run(cmd, env=env, sem=sem)
        else:
            with ThreadPoolExecutor(max_workers=min(jobs, len(checks))) as pool:
                futs = {
                    key: pool.submit(_run, cmd, env=env, sem=sem)
                    for key, cmd, env in checks
                }
                for key, fut in futs.items():
                    results[key] = fut.result()

        for err in (
            _check_positive("clang", results["pos_c"], c_manifest),
            _check_positive("clang++", results["pos_cxx"], cxx_manifest),
            _check_negative("-fexceptions", results["neg_exc"], ("-fno-exceptions", "exceptions")),
            _check_negative("-frtti", results["neg_rtti"], ("-fno-rtti", "rtti")),
            _check_negative("-O3", results["neg_opt"], ("-O3", "optimization")),
            _check_negative(
                "missing -fstack-size-section",
                results["neg_stack"],
                ("stack-size-section",),
            ),
        ):
            if err is not None:
                return err

    return {
        "id": gate_id,
        "name": gate_name,
        "status": "PASS",
        "detail": (
            "clang/clang++ manifests verified; -fexceptions, -frtti, -O3, and "
            "missing -fstack-size-section rejected"
        ),
    }


def _gate_repro_compile_clang(
    prefix: Path,
    target: str,
    opt_levels: list[str],
    *,
    jobs: int = 1,
    sem: threading.Semaphore | None = None,
) -> dict:
    gate_id = "QKIT-REPRO-COMPILE-CLANG"
    gate_name = "Reproducible Clang C11/C++17 multi-opt compile, .stack_sizes, and syntax reject"
    try:
        opt_levels = _validate_qkit_inputs(target, opt_levels, with_clang=True)
    except ValueError as exc:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": str(exc),
        }
    clang_bin = prefix / "bin" / "clang"
    clangxx_bin = prefix / "bin" / "clang++"
    if not clang_bin.is_file() or not os.access(clang_bin, os.X_OK):
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"missing executable: {clang_bin}",
        }
    if not clangxx_bin.is_file() or not os.access(clangxx_bin, os.X_OK):
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"missing executable: {clangxx_bin}",
        }
    profile = _resolve_clang_multilib(target)
    if profile is None:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"unsupported Clang multilib profile for --target={target}",
        }
    multilib_dir, clang_triple, cpu, abi = profile

    def _fail(detail: str) -> dict:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": detail,
            "multilib_profile": multilib_dir,
        }

    digests: dict[str, str] = {}
    with tempfile.TemporaryDirectory(prefix="rustauto-qkit-clang-") as td:
        base = Path(td)

        def _compile_probe(lang: str, opt: str, run_idx: str) -> tuple[str | None, dict | None]:
            work = Path(tempfile.mkdtemp(prefix=f"{lang}_O{opt}_{run_idx}_", dir=base))
            is_cxx = lang == "cxx17"
            ext = ".cpp" if is_cxx else ".c"
            src = work / f"qkit_sample{ext}"
            out = work / "qkit_sample.o"
            src.write_text(
                CANONICAL_CXX17_SRC if is_cxx else CANONICAL_C11_SRC,
                encoding="utf-8",
            )
            cmd = [
                str(clangxx_bin if is_cxx else clang_bin),
                f"--target={clang_triple}",
                f"-mcpu={cpu}",
            ]
            if abi is not None:
                cmd.append(f"-mabi={abi}")
            cmd.extend(
                [
                    "-std=c++17" if is_cxx else "-std=c11",
                    f"-O{opt}",
                    "-ffreestanding",
                ]
            )
            if is_cxx:
                cmd.extend(["-fno-exceptions", "-fno-rtti"])
            cmd.extend(
                [
                    "-fstack-size-section",
                    f"-ffile-prefix-map={work}=/src",
                    "-c",
                    str(src),
                    "-o",
                    str(out),
                ]
            )
            proc = _run(cmd, cwd=work, sem=sem)
            if proc.returncode != 0 or not out.is_file():
                return None, _fail(
                    f"{lang} -O{opt} ({run_idx}) failed (exit={proc.returncode}): "
                    f"{proc.stderr.strip()[:160]}"
                )
            sections = read_elf32_section_headers(out)
            if not any(s.name == ".stack_sizes" for s in sections):
                return None, _fail(
                    f"{lang} -O{opt} ({run_idx}) output missing .stack_sizes section"
                )
            return _sha256_file(out, sem=sem), None

        def _compile_bad(lang: str) -> dict | None:
            is_cxx = lang == "cxx17"
            bad_src = base / ("bad.cpp" if is_cxx else "bad.c")
            bad_out = base / ("bad_cxx.o" if is_cxx else "bad_c.o")
            bad_src.write_text(
                "namespace broken { int f( { }\n"
                if is_cxx
                else "unsigned int broken( {\n",
                encoding="utf-8",
            )
            cmd = [
                str(clangxx_bin if is_cxx else clang_bin),
                f"--target={clang_triple}",
                f"-mcpu={cpu}",
            ]
            if abi is not None:
                cmd.append(f"-mabi={abi}")
            cmd.extend(
                [
                    "-std=c++17" if is_cxx else "-std=c11",
                    "-O2",
                    "-ffreestanding",
                    "-c",
                    str(bad_src),
                    "-o",
                    str(bad_out),
                ]
            )
            proc = _run(cmd, sem=sem)
            if proc.returncode == 0 or bad_out.exists():
                return _fail(f"malformed {lang} source was not rejected cleanly")
            return None

        pairs = [(lang, opt) for opt in opt_levels for lang in ("c11", "cxx17")]
        if jobs == 1:
            for lang, opt in pairs:
                hash_a, err_a = _compile_probe(lang, opt, "run_a")
                if err_a is not None:
                    return err_a
                hash_b, err_b = _compile_probe(lang, opt, "run_b")
                if err_b is not None:
                    return err_b
                assert hash_a is not None and hash_b is not None
                if hash_a != hash_b:
                    return _fail(
                        f"{lang} -O{opt} non-reproducible output ({hash_a} != {hash_b})"
                    )
                digests[f"{lang}_O{opt}"] = hash_a
            for lang in ("c11", "cxx17"):
                bad_err = _compile_bad(lang)
                if bad_err is not None:
                    return bad_err
        else:
            total_tasks = 2 * len(pairs) + 2
            with ThreadPoolExecutor(max_workers=min(jobs, total_tasks)) as pool:
                pair_futs = [
                    (
                        lang,
                        opt,
                        pool.submit(_compile_probe, lang, opt, "run_a"),
                        pool.submit(_compile_probe, lang, opt, "run_b"),
                    )
                    for lang, opt in pairs
                ]
                bad_c_fut = pool.submit(_compile_bad, "c11")
                bad_cxx_fut = pool.submit(_compile_bad, "cxx17")
                pair_results = [
                    (lang, opt, fa.result(), fb.result())
                    for lang, opt, fa, fb in pair_futs
                ]
                bad_c_err = bad_c_fut.result()
                bad_cxx_err = bad_cxx_fut.result()

            for lang, opt, (hash_a, err_a), (hash_b, err_b) in pair_results:
                if err_a is not None:
                    return err_a
                if err_b is not None:
                    return err_b
                assert hash_a is not None and hash_b is not None
                if hash_a != hash_b:
                    return _fail(
                        f"{lang} -O{opt} non-reproducible output ({hash_a} != {hash_b})"
                    )
                digests[f"{lang}_O{opt}"] = hash_a
            if bad_c_err is not None:
                return bad_c_err
            if bad_cxx_err is not None:
                return bad_cxx_err

    return {
        "id": gate_id,
        "name": gate_name,
        "status": "PASS",
        "detail": (
            f"profile={multilib_dir}; "
            + ", ".join(f"{k}={v[:12]}" for k, v in digests.items())
        ),
        "multilib_profile": multilib_dir,
        "artifact_sha256": digests,
    }


def _collect_manifest_paths(
    manifest_files: list[Path],
    manifest_dirs: list[Path],
) -> tuple[list[Path], list[str]]:
    errors: list[str] = []
    collected: dict[Path, Path] = {}
    for p in manifest_files:
        if not p.is_file():
            errors.append(f"missing audit manifest file: {p}")
            continue
        collected[p.resolve()] = p
    for d in manifest_dirs:
        if not d.is_dir():
            errors.append(f"missing audit manifest directory: {d}")
            continue
        found = sorted(
            (
                item
                for item in d.rglob("*.json")
                if item.is_file()
                and not item.name.startswith(".")
                and not item.name.endswith(".cache.json")
            ),
            key=lambda p: p.as_posix(),
        )
        if not found:
            errors.append(f"no audit manifest JSON files found in directory: {d}")
            continue
        for item in found:
            collected[item.resolve()] = item
    ordered = [collected[k] for k in sorted(collected.keys(), key=lambda p: p.as_posix())]
    return ordered, errors


def _inspect_manifest_hints(manifest_files: list[Path], manifest_dirs: list[Path]) -> tuple[bool, bool]:
    """Best-effort pre-scan to detect Clang or RH850 manifests for auto-enabling gates."""
    has_clang = False
    has_rh850 = False
    paths, _ = _collect_manifest_paths(manifest_files, manifest_dirs)
    for p in paths:
        try:
            doc = json.loads(p.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        if not isinstance(doc, dict):
            continue
        ck = doc.get("compiler_kind")
        if ck in ("clang", "clang++"):
            has_clang = True
        tgt = doc.get("target")
        if isinstance(tgt, str) and _is_rh850_target(tgt):
            has_rh850 = True
    return has_clang, has_rh850


def _gate_project_manifest(
    prefix: Path,
    binaries: list[dict[str, str]],
    manifest_files: list[Path],
    manifest_dirs: list[Path],
    *,
    skip_compile: bool,
    jobs: int = 1,
    sem: threading.Semaphore | None = None,
) -> tuple[dict, dict]:
    gate_id = "QKIT-PROJECT-MANIFEST"
    gate_name = "Customer audit manifest validation and project flag replay"
    sc_bin = prefix / "bin" / "rustauto-safety-check"
    binaries_by_name = {b["name"]: b["sha256"] for b in binaries}

    paths, path_errors = _collect_manifest_paths(manifest_files, manifest_dirs)
    manifest_records: list[dict] = []
    flag_matrix: list[dict] = []
    all_opt_outs: set[str] = set()
    failures: list[str] = list(path_errors)

    unique_tuples: set[tuple[str, str, str, tuple[str, ...]]] = set()
    for p in paths:
        try:
            digest = _sha256_file(p, sem=sem)
            doc = json.loads(p.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            failures.append(f"{p.name}: malformed audit manifest ({exc})")
            continue
        if not isinstance(doc, dict):
            failures.append(f"{p.name}: audit manifest root must be a JSON object")
            continue

        schema_ver = doc.get("schema_version")
        tool_name = doc.get("tool")
        compiler_kind = doc.get("compiler_kind")
        compiler_sha = doc.get("compiler_sha256")
        tool_sha = doc.get("tool_sha256")
        m_target = doc.get("target")
        eff_profile = doc.get("effective_profile")
        val_flags = doc.get("validated_flags")
        opt_outs = doc.get("active_opt_outs")
        m_verdict = doc.get("verdict")
        m_errors = doc.get("errors", [])

        schema_errs: list[str] = []
        if schema_ver != "1":
            schema_errs.append(f"unexpected schema_version={schema_ver!r}")
        if tool_name != "rustauto-safety-check":
            schema_errs.append(f"unexpected tool={tool_name!r}")
        if compiler_kind not in ("rustc", "clang", "clang++"):
            schema_errs.append(f"unexpected compiler_kind={compiler_kind!r}")
        if not isinstance(compiler_sha, str) or not compiler_sha:
            schema_errs.append("missing compiler_sha256")
        if not isinstance(tool_sha, str) or not tool_sha:
            schema_errs.append("missing tool_sha256")
        if not isinstance(m_target, str) or not m_target:
            schema_errs.append("missing target")
        if not isinstance(eff_profile, str) or not eff_profile:
            schema_errs.append("missing effective_profile")
        elif eff_profile != "release":
            schema_errs.append(
                f"disallowed effective_profile={eff_profile!r} (expected 'release')"
            )
        if not isinstance(val_flags, list) or not all(isinstance(f, str) for f in val_flags):
            schema_errs.append("validated_flags must be a list of strings")
        if not isinstance(opt_outs, list) or not all(isinstance(o, str) for o in opt_outs):
            schema_errs.append("active_opt_outs must be a list of strings")
        if not isinstance(m_verdict, str):
            schema_errs.append("missing verdict")
        if not isinstance(m_errors, list):
            schema_errs.append("errors must be a list")

        rec = {
            "path": str(p),
            "sha256": digest,
            "compiler_kind": compiler_kind if isinstance(compiler_kind, str) else "unknown",
            "target": m_target if isinstance(m_target, str) else "unknown",
            "effective_profile": eff_profile if isinstance(eff_profile, str) else "unknown",
            "verdict": m_verdict if isinstance(m_verdict, str) else "unknown",
            "active_opt_outs": sorted(opt_outs) if isinstance(opt_outs, list) else [],
            "validated_flags": list(val_flags) if isinstance(val_flags, list) else [],
        }
        manifest_records.append(rec)
        if isinstance(opt_outs, list):
            all_opt_outs.update(o for o in opt_outs if isinstance(o, str))

        if schema_errs:
            failures.append(f"{p.name}: schema error ({'; '.join(schema_errs)})")
            continue

        if m_verdict != "pass" or len(m_errors) > 0:
            failures.append(f"{p.name}: manifest verdict is {m_verdict!r} (expected 'pass')")
            continue

        expected_tool_sha = binaries_by_name.get("rustauto-safety-check")
        if expected_tool_sha is None or tool_sha != expected_tool_sha:
            failures.append(
                f"{p.name}: tool_sha256 mismatch ({tool_sha[:12]} != "
                f"{(expected_tool_sha or 'missing')[:12]})"
            )
            continue

        expected_comp_sha = binaries_by_name.get(compiler_kind)
        if expected_comp_sha is None or compiler_sha != expected_comp_sha:
            failures.append(
                f"{p.name}: compiler_sha256 mismatch for {compiler_kind} "
                f"({compiler_sha[:12]} != {(expected_comp_sha or 'missing')[:12]})"
            )
            continue

        if not _is_qualified_manifest_target(compiler_kind, m_target):
            failures.append(
                f"{p.name}: target {m_target!r} is outside the qualified envelope for {compiler_kind}"
            )
            continue

        opt_out_err = _validate_manifest_opt_outs(m_target, opt_outs)
        if opt_out_err is not None:
            failures.append(f"{p.name}: {opt_out_err}")
            continue

        flag_err = _validate_manifest_flags(compiler_kind, val_flags)
        if flag_err is not None:
            failures.append(f"{p.name}: {flag_err}")
            continue

        key = (compiler_kind, m_target, eff_profile, tuple(val_flags))
        unique_tuples.add(key)

    if not sc_bin.is_file() or not os.access(sc_bin, os.X_OK):
        failures.append(f"missing executable: {sc_bin}")

    sorted_keys = sorted(unique_tuples)

    def _replay_tuple(
        idx: int,
        compiler_kind: str,
        m_target: str,
        flags_tuple: tuple[str, ...],
        eff_profile: str,
    ) -> tuple[dict, str | None]:
        flags_list = list(flags_tuple)
        entry: dict = {
            "compiler_kind": compiler_kind,
            "target": m_target,
            "effective_profile": eff_profile,
            "validated_flags": flags_list,
            "safety_check": "FAIL",
            "repro_sha256": None,
            "status": "FAIL",
        }
        if not sc_bin.is_file() or not os.access(sc_bin, os.X_OK):
            return entry, f"missing executable: {sc_bin}"

        with tempfile.TemporaryDirectory(prefix=f"rustauto-qkit-replay-{idx}-") as td:
            tmp = Path(td)
            mock_wrapper = tmp / compiler_kind
            _write_exec(mock_wrapper, f"#!{sys.executable}\nimport sys\nsys.exit(0)\n")
            replay_manifest = tmp / "replay-audit.json"
            replay_env = _clean_safety_env(
                {
                    "RUSTAUTO_SAFETY_PROFILE": eff_profile,
                    "RUSTAUTO_AUDIT_MANIFEST": str(replay_manifest),
                    "RUSTAUTO_AUDIT_CACHE": "0",
                }
            )
            if _is_rh850_target(m_target):
                replay_env["RUSTAUTO_ACK_HOST_ONLY_TARGET"] = "1"

            if compiler_kind == "rustc":
                probe = tmp / "probe.rs"
                probe.write_text(CANONICAL_NOSTD_SRC, encoding="utf-8")
                sc_cmd = [
                    str(sc_bin),
                    str(mock_wrapper),
                    "--target",
                    m_target,
                    "--crate-type=lib",
                ]
                for fl in flags_list:
                    sc_cmd.extend(_expand_validated_flag(fl))
                sc_cmd.append(str(probe))
            else:
                is_cxx = compiler_kind == "clang++"
                probe = tmp / ("probe.cpp" if is_cxx else "probe.c")
                probe.write_text(
                    CANONICAL_CXX17_SRC if is_cxx else CANONICAL_C11_SRC,
                    encoding="utf-8",
                )
                sc_cmd = [
                    str(sc_bin),
                    str(mock_wrapper),
                    f"--target={m_target}",
                    "-std=c++17" if is_cxx else "-std=c11",
                ]
                for fl in flags_list:
                    sc_cmd.extend(_expand_validated_flag(fl))
                sc_cmd.extend(["-c", str(probe)])

            sc_proc = _run(sc_cmd, env=replay_env, sem=sem)
            if sc_proc.returncode != 0 or not replay_manifest.is_file():
                return (
                    entry,
                    f"safety-check replay failed for ({compiler_kind}, {m_target}): "
                    f"{sc_proc.stderr.strip()[:160]}",
                )
            try:
                json.loads(replay_manifest.read_text(encoding="utf-8"))
            except json.JSONDecodeError as exc:
                return entry, f"invalid replay audit manifest JSON: {exc}"
            entry["safety_check"] = "PASS"

            if skip_compile:
                entry["status"] = "SKIPPED"
                return entry, None

            # Dual-run reproducible probe compile
            hashes: list[str] = []
            if compiler_kind == "rustc":
                rustc = prefix / "bin" / "rustc"
                sysroot = prefix / "lib" / "rustlib" / m_target / "lib"
                if not rustc.is_file() or not os.access(rustc, os.X_OK):
                    return entry, f"missing executable: {rustc}"
                if not (sysroot / "libcore.rlib").is_file():
                    return entry, f"missing sysroot libcore.rlib under {sysroot}"
                need_stack_sizes = any("emit-stack-sizes" in fl for fl in flags_list)
                for run_idx in ("run_a", "run_b"):
                    work = tmp / run_idx
                    work.mkdir(parents=True)
                    src = work / "qkit_replay.rs"
                    out = work / "qkit_replay.o"
                    src.write_text(CANONICAL_NOSTD_SRC, encoding="utf-8")
                    cmd = [
                        str(rustc),
                        "--target",
                        m_target,
                        "--edition=2024",
                        "--crate-type=lib",
                    ]
                    has_remap = False
                    for fl in flags_list:
                        if fl.startswith("--remap-path-prefix="):
                            has_remap = True
                        cmd.extend(_expand_validated_flag(fl, for_compile=True, work_dir=work))
                    if not has_remap:
                        cmd.append(f"--remap-path-prefix={work}=/src")
                    cmd.extend(
                        [
                            "--emit=obj",
                            "--extern",
                            f"core={sysroot / 'libcore.rlib'}",
                            "--extern",
                            f"compiler_builtins={sysroot / 'libcompiler_builtins.rlib'}",
                            str(src),
                            "-o",
                            str(out),
                        ]
                    )
                    proc = _run(cmd, cwd=work, sem=sem)
                    if proc.returncode != 0 or not out.is_file():
                        return (
                            entry,
                            f"rustc replay compile failed ({m_target}, {run_idx}): "
                            f"{proc.stderr.strip()[:160]}",
                        )
                    if need_stack_sizes:
                        sections = read_elf32_section_headers(out)
                        if not any(s.name == ".stack_sizes" for s in sections):
                            return (
                                entry,
                                f"rustc replay output missing .stack_sizes ({m_target}, {run_idx})",
                            )
                    hashes.append(_sha256_file(out, sem=sem))
            else:
                comp_bin = prefix / "bin" / compiler_kind
                if not comp_bin.is_file() or not os.access(comp_bin, os.X_OK):
                    return entry, f"missing executable: {comp_bin}"
                profile = _resolve_clang_multilib(m_target)
                if profile is None:
                    return entry, f"unsupported Clang multilib profile for target {m_target}"
                _ml_dir, clang_triple, cpu, abi = profile
                is_cxx = compiler_kind == "clang++"
                need_stack_sizes = any(fl == "-fstack-size-section" for fl in flags_list)
                has_mcpu = any(fl.startswith("-mcpu=") for fl in flags_list)
                has_mabi = any(fl.startswith("-mabi=") for fl in flags_list)
                for run_idx in ("run_a", "run_b"):
                    work = tmp / run_idx
                    work.mkdir(parents=True)
                    src = work / ("qkit_replay.cpp" if is_cxx else "qkit_replay.c")
                    out = work / "qkit_replay.o"
                    src.write_text(
                        CANONICAL_CXX17_SRC if is_cxx else CANONICAL_C11_SRC,
                        encoding="utf-8",
                    )
                    cmd = [str(comp_bin), f"--target={clang_triple}"]
                    if not has_mcpu:
                        cmd.append(f"-mcpu={cpu}")
                    if abi is not None and not has_mabi:
                        cmd.append(f"-mabi={abi}")
                    cmd.extend(["-std=c++17" if is_cxx else "-std=c11", "-ffreestanding"])
                    has_fpm = False
                    for fl in flags_list:
                        if fl.startswith("-ffile-prefix-map="):
                            has_fpm = True
                        cmd.extend(_expand_validated_flag(fl, for_compile=True, work_dir=work))
                    if not has_fpm:
                        cmd.append(f"-ffile-prefix-map={work}=/src")
                    cmd.extend(["-c", str(src), "-o", str(out)])
                    proc = _run(cmd, cwd=work, sem=sem)
                    if proc.returncode != 0 or not out.is_file():
                        return (
                            entry,
                            f"{compiler_kind} replay compile failed ({m_target}, {run_idx}): "
                            f"{proc.stderr.strip()[:160]}",
                        )
                    if need_stack_sizes:
                        sections = read_elf32_section_headers(out)
                        if not any(s.name == ".stack_sizes" for s in sections):
                            return (
                                entry,
                                f"{compiler_kind} replay output missing .stack_sizes ({m_target}, {run_idx})",
                            )
                    hashes.append(_sha256_file(out, sem=sem))

            if hashes[0] != hashes[1]:
                return (
                    entry,
                    f"non-reproducible replay output for ({compiler_kind}, {m_target}): "
                    f"{hashes[0]} != {hashes[1]}",
                )
            entry["repro_sha256"] = hashes[0]
            entry["status"] = "PASS"
            return entry, None

    if sorted_keys:
        if jobs == 1 or len(sorted_keys) <= 1:
            replay_results = [
                _replay_tuple(i, ck, tgt, fls, prof)
                for i, (ck, tgt, prof, fls) in enumerate(sorted_keys)
            ]
        else:
            with ThreadPoolExecutor(max_workers=min(jobs, len(sorted_keys))) as pool:
                futs = [
                    pool.submit(_replay_tuple, i, ck, tgt, fls, prof)
                    for i, (ck, tgt, prof, fls) in enumerate(sorted_keys)
                ]
                replay_results = [fut.result() for fut in futs]

        for entry, err in replay_results:
            flag_matrix.append(entry)
            if err is not None:
                failures.append(err)

    project_qual = {
        "manifests": manifest_records,
        "flag_matrix": flag_matrix,
        "active_opt_outs": sorted(all_opt_outs),
    }

    if failures:
        status = "FAIL"
        detail = failures[0] if len(failures) == 1 else f"{failures[0]} (+{len(failures) - 1} more)"
    elif skip_compile:
        status = "SKIPPED"
        detail = (
            f"{len(manifest_records)} manifest(s), {len(flag_matrix)} unique flag tuple(s) "
            "validated; replay compile skipped via --skip-compile"
        )
    else:
        status = "PASS"
        detail = (
            f"{len(manifest_records)} manifest(s) verified, "
            f"{len(flag_matrix)} unique flag tuple(s) replayed"
        )

    gate = {
        "id": gate_id,
        "name": gate_name,
        "status": status,
        "detail": detail,
        "manifests_verified": len(manifest_records),
        "flag_tuples_replayed": len(flag_matrix),
    }
    return gate, project_qual


def _has_rh850_scope(tqr: dict) -> bool:
    if _is_rh850_target(tqr.get("target", "")):
        return True
    if any(g.get("id") == "QKIT-QEMU-RH850" for g in tqr.get("gates", [])):
        return True
    pq = tqr.get("project_qualification")
    if isinstance(pq, dict):
        for m in pq.get("manifests", []):
            if isinstance(m, dict) and _is_rh850_target(str(m.get("target", ""))):
                return True
    return False


def _render_markdown(tqr: dict) -> str:
    env = tqr["environment"]
    lines = [
        "# RustAuto Tool Qualification Report (TQR)",
        "",
        f"- **Standard**: {tqr['standard']}",
        f"- **Schema Version**: `{tqr['schema_version']}`",
        f"- **Timestamp (UTC)**: `{tqr['timestamp_utc']}`",
        f"- **Target**: `{tqr['target']}`",
        f"- **Optimization Levels**: `{', '.join(tqr['opt_levels'])}`",
        f"- **Verdict**: **{tqr['verdict']}**",
        "",
        "## Environment",
        "",
        f"- **OS / Kernel**: `{env['os']} {env['kernel']}`",
        f"- **Architecture**: `{env['arch']}`",
        f"- **Python**: `{env['python']}`",
        f"- **Toolchain Prefix**: `{env['prefix']}`",
        "",
    ]
    if _has_rh850_scope(tqr):
        lines.extend(
            [
                "## Qualification Scope Notice",
                "",
                "- **RH850 Silicon Status**: Host/QEMU emulation only (`rh850-u2b` / `g4mh2`). "
                "**No physical RH850 silicon qualification is claimed** pending hardware sign-off "
                "(`KB-001` / `KL-01`; see `qualification/KNOWN_BUGS.md`).",
                "",
            ]
        )
    lines.extend(
        [
            "## Qualification Gates",
            "",
            "| Gate ID | Description | Status | Detail |",
            "| :--- | :--- | :---: | :--- |",
        ]
    )
    for g in tqr["gates"]:
        lines.append(
            f"| `{g['id']}` | {g['name']} | **{g['status']}** | `{g['detail']}` |"
        )
    pq = tqr.get("project_qualification")
    if isinstance(pq, dict):
        lines.extend(
            [
                "",
                "## Project Audit Manifests & Flag Matrix",
                "",
                f"- **Active Opt-Outs**: `{', '.join(pq['active_opt_outs']) if pq['active_opt_outs'] else 'none'}`",
                "",
                "### Ingested Audit Manifests",
                "",
                "| Manifest | Compiler | Target | Profile | Opt-Outs | SHA-256 |",
                "| :--- | :--- | :--- | :--- | :--- | :--- |",
            ]
        )
        for m in pq["manifests"]:
            opt_out_str = ", ".join(m["active_opt_outs"]) if m["active_opt_outs"] else "none"
            lines.append(
                f"| `{m['path']}` | `{m['compiler_kind']}` | `{m['target']}` | "
                f"`{m['effective_profile']}` | `{opt_out_str}` | `{m['sha256']}` |"
            )
        lines.extend(
            [
                "",
                "### Verified Project Flag Matrix",
                "",
                "| Compiler | Target | Validated Flags | Safety Check | Repro SHA-256 | Status |",
                "| :--- | :--- | :--- | :---: | :--- | :---: |",
            ]
        )
        for row in pq["flag_matrix"]:
            flags_str = " ".join(row["validated_flags"]) if row["validated_flags"] else "(none)"
            repro_str = row["repro_sha256"] or "n/a"
            lines.append(
                f"| `{row['compiler_kind']}` | `{row['target']}` | `{flags_str}` | "
                f"**{row['safety_check']}** | `{repro_str}` | **{row['status']}** |"
            )
    lines.extend(
        [
            "",
            "## Binary SHA-256 Inventory",
            "",
            "| Binary | SHA-256 |",
            "| :--- | :--- |",
        ]
    )
    for b in tqr["binaries"]:
        lines.append(f"| `{b['name']}` | `{b['sha256']}` |")
    lines.append("")
    return "\n".join(lines)


def _gate_qemu_tricore(
    prefix: Path,
    *,
    requested_target: str | None = None,
    sem: threading.Semaphore | None = None,
) -> dict:
    gate_name = "TriCore QEMU tc37x #![no_std] execution check"
    target = "tricore-tc162-unknown-none-eabi"
    target_note = (
        f" (qemu_target={target}; requested --target={requested_target})"
        if requested_target is not None and requested_target != target
        else ""
    )

    def _result(status: str, detail: str) -> dict:
        return {
            "id": "QKIT-QEMU-TRICORE",
            "name": gate_name,
            "status": status,
            "detail": f"{detail}{target_note}",
            "qemu_target": target,
        }

    qemu_bin = shutil.which("qemu-system-tricore")
    if qemu_bin is None:
        return _result("FAIL", "qemu-system-tricore not found on PATH")
    rustc = prefix / "bin" / "rustc"
    sysroot = prefix / "lib" / "rustlib" / target / "lib"
    if not rustc.is_file() or not (sysroot / "libcore.rlib").is_file():
        return _result("FAIL", f"missing rustc or {target} sysroot under {prefix}")

    repo_root = SCRIPT_DIR.parent
    ld_candidates = [
        sysroot / "default.ld",
        sysroot / "self-contained" / "default.ld",
        prefix / "share" / "rustauto" / "bsp" / "tricore-tc3xx" / "qemu-testboard.x",
        repo_root / "bsp" / "tricore-tc3xx" / "qemu-testboard.x",
    ]
    ld_script = next((p for p in ld_candidates if p.is_file()), None)
    if ld_script is None:
        return _result(
            "FAIL",
            f"missing {target} sysroot default.ld or bsp/tricore-tc3xx/qemu-testboard.x linker script",
        )

    with tempfile.TemporaryDirectory(prefix="rustauto-qkit-qemu-") as td:
        work = Path(td)
        start_obj_candidates = [
            sysroot / "start.o",
            sysroot / "self-contained" / "start.o",
            repo_root / "build" / "bsp" / "tricore_start_qemu.o",
        ]
        start_obj = next((p for p in start_obj_candidates if p.is_file()), None)
        if start_obj is None:
            start_s_candidates = [
                prefix / "share" / "rustauto" / "bsp" / "tricore-tc3xx" / "start_qemu.s",
                repo_root / "bsp" / "tricore-tc3xx" / "start_qemu.s",
            ]
            start_s = next((p for p in start_s_candidates if p.is_file()), None)
            inc_root = (
                prefix / "share" / "rustauto"
                if (prefix / "share" / "rustauto" / "bsp" / "common").is_dir()
                else repo_root
            )
            mc_candidates = [
                prefix / "bin" / "llvm-mc",
                repo_root / "build" / "llvm-rustc" / "bin" / "llvm-mc",
            ]
            llvm_mc = next((str(p) for p in mc_candidates if p.is_file()), shutil.which("llvm-mc"))
            if start_s is None or llvm_mc is None:
                return _result(
                    "FAIL",
                    f"missing {target} sysroot start.o, tricore_start_qemu.o, or llvm-mc to assemble start_qemu.s",
                )
            start_obj = work / "tricore_start_qemu.o"
            asm_proc = _run(
                [
                    llvm_mc,
                    "-triple=tricore-unknown-none-eabi",
                    "-mcpu=tc37x",
                    "-I",
                    str(inc_root),
                    "-I",
                    str(inc_root / "bsp" / "common"),
                    "-filetype=obj",
                    str(start_s),
                    "-o",
                    str(start_obj),
                ],
                sem=sem,
            )
            if asm_proc.returncode != 0:
                return _result(
                    "FAIL",
                    f"failed to assemble start_qemu.s: {asm_proc.stderr.strip()[:160]}",
                )

        src = work / "qkit_qemu.rs"
        elf = work / "qkit_qemu.elf"
        src.write_text(QEMU_NOSTD_SRC, encoding="utf-8")
        comp = _run(
            [
                str(rustc),
                "--target",
                target,
                "--edition=2024",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=2",
                "--extern",
                f"core={sysroot / 'libcore.rlib'}",
                "--extern",
                f"compiler_builtins={sysroot / 'libcompiler_builtins.rlib'}",
                "-C",
                f"link-arg=-T{ld_script}",
                "-C",
                f"link-arg={start_obj}",
                str(src),
                "-o",
                str(elf),
            ],
            cwd=work,
            sem=sem,
        )
        if comp.returncode != 0 or not elf.is_file():
            return _result("FAIL", f"compile failed: {comp.stderr.strip()[:160]}")
        try:
            halt_pc = find_symbol(str(elf), "_halt")
        except (RuntimeError, ValueError, OSError) as exc:
            return _result("FAIL", f"failed to resolve _halt symbol in {elf.name}: {exc}")
        if halt_pc is None:
            return _result("FAIL", f"missing required _halt symbol in {elf.name}")
        try:
            with _acquire_slot(sem):
                d2_val = run_qemu_tricore(
                    str(elf), halt_pc, timeout_s=10.0, qemu_bin=qemu_bin
                )
        except (OSError, RuntimeError) as exc:
            return _result("FAIL", str(exc))

        if d2_val != QEMU_NOSTD_EXPECTED:
            return _result("FAIL", f"d2={d2_val} != expected={QEMU_NOSTD_EXPECTED}")

    return _result("PASS", f"d2={QEMU_NOSTD_EXPECTED} == expected={QEMU_NOSTD_EXPECTED}")


def _gate_qemu_rh850(
    prefix: Path,
    *,
    requested_target: str | None = None,
    sem: threading.Semaphore | None = None,
) -> dict:
    gate_name = "RH850 QEMU rh850-u2b #![no_std] execution check (host emulation; non-silicon)"
    target = "rh850-g4mh-unknown-none-eabi"
    target_note = (
        f" (qemu_target={target}; requested --target={requested_target})"
        if requested_target is not None and requested_target != target
        else ""
    )

    def _result(status: str, detail: str) -> dict:
        return {
            "id": "QKIT-QEMU-RH850",
            "name": gate_name,
            "status": status,
            "detail": f"{detail}{target_note}",
            "qemu_target": target,
            "machine": "rh850-u2b",
            "cpu": "g4mh2",
            "silicon_qualified": False,
        }

    qemu_bin = find_qemu_rh850()
    if qemu_bin is None:
        return _result(
            "FAIL",
            "qemu-system-rh850 not found (set QEMU_RH850 or install on PATH / ~/bin)",
        )
    rustc = prefix / "bin" / "rustc"
    sysroot = prefix / "lib" / "rustlib" / target / "lib"
    if not rustc.is_file() or not (sysroot / "libcore.rlib").is_file():
        return _result("FAIL", f"missing rustc or {target} sysroot under {prefix}")

    repo_root = SCRIPT_DIR.parent
    ld_candidates = [
        sysroot / "default.ld",
        sysroot / "self-contained" / "default.ld",
        prefix / "share" / "rustauto" / "bsp" / "rh850-u2x" / "memory.x",
        repo_root / "bsp" / "rh850-u2x" / "memory.x",
    ]
    ld_script = next((p for p in ld_candidates if p.is_file()), None)
    if ld_script is None:
        return _result(
            "FAIL",
            f"missing {target} sysroot default.ld or bsp/rh850-u2x/memory.x linker script",
        )

    with tempfile.TemporaryDirectory(prefix="rustauto-qkit-qemu-rh850-") as td:
        work = Path(td)
        start_obj_candidates = [
            sysroot / "start.o",
            sysroot / "self-contained" / "start.o",
            repo_root / "build" / "bsp" / "rh850_start.o",
        ]
        start_obj = next((p for p in start_obj_candidates if p.is_file()), None)
        if start_obj is None:
            start_s_candidates = [
                prefix / "share" / "rustauto" / "bsp" / "rh850-u2x" / "start.s",
                repo_root / "bsp" / "rh850-u2x" / "start.s",
            ]
            start_s = next((p for p in start_s_candidates if p.is_file()), None)
            inc_root = (
                prefix / "share" / "rustauto"
                if (prefix / "share" / "rustauto" / "bsp" / "common").is_dir()
                else repo_root
            )
            mc_candidates = [
                prefix / "bin" / "llvm-mc",
                repo_root / "build" / "llvm-rustc" / "bin" / "llvm-mc",
            ]
            llvm_mc = next((str(p) for p in mc_candidates if p.is_file()), shutil.which("llvm-mc"))
            if start_s is None or llvm_mc is None:
                return _result(
                    "FAIL",
                    f"missing {target} sysroot start.o, rh850_start.o, or llvm-mc to assemble start.s",
                )
            start_obj = work / "rh850_start.o"
            asm_proc = _run(
                [
                    llvm_mc,
                    "-triple=rh850-unknown-none-eabi",
                    "-mcpu=rh850g4mh",
                    "-I",
                    str(inc_root),
                    "-I",
                    str(inc_root / "bsp" / "common"),
                    "-filetype=obj",
                    str(start_s),
                    "-o",
                    str(start_obj),
                ],
                sem=sem,
            )
            if asm_proc.returncode != 0:
                return _result(
                    "FAIL",
                    f"failed to assemble start.s: {asm_proc.stderr.strip()[:160]}",
                )

        src = work / "qkit_qemu_rh850.rs"
        elf = work / "qkit_qemu_rh850.elf"
        src.write_text(QEMU_NOSTD_SRC, encoding="utf-8")
        comp = _run(
            [
                str(rustc),
                "--target",
                target,
                "--edition=2024",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=2",
                "--extern",
                f"core={sysroot / 'libcore.rlib'}",
                "--extern",
                f"compiler_builtins={sysroot / 'libcompiler_builtins.rlib'}",
                "-C",
                f"link-arg=-T{ld_script}",
                "-C",
                f"link-arg={start_obj}",
                str(src),
                "-o",
                str(elf),
            ],
            cwd=work,
            sem=sem,
        )
        if comp.returncode != 0 or not elf.is_file():
            return _result("FAIL", f"compile failed: {comp.stderr.strip()[:160]}")
        try:
            halt_pc = find_symbol(str(elf), "_halt")
        except (RuntimeError, ValueError, OSError) as exc:
            return _result("FAIL", f"failed to resolve _halt symbol in {elf.name}: {exc}")
        if halt_pc is None:
            return _result("FAIL", f"missing required _halt symbol in {elf.name}")
        try:
            with _acquire_slot(sem):
                r10_val = run_qemu_rh850(
                    str(elf),
                    halt_pc,
                    timeout_s=10.0,
                    machine="rh850-u2b",
                    cpu="g4mh2",
                    qemu_bin=qemu_bin,
                )
        except (OSError, RuntimeError) as exc:
            return _result("FAIL", str(exc))

        if r10_val != QEMU_NOSTD_EXPECTED:
            return _result("FAIL", f"r10={r10_val} != expected={QEMU_NOSTD_EXPECTED}")

    return _result(
        "PASS",
        f"r10={QEMU_NOSTD_EXPECTED} == expected={QEMU_NOSTD_EXPECTED} (rh850-u2b/g4mh2, non-silicon)",
    )


def _find_staged_script(prefix: Path, script_name: str) -> Path | None:
    candidate = prefix / "scripts" / script_name
    if candidate.is_file():
        return candidate
    return None


def _summarize_proc_error(proc: subprocess.CompletedProcess[str]) -> str:
    text = (proc.stderr or proc.stdout or "").strip()
    if not text:
        return f"exit code {proc.returncode}"
    first_lines = " | ".join(line.strip() for line in text.splitlines()[:3] if line.strip())
    return f"rc={proc.returncode}: {first_lines[:220]}"


def _gate_fls_validation(
    prefix: Path,
    out_dir: Path,
    opt_levels: list[str],
    *,
    jobs: int = 1,
    sem: threading.Semaphore | None = None,
) -> dict:
    gate_id = "QKIT-FLS-VALIDATION"
    gate_name = "FLS-mapped #![no_std] conformance validation suite"
    report_name = "fls_validation_report.json"
    report_path = out_dir / report_name
    report_path.unlink(missing_ok=True)
    script = _find_staged_script(prefix, "test-fls-validation.py")
    if script is None:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"missing staged script {prefix / 'scripts' / 'test-fls-validation.py'}",
            "report": report_name,
        }
    proc = _run(
        [
            sys.executable,
            str(script),
            "--prefix",
            str(prefix),
            "--opt-levels",
            ",".join(opt_levels),
            "--json",
            str(report_path),
            "-j",
            str(max(1, jobs)),
        ],
        sem=sem,
    )
    if proc.returncode != 0:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": _summarize_proc_error(proc),
            "report": report_name,
        }
    if not report_path.is_file():
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"expected report not written: {report_path}",
            "report": report_name,
        }
    try:
        report = json.loads(report_path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"invalid JSON in {report_name}: {exc}",
            "report": report_name,
        }
    if report.get("verdict") != "PASS" or report.get("failed", 1) != 0:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": (
                f"verdict={report.get('verdict')} "
                f"passed={report.get('passed')}/{report.get('total')} "
                f"failed={report.get('failed')}"
            ),
            "report": report_name,
        }
    return {
        "id": gate_id,
        "name": gate_name,
        "status": "PASS",
        "detail": f"{report.get('passed')}/{report.get('total')} FLS cases passed",
        "report": report_name,
    }


def _gate_clause12_audit(
    prefix: Path,
    out_dir: Path,
    *,
    jobs: int = 1,
    sem: threading.Semaphore | None = None,
) -> dict:
    gate_id = "QKIT-CLAUSE12-AUDIT"
    gate_name = "ISO 26262-8 Clause 12 target-library audit"
    json_name = "clause12_audit.json"
    md_name = "clause12_audit.md"
    json_path = out_dir / json_name
    md_path = out_dir / md_name
    json_path.unlink(missing_ok=True)
    md_path.unlink(missing_ok=True)
    script = _find_staged_script(prefix, "audit-target-libs.py")
    if script is None:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"missing staged script {prefix / 'scripts' / 'audit-target-libs.py'}",
            "report": json_name,
        }
    proc = _run(
        [
            sys.executable,
            str(script),
            "--prefix",
            str(prefix),
            "--json",
            str(json_path),
            "--md",
            str(md_path),
            "-j",
            str(max(1, jobs)),
        ],
        sem=sem,
    )
    if proc.returncode != 0:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": _summarize_proc_error(proc),
            "report": json_name,
        }
    if not json_path.is_file():
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"expected report not written: {json_path}",
            "report": json_name,
        }
    try:
        report = json.loads(json_path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"invalid JSON in {json_name}: {exc}",
            "report": json_name,
        }
    checks = report.get("checks", [])
    if report.get("verdict") != "PASS":
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"verdict={report.get('verdict')} ({len(checks)} check(s))",
            "report": json_name,
        }
    return {
        "id": gate_id,
        "name": gate_name,
        "status": "PASS",
        "detail": f"{len(checks)} Clause 12 check(s) passed",
        "report": json_name,
    }


def _gate_core_alloc(
    prefix: Path,
    out_dir: Path,
    opt_levels: list[str],
    *,
    jobs: int = 1,
    sem: threading.Semaphore | None = None,
) -> dict:
    gate_id = "QKIT-CORE-ALLOC"
    gate_name = "#![no_std] core/alloc custom test harness validation"
    report_name = "core_alloc_report.json"
    report_path = out_dir / report_name
    report_path.unlink(missing_ok=True)
    script = _find_staged_script(prefix, "test-core-alloc.py")
    if script is None:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"missing staged script {prefix / 'scripts' / 'test-core-alloc.py'}",
            "report": report_name,
        }
    proc = _run(
        [
            sys.executable,
            str(script),
            "--prefix",
            str(prefix),
            "--opt-levels",
            ",".join(opt_levels),
            "--json",
            str(report_path),
            "-j",
            str(max(1, jobs)),
        ],
        sem=sem,
    )
    if proc.returncode != 0:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": _summarize_proc_error(proc),
            "report": report_name,
        }
    if not report_path.is_file():
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"expected report not written: {report_path}",
            "report": report_name,
        }
    try:
        report = json.loads(report_path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"invalid JSON in {report_name}: {exc}",
            "report": report_name,
        }
    if report.get("verdict") != "PASS" or report.get("failed", 1) != 0:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": (
                f"verdict={report.get('verdict')} "
                f"passed={report.get('passed')}/{report.get('total')} "
                f"failed={report.get('failed')}"
            ),
            "report": report_name,
        }
    return {
        "id": gate_id,
        "name": gate_name,
        "status": "PASS",
        "detail": f"{report.get('passed')}/{report.get('total')} core/alloc cases passed",
        "report": report_name,
    }


def _gate_traceability(
    prefix: Path,
    tqr_path: Path,
    *,
    fls_report_path: Path | None = None,
    sem: threading.Semaphore | None = None,
) -> dict:
    gate_id = "QKIT-TRACEABILITY"
    gate_name = "ISO 26262-8 bidirectional FLS/REQ/TQR traceability verification"
    script = _find_staged_script(prefix, "verify-traceability.py")
    if script is None:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": f"missing staged script {prefix / 'scripts' / 'verify-traceability.py'}",
        }
    cmd = [
        sys.executable,
        str(script),
        "--prefix",
        str(prefix),
        "--tqr",
        str(tqr_path),
    ]
    if fls_report_path is not None:
        if not fls_report_path.is_file():
            return {
                "id": gate_id,
                "name": gate_name,
                "status": "FAIL",
                "detail": f"missing FLS validation report for cross-check: {fls_report_path}",
            }
        cmd.extend(["--fls-report", str(fls_report_path)])
    proc = _run(cmd, sem=sem)
    if proc.returncode != 0:
        return {
            "id": gate_id,
            "name": gate_name,
            "status": "FAIL",
            "detail": _summarize_proc_error(proc),
        }
    summary = proc.stdout.strip().splitlines()[-1] if proc.stdout.strip() else "verified"
    return {
        "id": gate_id,
        "name": gate_name,
        "status": "PASS",
        "detail": summary[:220],
    }


def _atomic_write_bytes(path: Path, data: bytes) -> None:
    """Atomically write ``data`` to ``path`` via a same-directory temporary file."""
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp_path: Path | None = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="wb",
            dir=path.parent,
            prefix=f".{path.name}.",
            suffix=".tmp",
            delete=False,
        ) as tmp_file:
            tmp_path = Path(tmp_file.name)
            tmp_file.write(data)
            tmp_file.flush()
            os.fsync(tmp_file.fileno())
        os.replace(tmp_path, path)
        tmp_path = None
    finally:
        if tmp_path is not None:
            tmp_path.unlink(missing_ok=True)


def _export_assessor_bundle(
    prefix: Path,
    out_dir: Path,
    bundle_path: Path,
    *,
    source_date_epoch: int | None,
    sub_reports: tuple[str, ...] | list[str] = (),
) -> Path:
    """Export a deterministic assessor evidence archive (.tar.gz) with SHA256SUMS."""
    members: dict[str, bytes] = {}
    for name in ("TQR.json", "TQR.md"):
        p = out_dir / name
        if not p.is_file():
            raise RuntimeError(f"Cannot build assessor bundle: missing {p}")
        members[name] = p.read_bytes()

    for sub_report in sub_reports:
        p = out_dir / sub_report
        if p.is_file():
            members[sub_report] = p.read_bytes()
        elif sub_report.endswith(".json"):
            raise RuntimeError(f"Cannot build assessor bundle: missing {p}")

    qual_dir = prefix / "share" / "rustauto" / "qualification"
    traceability_json = qual_dir / "traceability.json"
    if not traceability_json.is_file():
        raise RuntimeError(f"Cannot build assessor bundle: missing {traceability_json}")
    members["traceability.json"] = traceability_json.read_bytes()

    traceability_md = qual_dir / "TRACEABILITY_MATRIX.md"
    if traceability_md.is_file():
        members["TRACEABILITY_MATRIX.md"] = traceability_md.read_bytes()

    sha_lines = [
        f"{hashlib.sha256(members[name]).hexdigest()}  {name}\n"
        for name in sorted(members)
    ]
    sha_bytes = "".join(sha_lines).encode("utf-8")
    _atomic_write_bytes(out_dir / "SHA256SUMS", sha_bytes)
    members["SHA256SUMS"] = sha_bytes

    mtime = 0 if source_date_epoch is None else int(source_date_epoch)
    bundle_path.parent.mkdir(parents=True, exist_ok=True)
    tmp_bundle: Path | None = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="wb",
            dir=bundle_path.parent,
            prefix=f".{bundle_path.name}.",
            suffix=".tmp",
            delete=False,
        ) as raw_out:
            tmp_bundle = Path(raw_out.name)
            with gzip.GzipFile(filename="", mode="wb", fileobj=raw_out, mtime=mtime) as gz_out:
                with tarfile.open(fileobj=gz_out, mode="w", format=tarfile.GNU_FORMAT) as tf:
                    for name in sorted(members):
                        payload = members[name]
                        ti = tarfile.TarInfo(name=name)
                        ti.size = len(payload)
                        ti.mtime = mtime
                        ti.mode = 0o644
                        ti.uid = 0
                        ti.gid = 0
                        ti.uname = ""
                        ti.gname = ""
                        ti.type = tarfile.REGTYPE
                        tf.addfile(ti, io.BytesIO(payload))
            raw_out.flush()
            os.fsync(raw_out.fileno())
        os.replace(tmp_bundle, bundle_path)
        tmp_bundle = None
    finally:
        if tmp_bundle is not None:
            tmp_bundle.unlink(missing_ok=True)
    return bundle_path


def run_qkit(
    *,
    prefix: Path,
    out_dir: Path,
    target: str,
    opt_levels: list[str],
    skip_compile: bool,
    qemu_tricore: bool = False,
    qemu_rh850: bool = False,
    with_clang: bool = False,
    with_fls: bool = False,
    with_clause12: bool = False,
    with_core_alloc: bool = False,
    with_traceability: bool = False,
    bundle_out: Path | None = None,
    audit_manifests: list[Path] | None = None,
    audit_manifest_dirs: list[Path] | None = None,
    source_date_epoch: int | None,
    jobs: int | None = None,
) -> tuple[int, dict]:
    workers = _default_jobs() if jobs is None else jobs
    if workers < 1:
        raise ValueError(f"jobs must be >= 1, got {workers}")
    opt_levels = _validate_qkit_inputs(target, opt_levels, with_clang=with_clang)

    manifest_files = list(audit_manifests or [])
    manifest_dirs = list(audit_manifest_dirs or [])
    has_manifests = bool(manifest_files or manifest_dirs)
    manifest_has_clang = False
    if has_manifests:
        manifest_has_clang, _manifest_has_rh850 = _inspect_manifest_hints(
            manifest_files, manifest_dirs
        )
    effective_with_clang = with_clang or manifest_has_clang
    if effective_with_clang and not with_clang:
        _validate_qkit_inputs(target, opt_levels, with_clang=True)

    out_dir.mkdir(parents=True, exist_ok=True)

    repro_skipped = {
        "id": "QKIT-REPRO-COMPILE",
        "name": "Reproducible multi-opt compile, .stack_sizes, and syntax reject",
        "status": "SKIPPED",
        "detail": "skipped via --skip-compile",
    }
    clang_repro_skipped = {
        "id": "QKIT-REPRO-COMPILE-CLANG",
        "name": "Reproducible Clang C11/C++17 multi-opt compile, .stack_sizes, and syntax reject",
        "status": "SKIPPED",
        "detail": "skipped via --skip-compile",
    }

    gate_safety_clang: dict | None = None
    gate_repro_clang: dict | None = None
    gate_project_manifest: dict | None = None
    project_qual: dict | None = None
    gate_qemu_rh850: dict | None = None
    gate_fls: dict | None = None
    gate_clause12: dict | None = None
    gate_core_alloc: dict | None = None

    if workers == 1:
        binaries = _collect_binaries(prefix, jobs=1)
        gate_self_test = _gate_self_test(prefix, skip_compile)
        gate_safety = _gate_safety_check(prefix, target, jobs=1)
        gate_repro = (
            repro_skipped
            if skip_compile
            else _gate_repro_compile(prefix, target, opt_levels, jobs=1)
        )
        if effective_with_clang:
            gate_safety_clang = _gate_safety_check_clang(prefix, target, jobs=1)
            gate_repro_clang = (
                clang_repro_skipped
                if skip_compile
                else _gate_repro_compile_clang(prefix, target, opt_levels, jobs=1)
            )
        if has_manifests:
            gate_project_manifest, project_qual = _gate_project_manifest(
                prefix,
                binaries,
                manifest_files,
                manifest_dirs,
                skip_compile=skip_compile,
                jobs=1,
            )
        gate_qemu = (
            _gate_qemu_tricore(prefix, requested_target=target) if qemu_tricore else None
        )
        gate_qemu_rh850 = (
            _gate_qemu_rh850(prefix, requested_target=target) if qemu_rh850 else None
        )
        gate_fls = (
            _gate_fls_validation(prefix, out_dir, opt_levels, jobs=1)
            if with_fls
            else None
        )
        gate_clause12 = (
            _gate_clause12_audit(prefix, out_dir, jobs=1) if with_clause12 else None
        )
        gate_core_alloc = (
            _gate_core_alloc(prefix, out_dir, opt_levels, jobs=1)
            if with_core_alloc
            else None
        )
    else:
        sem = threading.Semaphore(workers)
        if has_manifests:
            binaries = _collect_binaries(prefix, jobs=workers, sem=sem)
            bin_fut = None
        else:
            binaries = []
            bin_fut = None

        top_task_count = (
            (2 if has_manifests else 3)
            + (0 if skip_compile else 1)
            + (1 if effective_with_clang else 0)
            + (1 if (effective_with_clang and not skip_compile) else 0)
            + (1 if has_manifests else 0)
            + (1 if qemu_tricore else 0)
            + (1 if qemu_rh850 else 0)
            + (1 if with_fls else 0)
            + (1 if with_clause12 else 0)
            + (1 if with_core_alloc else 0)
        )
        with ThreadPoolExecutor(max_workers=min(workers, top_task_count)) as pool:
            if not has_manifests:
                bin_fut = pool.submit(_collect_binaries, prefix, jobs=workers, sem=sem)
            self_test_fut = pool.submit(_gate_self_test, prefix, skip_compile, sem=sem)
            safety_fut = pool.submit(
                _gate_safety_check, prefix, target, jobs=workers, sem=sem
            )
            repro_fut = (
                None
                if skip_compile
                else pool.submit(
                    _gate_repro_compile,
                    prefix,
                    target,
                    opt_levels,
                    jobs=workers,
                    sem=sem,
                )
            )
            safety_clang_fut = (
                pool.submit(
                    _gate_safety_check_clang, prefix, target, jobs=workers, sem=sem
                )
                if effective_with_clang
                else None
            )
            repro_clang_fut = (
                pool.submit(
                    _gate_repro_compile_clang,
                    prefix,
                    target,
                    opt_levels,
                    jobs=workers,
                    sem=sem,
                )
                if (effective_with_clang and not skip_compile)
                else None
            )
            manifest_fut = (
                pool.submit(
                    _gate_project_manifest,
                    prefix,
                    binaries,
                    manifest_files,
                    manifest_dirs,
                    skip_compile=skip_compile,
                    jobs=workers,
                    sem=sem,
                )
                if has_manifests
                else None
            )
            qemu_fut = (
                pool.submit(_gate_qemu_tricore, prefix, requested_target=target, sem=sem)
                if qemu_tricore
                else None
            )
            qemu_rh850_fut = (
                pool.submit(_gate_qemu_rh850, prefix, requested_target=target, sem=sem)
                if qemu_rh850
                else None
            )
            ext_parallel_gates = int(with_fls) + int(with_clause12) + int(with_core_alloc)
            ext_child_jobs = max(1, workers // ext_parallel_gates) if ext_parallel_gates else 1
            fls_fut = (
                pool.submit(
                    _gate_fls_validation,
                    prefix,
                    out_dir,
                    opt_levels,
                    jobs=ext_child_jobs,
                    sem=sem,
                )
                if with_fls
                else None
            )
            clause12_fut = (
                pool.submit(
                    _gate_clause12_audit,
                    prefix,
                    out_dir,
                    jobs=ext_child_jobs,
                    sem=sem,
                )
                if with_clause12
                else None
            )
            core_alloc_fut = (
                pool.submit(
                    _gate_core_alloc,
                    prefix,
                    out_dir,
                    opt_levels,
                    jobs=ext_child_jobs,
                    sem=sem,
                )
                if with_core_alloc
                else None
            )

            if bin_fut is not None:
                binaries = bin_fut.result()
            gate_self_test = self_test_fut.result()
            gate_safety = safety_fut.result()
            gate_repro = repro_skipped if repro_fut is None else repro_fut.result()
            if effective_with_clang:
                assert safety_clang_fut is not None
                gate_safety_clang = safety_clang_fut.result()
                gate_repro_clang = (
                    clang_repro_skipped
                    if repro_clang_fut is None
                    else repro_clang_fut.result()
                )
            if manifest_fut is not None:
                gate_project_manifest, project_qual = manifest_fut.result()
            gate_qemu = None if qemu_fut is None else qemu_fut.result()
            gate_qemu_rh850 = (
                None if qemu_rh850_fut is None else qemu_rh850_fut.result()
            )
            gate_fls = None if fls_fut is None else fls_fut.result()
            gate_clause12 = None if clause12_fut is None else clause12_fut.result()
            gate_core_alloc = None if core_alloc_fut is None else core_alloc_fut.result()

    gates: list[dict] = [
        {
            "id": "QKIT-BIN-INVENTORY",
            "name": "Toolchain binary inventory and SHA-256 capture",
            "status": "PASS" if binaries else "FAIL",
            "detail": (
                f"{len(binaries)} executable(s) inventoried"
                if binaries
                else f"no executables found under {prefix / 'bin'}"
            ),
        },
        gate_self_test,
        gate_safety,
        gate_repro,
    ]
    if gate_safety_clang is not None:
        gates.append(gate_safety_clang)
    if gate_repro_clang is not None:
        gates.append(gate_repro_clang)
    if gate_project_manifest is not None:
        gates.append(gate_project_manifest)
    if gate_qemu is not None:
        gates.append(gate_qemu)
    if gate_qemu_rh850 is not None:
        gates.append(gate_qemu_rh850)
    if gate_fls is not None:
        gates.append(gate_fls)
    if gate_clause12 is not None:
        gates.append(gate_clause12)
    if gate_core_alloc is not None:
        gates.append(gate_core_alloc)

    def _compute_verdict(gate_list: list[dict]) -> str:
        if any(g["status"] not in ("PASS", "SKIPPED") for g in gate_list):
            return "FAIL"
        if any(g["status"] == "SKIPPED" for g in gate_list):
            return "INCOMPLETE"
        return "PASS"

    verdict = _compute_verdict(gates)
    tqr: dict = {
        "schema_version": SCHEMA_VERSION,
        "standard": STANDARD_REF,
        "timestamp_utc": _timestamp_utc(source_date_epoch),
        "target": target,
        "opt_levels": opt_levels,
        "verdict": verdict,
        "environment": {
            "os": platform.system(),
            "kernel": platform.release(),
            "arch": platform.machine(),
            "python": platform.python_version(),
            "prefix": str(prefix),
        },
        "binaries": binaries,
        "gates": gates,
    }
    if project_qual is not None:
        tqr["project_qualification"] = project_qual
    if _has_rh850_scope(tqr):
        tqr["rh850_silicon_qualified"] = False

    tqr_json_path = out_dir / "TQR.json"
    tqr_json_path.write_text(
        json.dumps(tqr, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )

    if with_traceability:
        fls_report_path = (
            out_dir / "fls_validation_report.json" if with_fls else None
        )
        gate_traceability = _gate_traceability(
            prefix,
            tqr_json_path,
            fls_report_path=fls_report_path,
        )
        gates.append(gate_traceability)
        verdict = _compute_verdict(gates)
        tqr["verdict"] = verdict
        tqr_json_path.write_text(
            json.dumps(tqr, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )

    (out_dir / "TQR.md").write_text(_render_markdown(tqr), encoding="utf-8")
    if bundle_out is not None:
        bundle_sub_reports: list[str] = []
        if gate_fls is not None and gate_fls["status"] == "PASS":
            bundle_sub_reports.append("fls_validation_report.json")
        if gate_clause12 is not None and gate_clause12["status"] == "PASS":
            bundle_sub_reports.extend(["clause12_audit.json", "clause12_audit.md"])
        if gate_core_alloc is not None and gate_core_alloc["status"] == "PASS":
            bundle_sub_reports.append("core_alloc_report.json")
        _export_assessor_bundle(
            prefix,
            out_dir,
            bundle_out,
            source_date_epoch=source_date_epoch,
            sub_reports=bundle_sub_reports,
        )
    return (0 if verdict == "PASS" else 1), tqr


def _write_exec(path: Path, content: str) -> None:
    path.write_text(content, encoding="utf-8")
    path.chmod(0o755)


def _minimal_elf32_with_stack_sizes() -> bytes:
    """Build a minimal valid little-endian ELF32 object containing .stack_sizes."""
    return build_elf32(
        e_type=ET_REL,
        e_machine=EM_TRICORE,
        sections=(Elf32SectionSpec(name=".stack_sizes"),),
    )


def run_self_test() -> int:
    with tempfile.TemporaryDirectory(prefix="rustauto-qkit-selftest-") as td:
        root = Path(td)
        prefix = root / "toolchain"
        target = "tricore-tc18-unknown-none-eabi"
        sysroot = prefix / "lib" / "rustlib" / target / "lib"
        (prefix / "bin").mkdir(parents=True)
        sysroot.mkdir(parents=True)
        (sysroot / "libcore.rlib").write_bytes(b"mock-rlib")
        (sysroot / "libcompiler_builtins.rlib").write_bytes(b"mock-rlib")

        mock_elf_hex = _minimal_elf32_with_stack_sizes().hex()
        _write_exec(
            prefix / "bin" / "rustc",
            f"#!{sys.executable}\n"
            "import pathlib, sys\n"
            "args = sys.argv[1:]\n"
            "src = next((a for a in args if a.endswith('.rs')), '')\n"
            "if src.endswith('bad.rs'):\n"
            "    sys.stderr.write('error: expected identifier\\n')\n"
            "    sys.exit(1)\n"
            "out = args[args.index('-o') + 1]\n"
            f"pathlib.Path(out).write_bytes(bytes.fromhex({mock_elf_hex!r}))\n"
            "sys.exit(0)\n",
        )
        mock_clang_script = (
            f"#!{sys.executable}\n"
            "import pathlib, sys\n"
            "args = sys.argv[1:]\n"
            "src = next((a for a in args if a.endswith(('.c', '.cpp'))), '')\n"
            "if pathlib.Path(src).name in ('bad.c', 'bad.cpp'):\n"
            "    sys.stderr.write('error: expected identifier\\n')\n"
            "    sys.exit(1)\n"
            "out = args[args.index('-o') + 1]\n"
            f"pathlib.Path(out).write_bytes(bytes.fromhex({mock_elf_hex!r}))\n"
            "sys.exit(0)\n"
        )
        _write_exec(prefix / "bin" / "clang", mock_clang_script)
        _write_exec(prefix / "bin" / "clang++", mock_clang_script)
        _write_exec(
            prefix / "bin" / "rustauto-self-test",
            f"#!{sys.executable}\n"
            "import json, sys\n"
            "report = {\n"
            "    'schema_version': '1',\n"
            "    'tool': 'rustauto-self-test',\n"
            "    'passed': True,\n"
            "    'exit_code': 0,\n"
            "    'checks': [{'category': 'manifest', 'exit_code': 0, 'status': 'pass'}],\n"
            "    'warnings': [],\n"
            "}\n"
            "print(json.dumps(report))\n"
            "sys.exit(0)\n",
        )
        _write_exec(
            prefix / "bin" / "rustauto-safety-check",
            f"#!{sys.executable}\n"
            "import json, os, pathlib, sys\n"
            "args = sys.argv[1:]\n"
            "comp = pathlib.Path(args[0]).name if args else ''\n"
            "if 'clang' in comp:\n"
            "    if '-fexceptions' in args:\n"
            "        sys.stderr.write(\"error: C++ safety build requires '-fno-exceptions'\\n\")\n"
            "        sys.exit(1)\n"
            "    if '-frtti' in args:\n"
            "        sys.stderr.write(\"error: C++ safety build requires '-fno-rtti'\\n\")\n"
            "        sys.exit(1)\n"
            "    if '-O3' in args:\n"
            "        sys.stderr.write(\"error: unqualified optimization level '-O3'\\n\")\n"
            "        sys.exit(1)\n"
            "    if '-fstack-size-section' not in args:\n"
            "        sys.stderr.write(\"error: release build requires '-fstack-size-section'\\n\")\n"
            "        sys.exit(1)\n"
            "else:\n"
            "    if 'panic=unwind' in args:\n"
            "        sys.stderr.write(\"error: target requires '-C panic=abort', got '-C panic=unwind'\\n\")\n"
            "        sys.exit(1)\n"
            "    if '-C' in args and 'overflow-checks=yes' not in args:\n"
            "        sys.stderr.write(\"error: release build requires '-C overflow-checks=yes'\\n\")\n"
            "        sys.exit(1)\n"
            "mp = os.environ.get('RUSTAUTO_AUDIT_MANIFEST')\n"
            "if mp:\n"
            "    pathlib.Path(mp).write_text(json.dumps({'ok': True}), encoding='utf-8')\n"
            "sys.exit(0)\n",
        )

        # 1. Partial run with --skip-compile must yield INCOMPLETE and non-zero exit
        rc_inc, tqr_inc = run_qkit(
            prefix=prefix,
            out_dir=root / "out_incomplete",
            target=target,
            opt_levels=["0", "2", "z"],
            skip_compile=True,
            source_date_epoch=1735689600,
        )
        if rc_inc == 0 or tqr_inc["verdict"] != "INCOMPLETE":
            print(
                f"[qkit-selftest] FAIL: expected INCOMPLETE with non-zero rc, got rc={rc_inc}, verdict={tqr_inc['verdict']}",
                file=sys.stderr,
            )
            return 1
        st_gate = next(g for g in tqr_inc["gates"] if g["id"] == "QKIT-SELF-TEST")
        if st_gate["status"] != "PASS" or "status=None" in st_gate["detail"] or "passed=True" not in st_gate["detail"]:
            print(f"[qkit-selftest] FAIL: unexpected QKIT-SELF-TEST gate: {st_gate}", file=sys.stderr)
            return 1

        # 2. Full mock run (with Rust + Clang audit manifests) must yield PASS and exit 0
        tool_sha = _sha256_file(prefix / "bin" / "rustauto-safety-check")
        rustc_sha = _sha256_file(prefix / "bin" / "rustc")
        clang_sha = _sha256_file(prefix / "bin" / "clang")
        rust_manifest = root / "rust-audit.json"
        clang_manifest = root / "clang-audit.json"
        rust_manifest.write_text(
            json.dumps(
                {
                    "schema_version": "1",
                    "tool": "rustauto-safety-check",
                    "tool_sha256": tool_sha,
                    "compiler": str(prefix / "bin" / "rustc"),
                    "compiler_kind": "rustc",
                    "compiler_sha256": rustc_sha,
                    "target": target,
                    "effective_profile": "release",
                    "validated_flags": [
                        "-C panic=abort",
                        "-C opt-level=2",
                        "-C overflow-checks=yes",
                        "--remap-path-prefix=/src=/src",
                        "-Z emit-stack-sizes",
                    ],
                    "active_opt_outs": [],
                    "warnings": [],
                    "errors": [],
                    "verdict": "pass",
                }
            ),
            encoding="utf-8",
        )
        clang_manifest.write_text(
            json.dumps(
                {
                    "schema_version": "1",
                    "tool": "rustauto-safety-check",
                    "tool_sha256": tool_sha,
                    "compiler": str(prefix / "bin" / "clang"),
                    "compiler_kind": "clang",
                    "compiler_sha256": clang_sha,
                    "target": "tricore-unknown-none-eabi",
                    "effective_profile": "release",
                    "validated_flags": [
                        "-O2",
                        "-fstack-size-section",
                        "-ffile-prefix-map=/src=/src",
                    ],
                    "active_opt_outs": [],
                    "warnings": [],
                    "errors": [],
                    "verdict": "pass",
                }
            ),
            encoding="utf-8",
        )

        rc_ok, tqr_ok = run_qkit(
            prefix=prefix,
            out_dir=root / "out_ok",
            target=target,
            opt_levels=["0", "2", "z"],
            skip_compile=False,
            audit_manifests=[rust_manifest, clang_manifest],
            source_date_epoch=1735689600,
        )
        if rc_ok != 0 or tqr_ok["verdict"] != "PASS":
            print(
                f"[qkit-selftest] FAIL: expected PASS, got rc={rc_ok}, verdict={tqr_ok['verdict']}, gates={tqr_ok['gates']}",
                file=sys.stderr,
            )
            return 1
        gate_ids = {g["id"] for g in tqr_ok["gates"]}
        for req_id in (
            "QKIT-PROJECT-MANIFEST",
            "QKIT-SAFETY-CHECK-CLANG",
            "QKIT-REPRO-COMPILE-CLANG",
        ):
            if req_id not in gate_ids:
                print(f"[qkit-selftest] FAIL: missing gate {req_id}", file=sys.stderr)
                return 1
        if not (root / "out_ok" / "TQR.json").is_file() or not (
            root / "out_ok" / "TQR.md"
        ).is_file():
            print("[qkit-selftest] FAIL: missing TQR output files", file=sys.stderr)
            return 1

        # 2a. Extended gates (FLS, Clause 12, core/alloc, traceability) + deterministic bundle
        # Missing staged scripts must fail closed first
        rc_missing_ext, tqr_missing_ext = run_qkit(
            prefix=prefix,
            out_dir=root / "out_missing_ext",
            target=target,
            opt_levels=["0", "2", "z"],
            skip_compile=False,
            with_fls=True,
            source_date_epoch=1735689600,
        )
        if rc_missing_ext == 0 or tqr_missing_ext["verdict"] != "FAIL":
            print(
                "[qkit-selftest] FAIL: missing staged FLS script did not fail closed",
                file=sys.stderr,
            )
            return 1

        (prefix / "scripts").mkdir(parents=True, exist_ok=True)
        qual_dir = prefix / "share" / "rustauto" / "qualification"
        qual_dir.mkdir(parents=True, exist_ok=True)
        (qual_dir / "traceability.json").write_text(
            json.dumps({"schema_version": "1.0", "requirements": [], "fls_mapping": []}) + "\n",
            encoding="utf-8",
        )
        _write_exec(
            prefix / "scripts" / "test-fls-validation.py",
            f"#!{sys.executable}\n"
            "import json, pathlib, sys\n"
            "args = sys.argv[1:]\n"
            "out = pathlib.Path(args[args.index('--json') + 1])\n"
            "out.parent.mkdir(parents=True, exist_ok=True)\n"
            "out.write_text(json.dumps({'schema_version': '1.0', 'verdict': 'PASS', 'total': 1, 'passed': 1, 'failed': 0, 'fls_clauses': []}, sort_keys=True) + '\\n', encoding='utf-8')\n"
            "sys.exit(0)\n",
        )
        _write_exec(
            prefix / "scripts" / "audit-target-libs.py",
            f"#!{sys.executable}\n"
            "import json, pathlib, sys\n"
            "args = sys.argv[1:]\n"
            "jout = pathlib.Path(args[args.index('--json') + 1])\n"
            "mout = pathlib.Path(args[args.index('--md') + 1])\n"
            "jout.parent.mkdir(parents=True, exist_ok=True)\n"
            "jout.write_text(json.dumps({'schema_version': '1.0', 'verdict': 'PASS', 'checks': [{'id': 'C12-MOCK', 'status': 'PASS'}]}, sort_keys=True) + '\\n', encoding='utf-8')\n"
            "mout.write_text('# Clause 12 Mock\\n', encoding='utf-8')\n"
            "sys.exit(0)\n",
        )
        _write_exec(
            prefix / "scripts" / "test-core-alloc.py",
            f"#!{sys.executable}\n"
            "import json, pathlib, sys\n"
            "args = sys.argv[1:]\n"
            "out = pathlib.Path(args[args.index('--json') + 1])\n"
            "out.parent.mkdir(parents=True, exist_ok=True)\n"
            "out.write_text(json.dumps({'schema_version': '1.0', 'verdict': 'PASS', 'total': 1, 'passed': 1, 'failed': 0}, sort_keys=True) + '\\n', encoding='utf-8')\n"
            "sys.exit(0)\n",
        )
        _write_exec(
            prefix / "scripts" / "verify-traceability.py",
            f"#!{sys.executable}\n"
            "import json, pathlib, sys\n"
            "args = sys.argv[1:]\n"
            "tqr = json.loads(pathlib.Path(args[args.index('--tqr') + 1]).read_text(encoding='utf-8'))\n"
            "fls = json.loads(pathlib.Path(args[args.index('--fls-report') + 1]).read_text(encoding='utf-8'))\n"
            "if tqr.get('verdict') != 'PASS' or fls.get('verdict') != 'PASS':\n"
            "    sys.exit(1)\n"
            "print('Traceability verification passed (mock).')\n"
            "sys.exit(0)\n",
        )

        bundle_a = root / "bundle_a.tar.gz"
        bundle_b = root / "bundle_b.tar.gz"
        rc_ext_a, tqr_ext_a = run_qkit(
            prefix=prefix,
            out_dir=root / "out_ext_a",
            target=target,
            opt_levels=["0", "2", "z"],
            skip_compile=False,
            with_fls=True,
            with_clause12=True,
            with_core_alloc=True,
            with_traceability=True,
            bundle_out=bundle_a,
            source_date_epoch=1735689600,
        )
        rc_ext_b, _ = run_qkit(
            prefix=prefix,
            out_dir=root / "out_ext_b",
            target=target,
            opt_levels=["0", "2", "z"],
            skip_compile=False,
            with_fls=True,
            with_clause12=True,
            with_core_alloc=True,
            with_traceability=True,
            bundle_out=bundle_b,
            source_date_epoch=1735689600,
        )
        if rc_ext_a != 0 or rc_ext_b != 0 or tqr_ext_a["verdict"] != "PASS":
            print(
                f"[qkit-selftest] FAIL: extended qualification failed: rc={rc_ext_a}, gates={tqr_ext_a['gates']}",
                file=sys.stderr,
            )
            return 1
        ext_gate_ids = {g["id"] for g in tqr_ext_a["gates"]}
        for req_ext_id in (
            "QKIT-FLS-VALIDATION",
            "QKIT-CLAUSE12-AUDIT",
            "QKIT-CORE-ALLOC",
            "QKIT-TRACEABILITY",
        ):
            if req_ext_id not in ext_gate_ids:
                print(
                    f"[qkit-selftest] FAIL: missing extended gate {req_ext_id}",
                    file=sys.stderr,
                )
                return 1
        if bundle_a.read_bytes() != bundle_b.read_bytes():
            print(
                "[qkit-selftest] FAIL: deterministic assessor bundle archives diverged",
                file=sys.stderr,
            )
            return 1
        with tarfile.open(bundle_a, "r:gz") as tf:
            names = tf.getnames()
            if names != sorted(names) or "SHA256SUMS" not in names or "traceability.json" not in names:
                print(
                    f"[qkit-selftest] FAIL: unexpected bundle members: {names}",
                    file=sys.stderr,
                )
                return 1
            sums_member = tf.extractfile("SHA256SUMS")
            if sums_member is None:
                print(
                    "[qkit-selftest] FAIL: could not extract SHA256SUMS from bundle",
                    file=sys.stderr,
                )
                return 1
            for line in sums_member.read().decode("utf-8").splitlines():
                expected_hex, rel = line.split("  ", 1)
                m = tf.extractfile(rel)
                if m is None or hashlib.sha256(m.read()).hexdigest() != expected_hex:
                    print(
                        f"[qkit-selftest] FAIL: SHA256SUMS mismatch for {rel}",
                        file=sys.stderr,
                    )
                    return 1

        # 2b. Tampered audit manifest digest must fail closed
        tampered_manifest = root / "tampered-audit.json"
        tampered_doc = json.loads(rust_manifest.read_text(encoding="utf-8"))
        tampered_doc["compiler_sha256"] = "0" * 64
        tampered_manifest.write_text(json.dumps(tampered_doc), encoding="utf-8")
        rc_tampered, tqr_tampered = run_qkit(
            prefix=prefix,
            out_dir=root / "out_tampered",
            target=target,
            opt_levels=["0", "2", "z"],
            skip_compile=True,
            audit_manifests=[tampered_manifest],
            source_date_epoch=1735689600,
        )
        if rc_tampered == 0 or tqr_tampered["verdict"] != "FAIL":
            print(
                "[qkit-selftest] FAIL: tampered audit manifest did not fail",
                file=sys.stderr,
            )
            return 1

        # 3. Tampered / failing self-test must yield FAIL (even if exit code is 0)
        _write_exec(
            prefix / "bin" / "rustauto-self-test",
            f"#!{sys.executable}\n"
            "import json, sys\n"
            "report = {\n"
            "    'schema_version': '1',\n"
            "    'tool': 'rustauto-self-test',\n"
            "    'passed': False,\n"
            "    'exit_code': 13,\n"
            "    'checks': [{'category': 'manifest', 'exit_code': 13, 'status': 'fail'}],\n"
            "    'warnings': [],\n"
            "}\n"
            "print(json.dumps(report))\n"
            "sys.exit(13)\n",
        )
        rc_bad_st, tqr_bad_st = run_qkit(
            prefix=prefix,
            out_dir=root / "out_bad_st",
            target=target,
            opt_levels=["0", "2", "z"],
            skip_compile=True,
            source_date_epoch=1735689600,
        )
        if rc_bad_st == 0 or tqr_bad_st["verdict"] != "FAIL":
            print("[qkit-selftest] FAIL: tampered self-test did not fail", file=sys.stderr)
            return 1

        # 4. Permissive safety-check must yield FAIL
        _write_exec(
            prefix / "bin" / "rustauto-self-test",
            f"#!{sys.executable}\n"
            "import json, sys\n"
            "report = {\n"
            "    'schema_version': '1',\n"
            "    'tool': 'rustauto-self-test',\n"
            "    'passed': True,\n"
            "    'exit_code': 0,\n"
            "    'checks': [{'category': 'manifest', 'exit_code': 0, 'status': 'pass'}],\n"
            "    'warnings': [],\n"
            "}\n"
            "print(json.dumps(report))\n"
            "sys.exit(0)\n",
        )
        _write_exec(
            prefix / "bin" / "rustauto-safety-check",
            f"#!{sys.executable}\n"
            "import sys\n"
            "sys.exit(0)\n",
        )
        rc_bad_sc, tqr_bad_sc = run_qkit(
            prefix=prefix,
            out_dir=root / "out_bad_sc",
            target=target,
            opt_levels=["0", "2", "z"],
            skip_compile=True,
            source_date_epoch=1735689600,
        )
        if rc_bad_sc == 0 or tqr_bad_sc["verdict"] != "FAIL":
            print(
                "[qkit-selftest] FAIL: permissive safety-check did not fail",
                file=sys.stderr,
            )
            return 1

        # 5. Fail-closed input validation (run_qkit API, direct gates, and CLI main)
        for label, bad_target, bad_opts in (
            ("unqualified opt-level", target, ["3"]),
            ("unqualified target", "x86_64-unknown-linux-gnu", ["2"]),
            ("duplicate opt-levels", target, ["2", "2"]),
            ("empty opt-levels", target, []),
        ):
            bad_out = root / f"out_invalid_{label.replace(' ', '_')}"
            try:
                run_qkit(
                    prefix=prefix,
                    out_dir=bad_out,
                    target=bad_target,
                    opt_levels=bad_opts,
                    skip_compile=True,
                    source_date_epoch=1735689600,
                )
            except ValueError:
                pass
            else:
                print(
                    f"[qkit-selftest] FAIL: run_qkit() did not raise ValueError for {label}",
                    file=sys.stderr,
                )
                return 1
            if (bad_out / "TQR.json").exists() or (bad_out / "TQR.md").exists():
                print(
                    f"[qkit-selftest] FAIL: run_qkit() emitted TQR for {label}",
                    file=sys.stderr,
                )
                return 1

        # 5b. Direct internal gate calls must fail closed without invoking compilers
        sentinel = root / "compiler_invoked.sentinel"
        sentinel_script = (
            f"#!{sys.executable}\n"
            "import pathlib, sys\n"
            f"pathlib.Path({str(sentinel)!r}).write_text('invoked', encoding='utf-8')\n"
            "sys.exit(0)\n"
        )
        _write_exec(prefix / "bin" / "rustc", sentinel_script)
        _write_exec(prefix / "bin" / "clang", sentinel_script)
        _write_exec(prefix / "bin" / "clang++", sentinel_script)
        for bad_opts in (["3"], ["2", "2"]):
            g_rust = _gate_repro_compile(prefix, target, bad_opts, jobs=1)
            g_clang = _gate_repro_compile_clang(prefix, target, bad_opts, jobs=1)
            if g_rust["status"] != "FAIL" or g_clang["status"] != "FAIL":
                print(
                    f"[qkit-selftest] FAIL: direct gate did not fail for opt_levels={bad_opts}: "
                    f"rust={g_rust}, clang={g_clang}",
                    file=sys.stderr,
                )
                return 1
        if sentinel.exists():
            print(
                "[qkit-selftest] FAIL: direct gate invoked compiler on invalid opt_levels",
                file=sys.stderr,
            )
            return 1

        # 5c. CLI main() must exit 2, print allowed values, and emit no TQR artifacts
        cli_cases = (
            (
                "cli_opt3",
                ["--opt-levels", "3"],
                "allowed optimization levels",
            ),
            (
                "cli_opt3_clang",
                ["--opt-levels", "3", "--with-clang"],
                "allowed optimization levels",
            ),
            (
                "cli_bad_target",
                ["--target", "x86_64-unknown-linux-gnu"],
                "allowed targets",
            ),
            (
                "cli_dup_opt",
                ["--opt-levels", "2,2"],
                "duplicate optimization level",
            ),
        )
        for case_name, extra_args, expected_substr in cli_cases:
            cli_out = root / f"out_{case_name}"
            stderr_buf = io.StringIO()
            with contextlib.redirect_stderr(stderr_buf):
                cli_rc = main(
                    [
                        "--prefix",
                        str(prefix),
                        "--out-dir",
                        str(cli_out),
                        *extra_args,
                    ]
                )
            err_text = stderr_buf.getvalue()
            if cli_rc != 2 or expected_substr not in err_text:
                print(
                    f"[qkit-selftest] FAIL: CLI {case_name} expected rc=2 with "
                    f"{expected_substr!r}, got rc={cli_rc}, stderr={err_text!r}",
                    file=sys.stderr,
                )
                return 1
            if (cli_out / "TQR.json").exists() or (cli_out / "TQR.md").exists():
                print(
                    f"[qkit-selftest] FAIL: CLI {case_name} emitted TQR artifacts",
                    file=sys.stderr,
                )
                return 1

    print(
        "[qkit-selftest] PASS (incomplete skip, mock+clang+manifest pass, "
        "tampered manifest fail, tampered self-test fail, bad safety-check fail, "
        "fail-closed input validation)"
    )
    return 0


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    default_jobs = _default_jobs()
    parser = argparse.ArgumentParser(
        description="Run RustAuto Customer Qualification Kit (QKit) and emit TQR."
    )
    parser.add_argument(
        "--prefix",
        type=Path,
        default=Path("build/toolchain"),
        help="Installed RustAuto toolchain prefix (default: build/toolchain).",
    )
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=Path("build/qkit"),
        help="Output directory for TQR.json and TQR.md (default: build/qkit).",
    )
    parser.add_argument(
        "--target",
        default="tricore-tc18-unknown-none-eabi",
        help="Target triple to qualify (default: tricore-tc18-unknown-none-eabi).",
    )
    parser.add_argument(
        "--opt-levels",
        default="0,2,z",
        help="Comma-separated optimization levels (default: 0,2,z).",
    )
    parser.add_argument(
        "--skip-compile",
        action="store_true",
        help="Skip multi-opt compilation and syntax-rejection checks.",
    )
    parser.add_argument(
        "--audit-manifest",
        action="append",
        type=Path,
        default=[],
        help="Path to a RUSTAUTO_AUDIT_MANIFEST JSON file to validate and replay (repeatable).",
    )
    parser.add_argument(
        "--audit-manifest-dir",
        action="append",
        type=Path,
        default=[],
        help="Directory containing RUSTAUTO_AUDIT_MANIFEST JSON files to validate and replay (repeatable).",
    )
    parser.add_argument(
        "--with-clang",
        action="store_true",
        help="Run Clang/Clang++ safety-check and reproducible C11/C++17 compile gates.",
    )
    parser.add_argument(
        "--qemu-tricore",
        action="store_true",
        help="Run optional TriCore tc37x QEMU #![no_std] execution gate.",
    )
    parser.add_argument(
        "--qemu-rh850",
        action="store_true",
        help="Run optional RH850 rh850-u2b QEMU #![no_std] execution gate (host emulation; non-silicon).",
    )
    parser.add_argument(
        "--with-fls",
        action="store_true",
        help="Run staged FLS conformance validation gate (QKIT-FLS-VALIDATION).",
    )
    parser.add_argument(
        "--with-clause12",
        action="store_true",
        help="Run staged ISO 26262-8 Clause 12 target-library audit gate (QKIT-CLAUSE12-AUDIT).",
    )
    parser.add_argument(
        "--with-core-alloc",
        action="store_true",
        help="Run staged #![no_std] core/alloc custom test harness gate (QKIT-CORE-ALLOC).",
    )
    parser.add_argument(
        "--with-traceability",
        action="store_true",
        help="Run staged ISO 26262-8 bidirectional traceability gate (QKIT-TRACEABILITY).",
    )
    parser.add_argument(
        "--full-qualification",
        action="store_true",
        help="Enable all extended qualification gates (--with-fls, --with-clause12, --with-core-alloc, --with-traceability).",
    )
    parser.add_argument(
        "--bundle-out",
        type=Path,
        default=None,
        help="Export a deterministic assessor evidence bundle (.tar.gz with SHA256SUMS).",
    )
    parser.add_argument(
        "--source-date-epoch",
        type=int,
        default=None,
        help="Override timestamp with deterministic Unix epoch seconds.",
    )
    parser.add_argument(
        "-j",
        "--jobs",
        type=_positive_int,
        default=default_jobs,
        help=f"Maximum concurrent worker threads (default: {default_jobs}).",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run built-in mock pass/fail self-tests and exit.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.self_test:
        return run_self_test()

    if not args.opt_levels.strip():
        allowed_opts = ", ".join(sorted(_ALLOWED_OPT_LEVELS))
        print(
            "ERROR: --opt-levels must contain at least one level "
            f"(allowed optimization levels: {allowed_opts}).",
            file=sys.stderr,
        )
        return 2
    raw_opt_levels = [o.strip() for o in args.opt_levels.split(",")]
    try:
        opt_levels = _validate_qkit_inputs(
            args.target,
            raw_opt_levels,
            with_clang=args.with_clang,
        )
    except ValueError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2

    with_fls = args.with_fls or args.full_qualification
    with_clause12 = args.with_clause12 or args.full_qualification
    with_core_alloc = args.with_core_alloc or args.full_qualification
    with_traceability = args.with_traceability or args.full_qualification

    try:
        rc, tqr = run_qkit(
            prefix=args.prefix.resolve(),
            out_dir=args.out_dir.resolve(),
            target=args.target,
            opt_levels=opt_levels,
            skip_compile=args.skip_compile,
            qemu_tricore=args.qemu_tricore,
            qemu_rh850=args.qemu_rh850,
            with_clang=args.with_clang,
            with_fls=with_fls,
            with_clause12=with_clause12,
            with_core_alloc=with_core_alloc,
            with_traceability=with_traceability,
            bundle_out=args.bundle_out.resolve() if args.bundle_out else None,
            audit_manifests=args.audit_manifest,
            audit_manifest_dirs=args.audit_manifest_dir,
            source_date_epoch=args.source_date_epoch,
            jobs=args.jobs,
        )
    except RuntimeError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1
    for g in tqr["gates"]:
        print(f"[qkit] {g['status']} {g['id']}: {g['name']} ({g['detail']})")
    if tqr["verdict"] == "INCOMPLETE":
        print(
            "[qkit] WARNING: qualification run is INCOMPLETE because one or more "
            "gates were skipped; this report is not a passing qualification.",
            file=sys.stderr,
        )
    print(f"[qkit] Verdict: {tqr['verdict']} -> {args.out_dir / 'TQR.json'}")
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
