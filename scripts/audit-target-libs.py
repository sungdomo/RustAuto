#!/usr/bin/env python3
"""ISO 26262-8 Clause 12 target-library audit for compiler_builtins & core subset.

Verifies boundary behavior (differential host x86_64 vs. TriCore QEMU tc37x),
symbol hygiene (zero undefined symbols, zero unexpected alloc/std symbols),
and TC1.6.2 soft-float vs. TC1.8 hardware DFPU lowering.
"""

from __future__ import annotations

import argparse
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
    find_sysroot as _ra_find_sysroot,
)

if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402
from elf32_util import find_symbol, read_elf32_flags  # noqa: E402

TC162_TARGET = "tricore-tc162-unknown-none-eabi"
TC18_TARGET = "tricore-tc18-unknown-none-eabi"
TC18_EFLAGS = 0x80000
SOFT_F64_ARITH_SYMS = ("__adddf3", "__muldf3", "__divdf3")
FORBIDDEN_PREFIXES = ("_RNvNtCs", "alloc::", "std::", "_ZN5alloc", "_ZN3std")


def _load_qemu_runner():
    path = ROOT_DIR / "scripts" / "c-differential-qemu.py"
    spec = importlib.util.spec_from_file_location("c_differential_qemu_c12", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Failed to load {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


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


def _find_tool(name: str, candidates: list[Path]) -> Path:
    for c in candidates:
        if c.is_file() and os.access(c, os.X_OK):
            return c
    found = shutil.which(name)
    if found:
        return Path(found)
    raise RuntimeError(f"Could not locate {name}")


def _find_sysroot(target: str) -> Path:
    return _ra_find_sysroot(ROOT_DIR, target)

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


def run_audit(json_out: Path, md_out: Path) -> tuple[int, dict]:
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
    rustc = _find_tool(
        "rustc",
        [
            ROOT_DIR / "build" / "toolchain" / "bin" / "rustc",
            ROOT_DIR
            / "upstream"
            / "rust"
            / "build"
            / "x86_64-unknown-linux-gnu"
            / "stage1"
            / "bin"
            / "rustc",
        ],
    )
    host_rustc = os.environ.get("RUSTC") or shutil.which("rustc") or str(Path.home() / ".cargo/bin/rustc")
    llvm_nm = _find_tool(
        "llvm-nm",
        [
            ROOT_DIR / "build" / "toolchain" / "bin" / "llvm-nm",
            ROOT_DIR / "build" / "llvm-rustc" / "bin" / "llvm-nm",
        ],
    )
    dwarfdump = cli_util.resolve_dwarfdump()
    qemu = _load_qemu_runner()

    tc162_sys = _find_sysroot(TC162_TARGET)
    tc18_sys = _find_sysroot(TC18_TARGET)
    src = ROOT_DIR / "tests" / "validation" / "val_compiler_builtins.rs"
    tc3_ld = ROOT_DIR / "bsp" / "tricore-tc3xx" / "qemu-testboard.x"
    tc4_ld = ROOT_DIR / "bsp" / "tricore-tc4xx" / "ram-hil.x"
    tc3_start = ROOT_DIR / "build" / "bsp" / "tricore_start_qemu.o"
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

        for opt in ("0", "2", "z"):
            work = tmp / f"tc162_O{opt}"
            work.mkdir()
            elf = work / f"val_cb_tc162_O{opt}.elf"
            comp = _run_cmd(
                [
                    str(rustc),
                    "--target",
                    TC162_TARGET,
                    "--edition=2024",
                    "-g",
                    "-C",
                    "panic=abort",
                    "-C",
                    f"opt-level={opt}",
                    "--extern",
                    f"core={tc162_sys / 'libcore.rlib'}",
                    "--extern",
                    f"compiler_builtins={tc162_sys / 'libcompiler_builtins.rlib'}",
                    "-C",
                    f"link-arg=-T{tc3_ld}",
                    "-C",
                    f"link-arg={tc3_start}",
                    str(src),
                    "-o",
                    str(elf),
                ],
                cwd=work,
            )
            if comp.returncode != 0:
                checks.append(
                    {
                        "id": f"C12-TC162-O{opt}",
                        "target": TC162_TARGET,
                        "opt_level": opt,
                        "status": "FAIL",
                        "detail": f"compile failed: {comp.stderr.strip()[:160]}",
                        "symbols": {},
                    }
                )
                continue
            nm_out = _run_cmd([str(llvm_nm), str(elf)]).stdout
            sym_info = _classify_linked_symbols(nm_out)
            dw = _run_cmd([dwarfdump, "--verify", str(elf)])
            halt_pc = find_symbol(str(elf), "_halt")
            got = qemu.run_qemu_tricore(str(elf), halt_pc, timeout_s=15.0)
            issues: list[str] = []
            if got != host_expected:
                issues.append(f"d2=0x{got:08x}!=0x{host_expected:08x}")
            if dw.returncode != 0:
                issues.append("dwarf_verify_fail")
            if sym_info["undefined_symbols"]:
                issues.append(f"undef={len(sym_info['undefined_symbols'])}")
            if sym_info["forbidden_symbols"]:
                issues.append(f"forbidden={sym_info['forbidden_symbols'][:3]}")
            if not sym_info["soft_f64_arith_symbols"]:
                issues.append("expected soft-f64 builtins on TC1.6.2")
            checks.append(
                {
                    "id": f"C12-TC162-O{opt}",
                    "target": TC162_TARGET,
                    "opt_level": opt,
                    "status": "PASS" if not issues else "FAIL",
                    "detail": (
                        f"d2=0x{got:08x}, soft_f64={sym_info['soft_f64_arith_symbols']}"
                        if not issues
                        else "; ".join(issues)
                    ),
                    "symbols": sym_info,
                }
            )

        for opt in ("2", "z"):
            work = tmp / f"tc18_O{opt}"
            work.mkdir()
            elf = work / f"val_cb_tc18_O{opt}.elf"
            comp = _run_cmd(
                [
                    str(rustc),
                    "--target",
                    TC18_TARGET,
                    "--edition=2024",
                    "-g",
                    "-C",
                    "panic=abort",
                    "-C",
                    f"opt-level={opt}",
                    "--extern",
                    f"core={tc18_sys / 'libcore.rlib'}",
                    "--extern",
                    f"compiler_builtins={tc18_sys / 'libcompiler_builtins.rlib'}",
                    "-C",
                    f"link-arg=-T{tc4_ld}",
                    "-C",
                    f"link-arg={tc4_start}",
                    str(src),
                    "-o",
                    str(elf),
                ],
                cwd=work,
            )
            if comp.returncode != 0:
                checks.append(
                    {
                        "id": f"C12-TC18-O{opt}",
                        "target": TC18_TARGET,
                        "opt_level": opt,
                        "status": "FAIL",
                        "detail": f"compile failed: {comp.stderr.strip()[:160]}",
                        "symbols": {},
                    }
                )
                continue
            nm_out = _run_cmd([str(llvm_nm), str(elf)]).stdout
            sym_info = _classify_linked_symbols(nm_out)
            eflags = read_elf32_flags(str(elf))
            dw = _run_cmd([dwarfdump, "--verify", str(elf)])
            issues = []
            if eflags != TC18_EFLAGS:
                issues.append(f"e_flags=0x{eflags:x}!=0x{TC18_EFLAGS:x}")
            if dw.returncode != 0:
                issues.append("dwarf_verify_fail")
            if sym_info["undefined_symbols"]:
                issues.append(f"undef={len(sym_info['undefined_symbols'])}")
            if sym_info["forbidden_symbols"]:
                issues.append(f"forbidden={sym_info['forbidden_symbols'][:3]}")
            if sym_info["soft_f64_arith_symbols"]:
                issues.append(f"unexpected_soft_f64={sym_info['soft_f64_arith_symbols']}")
            checks.append(
                {
                    "id": f"C12-TC18-O{opt}",
                    "target": TC18_TARGET,
                    "opt_level": opt,
                    "status": "PASS" if not issues else "FAIL",
                    "detail": (
                        f"e_flags=0x{eflags:x}, hw_dfpu=true, DWARF verified"
                        if not issues
                        else "; ".join(issues)
                    ),
                    "symbols": sym_info,
                }
            )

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
    parser = argparse.ArgumentParser(description=__doc__)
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
        "--self-test",
        action="store_true",
        help="Run offline symbol-classifier and renderer self-tests.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.self_test:
        return _run_self_test()
    rc, report = run_audit(args.json.resolve(), args.md.resolve())
    for chk in report["checks"]:
        print(f"[clause12] {chk['status']} {chk['id']} ({chk['target']} -O{chk['opt_level']}): {chk['detail']}")
    print(f"[clause12] Verdict: {report['verdict']} -> {args.json}")
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
