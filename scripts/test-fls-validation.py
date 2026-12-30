#!/usr/bin/env python3
"""FLS-mapped #![no_std] Rust compiler validation suite (differential host vs. TriCore QEMU).

Compiles and executes FLS-tagged validation tests across -O0, -O2, and -Oz:
  1. Differential host x86_64 vs. TriCore tc37x (QEMU) for val_fls_suite.rs.
  2. TriCore TC1.8 (tc49x) ELF32 + DWARF verification (e_flags == 0x80000).
  3. Active panic=abort trap verification for overflow and slice bounds checks.
  4. Stack-protector (__stack_chk_guard / __stack_chk_fail) trip verification.
"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

SCRIPT_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPT_DIR.parent

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

from rustauto_tools.toolchain import (  # noqa: E402
    find_host_rustc as _ra_find_host_rustc,
    find_rustc as _ra_find_rustc,
    find_sysroot as _ra_find_sysroot,
)

if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402
from elf32_util import find_symbol, read_elf32_flags  # noqa: E402

FLS_CLAUSES: tuple[dict[str, str], ...] = (
    {
        "id": "FLS-04.02",
        "title": "Integer arithmetic (checked/wrapping/saturating/overflowing, 64/128-bit, shifts)",
        "file": "tests/validation/val_fls_suite.rs",
        "symbol": "fls_04_02_integer_arithmetic",
    },
    {
        "id": "FLS-04.03",
        "title": "IEEE-754 f32/f64 arithmetic, NaN/Inf/signed-zero, and numeric casts",
        "file": "tests/validation/val_fls_suite.rs",
        "symbol": "fls_04_03_float_ieee754",
    },
    {
        "id": "FLS-05.03",
        "title": "Tagged enums, niche optimization, dense match, repr(C/packed/align)",
        "file": "tests/validation/val_fls_suite.rs",
        "symbol": "fls_05_03_enums_niches_layout",
    },
    {
        "id": "FLS-06.05",
        "title": "Generics, dyn trait vtables, Fn/FnMut/FnOnce closures, slices, iterators",
        "file": "tests/validation/val_fls_suite.rs",
        "symbol": "fls_06_05_generics_dyn_closures",
    },
    {
        "id": "FLS-07.03",
        "title": "Deterministic RAII Drop order across scopes, return, break, continue, fields",
        "file": "tests/validation/val_fls_suite.rs",
        "symbol": "fls_07_03_drop_order_control_flow",
    },
    {
        "id": "FLS-15.16",
        "title": "MaybeUninit initialization, volatile MMIO ordering, raw pointer arithmetic, mem ops",
        "file": "tests/validation/val_fls_suite.rs",
        "symbol": "fls_15_16_memory_maybeuninit_volatile",
    },
    {
        "id": "FLS-15.14",
        "title": "Active panic=abort trap lowering for overflow and slice bounds checks",
        "file": "tests/validation/val_fls_panic_abort.rs",
        "symbol": "_panic_halt",
    },
    {
        "id": "FLS-21.03",
        "title": "Stack-protector (__stack_chk_guard / __stack_chk_fail) trip under strong mode",
        "file": "tests/validation/val_fls_stack_canary.rs",
        "symbol": "_canary_tripped",
    },
)

TC162_TARGET = "tricore-tc162-unknown-none-eabi"
TC18_TARGET = "tricore-tc18-unknown-none-eabi"
RH850_TARGET = "rh850-g4mh-unknown-none-eabi"
TC18_EFLAGS = 0x80000
RH850_EFLAGS = 0x301501


@dataclass
class FlsCaseResult:
    case_id: str
    fls_clause: str
    target: str
    opt_level: str
    passed: bool
    detail: str


def _load_qemu_runner():
    path = ROOT_DIR / "scripts" / "c-differential-qemu.py"
    spec = importlib.util.spec_from_file_location("c_differential_qemu_fls", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Failed to load {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _find_rustc(prefix: Path | None) -> Path:
    return _ra_find_rustc(ROOT_DIR, prefix)

def _find_host_rustc() -> str:
    return _ra_find_host_rustc("for differential oracle")

def _find_sysroot(target: str, prefix: Path | None) -> Path:
    return _ra_find_sysroot(ROOT_DIR, target, prefix)

def _find_llvm_nm(prefix: Path | None) -> str:
    candidates: list[Path] = []
    if prefix is not None:
        candidates.append(prefix / "bin" / "llvm-nm")
    candidates.append(ROOT_DIR / "build" / "llvm-rustc" / "bin" / "llvm-nm")
    for c in candidates:
        if c.is_file() and os.access(c, os.X_OK):
            return str(c)
    found = shutil.which("llvm-nm")
    if found:
        return found
    raise RuntimeError("Could not locate llvm-nm")


def _build_report(cases: list[FlsCaseResult], opt_levels: list[str]) -> dict:
    passed = sum(1 for c in cases if c.passed)
    failed = len(cases) - passed
    return {
        "schema_version": "1.0",
        "standard": "ISO 26262-8:2018 Clause 11 / FLS",
        "opt_levels": opt_levels,
        "verdict": "PASS" if failed == 0 else "FAIL",
        "total": len(cases),
        "passed": passed,
        "failed": failed,
        "fls_clauses": [dict(item) for item in FLS_CLAUSES],
        "cases": [asdict(c) for c in cases],
    }


def _run_cmd(cmd: list[str], *, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, cwd=cwd, text=True, capture_output=True, check=False)


def _check_differential_result(
    case_id: str,
    fls_clause: str,
    target: str,
    opt_level: str,
    got: int,
    expected: int,
) -> FlsCaseResult:
    if got != expected:
        return FlsCaseResult(
            case_id=case_id,
            fls_clause=fls_clause,
            target=target,
            opt_level=opt_level,
            passed=False,
            detail=f"d2=0x{got:08x} != expected=0x{expected:08x}",
        )
    return FlsCaseResult(
        case_id=case_id,
        fls_clause=fls_clause,
        target=target,
        opt_level=opt_level,
        passed=True,
        detail=f"d2=0x{got:08x} == expected=0x{expected:08x}",
    )


def _ensure_start_obj(
    out_path: Path, src_s: Path, cpu: str, prefix: Path | None
) -> Path:
    if out_path.is_file():
        return out_path
    mc_candidates: list[Path] = []
    if prefix is not None:
        mc_candidates.append(prefix / "bin" / "llvm-mc")
    mc_candidates.append(ROOT_DIR / "build" / "llvm-rustc" / "bin" / "llvm-mc")
    llvm_mc = next((str(c) for c in mc_candidates if c.is_file() and os.access(c, os.X_OK)), None)
    if llvm_mc is None:
        raise RuntimeError(f"Missing startup object {out_path} and llvm-mc not found")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    proc = _run_cmd(
        [
            llvm_mc,
            "-triple=tricore-unknown-none-eabi",
            f"-mcpu={cpu}",
            "-I",
            str(ROOT_DIR),
            "-I",
            str(ROOT_DIR / "bsp" / "common"),
            "-filetype=obj",
            str(src_s),
            "-o",
            str(out_path),
        ]
    )
    if proc.returncode != 0:
        raise RuntimeError(f"Failed to assemble {src_s}: {proc.stderr.strip()}")
    return out_path


def _compile_tricore_elf(
    *,
    rustc: Path,
    sysroot: Path,
    target: str,
    opt: str,
    src: Path,
    out_elf: Path,
    ld_script: Path,
    start_obj: Path,
    work_dir: Path,
    extra_args: list[str] | None = None,
) -> subprocess.CompletedProcess[str]:
    tmp_elf = work_dir / out_elf.name
    cmd = [
        str(rustc),
        "--target",
        target,
        "--edition=2024",
        "-g",
        "-C",
        "panic=abort",
        "-C",
        f"opt-level={opt}",
        "-L",
        str(sysroot),
        "--extern",
        f"core={sysroot / 'libcore.rlib'}",
        "--extern",
        f"compiler_builtins={sysroot / 'libcompiler_builtins.rlib'}",
        "-C",
        f"link-arg=-T{ld_script}",
        "-C",
        f"link-arg={start_obj}",
    ]
    if extra_args:
        cmd.extend(extra_args)
    cmd.extend([str(src), "-o", str(tmp_elf)])
    proc = _run_cmd(cmd, cwd=work_dir)
    if proc.returncode == 0 and tmp_elf.is_file():
        out_elf.parent.mkdir(parents=True, exist_ok=True)
        shutil.move(str(tmp_elf), str(out_elf))
    return proc


def _run_self_test() -> int:
    # Verify clause table invariants and referenced files/symbols exist.
    seen_ids: set[str] = set()
    for clause in FLS_CLAUSES:
        cid = clause["id"]
        if cid in seen_ids:
            print(f"[fls-selftest] FAIL: duplicate clause {cid}", file=sys.stderr)
            return 1
        seen_ids.add(cid)
        p = ROOT_DIR / clause["file"]
        if not p.is_file():
            print(f"[fls-selftest] FAIL: missing file {p}", file=sys.stderr)
            return 1
        src = p.read_text(encoding="utf-8")
        if clause["symbol"] not in src:
            print(
                f"[fls-selftest] FAIL: symbol '{clause['symbol']}' missing from {p}",
                file=sys.stderr,
            )
            return 1

    ok_res = _check_differential_result("FLS-TEST-OK", "FLS-04.02", TC162_TARGET, "2", 0x1234, 0x1234)
    bad_res = _check_differential_result("FLS-TEST-BAD", "FLS-04.02", TC162_TARGET, "2", 0x1234, 0x5678)
    if not ok_res.passed or bad_res.passed:
        print("[fls-selftest] FAIL: differential matcher logic broken", file=sys.stderr)
        return 1

    pass_report = _build_report([ok_res], ["0", "2", "z"])
    fail_report = _build_report([ok_res, bad_res], ["0", "2", "z"])
    if pass_report["verdict"] != "PASS" or pass_report["failed"] != 0:
        print("[fls-selftest] FAIL: pass report schema invalid", file=sys.stderr)
        return 1
    if fail_report["verdict"] != "FAIL" or fail_report["failed"] != 1:
        print("[fls-selftest] FAIL: fail report did not fail closed", file=sys.stderr)
        return 1

    print("[fls-selftest] PASS (clauses, symbols, differential matcher, report schema)")
    return 0


def run_suite(
    *,
    prefix: Path | None,
    opt_levels: list[str],
    json_out: Path,
) -> tuple[int, dict]:
    cli_util.require_tools(
        [
            cli_util.ToolSpec(
                "qemu-system-tricore",
                "qemu-system-tricore",
                "Install qemu-system-misc (e.g. 'sudo apt-get install qemu-system-misc').",
            ),
        ],
        root=ROOT_DIR,
    )
    rustc = _find_rustc(prefix)
    host_rustc = _find_host_rustc()
    tc162_sys = _find_sysroot(TC162_TARGET, prefix)
    tc18_sys = _find_sysroot(TC18_TARGET, prefix)
    dwarfdump = cli_util.resolve_dwarfdump()
    llvm_nm = _find_llvm_nm(prefix)
    qemu = _load_qemu_runner()

    suite_rs = ROOT_DIR / "tests" / "validation" / "val_fls_suite.rs"
    panic_rs = ROOT_DIR / "tests" / "validation" / "val_fls_panic_abort.rs"
    canary_rs = ROOT_DIR / "tests" / "validation" / "val_fls_stack_canary.rs"
    tc3_ld = ROOT_DIR / "bsp" / "tricore-tc3xx" / "qemu-testboard.x"
    tc4_ld = ROOT_DIR / "bsp" / "tricore-tc4xx" / "ram-hil.x"

    cases: list[FlsCaseResult] = []
    with tempfile.TemporaryDirectory(prefix="rustauto-fls-") as td:
        tmp = Path(td)
        tc3_start = _ensure_start_obj(
            ROOT_DIR / "build" / "bsp" / "tricore_start_qemu.o",
            ROOT_DIR / "bsp" / "tricore-tc3xx" / "start_qemu.s",
            "tc37x",
            prefix,
        )
        tc4_start = _ensure_start_obj(
            ROOT_DIR / "build" / "bsp" / "tricore_tc4xx_start_ram.o",
            ROOT_DIR / "bsp" / "tricore-tc4xx" / "start_ram.s",
            "tc4dx",
            prefix,
        )

        # 1. Host x86_64 oracle
        host_bin = tmp / "val_fls_host"
        host_compile = _run_cmd(
            [host_rustc, "--edition=2024", "-O", str(suite_rs), "-o", str(host_bin)]
        )
        if host_compile.returncode != 0:
            raise RuntimeError(f"Host FLS oracle build failed:\n{host_compile.stderr}")
        host_run = _run_cmd([str(host_bin)])
        if host_run.returncode != 0:
            raise RuntimeError(f"Host FLS oracle run failed:\n{host_run.stderr}")
        host_expected = int(host_run.stdout.strip(), 10)
        cases.append(
            FlsCaseResult(
                case_id="FLS-HOST-ORACLE",
                fls_clause="FLS-04.02..FLS-15.16",
                target="x86_64-host",
                opt_level="2",
                passed=True,
                detail=f"oracle=0x{host_expected:08x}",
            )
        )

        # 2. TriCore TC1.6.2 differential QEMU across opt levels
        for opt in opt_levels:
            work = tmp / f"tc162_O{opt}"
            work.mkdir()
            elf = tmp / f"val_fls_tc162_O{opt}.elf"
            comp = _compile_tricore_elf(
                rustc=rustc,
                sysroot=tc162_sys,
                target=TC162_TARGET,
                opt=opt,
                src=suite_rs,
                out_elf=elf,
                ld_script=tc3_ld,
                start_obj=tc3_start,
                work_dir=work,
            )
            if comp.returncode != 0:
                cases.append(
                    FlsCaseResult(
                        f"FLS-TC162-O{opt}",
                        "FLS-04.02..FLS-15.16",
                        TC162_TARGET,
                        opt,
                        False,
                        f"compile failed: {comp.stderr.strip()[:200]}",
                    )
                )
                continue
            dw = _run_cmd([dwarfdump, "--verify", str(elf)])
            if dw.returncode != 0:
                cases.append(
                    FlsCaseResult(
                        f"FLS-TC162-O{opt}",
                        "FLS-04.02..FLS-15.16",
                        TC162_TARGET,
                        opt,
                        False,
                        f"DWARF verify failed: {(dw.stdout + dw.stderr).strip()[:200]}",
                    )
                )
                continue
            halt_pc = find_symbol(str(elf), "_halt")
            got = qemu.run_qemu_tricore(str(elf), halt_pc, timeout_s=15.0)
            cases.append(
                _check_differential_result(
                    f"FLS-TC162-O{opt}",
                    "FLS-04.02..FLS-15.16",
                    TC162_TARGET,
                    opt,
                    got,
                    host_expected,
                )
            )

        # 3. TriCore TC1.8 ELF32 + e_flags + DWARF verification
        for opt in opt_levels:
            work = tmp / f"tc18_O{opt}"
            work.mkdir()
            elf = tmp / f"val_fls_tc18_O{opt}.elf"
            comp = _compile_tricore_elf(
                rustc=rustc,
                sysroot=tc18_sys,
                target=TC18_TARGET,
                opt=opt,
                src=suite_rs,
                out_elf=elf,
                ld_script=tc4_ld,
                start_obj=tc4_start,
                work_dir=work,
            )
            if comp.returncode != 0:
                cases.append(
                    FlsCaseResult(
                        f"FLS-TC18-O{opt}",
                        "FLS-04.02..FLS-15.16",
                        TC18_TARGET,
                        opt,
                        False,
                        f"compile failed: {comp.stderr.strip()[:200]}",
                    )
                )
                continue
            eflags = read_elf32_flags(str(elf))
            dw = _run_cmd([dwarfdump, "--verify", str(elf)])
            ok = eflags == TC18_EFLAGS and dw.returncode == 0
            detail = (
                f"e_flags=0x{eflags:x}, DWARF verified"
                if ok
                else f"e_flags=0x{eflags:x} (exp 0x{TC18_EFLAGS:x}), dw_rc={dw.returncode}"
            )
            cases.append(
                FlsCaseResult(
                    f"FLS-TC18-O{opt}",
                    "FLS-04.02..FLS-15.16",
                    TC18_TARGET,
                    opt,
                    ok,
                    detail,
                )
            )

        # 3b. Optional RH850 G4MH live QEMU verification across opt levels
        qemu_rh = qemu.find_qemu_rh850()
        rh_start = ROOT_DIR / "build" / "bsp" / "rh850_start.o"
        rh_ld = ROOT_DIR / "bsp" / "rh850-u2x" / "memory.x"
        if qemu_rh is not None and rh_start.is_file() and rh_ld.is_file():
            rh_sys = _find_sysroot(RH850_TARGET, prefix)
            for opt in opt_levels:
                work = tmp / f"rh850_O{opt}"
                work.mkdir()
                elf = tmp / f"val_fls_rh850_O{opt}.elf"
                comp = _compile_tricore_elf(
                    rustc=rustc,
                    sysroot=rh_sys,
                    target=RH850_TARGET,
                    opt=opt,
                    src=suite_rs,
                    out_elf=elf,
                    ld_script=rh_ld,
                    start_obj=rh_start,
                    work_dir=work,
                )
                if comp.returncode != 0:
                    cases.append(
                        FlsCaseResult(
                            f"FLS-RH850-O{opt}",
                            "FLS-04.02..FLS-15.16",
                            RH850_TARGET,
                            opt,
                            False,
                            f"compile failed: {comp.stderr.strip()[:200]}",
                        )
                    )
                    continue
                eflags = read_elf32_flags(str(elf))
                dw = _run_cmd([dwarfdump, "--verify", str(elf)])
                if eflags != RH850_EFLAGS or dw.returncode != 0:
                    cases.append(
                        FlsCaseResult(
                            f"FLS-RH850-O{opt}",
                            "FLS-04.02..FLS-15.16",
                            RH850_TARGET,
                            opt,
                            False,
                            f"e_flags=0x{eflags:x} dw_rc={dw.returncode}",
                        )
                    )
                    continue
                halt_pc = find_symbol(str(elf), "_halt")
                got = qemu.run_qemu_rh850(str(elf), halt_pc, timeout_s=15.0, qemu_bin=qemu_rh)
                res = _check_differential_result(
                    f"FLS-RH850-O{opt}",
                    "FLS-04.02..FLS-15.16",
                    RH850_TARGET,
                    opt,
                    got,
                    host_expected,
                )
                if res.passed:
                    res.detail = f"r10=0x{got:08x} == expected=0x{host_expected:08x}"
                else:
                    res.detail = f"r10=0x{got:08x} != expected=0x{host_expected:08x}"
                cases.append(res)

        # 4. Active panic=abort trap verification (overflow & bounds)
        panic_specs = (
            ("FLS-PANIC-OVERFLOW-O0", "overflow", "0", 0xDEAD_AB01),
            ("FLS-PANIC-OVERFLOW-O2", "overflow", "2", 0xDEAD_AB01),
            ("FLS-PANIC-BOUNDS-O2", "bounds", "2", 0xDEAD_AB02),
        )
        for cid, mode, opt, sentinel in panic_specs:
            work = tmp / f"panic_{mode}_O{opt}"
            work.mkdir()
            elf = tmp / f"val_panic_{mode}_O{opt}.elf"
            comp = _compile_tricore_elf(
                rustc=rustc,
                sysroot=tc162_sys,
                target=TC162_TARGET,
                opt=opt,
                src=panic_rs,
                out_elf=elf,
                ld_script=tc3_ld,
                start_obj=tc3_start,
                work_dir=work,
                extra_args=[
                    "-C",
                    "overflow-checks=yes",
                    "--cfg",
                    f'panic_case="{mode}"',
                ],
            )
            if comp.returncode != 0:
                cases.append(
                    FlsCaseResult(
                        cid,
                        "FLS-15.14",
                        TC162_TARGET,
                        opt,
                        False,
                        f"compile failed: {comp.stderr.strip()[:200]}",
                    )
                )
                continue
            trap_pc = find_symbol(str(elf), "_panic_halt")
            got = qemu.run_qemu_tricore(str(elf), trap_pc, timeout_s=15.0)
            cases.append(
                _check_differential_result(cid, "FLS-15.14", TC162_TARGET, opt, got, sentinel)
            )

        # 5. Stack-protector (__stack_chk_guard / __stack_chk_fail) trip
        canary_work = tmp / "canary_O2"
        canary_work.mkdir()
        canary_elf = tmp / "val_canary_O2.elf"
        canary_comp = _compile_tricore_elf(
            rustc=rustc,
            sysroot=tc162_sys,
            target=TC162_TARGET,
            opt="2",
            src=canary_rs,
            out_elf=canary_elf,
            ld_script=tc3_ld,
            start_obj=tc3_start,
            work_dir=canary_work,
            extra_args=["-Z", "stack-protector=strong"],
        )
        if canary_comp.returncode != 0:
            cases.append(
                FlsCaseResult(
                    "FLS-CANARY-STRONG-O2",
                    "FLS-21.03",
                    TC162_TARGET,
                    "2",
                    False,
                    f"compile failed: {canary_comp.stderr.strip()[:200]}",
                )
            )
        else:
            nm_out = _run_cmd([llvm_nm, str(canary_elf)]).stdout
            has_guard = "__stack_chk_guard" in nm_out
            has_fail = "__stack_chk_fail" in nm_out
            if not (has_guard and has_fail):
                cases.append(
                    FlsCaseResult(
                        "FLS-CANARY-STRONG-O2",
                        "FLS-21.03",
                        TC162_TARGET,
                        "2",
                        False,
                        f"missing canary symbols (guard={has_guard}, fail={has_fail})",
                    )
                )
            else:
                trip_pc = find_symbol(str(canary_elf), "_canary_tripped")
                try:
                    got = qemu.run_qemu_tricore(str(canary_elf), trip_pc, timeout_s=15.0)
                    cases.append(
                        _check_differential_result(
                            "FLS-CANARY-STRONG-O2",
                            "FLS-21.03",
                            TC162_TARGET,
                            "2",
                            got,
                            0xCAFE_5599,
                        )
                    )
                except RuntimeError as exc:
                    cases.append(
                        FlsCaseResult(
                            "FLS-CANARY-STRONG-O2",
                            "FLS-21.03",
                            TC162_TARGET,
                            "2",
                            False,
                            str(exc),
                        )
                    )

    report = _build_report(cases, opt_levels)
    json_out.parent.mkdir(parents=True, exist_ok=True)
    json_out.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return (0 if report["failed"] == 0 else 1), report


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--prefix",
        type=Path,
        default=None,
        help="Optional installed RustAuto toolchain prefix.",
    )
    parser.add_argument(
        "--json",
        type=Path,
        default=ROOT_DIR / "build" / "validation" / "fls_validation_report.json",
        help="Output JSON report path.",
    )
    parser.add_argument(
        "--opt-levels",
        default="0,2,z",
        help="Comma-separated optimization levels (default: 0,2,z).",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run offline clause/symbol/report self-tests.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.self_test:
        return _run_self_test()
    opt_levels = [o.strip() for o in args.opt_levels.split(",") if o.strip()]
    if not opt_levels:
        print("ERROR: --opt-levels must contain at least one level.", file=sys.stderr)
        return 2
    prefix = args.prefix.resolve() if args.prefix else None
    rc, report = run_suite(prefix=prefix, opt_levels=opt_levels, json_out=args.json.resolve())
    for c in report["cases"]:
        tag = "PASS" if c["passed"] else "FAIL"
        print(f"[fls] {tag} {c['case_id']} ({c['fls_clause']}, -O{c['opt_level']}): {c['detail']}")
    print(f"[fls] Summary: {report['passed']}/{report['total']} passed ({report['verdict']})")
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
