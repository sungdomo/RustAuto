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
import json
import os
from pathlib import Path
import platform
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402
from elf32_util import find_symbol, read_elf32_section_headers  # noqa: E402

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
            work = base / f"opt_{opt}_{run_idx}"
            work.mkdir(parents=True)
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
        "## Qualification Gates",
        "",
        "| Gate ID | Description | Status | Detail |",
        "| :--- | :--- | :---: | :--- |",
    ]
    for g in tqr["gates"]:
        lines.append(
            f"| `{g['id']}` | {g['name']} | **{g['status']}** | `{g['detail']}` |"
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


def _parse_qemu_d2_at_pc(log_text: str, target_pc: int) -> int | None:
    prefix = f"PC: {target_pc:08x}"
    in_target = False
    d2_value: int | None = None
    for line in log_text.splitlines():
        t = line.strip()
        if t.startswith("PC:"):
            in_target = t.startswith(prefix) and (
                len(t) == len(prefix) or t[len(prefix)].isspace()
            )
            continue
        if in_target and t.startswith("GPR D00:"):
            cols = t[8:].split()
            if len(cols) >= 4 and all(len(c) == 8 for c in cols[:4]):
                try:
                    d2_value = int(cols[2], 16)
                except ValueError:
                    pass
    return d2_value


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
        log_path = work / "qemu.log"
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
        d2_val: int | None = None
        with _acquire_slot(sem):
            proc = subprocess.Popen(
                [
                    qemu_bin,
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
                    str(log_path),
                    "-kernel",
                    str(elf),
                ],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            try:
                deadline = time.monotonic() + 10.0
                while time.monotonic() < deadline:
                    if log_path.is_file():
                        d2_val = _parse_qemu_d2_at_pc(
                            log_path.read_text(encoding="utf-8", errors="ignore"),
                            halt_pc,
                        )
                        if d2_val is not None:
                            break
                    if proc.poll() is not None:
                        break
                    time.sleep(0.05)
            finally:
                if proc.poll() is None:
                    proc.kill()
                proc.wait()

        if d2_val != QEMU_NOSTD_EXPECTED:
            return _result("FAIL", f"d2={d2_val} != expected={QEMU_NOSTD_EXPECTED}")

    return _result("PASS", f"d2={QEMU_NOSTD_EXPECTED} == expected={QEMU_NOSTD_EXPECTED}")


def run_qkit(
    *,
    prefix: Path,
    out_dir: Path,
    target: str,
    opt_levels: list[str],
    skip_compile: bool,
    qemu_tricore: bool = False,
    source_date_epoch: int | None,
    jobs: int | None = None,
) -> tuple[int, dict]:
    workers = _default_jobs() if jobs is None else jobs
    if workers < 1:
        raise ValueError(f"jobs must be >= 1, got {workers}")

    repro_skipped = {
        "id": "QKIT-REPRO-COMPILE",
        "name": "Reproducible multi-opt compile, .stack_sizes, and syntax reject",
        "status": "SKIPPED",
        "detail": "skipped via --skip-compile",
    }

    if workers == 1:
        binaries = _collect_binaries(prefix, jobs=1)
        gate_self_test = _gate_self_test(prefix, skip_compile)
        gate_safety = _gate_safety_check(prefix, target, jobs=1)
        gate_repro = (
            repro_skipped
            if skip_compile
            else _gate_repro_compile(prefix, target, opt_levels, jobs=1)
        )
        gate_qemu = (
            _gate_qemu_tricore(prefix, requested_target=target) if qemu_tricore else None
        )
    else:
        sem = threading.Semaphore(workers)
        top_task_count = 3 + (0 if skip_compile else 1) + (1 if qemu_tricore else 0)
        with ThreadPoolExecutor(max_workers=min(workers, top_task_count)) as pool:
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
            qemu_fut = (
                pool.submit(_gate_qemu_tricore, prefix, requested_target=target, sem=sem)
                if qemu_tricore
                else None
            )

            binaries = bin_fut.result()
            gate_self_test = self_test_fut.result()
            gate_safety = safety_fut.result()
            gate_repro = repro_skipped if repro_fut is None else repro_fut.result()
            gate_qemu = None if qemu_fut is None else qemu_fut.result()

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
    if gate_qemu is not None:
        gates.append(gate_qemu)

    if any(g["status"] not in ("PASS", "SKIPPED") for g in gates):
        verdict = "FAIL"
    elif any(g["status"] == "SKIPPED" for g in gates):
        verdict = "INCOMPLETE"
    else:
        verdict = "PASS"
    tqr = {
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

    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "TQR.json").write_text(
        json.dumps(tqr, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    (out_dir / "TQR.md").write_text(_render_markdown(tqr), encoding="utf-8")
    return (0 if verdict == "PASS" else 1), tqr


def _write_exec(path: Path, content: str) -> None:
    path.write_text(content, encoding="utf-8")
    path.chmod(0o755)


def _minimal_elf32_with_stack_sizes() -> bytes:
    """Build a minimal valid little-endian ELF32 object containing .stack_sizes."""
    shstrtab = b"\x00.stack_sizes\x00.shstrtab\x00"
    shstrtab_off = 52
    shoff = shstrtab_off + len(shstrtab)
    ehdr = struct.pack(
        "<16sHHIIIIIHHHHHH",
        b"\x7fELF\x01\x01\x01" + b"\x00" * 9,
        1,  # ET_REL
        44,  # EM_TRICORE
        1,  # EV_CURRENT
        0,  # e_entry
        0,  # e_phoff
        shoff,  # e_shoff
        0,  # e_flags
        52,  # e_ehsize
        0,  # e_phentsize
        0,  # e_phnum
        40,  # e_shentsize
        3,  # e_shnum
        2,  # e_shstrndx
    )
    sh_null = struct.pack("<10I", 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
    sh_stack = struct.pack("<10I", 1, 1, 0, 0, shstrtab_off, 0, 0, 0, 1, 0)
    sh_shstr = struct.pack("<10I", 14, 3, 0, 0, shstrtab_off, len(shstrtab), 0, 0, 1, 0)
    return ehdr + shstrtab + sh_null + sh_stack + sh_shstr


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
            "if 'panic=unwind' in args:\n"
            "    sys.stderr.write(\"error: target requires '-C panic=abort', got '-C panic=unwind'\\n\")\n"
            "    sys.exit(1)\n"
            "if '-C' in args and 'overflow-checks=yes' not in args:\n"
            "    sys.stderr.write(\"error: release build requires '-C overflow-checks=yes'\\n\")\n"
            "    sys.exit(1)\n"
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

        # 2. Full mock run must yield PASS and exit 0
        rc_ok, tqr_ok = run_qkit(
            prefix=prefix,
            out_dir=root / "out_ok",
            target=target,
            opt_levels=["0", "2", "z"],
            skip_compile=False,
            source_date_epoch=1735689600,
        )
        if rc_ok != 0 or tqr_ok["verdict"] != "PASS":
            print(
                f"[qkit-selftest] FAIL: expected PASS, got rc={rc_ok}, verdict={tqr_ok['verdict']}",
                file=sys.stderr,
            )
            return 1
        if not (root / "out_ok" / "TQR.json").is_file() or not (
            root / "out_ok" / "TQR.md"
        ).is_file():
            print("[qkit-selftest] FAIL: missing TQR output files", file=sys.stderr)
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

    print("[qkit-selftest] PASS (incomplete skip, mock pass, tampered self-test fail, bad safety-check fail)")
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
        "--qemu-tricore",
        action="store_true",
        help="Run optional TriCore tc37x QEMU #![no_std] execution gate.",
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

    opt_levels = [o.strip() for o in args.opt_levels.split(",") if o.strip()]
    if not opt_levels:
        print("ERROR: --opt-levels must contain at least one level.", file=sys.stderr)
        return 2

    rc, tqr = run_qkit(
        prefix=args.prefix.resolve(),
        out_dir=args.out_dir.resolve(),
        target=args.target,
        opt_levels=opt_levels,
        skip_compile=args.skip_compile,
        qemu_tricore=args.qemu_tricore,
        source_date_epoch=args.source_date_epoch,
        jobs=args.jobs,
    )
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
