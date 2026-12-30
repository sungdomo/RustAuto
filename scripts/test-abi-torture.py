#!/usr/bin/env python3
"""Differential bidirectional ABI & C-interop torture suite (Rust <-> C).

Compiles `tests/clang/abi_torture_c.c` and `tests/clang/abi_torture_rust.rs`:
  1. Host x86_64 oracle (HOST_CC -O2 + host rustc -O) -> 32-bit FNV-1a checksum.
  2. TriCore tc37x QEMU across matched opt levels (0,2,z) AND cross-opt pairs
     (C=-O0/Rust=-O2, C=-O2/Rust=-Oz) + llvm-dwarfdump --verify.
  3. ELF32 + DWARF verification on TriCore TC1.8 (`e_flags == 0x80000`),
     RH850 G4MH EABI (`e_flags == 0x301501`), and RH850 G4MH CC-RH
     (`e_flags == 0x301501`, `--defsym=rust_main=_rust_main`).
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
    find_sysroot as _ra_find_sysroot,
    verify_dwarf as _ra_verify_dwarf,
)

if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402
from elf32_util import find_symbol, read_elf32_flags  # noqa: E402

TC162_TARGET = "tricore-tc162-unknown-none-eabi"
TC18_TARGET = "tricore-tc18-unknown-none-eabi"
RH850_TARGET = "rh850-g4mh-unknown-none-eabi"
RH850_CCRH_TARGET = "rh850-g4mh-unknown-none-ccrh"

TC18_EFLAGS = 0x80000
RH850_EFLAGS = 0x301501


@dataclass
class CaseResult:
    case_id: str
    target: str
    c_opt: str
    rust_opt: str
    passed: bool
    detail: str


def build_opt_matrix(opt_levels: list[str]) -> list[tuple[str, str]]:
    """Build matched opt-level pairs plus asymmetric cross-opt pairs."""
    pairs = [(o, o) for o in opt_levels]
    for extra in (("0", "2"), ("2", "z")):
        if extra not in pairs:
            pairs.append(extra)
    return pairs


def _load_cdiff():
    path = ROOT_DIR / "scripts" / "c-differential-qemu.py"
    spec = importlib.util.spec_from_file_location("c_differential_qemu_abi", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Failed to load {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _find_bin(name: str, env_key: str | None = None) -> Path:
    if env_key and os.environ.get(env_key):
        p = Path(os.environ[env_key])
        if p.is_file():
            return p
    for base in (
        ROOT_DIR / "build" / "toolchain" / "bin",
        ROOT_DIR / "build" / "llvm-rustc" / "bin",
    ):
        cand = base / name
        if cand.is_file() and os.access(cand, os.X_OK):
            return cand
    found = shutil.which(name)
    if found:
        return Path(found)
    raise RuntimeError(f"Could not locate {name}")


def _find_host_tool(env_key: str, fallbacks: tuple[str, ...]) -> str:
    env_val = os.environ.get(env_key)
    if env_val and shutil.which(env_val):
        return env_val
    for name in fallbacks:
        found = shutil.which(name)
        if found:
            return found
    alt = Path.home() / ".cargo" / "bin" / fallbacks[0]
    if alt.is_file():
        return str(alt)
    raise RuntimeError(f"Could not locate host tool ({', '.join(fallbacks)})")


def _find_sysroot(target: str) -> Path:
    return _ra_find_sysroot(ROOT_DIR, target)

def _verify_dwarf(dwarfdump: str, elf_path: Path) -> str | None:
    return _ra_verify_dwarf(dwarfdump, elf_path)

def _run_self_test() -> int:
    assert build_opt_matrix(["0", "2", "z"]) == [
        ("0", "0"),
        ("2", "2"),
        ("z", "z"),
        ("0", "2"),
        ("2", "z"),
    ]
    assert build_opt_matrix(["2"]) == [("2", "2"), ("0", "2"), ("2", "z")]
    print("[abi-torture-selftest] PASS")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Differential bidirectional ABI & C-interop torture suite"
    )
    parser.add_argument("--opt-levels", default="0,2,z")
    parser.add_argument("--json", dest="json_out", default=None)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)

    if args.self_test:
        return _run_self_test()

    opt_levels = [o.strip() for o in args.opt_levels.split(",") if o.strip()]
    if not opt_levels:
        print("ERROR: --opt-levels must be non-empty", file=sys.stderr)
        return 2

    rustc_target = _find_bin("rustc")
    clang_target = _find_bin("clang", "CLANG_CC")
    host_cc = _find_host_tool("HOST_CC", ("clang", "cc", "gcc"))
    host_rustc = _find_host_tool("RUSTC", ("rustc",))
    dwarfdump = cli_util.resolve_dwarfdump()
    cli_util.require_tools(
        [
            cli_util.ToolSpec("rustc", str(rustc_target), "Run 'make install-toolchain' first."),
            cli_util.ToolSpec("clang", str(clang_target), "Run 'make install-toolchain' first."),
            cli_util.ToolSpec("host-cc", host_cc, "Install a host C compiler."),
            cli_util.ToolSpec("host-rustc", host_rustc, "Install host rustc."),
            cli_util.ToolSpec("qemu-system-tricore", "qemu-system-tricore", "Install qemu-system-misc."),
            cli_util.ToolSpec("llvm-dwarfdump", dwarfdump, "Install llvm-dwarfdump-22."),
        ],
        root=ROOT_DIR,
    )

    c_src = ROOT_DIR / "tests" / "clang" / "abi_torture_c.c"
    rs_src = ROOT_DIR / "tests" / "clang" / "abi_torture_rust.rs"
    tc_start = ROOT_DIR / "build" / "bsp" / "tricore_start_qemu.o"
    tc18_start = ROOT_DIR / "build" / "bsp" / "tricore_tc4xx_start_ram.o"
    rh_start = ROOT_DIR / "build" / "bsp" / "rh850_start.o"
    for p in (c_src, rs_src, tc_start, tc18_start, rh_start):
        if not p.is_file():
            print(f"ERROR: missing required file {p}", file=sys.stderr)
            return 2

    sysroots = {
        TC162_TARGET: _find_sysroot(TC162_TARGET),
        TC18_TARGET: _find_sysroot(TC18_TARGET),
        RH850_TARGET: _find_sysroot(RH850_TARGET),
        RH850_CCRH_TARGET: _find_sysroot(RH850_CCRH_TARGET),
    }
    cdiff = _load_cdiff()
    results: list[CaseResult] = []
    opt_matrix = build_opt_matrix(opt_levels)

    with tempfile.TemporaryDirectory(prefix="rustauto-abi-torture-") as td:
        work = Path(td)

        # 1. Host oracle.
        host_c_obj = work / "abi_host.o"
        host_bin = work / "abi_host_bin"
        hc = subprocess.run(
            [host_cc, "-std=c11", "-O2", "-Wall", "-Werror", "-c", str(c_src), "-o", str(host_c_obj)],
            cwd=work,
            text=True,
            capture_output=True,
            check=False,
        )
        if hc.returncode != 0:
            results.append(CaseResult("host-oracle-c", "host-x86_64", "O2", "O2", False, hc.stderr.strip()[:400]))
            expected = 0
        else:
            hr = subprocess.run(
                [
                    host_rustc,
                    "--edition=2024",
                    "-O",
                    "-C",
                    f"link-arg={host_c_obj}",
                    str(rs_src),
                    "-o",
                    str(host_bin),
                ],
                cwd=work,
                text=True,
                capture_output=True,
                check=False,
            )
            if hr.returncode != 0:
                results.append(
                    CaseResult("host-oracle-rs", "host-x86_64", "O2", "O2", False, hr.stderr.strip()[:400])
                )
                expected = 0
            else:
                run = subprocess.run([str(host_bin)], text=True, capture_output=True, check=False, timeout=10)
                if run.returncode != 0:
                    results.append(
                        CaseResult(
                            "host-oracle",
                            "host-x86_64",
                            "O2",
                            "O2",
                            False,
                            f"rc={run.returncode} stderr={run.stderr.strip()[:300]}",
                        )
                    )
                    expected = 0
                else:
                    expected = int(run.stdout.strip(), 16)
                    results.append(
                        CaseResult("host-oracle", "host-x86_64", "O2", "O2", True, f"hash=0x{expected:08x}")
                    )

        def build_pair(
            case_id: str,
            c_triple: str,
            cpu: str,
            r_target: str,
            c_opt: str,
            r_opt: str,
            lds: Path,
            start: Path,
            extra_c: list[str] | None = None,
            extra_rs: list[str] | None = None,
        ) -> Path | None:
            sub = work / case_id
            sub.mkdir(parents=True, exist_ok=True)
            c_obj = sub / "abi_c.o"
            elf = sub / f"{case_id}.elf"
            c_cmd = [
                str(clang_target),
                f"--target={c_triple}",
                f"-mcpu={cpu}",
                "-std=c11",
                "-ffreestanding",
                "-fno-builtin",
                f"-O{c_opt}",
                "-g",
                "-Wall",
                "-Werror",
                *(extra_c or []),
                "-c",
                str(c_src),
                "-o",
                str(c_obj),
            ]
            cp = subprocess.run(c_cmd, cwd=sub, text=True, capture_output=True, check=False)
            if cp.returncode != 0:
                results.append(
                    CaseResult(case_id, r_target, f"O{c_opt}", f"O{r_opt}", False, cp.stderr.strip()[:500])
                )
                return None
            sr = sysroots[r_target]
            r_cmd = [
                str(rustc_target),
                "--target",
                r_target,
                "--edition=2024",
                "-g",
                "-C",
                f"opt-level={r_opt}",
                "-L",
                str(sr),
                "--extern",
                f"core={sr / 'libcore.rlib'}",
                "--extern",
                f"compiler_builtins={sr / 'libcompiler_builtins.rlib'}",
                "-C",
                f"link-arg=-T{lds}",
                "-C",
                f"link-arg={start}",
                "-C",
                f"link-arg={c_obj}",
                *(extra_rs or []),
                str(rs_src),
                "-o",
                str(elf),
            ]
            rp = subprocess.run(r_cmd, cwd=sub, text=True, capture_output=True, check=False)
            if rp.returncode != 0:
                results.append(
                    CaseResult(case_id, r_target, f"O{c_opt}", f"O{r_opt}", False, rp.stderr.strip()[:500])
                )
                return None
            return elf

        # 2. TriCore tc37x QEMU across matched and cross-opt pairs.
        tc162_lds = ROOT_DIR / "bsp" / "tricore-tc3xx" / "qemu-testboard.x"
        for c_opt, r_opt in opt_matrix:
            cid = f"tc162-cO{c_opt}-rO{r_opt}"
            elf = build_pair(
                cid, "tricore-unknown-none-eabi", "tc37x", TC162_TARGET, c_opt, r_opt, tc162_lds, tc_start
            )
            if elf is None:
                continue
            derr = _verify_dwarf(dwarfdump, elf)
            if derr:
                results.append(CaseResult(cid, TC162_TARGET, f"O{c_opt}", f"O{r_opt}", False, derr))
                continue
            halt_pc = find_symbol(str(elf), "_halt")
            got = cdiff.run_qemu_tricore(str(elf), halt_pc)
            ok = got == expected and expected != 0
            detail = (
                f"d2=0x{got:08x} == host=0x{expected:08x}"
                if ok
                else f"d2=0x{got:08x} != host=0x{expected:08x}"
            )
            results.append(CaseResult(cid, TC162_TARGET, f"O{c_opt}", f"O{r_opt}", ok, detail))

        # 3. TC1.8, RH850 G4MH EABI, and RH850 G4MH CC-RH ELF32 + DWARF checks.
        elf_checks = [
            (
                "tc18-O2-elf",
                "tricore-unknown-none-eabi",
                "tc49x",
                TC18_TARGET,
                ROOT_DIR / "bsp" / "tricore-tc4xx" / "ram-hil.x",
                tc18_start,
                TC18_EFLAGS,
                [],
                [],
            ),
            (
                "rh850-eabi-O2-elf",
                "rh850-unknown-none-eabi",
                "rh850g4mh",
                RH850_TARGET,
                ROOT_DIR / "bsp" / "rh850-u2x" / "memory.x",
                rh_start,
                RH850_EFLAGS,
                [],
                [],
            ),
            (
                "rh850-ccrh-O2-elf",
                "rh850-unknown-none-ccrh",
                "rh850g4mh",
                RH850_CCRH_TARGET,
                ROOT_DIR / "bsp" / "rh850-u2x" / "memory.x",
                rh_start,
                RH850_EFLAGS,
                ["-mabi=ccrh"],
                ["-C", "link-arg=--defsym=rust_main=_rust_main"],
            ),
        ]
        for cid, c_tri, cpu, r_tgt, lds, start, want_ef, exc, exr in elf_checks:
            elf = build_pair(cid, c_tri, cpu, r_tgt, "2", "2", lds, start, exc, exr)
            if elf is None:
                continue
            ef = read_elf32_flags(str(elf))
            derr = _verify_dwarf(dwarfdump, elf)
            ok = ef == want_ef and derr is None
            detail = f"e_flags=0x{ef:x}" + (f" {derr}" if derr else " dwarf=ok")
            if ok and r_tgt in (RH850_TARGET, RH850_CCRH_TARGET):
                qemu_rh = cdiff.find_qemu_rh850()
                if qemu_rh is not None:
                    halt_pc = find_symbol(str(elf), "_halt")
                    got_rh = cdiff.run_qemu_rh850(str(elf), halt_pc, qemu_bin=qemu_rh)
                    ok = got_rh == expected and expected != 0
                    detail += (
                        f" r10=0x{got_rh:08x} == host=0x{expected:08x}"
                        if ok
                        else f" r10=0x{got_rh:08x} != host=0x{expected:08x}"
                    )
            results.append(CaseResult(cid, r_tgt, "O2", "O2", ok, detail))

    passed = sum(1 for r in results if r.passed)
    failed = len(results) - passed
    report = {
        "schema_version": "1.0",
        "suite": "abi-c-interop-torture",
        "opt_matrix": [{"c_opt": c, "rust_opt": r} for c, r in opt_matrix],
        "verdict": "PASS" if failed == 0 else "FAIL",
        "total": len(results),
        "passed": passed,
        "failed": failed,
        "cases": [asdict(r) for r in results],
    }
    if args.json_out:
        out_path = Path(args.json_out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    for r in results:
        tag = "PASS" if r.passed else "FAIL"
        print(f"[{tag}] {r.case_id} ({r.target} C={r.c_opt}/Rust={r.rust_opt}): {r.detail}")
    if failed:
        print(f"ABI torture suite FAILED: {passed}/{len(results)} passed", file=sys.stderr)
        return 1
    print(f"ABI torture suite PASSED: {passed}/{len(results)} passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
