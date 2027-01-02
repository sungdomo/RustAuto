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
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, dataclass
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

SCRIPT_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPT_DIR.parent

if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402
from elf32_util import find_symbol, read_elf32_flags  # noqa: E402
from qemu_util import find_qemu_rh850, run_qemu_rh850, run_qemu_tricore  # noqa: E402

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


@dataclass(frozen=True)
class _FlsCaseSpec:
    case_id: str
    fls_clause: str
    target: str
    opt: str
    sysroot: Path
    src: Path
    ld_script: Path
    start_obj: Path
    work_name: str
    elf_name: str
    extra_args: tuple[str, ...] = ()
    verify_dwarf: bool = False
    expected_eflags: int | None = None
    check_canary_symbols: bool = False
    qemu_mode: str | None = None
    halt_symbol: str | None = None
    expected_value: int | None = None
    reg_label: str = "d2"
    catch_qemu_error: bool = False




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
    *,
    reg: str = "d2",
) -> FlsCaseResult:
    if got != expected:
        return FlsCaseResult(
            case_id=case_id,
            fls_clause=fls_clause,
            target=target,
            opt_level=opt_level,
            passed=False,
            detail=f"{reg}=0x{got:08x} != expected=0x{expected:08x}",
        )
    return FlsCaseResult(
        case_id=case_id,
        fls_clause=fls_clause,
        target=target,
        opt_level=opt_level,
        passed=True,
        detail=f"{reg}=0x{got:08x} == expected=0x{expected:08x}",
    )


