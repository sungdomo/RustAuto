#!/usr/bin/env python3
"""ISO 26262-8 Clause 12 target-library audit for compiler_builtins & core subset.

Verifies boundary behavior (differential host x86_64 vs. TriCore QEMU tc37x),
symbol hygiene (zero undefined symbols, zero unexpected alloc/std symbols),
and TC1.6.2 soft-float vs. TC1.8 hardware DFPU lowering.
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

SCRIPT_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPT_DIR.parent

if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402
from elf32_util import find_symbol, read_elf32_flags  # noqa: E402
from qemu_util import run_qemu_tricore  # noqa: E402

TC162_TARGET = "tricore-tc162-unknown-none-eabi"
TC18_TARGET = "tricore-tc18-unknown-none-eabi"
TC18_EFLAGS = 0x80000
SOFT_F64_ARITH_SYMS = ("__adddf3", "__muldf3", "__divdf3")
FORBIDDEN_PREFIXES = ("_RNvNtCs", "alloc::", "std::", "_ZN5alloc", "_ZN3std")


@dataclass(frozen=True)
class _TargetAuditSpec:
    work_prefix: str
    id_tag: str
    target: str
    sysroot: Path
    ld_script: Path
    start_obj: Path
    opt_levels: tuple[str, ...]
    require_soft_f64: bool
    expected_eflags: int | None = None


def _parse_nm_symbols(nm_output: str) -> dict[str, list[str]]:
    defined: list[str] = []
    undefined: list[str] = []
    for line in nm_output.splitlines():
        parts = line.strip().split()
        if len(parts) == 2 and parts[0] == "U":
            undefined.append(parts[1])
        elif len(parts) >= 3:
            sym_type, sym_name = parts[1], parts[2]
            if sym_type == "U":
                undefined.append(sym_name)
            else:
                defined.append(sym_name)
    return {
        "defined": sorted(set(defined)),
        "undefined": sorted(set(undefined)),
    }


def _classify_linked_symbols(nm_output: str) -> dict:
    parsed = _parse_nm_symbols(nm_output)
    defined = parsed["defined"]
    undefined = parsed["undefined"]
    builtin_syms = sorted(
        s
        for s in defined
        if s.startswith("__")
        or s in ("memcpy", "memmove", "memset", "memcmp", "bcmp")
    )
    soft_f64 = sorted(s for s in builtin_syms if s in SOFT_F64_ARITH_SYMS)
    forbidden = sorted(
        s for s in defined if any(tok in s for tok in ("alloc::", "std::", "_ZN5alloc", "_ZN3std"))
    )
    return {
        "defined_count": len(defined),
        "undefined_symbols": undefined,
        "reachable_builtins": builtin_syms,
        "soft_f64_arith_symbols": soft_f64,
        "forbidden_symbols": forbidden,
    }


def _render_markdown(report: dict) -> str:
    lines = [
        "# ISO 26262-8 Clause 12 Target-Library Audit Report",
        "",
        f"- **Schema Version**: `{report['schema_version']}`",
        f"- **Standard**: {report['standard']}",
        f"- **Verdict**: **{report['verdict']}**",
        f"- **Host Oracle Digest**: `{report['host_oracle']}`",
        "",
        "## Linked Target Checks",
        "",
        "| Check ID | Target | Opt | Defined Syms | Undefined | Soft-f64 Arith | Status | Detail |",
        "| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :--- |",
    ]
    for chk in report["checks"]:
        sym_info = chk.get("symbols") or {}
        lines.append(
            f"| `{chk['id']}` | `{chk['target']}` | `-O{chk['opt_level']}` "
            f"| {sym_info.get('defined_count', '-')} "
            f"| {len(sym_info.get('undefined_symbols', []))} "
            f"| {len(sym_info.get('soft_f64_arith_symbols', []))} "
            f"| **{chk['status']}** | `{chk['detail']}` |"
        )
    lines.extend(["", "## `libcompiler_builtins.rlib` Inventory", ""])
    for tgt, count in sorted(report["rlib_builtin_counts"].items()):
        lines.append(f"- `{tgt}`: **{count}** defined symbol(s)")
    lines.append("")
    return "\n".join(lines)


def _run_cmd(cmd: list[str], *, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, cwd=cwd, text=True, capture_output=True, check=False)


def _run_self_test() -> int:
    sample_ok = (
        "00000000 T rust_main\n"
        "00000100 T __adddf3\n"
        "00000200 T __udivdi3\n"
        "00000300 T memcpy\n"
    )
    info = _classify_linked_symbols(sample_ok)
    if info["undefined_symbols"] or info["forbidden_symbols"]:
        print("[clause12-selftest] FAIL: unexpected undef/forbidden", file=sys.stderr)
        return 1
    if info["soft_f64_arith_symbols"] != ["__adddf3"]:
        print("[clause12-selftest] FAIL: soft-f64 classification mismatch", file=sys.stderr)
        return 1

    sample_bad = "         U missing_sym\n00000010 T _ZN5alloc3vec3Vec\n"
    bad_info = _classify_linked_symbols(sample_bad)
    if bad_info["undefined_symbols"] != ["missing_sym"]:
        print("[clause12-selftest] FAIL: failed to detect undefined symbol", file=sys.stderr)
        return 1
    if not bad_info["forbidden_symbols"]:
        print("[clause12-selftest] FAIL: failed to detect forbidden alloc symbol", file=sys.stderr)
        return 1

    dummy_report = {
        "schema_version": "1.0",
        "standard": "ISO 26262-8:2018 Clause 12",
        "verdict": "PASS",
        "host_oracle": "0x12345678",
        "rlib_builtin_counts": {TC162_TARGET: 100, TC18_TARGET: 90},
        "checks": [
            {
                "id": "C12-TEST",
                "target": TC162_TARGET,
                "opt_level": "2",
                "status": "PASS",
                "detail": "ok",
                "symbols": info,
            }
        ],
    }
    md = _render_markdown(dummy_report)
    if "Clause 12 Target-Library Audit Report" not in md or "C12-TEST" not in md:
        print("[clause12-selftest] FAIL: markdown rendering missing expected text", file=sys.stderr)
        return 1

    print("[clause12-selftest] PASS (nm classifier, undef/alloc reject, markdown renderer)")
    return 0


def run_audit(
    json_out: Path,
    md_out: Path,
    *,
    prefix: Path | None = None,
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
    if strict:
        rustc = cli_util.find_rustc(ROOT_DIR, effective_prefix, strict_prefix=True)
    else:
        rustc = cli_util.find_binary(
            "rustc",
            candidates=[
                ROOT_DIR / "build" / "toolchain" / "bin" / "rustc",
                ROOT_DIR / "build" / "rustc-tricore" / "x86_64-unknown-linux-gnu" / "stage1" / "bin" / "rustc",
            ],
        )
    host_rustc = os.environ.get("RUSTC") or cli_util.find_host_rustc(
        purpose="for Clause 12 differential oracle"
    )
    nm_candidates: list[Path] = []
    if effective_prefix is not None:
        nm_candidates.append(effective_prefix / "bin" / "llvm-nm")
    else:
        nm_candidates.extend(
            [
                ROOT_DIR / "build" / "toolchain" / "bin" / "llvm-nm",
                ROOT_DIR / "build" / "llvm-rustc" / "bin" / "llvm-nm",
            ]
        )
    llvm_nm = cli_util.find_binary("llvm-nm", candidates=nm_candidates)
    dwarfdump = cli_util.resolve_dwarfdump()

    tc162_sys = cli_util.find_sysroot(ROOT_DIR, TC162_TARGET, effective_prefix, strict_prefix=strict)
    tc18_sys = cli_util.find_sysroot(ROOT_DIR, TC18_TARGET, effective_prefix, strict_prefix=strict)
    bsp_dir = cli_util.find_bsp_dir(ROOT_DIR, effective_prefix)
    src = cli_util.find_validation_file(ROOT_DIR, "val_compiler_builtins.rs", effective_prefix)
    tc3_ld = bsp_dir / "tricore-tc3xx" / "qemu-testboard.x"
    if effective_prefix is not None and (tc18_sys / "start.o").is_file():
        tc4_ld = (
            tc18_sys / "default.ld"
            if (tc18_sys / "default.ld").is_file()
            else bsp_dir / "tricore-tc4xx" / "memory.x"
        )
    else:
        tc4_ld = bsp_dir / "tricore-tc4xx" / "ram-hil.x"
    tc3_start = cli_util.find_start_object(
        ROOT_DIR, tc162_sys, "tricore_start_qemu.o", effective_prefix
    )
    tc4_start = cli_util.find_start_object(
        ROOT_DIR, tc18_sys, "tricore_tc4xx_start_ram.o", effective_prefix
    )
    if strict:
        for label, p in (
            ("TC1.6.2 linker script", tc3_ld),
            ("TC1.8 linker script", tc4_ld),
            ("TC1.6.2 startup object", tc3_start),
            ("TC1.8 startup object", tc4_start),
        ):
            if p is None or not p.is_file():
                raise RuntimeError(f"Missing required {label}: {p}")
    else:
        if tc3_start is None:
            tc3_start = ROOT_DIR / "build" / "bsp" / "tricore_start_qemu.o"
        if tc4_start is None:
            tc4_start = ROOT_DIR / "build" / "bsp" / "tricore_tc4xx_start_ram.o"

    rlib_counts: dict[str, int] = {}
    for tgt, sysroot in ((TC162_TARGET, tc162_sys), (TC18_TARGET, tc18_sys)):
        nm_rlib = _run_cmd([str(llvm_nm), "--defined-only", str(sysroot / "libcompiler_builtins.rlib")])
        parsed = _parse_nm_symbols(nm_rlib.stdout)
        rlib_counts[tgt] = len(parsed["defined"])

    checks: list[dict] = []
    with tempfile.TemporaryDirectory(prefix="rustauto-clause12-") as td:
        tmp = Path(td)
        host_bin = tmp / "val_cb_host"
        hc = _run_cmd([host_rustc, "--edition=2024", "-O", str(src), "-o", str(host_bin)])
        if hc.returncode != 0:
            raise RuntimeError(f"Host compiler_builtins oracle failed:\n{hc.stderr}")
        host_expected = int(_run_cmd([str(host_bin)]).stdout.strip(), 10)

        def run_target_check(spec: _TargetAuditSpec, opt: str) -> dict:
            check_id = f"C12-{spec.id_tag}-O{opt}"
            work = tmp / f"{spec.work_prefix}_O{opt}"
            work.mkdir()
            elf = work / f"val_cb_{spec.work_prefix}_O{opt}.elf"
            comp = _run_cmd(
                [
                    str(rustc),
                    "--target",
                    spec.target,
                    "--edition=2024",
                    "-g",
                    "-C",
                    "panic=abort",
                    "-C",
                    f"opt-level={opt}",
                    "--extern",
                    f"core={spec.sysroot / 'libcore.rlib'}",
                    "--extern",
                    f"compiler_builtins={spec.sysroot / 'libcompiler_builtins.rlib'}",
                    "-C",
                    f"link-arg=-T{spec.ld_script}",
                    "-C",
                    f"link-arg={spec.start_obj}",
                    str(src),
                    "-o",
                    str(elf),
                ],
                cwd=work,
            )
            if comp.returncode != 0:
                return {
                    "id": check_id,
                    "target": spec.target,
                    "opt_level": opt,
                    "status": "FAIL",
                    "detail": f"compile failed: {comp.stderr.strip()[:160]}",
                    "symbols": {},
                }
            nm_out = _run_cmd([str(llvm_nm), str(elf)]).stdout
            sym_info = _classify_linked_symbols(nm_out)
            issues: list[str] = []
            if spec.expected_eflags is None:
                dw = _run_cmd([dwarfdump, "--verify", str(elf)])
                halt_pc = find_symbol(str(elf), "_halt")
                got = run_qemu_tricore(str(elf), halt_pc, timeout_s=15.0)
                if got != host_expected:
                    issues.append(f"d2=0x{got:08x}!=0x{host_expected:08x}")
                pass_detail = f"d2=0x{got:08x}, soft_f64={sym_info['soft_f64_arith_symbols']}"
            else:
                eflags = read_elf32_flags(str(elf))
                dw = _run_cmd([dwarfdump, "--verify", str(elf)])
                if eflags != spec.expected_eflags:
                    issues.append(f"e_flags=0x{eflags:x}!=0x{spec.expected_eflags:x}")
                pass_detail = f"e_flags=0x{eflags:x}, hw_dfpu=true, DWARF verified"
            if dw.returncode != 0:
                issues.append("dwarf_verify_fail")
            if sym_info["undefined_symbols"]:
                issues.append(f"undef={len(sym_info['undefined_symbols'])}")
            if sym_info["forbidden_symbols"]:
                issues.append(f"forbidden={sym_info['forbidden_symbols'][:3]}")
            if spec.require_soft_f64 and not sym_info["soft_f64_arith_symbols"]:
                issues.append("expected soft-f64 builtins on TC1.6.2")
            elif not spec.require_soft_f64 and sym_info["soft_f64_arith_symbols"]:
                issues.append(f"unexpected_soft_f64={sym_info['soft_f64_arith_symbols']}")
            return {
                "id": check_id,
                "target": spec.target,
                "opt_level": opt,
                "status": "PASS" if not issues else "FAIL",
                "detail": pass_detail if not issues else "; ".join(issues),
                "symbols": sym_info,
            }

        target_specs = (
            _TargetAuditSpec(
                work_prefix="tc162",
                id_tag="TC162",
                target=TC162_TARGET,
                sysroot=tc162_sys,
                ld_script=tc3_ld,
                start_obj=tc3_start,
                opt_levels=("0", "2", "z"),
                require_soft_f64=True,
            ),
            _TargetAuditSpec(
                work_prefix="tc18",
                id_tag="TC18",
                target=TC18_TARGET,
                sysroot=tc18_sys,
                ld_script=tc4_ld,
                start_obj=tc4_start,
                opt_levels=("2", "z"),
                require_soft_f64=False,
                expected_eflags=TC18_EFLAGS,
            ),
        )
        work_items = [(spec, opt) for spec in target_specs for opt in spec.opt_levels]

        if worker_jobs == 1 or len(work_items) <= 1:
            for spec, opt in work_items:
                checks.append(run_target_check(spec, opt))
        else:
            with ThreadPoolExecutor(max_workers=min(worker_jobs, len(work_items))) as pool:
                futs = [pool.submit(run_target_check, spec, opt) for spec, opt in work_items]
                for fut in futs:
                    checks.append(fut.result())

    verdict = "PASS" if all(c["status"] == "PASS" for c in checks) else "FAIL"
    report = {
        "schema_version": "1.0",
        "standard": "ISO 26262-8:2018 Clause 12",
        "verdict": verdict,
        "host_oracle": f"0x{host_expected:08x}",
        "rlib_builtin_counts": rlib_counts,
        "checks": checks,
    }
    json_out.parent.mkdir(parents=True, exist_ok=True)
    md_out.parent.mkdir(parents=True, exist_ok=True)
    json_out.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    md_out.write_text(_render_markdown(report), encoding="utf-8")
    return (0 if verdict == "PASS" else 1), report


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
        default=ROOT_DIR / "build" / "clause12" / "clause12_audit.json",
        help="Output JSON report path.",
    )
    parser.add_argument(
        "--md",
        type=Path,
        default=ROOT_DIR / "build" / "clause12" / "clause12_audit.md",
        help="Output Markdown summary path.",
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
        help="Run offline symbol-classifier and renderer self-tests.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.self_test:
        return _run_self_test()
    prefix = args.prefix.resolve() if args.prefix else None
    rc, report = run_audit(
        args.json.resolve(),
        args.md.resolve(),
        prefix=prefix,
        jobs=args.jobs,
    )
    for chk in report["checks"]:
        print(f"[clause12] {chk['status']} {chk['id']} ({chk['target']} -O{chk['opt_level']}): {chk['detail']}")
    print(f"[clause12] Verdict: {report['verdict']} -> {args.json}")
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
