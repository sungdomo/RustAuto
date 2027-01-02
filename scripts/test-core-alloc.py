#!/usr/bin/env python3
"""Custom #![no_std] test harness + core/alloc QEMU validation runner.

Compiles `tests/validation/val_core_alloc_suite.rs` with `RUSTC_BOOTSTRAP=1`
`rustc --test` (custom_test_frameworks), verifies:
  1. Host x86_64 execution: 24/24 PASS and `RESULT=0xA0000018`.
  2. TriCore tc37x QEMU across `--opt-levels` (default 0,2,z) + DWARF verify.
  3. Negative fail-closed harness test on QEMU tc37x (`d2 == 0xE0010001`).
  4. TriCore TC1.8 (`e_flags == 0x80000`) & RH850 G4MH (`e_flags == 0x301501`)
     ELF32 + DWARF verification.
"""

from __future__ import annotations

import argparse
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, dataclass
import json
import os
from pathlib import Path
import re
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

TC162_TARGET = "tricore-tc162-unknown-none-eabi"
TC18_TARGET = "tricore-tc18-unknown-none-eabi"
RH850_TARGET = "rh850-g4mh-unknown-none-eabi"

TC18_EFLAGS = 0x80000
RH850_EFLAGS = 0x301501

RESULT_LINE_RE = re.compile(r"^RESULT=(0x[0-9a-fA-F]{8})$", re.MULTILINE)
TEST_LINE_RE = re.compile(r"^\[(PASS|FAIL)\]\s+(.+)$", re.MULTILINE)

NEG_FIXTURE_RS = r"""#![cfg_attr(any(target_arch = "tricore", target_arch = "rh850"), no_std)]
#![cfg_attr(any(target_arch = "tricore", target_arch = "rh850"), no_main)]
#![feature(custom_test_frameworks)]
#![test_runner(harness::run_tests)]
#![reexport_test_harness_main = "test_main"]

#[path = "{HARNESS_PATH}"]
mod harness;

#[cfg(any(target_arch = "tricore", target_arch = "rh850"))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {{
    loop {{}}
}}

#[test_case]
fn neg_pass_first() -> bool {{
    true
}}

#[test_case]
fn neg_fail_second() -> bool {{
    false
}}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {{
    #[cfg(test)]
    test_main();
    harness::result_code()
}}
"""


@dataclass
class CaseResult:
    case_id: str
    target: str
    opt_level: str
    passed: bool
    detail: str


def decode_harness_code(code: int) -> tuple[bool, int, int | None]:
    """Decode harness status word: (all_ok, count_or_failed, first_fail_idx)."""
    tag = (code >> 28) & 0xF
    if tag == 0xA:
        return True, code & 0xFFFF, None
    if tag == 0xE:
        first_fail_idx = (code >> 16) & 0x0FFF
        failed = code & 0xFFFF
        return False, failed, first_fail_idx
    return False, 0, None



def _run_self_test() -> int:
    assert decode_harness_code(0xA0000018) == (True, 24, None)
    assert decode_harness_code(0xE0010001) == (False, 1, 1)
    assert decode_harness_code(0xE0030002) == (False, 2, 3)
    assert decode_harness_code(0x00000000) == (False, 0, None)
    print("[core-alloc-selftest] PASS")
    return 0