def _ensure_start_obj(
    out_path: Path,
    src_s: Path,
    cpu: str,
    prefix: Path | None,
) -> Path:
    if out_path.is_file():
        return out_path
    mc_candidates: list[Path] = []
    if prefix is not None:
        mc_candidates.append(prefix / "bin" / "llvm-mc")
    else:
        mc_candidates.append(ROOT_DIR / "build" / "llvm-rustc" / "bin" / "llvm-mc")
    llvm_mc = next((str(c) for c in mc_candidates if c.is_file() and os.access(c, os.X_OK)), None)
    if llvm_mc is None:
        raise RuntimeError(f"Missing startup object {out_path} and llvm-mc not found")
    bsp_root = src_s.parent.parent if src_s.parent.parent.name == "bsp" else ROOT_DIR / "bsp"
    inc_base = bsp_root.parent
    inc_common = bsp_root / "common"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    proc = _run_cmd(
        [
            llvm_mc,
            "-triple=tricore-unknown-none-eabi",
            f"-mcpu={cpu}",
            "-I",
            str(inc_base),
            "-I",
            str(inc_common),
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
    auto_prefix = cli_util.detect_installed_prefix(SCRIPT_DIR)
    seen_ids: set[str] = set()
    for clause in FLS_CLAUSES:
        cid = clause["id"]
        if cid in seen_ids:
            print(f"[fls-selftest] FAIL: duplicate clause {cid}", file=sys.stderr)
            return 1
        seen_ids.add(cid)
        try:
            p = cli_util.find_validation_file(ROOT_DIR, clause["file"], auto_prefix)
        except RuntimeError as exc:
            print(f"[fls-selftest] FAIL: {exc}", file=sys.stderr)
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
    jobs: int | None = None,
) -> tuple[int, dict]:
    worker_jobs = cli_util.default_jobs() if jobs is None else jobs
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
    effective_prefix = cli_util.detect_installed_prefix(SCRIPT_DIR, prefix)
    strict = effective_prefix is not None
    rustc = cli_util.find_rustc(ROOT_DIR, effective_prefix, strict_prefix=strict)
    host_rustc = cli_util.find_host_rustc(purpose="for differential oracle")
    tc162_sys = cli_util.find_sysroot(ROOT_DIR, TC162_TARGET, effective_prefix, strict_prefix=strict)
    tc18_sys = cli_util.find_sysroot(ROOT_DIR, TC18_TARGET, effective_prefix, strict_prefix=strict)
    dwarfdump = cli_util.resolve_dwarfdump()
    nm_candidates: list[Path] = []
    if effective_prefix is not None:
        nm_candidates.append(effective_prefix / "bin" / "llvm-nm")
    else:
        nm_candidates.append(ROOT_DIR / "build" / "llvm-rustc" / "bin" / "llvm-nm")
    llvm_nm = str(cli_util.find_binary("llvm-nm", candidates=nm_candidates))

    bsp_dir = cli_util.find_bsp_dir(ROOT_DIR, effective_prefix)
    suite_rs = cli_util.find_validation_file(ROOT_DIR, "val_fls_suite.rs", effective_prefix)
    panic_rs = cli_util.find_validation_file(ROOT_DIR, "val_fls_panic_abort.rs", effective_prefix)
    canary_rs = cli_util.find_validation_file(ROOT_DIR, "val_fls_stack_canary.rs", effective_prefix)
    tc3_ld = bsp_dir / "tricore-tc3xx" / "qemu-testboard.x"
    if effective_prefix is not None and (tc18_sys / "start.o").is_file():
        tc4_ld = (
            tc18_sys / "default.ld"
            if (tc18_sys / "default.ld").is_file()
            else bsp_dir / "tricore-tc4xx" / "memory.x"
        )
    else:
        tc4_ld = bsp_dir / "tricore-tc4xx" / "ram-hil.x"
    for req_ld in (tc3_ld, tc4_ld):
        if not req_ld.is_file():
            raise RuntimeError(f"Missing required linker script: {req_ld}")

    cases: list[FlsCaseResult] = []
    with tempfile.TemporaryDirectory(prefix="rustauto-fls-") as td:
        tmp = Path(td)
        tc3_start_found = cli_util.find_start_object(
            ROOT_DIR, tc162_sys, "tricore_start_qemu.o", effective_prefix
        )
        tc3_start = (
            tc3_start_found
            if tc3_start_found is not None
            else _ensure_start_obj(
                tmp / "tricore_start_qemu.o"
                if effective_prefix is not None
                else ROOT_DIR / "build" / "bsp" / "tricore_start_qemu.o",
                bsp_dir / "tricore-tc3xx" / "start_qemu.s",
                "tc37x",
                effective_prefix,
            )
        )
        tc4_start_found = cli_util.find_start_object(
            ROOT_DIR, tc18_sys, "tricore_tc4xx_start_ram.o", effective_prefix
        )
        tc4_start = (
            tc4_start_found
            if tc4_start_found is not None
            else _ensure_start_obj(
                tmp / "tricore_tc4xx_start_ram.o"
                if effective_prefix is not None
                else ROOT_DIR / "build" / "bsp" / "tricore_tc4xx_start_ram.o",
                bsp_dir / "tricore-tc4xx" / "start_ram.s",
                "tc4dx",
                effective_prefix,
            )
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

        qemu_rh = find_qemu_rh850()

        def run_case(spec: _FlsCaseSpec) -> FlsCaseResult:
            work = tmp / spec.work_name
            work.mkdir()
            elf = tmp / spec.elf_name
            comp = _compile_tricore_elf(
                rustc=rustc,
                sysroot=spec.sysroot,
                target=spec.target,
                opt=spec.opt,
                src=spec.src,
                out_elf=elf,
                ld_script=spec.ld_script,
                start_obj=spec.start_obj,
                work_dir=work,
                extra_args=list(spec.extra_args) if spec.extra_args else None,
            )
            if comp.returncode != 0:
                return FlsCaseResult(
                    spec.case_id,
                    spec.fls_clause,
                    spec.target,
                    spec.opt,
                    False,
                    f"compile failed: {comp.stderr.strip()[:200]}",
                )

            if spec.expected_eflags is not None:
                eflags = read_elf32_flags(str(elf))
                dw = _run_cmd([dwarfdump, "--verify", str(elf)])
                eflags_ok = eflags == spec.expected_eflags and dw.returncode == 0
                if spec.qemu_mode is None:
                    detail = (
                        f"e_flags=0x{eflags:x}, DWARF verified"
                        if eflags_ok
                        else f"e_flags=0x{eflags:x} (exp 0x{spec.expected_eflags:x}), dw_rc={dw.returncode}"
                    )
                    return FlsCaseResult(
                        spec.case_id,
                        spec.fls_clause,
                        spec.target,
                        spec.opt,
                        eflags_ok,
                        detail,
                    )
                if not eflags_ok:
                    return FlsCaseResult(
                        spec.case_id,
                        spec.fls_clause,
                        spec.target,
                        spec.opt,
                        False,
                        f"e_flags=0x{eflags:x} dw_rc={dw.returncode}",
                    )
            elif spec.verify_dwarf:
                dw = _run_cmd([dwarfdump, "--verify", str(elf)])
                if dw.returncode != 0:
                    return FlsCaseResult(
                        spec.case_id,
                        spec.fls_clause,
                        spec.target,
                        spec.opt,
                        False,
                        f"DWARF verify failed: {(dw.stdout + dw.stderr).strip()[:200]}",
                    )

            if spec.check_canary_symbols:
                nm_out = _run_cmd([llvm_nm, str(elf)]).stdout
                has_guard = "__stack_chk_guard" in nm_out
                has_fail = "__stack_chk_fail" in nm_out
                if not (has_guard and has_fail):
                    return FlsCaseResult(
                        spec.case_id,
                        spec.fls_clause,
                        spec.target,
                        spec.opt,
                        False,
                        f"missing canary symbols (guard={has_guard}, fail={has_fail})",
                    )

            assert spec.halt_symbol is not None and spec.expected_value is not None
            halt_pc = find_symbol(str(elf), spec.halt_symbol)
            try:
                if spec.qemu_mode == "rh850":
                    got = run_qemu_rh850(str(elf), halt_pc, timeout_s=15.0, qemu_bin=qemu_rh)
                else:
                    got = run_qemu_tricore(str(elf), halt_pc, timeout_s=15.0)
            except RuntimeError as exc:
                if spec.catch_qemu_error:
                    return FlsCaseResult(
                        spec.case_id,
                        spec.fls_clause,
                        spec.target,
                        spec.opt,
                        False,
                        str(exc),
                    )
                raise
            return _check_differential_result(
                spec.case_id,
                spec.fls_clause,
                spec.target,
                spec.opt,
                got,
                spec.expected_value,
                reg=spec.reg_label,
            )

        # 2. TriCore TC1.6.2 differential QEMU across opt levels
        specs: list[_FlsCaseSpec] = [
            _FlsCaseSpec(
                case_id=f"FLS-TC162-O{opt}",
                fls_clause="FLS-04.02..FLS-15.16",
                target=TC162_TARGET,
                opt=opt,
                sysroot=tc162_sys,
                src=suite_rs,
                ld_script=tc3_ld,
                start_obj=tc3_start,
                work_name=f"tc162_O{opt}",
                elf_name=f"val_fls_tc162_O{opt}.elf",
                verify_dwarf=True,
                qemu_mode="tricore",
                halt_symbol="_halt",
                expected_value=host_expected,
            )
            for opt in opt_levels
        ]

        # 3. TriCore TC1.8 ELF32 + e_flags + DWARF verification
        specs.extend(
            _FlsCaseSpec(
                case_id=f"FLS-TC18-O{opt}",
                fls_clause="FLS-04.02..FLS-15.16",
                target=TC18_TARGET,
                opt=opt,
                sysroot=tc18_sys,
                src=suite_rs,
                ld_script=tc4_ld,
                start_obj=tc4_start,
                work_name=f"tc18_O{opt}",
                elf_name=f"val_fls_tc18_O{opt}.elf",
                expected_eflags=TC18_EFLAGS,
            )
            for opt in opt_levels
        )

        # 3b. Optional RH850 G4MH live QEMU verification across opt levels
        rh_sys = cli_util.find_sysroot(
            ROOT_DIR, RH850_TARGET, effective_prefix, strict_prefix=strict, required=False
        )
        rh_start = (
            cli_util.find_start_object(ROOT_DIR, rh_sys, "rh850_start.o", effective_prefix)
            if rh_sys is not None
            else None
        )
        rh_ld = bsp_dir / "rh850-u2x" / "memory.x"
        if qemu_rh is not None and rh_sys is not None and rh_start is not None and rh_ld.is_file():
            specs.extend(
                _FlsCaseSpec(
                    case_id=f"FLS-RH850-O{opt}",
                    fls_clause="FLS-04.02..FLS-15.16",
                    target=RH850_TARGET,
                    opt=opt,
                    sysroot=rh_sys,
                    src=suite_rs,
                    ld_script=rh_ld,
                    start_obj=rh_start,
                    work_name=f"rh850_O{opt}",
                    elf_name=f"val_fls_rh850_O{opt}.elf",
                    expected_eflags=RH850_EFLAGS,
                    qemu_mode="rh850",
                    halt_symbol="_halt",
                    expected_value=host_expected,
                    reg_label="r10",
                )
                for opt in opt_levels
            )

        # 4. Active panic=abort trap verification (overflow & bounds)
        panic_specs = (
            ("FLS-PANIC-OVERFLOW-O0", "overflow", "0", 0xDEAD_AB01),
            ("FLS-PANIC-OVERFLOW-O2", "overflow", "2", 0xDEAD_AB01),
            ("FLS-PANIC-BOUNDS-O2", "bounds", "2", 0xDEAD_AB02),
        )
        specs.extend(
            _FlsCaseSpec(
                case_id=cid,
                fls_clause="FLS-15.14",
                target=TC162_TARGET,
                opt=opt,
                sysroot=tc162_sys,
                src=panic_rs,
                ld_script=tc3_ld,
                start_obj=tc3_start,
                work_name=f"panic_{mode}_O{opt}",
                elf_name=f"val_panic_{mode}_O{opt}.elf",
                extra_args=("-C", "overflow-checks=yes", "--cfg", f'panic_case="{mode}"'),
                qemu_mode="tricore",
                halt_symbol="_panic_halt",
                expected_value=sentinel,
            )
            for cid, mode, opt, sentinel in panic_specs
        )

        # 5. Stack-protector (__stack_chk_guard / __stack_chk_fail) trip
        specs.append(
            _FlsCaseSpec(
                case_id="FLS-CANARY-STRONG-O2",
                fls_clause="FLS-21.03",
                target=TC162_TARGET,
                opt="2",
                sysroot=tc162_sys,
                src=canary_rs,
                ld_script=tc3_ld,
                start_obj=tc3_start,
                work_name="canary_O2",
                elf_name="val_canary_O2.elf",
                extra_args=("-Z", "stack-protector=strong"),
                check_canary_symbols=True,
                qemu_mode="tricore",
                halt_symbol="_canary_tripped",
                expected_value=0xCAFE_5599,
                catch_qemu_error=True,
            )
        )

        if worker_jobs == 1 or len(specs) <= 1:
            for spec in specs:
                cases.append(run_case(spec))
        else:
            with ThreadPoolExecutor(max_workers=min(worker_jobs, len(specs))) as pool:
                futs = [pool.submit(run_case, spec) for spec in specs]
                for fut in futs:
                    cases.append(fut.result())

    report = _build_report(cases, opt_levels)
    json_out.parent.mkdir(parents=True, exist_ok=True)
    json_out.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return (0 if report["failed"] == 0 else 1), report


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    default_jobs = cli_util.default_jobs()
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
        "-j",
        "--jobs",
        type=cli_util.positive_int,
        default=default_jobs,
        help=f"Maximum concurrent test workers (default: {default_jobs}).",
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
    rc, report = run_suite(
        prefix=prefix,
        opt_levels=opt_levels,
        json_out=args.json.resolve(),
        jobs=args.jobs,
    )
    for c in report["cases"]:
        tag = "PASS" if c["passed"] else "FAIL"
        print(f"[fls] {tag} {c['case_id']} ({c['fls_clause']}, -O{c['opt_level']}): {c['detail']}")
    print(f"[fls] Summary: {report['passed']}/{report['total']} passed ({report['verdict']})")
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