def main(argv: list[str] | None = None) -> int:
    default_jobs = cli_util.default_jobs()
    parser = argparse.ArgumentParser(
        description="Custom #![no_std] test harness + core/alloc QEMU validation"
    )
    parser.add_argument(
        "--prefix",
        type=Path,
        default=None,
        help="Optional installed RustAuto toolchain prefix.",
    )
    parser.add_argument("--opt-levels", default="0,2,z")
    parser.add_argument("--json", dest="json_out", default=None)
    parser.add_argument(
        "-j",
        "--jobs",
        type=cli_util.positive_int,
        default=default_jobs,
        help=f"Maximum concurrent test workers (default: {default_jobs}).",
    )
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)

    if args.self_test:
        return _run_self_test()

    opt_levels = [o.strip() for o in args.opt_levels.split(",") if o.strip()]
    if not opt_levels:
        print("ERROR: --opt-levels must be non-empty", file=sys.stderr)
        return 2

    effective_prefix = cli_util.detect_installed_prefix(SCRIPT_DIR, args.prefix)
    strict = effective_prefix is not None
    rustc_target = cli_util.find_rustc(ROOT_DIR, effective_prefix, strict_prefix=strict)
    host_rustc = cli_util.find_host_rustc()
    dwarfdump = cli_util.resolve_dwarfdump()
    cli_util.require_tools(
        [
            cli_util.ToolSpec("rustc", str(rustc_target), "Run 'make install-toolchain' first."),
            cli_util.ToolSpec("host-rustc", host_rustc, "Install host rustc."),
            cli_util.ToolSpec("qemu-system-tricore", "qemu-system-tricore", "Install qemu-system-misc."),
            cli_util.ToolSpec("llvm-dwarfdump", dwarfdump, "Install llvm-dwarfdump-22."),
        ],
        root=ROOT_DIR,
    )

    sysroots = {
        TC162_TARGET: cli_util.find_sysroot(
            ROOT_DIR, TC162_TARGET, effective_prefix, require_alloc=True, strict_prefix=strict
        ),
        TC18_TARGET: cli_util.find_sysroot(
            ROOT_DIR, TC18_TARGET, effective_prefix, require_alloc=True, strict_prefix=strict
        ),
        RH850_TARGET: cli_util.find_sysroot(
            ROOT_DIR, RH850_TARGET, effective_prefix, require_alloc=True, strict_prefix=strict
        ),
    }

    bsp_dir = cli_util.find_bsp_dir(ROOT_DIR, effective_prefix)
    suite_rs = cli_util.find_validation_file(ROOT_DIR, "val_core_alloc_suite.rs", effective_prefix)
    harness_rs = cli_util.find_validation_file(ROOT_DIR, "nostd_test_harness.rs", effective_prefix)
    tc_start = cli_util.find_start_object(
        ROOT_DIR, sysroots[TC162_TARGET], "tricore_start_qemu.o", effective_prefix
    )
    tc18_start = cli_util.find_start_object(
        ROOT_DIR, sysroots[TC18_TARGET], "tricore_tc4xx_start_ram.o", effective_prefix
    )
    rh_start = cli_util.find_start_object(
        ROOT_DIR, sysroots[RH850_TARGET], "rh850_start.o", effective_prefix
    )
    tc162_lds = bsp_dir / "tricore-tc3xx" / "qemu-testboard.x"
    if effective_prefix is not None and (sysroots[TC18_TARGET] / "start.o").is_file():
        tc18_lds = (
            sysroots[TC18_TARGET] / "default.ld"
            if (sysroots[TC18_TARGET] / "default.ld").is_file()
            else bsp_dir / "tricore-tc4xx" / "memory.x"
        )
    else:
        tc18_lds = bsp_dir / "tricore-tc4xx" / "ram-hil.x"
    rh_lds = bsp_dir / "rh850-u2x" / "memory.x"
    for p in (suite_rs, harness_rs, tc_start, tc18_start, rh_start, tc162_lds, tc18_lds, rh_lds):
        if p is None or not p.is_file():
            print(f"ERROR: missing required file {p}", file=sys.stderr)
            return 2
    env = os.environ.copy()
    env["RUSTC_BOOTSTRAP"] = "1"
    results: list[CaseResult] = []
    test_names: list[str] = []

    with tempfile.TemporaryDirectory(prefix="rustauto-core-alloc-") as td:
        work = Path(td)

        # 1. Host oracle.
        host_bin = work / "host_core_alloc"
        comp = subprocess.run(
            [host_rustc, "--test", "--edition=2024", "-O", str(suite_rs), "-o", str(host_bin)],
            cwd=work,
            env=env,
            text=True,
            capture_output=True,
            check=False,
        )
        if comp.returncode != 0:
            results.append(CaseResult("host-oracle", "host-x86_64", "O2", False, comp.stderr.strip()[:500]))
            expected = 0
        else:
            run = subprocess.run([str(host_bin)], text=True, capture_output=True, check=False, timeout=15)
            test_names = [m.group(2) for m in TEST_LINE_RE.finditer(run.stdout)]
            rm = RESULT_LINE_RE.search(run.stdout)
            if run.returncode != 0 or rm is None:
                results.append(
                    CaseResult(
                        "host-oracle",
                        "host-x86_64",
                        "O2",
                        False,
                        f"rc={run.returncode} stdout={run.stdout.strip()[:400]} stderr={run.stderr.strip()[:300]}",
                    )
                )
                expected = 0
            else:
                expected = int(rm.group(1), 16)
                ok, cnt, first_fail = decode_harness_code(expected)
                results.append(
                    CaseResult(
                        "host-oracle",
                        "host-x86_64",
                        "O2",
                        ok and cnt == 24,
                        f"RESULT=0x{expected:08x} tests={cnt} first_fail={first_fail}",
                    )
                )

        def build_nostd_test(
            src: Path,
            target: str,
            opt: str,
            lds: Path,
            start: Path,
            out: Path,
            with_alloc: bool = True,
            extra_link_args: list[str] | None = None,
        ) -> subprocess.CompletedProcess[str]:
            sr = sysroots[target]
            cmd = [
                str(rustc_target),
                "--test",
                "--target",
                target,
                "--edition=2024",
                "-g",
                "-C",
                f"opt-level={opt}",
                "-L",
                str(sr),
                "--extern",
                f"core={sr / 'libcore.rlib'}",
                "--extern",
                f"compiler_builtins={sr / 'libcompiler_builtins.rlib'}",
            ]
            if with_alloc:
                cmd.extend(["--extern", f"alloc={sr / 'liballoc.rlib'}"])
            if extra_link_args:
                cmd.extend(extra_link_args)
            cmd.extend(
                [
                    "-C",
                    f"link-arg=-T{lds}",
                    "-C",
                    f"link-arg={start}",
                    str(src),
                    "-o",
                    str(out),
                ]
            )
            return subprocess.run(cmd, cwd=out.parent, env=env, text=True, capture_output=True, check=False)

        # 2. TriCore tc37x QEMU across opt levels (disable default 12K heap since FreeListAlloc owns 12K).
        tc162_link_extra = ["-C", "link-arg=--defsym=__HEAP_SIZE=0"]
        qemu_rh = find_qemu_rh850()

        def run_tc162_opt(opt: str) -> CaseResult:
            sub = work / f"tc162_O{opt}"
            sub.mkdir()
            elf = sub / f"core_alloc_O{opt}.elf"
            proc = build_nostd_test(
                suite_rs,
                TC162_TARGET,
                opt,
                tc162_lds,
                tc_start,
                elf,
                extra_link_args=tc162_link_extra,
            )
            if proc.returncode != 0:
                return CaseResult(f"tc162-O{opt}", TC162_TARGET, f"O{opt}", False, proc.stderr.strip()[:500])
            dwarf_err = cli_util.verify_dwarf(dwarfdump, elf)
            if dwarf_err:
                return CaseResult(f"tc162-O{opt}", TC162_TARGET, f"O{opt}", False, dwarf_err)
            halt_pc = find_symbol(str(elf), "_halt")
            got = run_qemu_tricore(str(elf), halt_pc)
            if got == expected and expected != 0:
                return CaseResult(
                    f"tc162-O{opt}",
                    TC162_TARGET,
                    f"O{opt}",
                    True,
                    f"d2=0x{got:08x} == host=0x{expected:08x}",
                )
            _, failed_cnt, first_idx = decode_harness_code(got)
            fail_name = (
                test_names[first_idx]
                if first_idx is not None and 0 <= first_idx < len(test_names)
                else f"idx={first_idx}"
            )
            return CaseResult(
                f"tc162-O{opt}",
                TC162_TARGET,
                f"O{opt}",
                False,
                f"d2=0x{got:08x} != host=0x{expected:08x} failed={failed_cnt} first={fail_name}",
            )

        # 3. Negative fail-closed harness test: host oracle vs. QEMU tc37x.
        def run_neg_harness() -> CaseResult:
            neg_dir = work / "neg_tc162"
            neg_dir.mkdir()
            neg_rs = neg_dir / "neg_harness.rs"
            neg_rs.write_text(NEG_FIXTURE_RS.format(HARNESS_PATH=str(harness_rs)), encoding="utf-8")
            neg_host_bin = neg_dir / "neg_host"
            neg_host_comp = subprocess.run(
                [host_rustc, "--test", "--edition=2024", "-O", str(neg_rs), "-o", str(neg_host_bin)],
                cwd=neg_dir,
                env=env,
                text=True,
                capture_output=True,
                check=False,
            )
            if neg_host_comp.returncode != 0:
                return CaseResult(
                    "tc162-neg-harness",
                    TC162_TARGET,
                    "O2",
                    False,
                    f"host neg compile failed: {neg_host_comp.stderr.strip()[:400]}",
                )
            neg_host_run = subprocess.run(
                [str(neg_host_bin)], text=True, capture_output=True, check=False, timeout=10
            )
            nm = RESULT_LINE_RE.search(neg_host_run.stdout)
            if neg_host_run.returncode != 1 or nm is None:
                return CaseResult(
                    "tc162-neg-harness",
                    TC162_TARGET,
                    "O2",
                    False,
                    f"host neg rc={neg_host_run.returncode} out={neg_host_run.stdout.strip()[:200]}",
                )
            expected_neg = int(nm.group(1), 16)
            neg_ok, neg_failed, _ = decode_harness_code(expected_neg)
            if neg_ok or neg_failed != 1:
                return CaseResult(
                    "tc162-neg-harness",
                    TC162_TARGET,
                    "O2",
                    False,
                    f"host neg bad code=0x{expected_neg:08x}",
                )
            neg_elf = neg_dir / "neg_harness.elf"
            neg_proc = build_nostd_test(
                neg_rs,
                TC162_TARGET,
                "2",
                tc162_lds,
                tc_start,
                neg_elf,
                with_alloc=False,
                extra_link_args=tc162_link_extra,
            )
            if neg_proc.returncode != 0:
                return CaseResult(
                    "tc162-neg-harness", TC162_TARGET, "O2", False, neg_proc.stderr.strip()[:500]
                )
            halt_pc = find_symbol(str(neg_elf), "_halt")
            got_neg = run_qemu_tricore(str(neg_elf), halt_pc)
            return CaseResult(
                "tc162-neg-harness",
                TC162_TARGET,
                "O2",
                got_neg == expected_neg,
                f"d2=0x{got_neg:08x} (expect host=0x{expected_neg:08x})",
            )

        # 4. TriCore TC1.8 (-O2) ELF e_flags + DWARF.
        def run_tc18_elf() -> CaseResult:
            sub18 = work / "tc18_O2"
            sub18.mkdir()
            elf18 = sub18 / "core_alloc_tc18.elf"
            p18 = build_nostd_test(
                suite_rs, TC18_TARGET, "2", tc18_lds, tc18_start, elf18
            )
            if p18.returncode != 0:
                return CaseResult("tc18-O2-elf", TC18_TARGET, "O2", False, p18.stderr.strip()[:500])
            ef = read_elf32_flags(str(elf18))
            derr = cli_util.verify_dwarf(dwarfdump, elf18)
            return CaseResult(
                "tc18-O2-elf",
                TC18_TARGET,
                "O2",
                ef == TC18_EFLAGS and derr is None,
                f"e_flags=0x{ef:x}" + (f" {derr}" if derr else " dwarf=ok"),
            )

        # 5. RH850 G4MH (-O2) ELF e_flags + DWARF.
        def run_rh850_elf() -> CaseResult:
            subrh = work / "rh850_O2"
            subrh.mkdir()
            elfrh = subrh / "core_alloc_rh850.elf"
            prh = build_nostd_test(
                suite_rs, RH850_TARGET, "2", rh_lds, rh_start, elfrh
            )
            if prh.returncode != 0:
                return CaseResult("rh850-O2-elf", RH850_TARGET, "O2", False, prh.stderr.strip()[:500])
            ef = read_elf32_flags(str(elfrh))
            derr = cli_util.verify_dwarf(dwarfdump, elfrh)
            ok = ef == RH850_EFLAGS and derr is None
            detail = f"e_flags=0x{ef:x}" + (f" {derr}" if derr else " dwarf=ok")
            if ok and qemu_rh is not None:
                halt_pc = find_symbol(str(elfrh), "_halt")
                got_rh = run_qemu_rh850(str(elfrh), halt_pc, qemu_bin=qemu_rh)
                if got_rh == expected and expected != 0:
                    detail += f" r10=0x{got_rh:08x} == host=0x{expected:08x}"
                else:
                    ok = False
                    _, failed_rh, first_idx_rh = decode_harness_code(got_rh)
                    fail_name = (
                        test_names[first_idx_rh]
                        if first_idx_rh is not None and 0 <= first_idx_rh < len(test_names)
                        else f"idx={first_idx_rh}"
                    )
                    detail += (
                        f" r10=0x{got_rh:08x} != host=0x{expected:08x} "
                        f"failed={failed_rh} first={fail_name}"
                    )
            return CaseResult("rh850-O2-elf", RH850_TARGET, "O2", ok, detail)

        tasks: list[Callable[[], CaseResult]] = [
            (lambda o=opt: run_tc162_opt(o)) for opt in opt_levels
        ]
        tasks.extend([run_neg_harness, run_tc18_elf, run_rh850_elf])

        if args.jobs == 1 or len(tasks) <= 1:
            for task in tasks:
                results.append(task())
        else:
            with ThreadPoolExecutor(max_workers=min(args.jobs, len(tasks))) as pool:
                futs = [pool.submit(task) for task in tasks]
                for fut in futs:
                    results.append(fut.result())

    passed = sum(1 for r in results if r.passed)
    failed = len(results) - passed
    report = {
        "schema_version": "1.0",
        "suite": "core-alloc-custom-harness",
        "opt_levels": opt_levels,
        "verdict": "PASS" if failed == 0 else "FAIL",
        "total": len(results),
        "passed": passed,
        "failed": failed,
        "test_names": test_names,
        "cases": [asdict(r) for r in results],
    }
    if args.json_out:
        out_path = Path(args.json_out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    for r in results:
        tag = "PASS" if r.passed else "FAIL"
        print(f"[{tag}] {r.case_id} ({r.target} {r.opt_level}): {r.detail}")
    if failed:
        print(f"core/alloc custom harness FAILED: {passed}/{len(results)} passed", file=sys.stderr)
        return 1
    print(f"core/alloc custom harness PASSED: {passed}/{len(results)} passed (24/24 tests on QEMU tc37x).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
