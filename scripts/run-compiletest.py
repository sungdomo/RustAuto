#!/usr/bin/env python3
"""RustAuto rustc compiletest runner (UI, LLVM IR/ASM FileCheck, QEMU run-pass).

Supports standard directive headers in `.rs` files under `tests/compiletest/`:
  //@ mode: check-pass | check-fail | build-pass | build-fail |
            codegen-llvm | assembly-llvm | run-pass
  //@ targets: <comma-separated target triples>
  //@ compile-flags: <shlex flags> (repeatable)
  //@ check-prefix: <PREFIX> (default: CHECK)
  //@ expected-d2: <int or 0xHEX> (required for run-pass)
  //~ ERROR <substring> (one or more required for check-fail / build-fail)

Also supports `--upstream curated` (or explicit upstream test paths) to invoke
`upstream/rust/x.py test --stage 1 --keep-stage 1 --no-doc` locally.
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, dataclass, field
import importlib.util
import json
import os
from pathlib import Path
import re
import shlex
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
    find_rustc as _ra_find_rustc,
    find_sysroot as _ra_find_sysroot,
)

if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402
from elf32_util import find_symbol  # noqa: E402

DEFAULT_SUITE_ROOT = ROOT_DIR / "tests" / "compiletest"
DEFAULT_TARGET = "tricore-tc18-unknown-none-eabi"
VALID_MODES = frozenset(
    {
        "check-pass",
        "check-fail",
        "build-pass",
        "build-fail",
        "codegen-llvm",
        "assembly-llvm",
        "run-pass",
    }
)
DIRECTIVE_RE = re.compile(r"^//@\s*([a-z0-9-]+)\s*:\s*(.*)$")
EXPECT_ERR_RE = re.compile(r"//~\s*ERROR\s+(.*)$")

CURATED_UPSTREAM_TESTS: tuple[str, ...] = (
    "tests/ui/consts/const-eval/const_panic.rs",
    "tests/ui/borrowck/borrowck-move-moved-value-into-closure.rs",
    "tests/ui/never_type/exhaustive_patterns.rs",
)


@dataclass
class TestSpec:
    path: Path
    suite: str
    mode: str
    targets: list[str]
    compile_flags: list[str] = field(default_factory=list)
    check_prefix: str = "CHECK"
    expected_d2: int | None = None
    expected_errors: list[str] = field(default_factory=list)


@dataclass
class CaseResult:
    test: str
    suite: str
    mode: str
    target: str
    passed: bool
    detail: str


def parse_test_file(path: Path, suite_root: Path = DEFAULT_SUITE_ROOT) -> TestSpec:
    text = path.read_text(encoding="utf-8")
    try:
        rel = path.relative_to(suite_root)
        suite = rel.parts[0] if len(rel.parts) > 1 else "root"
    except ValueError:
        suite = path.parent.name

    mode: str | None = None
    targets: list[str] = [DEFAULT_TARGET]
    compile_flags: list[str] = []
    check_prefix = "CHECK"
    expected_d2: int | None = None
    expected_errors: list[str] = []

    for line in text.splitlines():
        stripped = line.strip()
        m = DIRECTIVE_RE.match(stripped)
        if m:
            key, val = m.group(1), m.group(2).strip()
            if key == "mode":
                mode = val
            elif key == "targets":
                targets = [t.strip() for t in val.split(",") if t.strip()]
            elif key == "compile-flags":
                compile_flags.extend(shlex.split(val))
            elif key == "check-prefix":
                check_prefix = val
            elif key == "expected-d2":
                expected_d2 = int(val, 0)
            else:
                raise ValueError(f"{path}: unknown directive '//@ {key}:'")
            continue
        em = EXPECT_ERR_RE.search(line)
        if em:
            needle = em.group(1).strip()
            if needle:
                expected_errors.append(needle)

    if mode is None or mode not in VALID_MODES:
        raise ValueError(f"{path}: missing or invalid '//@ mode:' ({mode!r})")
    if not targets:
        raise ValueError(f"{path}: '//@ targets:' must list at least one target")
    if mode in ("check-fail", "build-fail") and not expected_errors:
        raise ValueError(f"{path}: mode '{mode}' requires at least one '//~ ERROR <text>'")
    if mode == "run-pass" and expected_d2 is None:
        raise ValueError(f"{path}: mode 'run-pass' requires '//@ expected-d2: <int>'")

    return TestSpec(
        path=path,
        suite=suite,
        mode=mode,
        targets=targets,
        compile_flags=compile_flags,
        check_prefix=check_prefix,
        expected_d2=expected_d2,
        expected_errors=expected_errors,
    )


def discover_tests(suite_root: Path, suite_filters: list[str]) -> list[TestSpec]:
    if not suite_root.is_dir():
        raise RuntimeError(f"Compiletest suite directory not found: {suite_root}")
    files = sorted(suite_root.rglob("*.rs"))
    specs: list[TestSpec] = []
    for f in files:
        spec = parse_test_file(f, suite_root)
        if suite_filters and spec.suite not in suite_filters:
            continue
        specs.append(spec)
    return specs


def _find_rustc(prefix: Path | None) -> Path:
    return _ra_find_rustc(ROOT_DIR, prefix)

def _find_sysroot(target: str, prefix: Path | None) -> Path:
    return _ra_find_sysroot(ROOT_DIR, target, prefix)

def _find_filecheck(prefix: Path | None) -> str:
    candidates: list[str] = []
    if prefix is not None:
        candidates.append(str(prefix / "bin" / "FileCheck"))
    candidates.append(str(ROOT_DIR / "build" / "llvm-rustc" / "bin" / "FileCheck"))
    for c in candidates:
        p = Path(c)
        if p.is_file() and os.access(p, os.X_OK):
            return c
    for name in ("FileCheck", "FileCheck-22"):
        found = shutil.which(name)
        if found:
            return found
    alt = Path("/usr/lib/llvm-22/bin/FileCheck")
    if alt.is_file() and os.access(alt, os.X_OK):
        return str(alt)
    raise RuntimeError("Could not locate FileCheck (install llvm-22-tools or build LLVM)")


def _load_qemu_runner():
    path = ROOT_DIR / "scripts" / "c-differential-qemu.py"
    spec = importlib.util.spec_from_file_location("c_differential_qemu_ct", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Failed to load {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _check_expected_errors(stderr: str, expected_errors: list[str]) -> list[str]:
    return [needle for needle in expected_errors if needle not in stderr]


def _run_filecheck(filecheck: str, test_file: Path, prefix: str, data: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [filecheck, str(test_file), f"--check-prefix={prefix}"],
        input=data,
        text=True,
        capture_output=True,
        check=False,
    )


def _run_single_case(
    spec: TestSpec,
    target: str,
    *,
    rustc: Path,
    prefix: Path | None,
    filecheck: str | None,
    dwarfdump: str,
    qemu_mod,
    start_obj: Path,
    ld_script: Path,
) -> CaseResult:
    rel_name = (
        spec.path.relative_to(ROOT_DIR).as_posix()
        if spec.path.is_relative_to(ROOT_DIR)
        else str(spec.path)
    )
    sysroot = _find_sysroot(target, prefix)
    base_cmd = [
        str(rustc),
        "--target",
        target,
        "--edition=2024",
        "-C",
        "panic=abort",
        "-L",
        str(sysroot),
        "--extern",
        f"core={sysroot / 'libcore.rlib'}",
        "--extern",
        f"compiler_builtins={sysroot / 'libcompiler_builtins.rlib'}",
    ]

    with tempfile.TemporaryDirectory(prefix="rustauto-ct-") as td:
        work = Path(td)
        mode = spec.mode

        if mode in ("check-pass", "check-fail"):
            out_meta = work / "out.rmeta"
            cmd = [
                *base_cmd,
                "--crate-type=lib",
                "--emit=metadata",
                *spec.compile_flags,
                str(spec.path),
                "-o",
                str(out_meta),
            ]
            proc = subprocess.run(cmd, cwd=work, text=True, capture_output=True, check=False)
            if mode == "check-pass":
                ok = proc.returncode == 0
                detail = "ok" if ok else (proc.stderr.strip().splitlines()[:3] or ["failed"])[0][:200]
                return CaseResult(rel_name, spec.suite, mode, target, ok, detail)
            if proc.returncode == 0:
                return CaseResult(rel_name, spec.suite, mode, target, False, "expected compile failure, got exit 0")
            missing = _check_expected_errors(proc.stderr, spec.expected_errors)
            if missing:
                return CaseResult(
                    rel_name,
                    spec.suite,
                    mode,
                    target,
                    False,
                    f"missing expected error substring(s): {missing}",
                )
            return CaseResult(rel_name, spec.suite, mode, target, True, f"matched {len(spec.expected_errors)} error(s)")

        if mode in ("build-pass", "build-fail"):
            out_obj = work / "out.o"
            cmd = [
                *base_cmd,
                "--crate-type=lib",
                "--emit=obj",
                *spec.compile_flags,
                str(spec.path),
                "-o",
                str(out_obj),
            ]
            proc = subprocess.run(cmd, cwd=work, text=True, capture_output=True, check=False)
            if mode == "build-pass":
                ok = proc.returncode == 0 and out_obj.is_file() and out_obj.stat().st_size > 0
                detail = f"obj={out_obj.stat().st_size}B" if ok else (proc.stderr.strip()[:200] or "no object emitted")
                return CaseResult(rel_name, spec.suite, mode, target, ok, detail)
            if proc.returncode == 0 or out_obj.exists():
                return CaseResult(rel_name, spec.suite, mode, target, False, "expected build failure with no .o emitted")
            missing = _check_expected_errors(proc.stderr, spec.expected_errors)
            if missing:
                return CaseResult(
                    rel_name,
                    spec.suite,
                    mode,
                    target,
                    False,
                    f"missing expected error substring(s): {missing}",
                )
            return CaseResult(rel_name, spec.suite, mode, target, True, f"matched {len(spec.expected_errors)} error(s)")

        if mode in ("codegen-llvm", "assembly-llvm"):
            assert filecheck is not None
            emit_kind = "llvm-ir" if mode == "codegen-llvm" else "asm"
            out_path = work / ("out.ll" if mode == "codegen-llvm" else "out.s")
            cmd = [
                *base_cmd,
                "--crate-type=lib",
                f"--emit={emit_kind}",
                *spec.compile_flags,
                str(spec.path),
                "-o",
                str(out_path),
            ]
            proc = subprocess.run(cmd, cwd=work, text=True, capture_output=True, check=False)
            if proc.returncode != 0 or not out_path.is_file():
                return CaseResult(
                    rel_name,
                    spec.suite,
                    mode,
                    target,
                    False,
                    f"compile failed ({proc.returncode}): {proc.stderr.strip()[:200]}",
                )
            emitted = out_path.read_text(encoding="utf-8", errors="replace")
            fc = _run_filecheck(filecheck, spec.path, spec.check_prefix, emitted)
            if fc.returncode != 0:
                snippet = (fc.stderr + "\n" + fc.stdout).strip()[:300]
                return CaseResult(rel_name, spec.suite, mode, target, False, f"FileCheck failed: {snippet}")
            return CaseResult(rel_name, spec.suite, mode, target, True, f"FileCheck {spec.check_prefix} ok")

        if mode == "run-pass":
            assert spec.expected_d2 is not None
            out_elf = work / "out.elf"
            cmd = [
                *base_cmd,
                "-g",
                *spec.compile_flags,
                "-C",
                f"link-arg=-T{ld_script}",
                "-C",
                f"link-arg={start_obj}",
                str(spec.path),
                "-o",
                str(out_elf),
            ]
            proc = subprocess.run(cmd, cwd=work, text=True, capture_output=True, check=False)
            if proc.returncode != 0 or not out_elf.is_file():
                return CaseResult(
                    rel_name,
                    spec.suite,
                    mode,
                    target,
                    False,
                    f"compile/link failed ({proc.returncode}): {proc.stderr.strip()[:200]}",
                )
            dw = subprocess.run([dwarfdump, "--verify", str(out_elf)], text=True, capture_output=True, check=False)
            if dw.returncode != 0:
                return CaseResult(rel_name, spec.suite, mode, target, False, f"DWARF verify failed: {(dw.stdout + dw.stderr).strip()[:200]}")
            halt_pc = find_symbol(str(out_elf), "_halt")
            got = qemu_mod.run_qemu_tricore(str(out_elf), halt_pc, timeout_s=15.0)
            ok = got == spec.expected_d2
            return CaseResult(
                rel_name,
                spec.suite,
                mode,
                target,
                ok,
                f"d2=0x{got:x} {'==' if ok else '!='} expected=0x{spec.expected_d2:x}",
            )

    return CaseResult(rel_name, spec.suite, spec.mode, target, False, f"unsupported mode {spec.mode}")


def run_upstream(specs: list[str]) -> int:
    rust_dir = ROOT_DIR / "upstream" / "rust"
    x_py = rust_dir / "x.py"
    if not x_py.is_file():
        print(
            "ERROR: upstream/rust/x.py not found; run 'bash scripts/sync-upstream.sh --confirm' first.",
            file=sys.stderr,
        )
        return 1

    paths: list[str] = []
    for item in specs:
        if item == "curated":
            paths.extend(CURATED_UPSTREAM_TESTS)
        else:
            paths.append(item)

    env = os.environ.copy()
    env["BOOTSTRAP_SKIP_TARGET_SANITY"] = "1"
    llvm_bin = "/usr/lib/llvm-22/bin"
    if Path(llvm_bin).is_dir():
        env["PATH"] = f"{llvm_bin}:{env.get('PATH', '')}"

    cmd = [
        sys.executable,
        str(x_py),
        "test",
        "--stage",
        "1",
        "--keep-stage",
        "1",
        "--no-doc",
        *paths,
    ]
    print(f"[compiletest-upstream] Running: {' '.join(cmd)}")
    proc = subprocess.run(cmd, cwd=rust_dir, env=env, check=False)
    return proc.returncode


def run_self_test() -> int:
    with tempfile.TemporaryDirectory(prefix="rustauto-ct-selftest-") as td:
        root = Path(td)
        ui_dir = root / "ui"
        ui_dir.mkdir()

        fail_rs = ui_dir / "fail_sample.rs"
        fail_rs.write_text(
            "//@ mode: check-fail\n"
            "//@ targets: tricore-tc18-unknown-none-eabi\n"
            "//~ ERROR mismatched types\n"
            "pub fn f() -> u32 { true }\n",
            encoding="utf-8",
        )
        spec = parse_test_file(fail_rs, root)
        if spec.mode != "check-fail" or spec.expected_errors != ["mismatched types"]:
            print("[compiletest-selftest] FAIL: directive parse mismatch", file=sys.stderr)
            return 1

        if _check_expected_errors("error[E0308]: mismatched types", spec.expected_errors):
            print("[compiletest-selftest] FAIL: error matcher missed match", file=sys.stderr)
            return 1
        if not _check_expected_errors("error[E0425]: cannot find value", spec.expected_errors):
            print("[compiletest-selftest] FAIL: error matcher accepted mismatch", file=sys.stderr)
            return 1

        fc = _find_filecheck(None)
        cg_rs = ui_dir / "cg_sample.rs"
        cg_rs.write_text("// CHECK: define i32 @foo\n", encoding="utf-8")
        if _run_filecheck(fc, cg_rs, "CHECK", "define i32 @foo() {\n}\n").returncode != 0:
            print("[compiletest-selftest] FAIL: FileCheck positive case failed", file=sys.stderr)
            return 1
        if _run_filecheck(fc, cg_rs, "CHECK", "define i32 @bar() {\n}\n").returncode == 0:
            print("[compiletest-selftest] FAIL: FileCheck negative case did not fail", file=sys.stderr)
            return 1

        # Missing expected-d2 in run-pass must fail fast.
        bad_run = ui_dir / "bad_run.rs"
        bad_run.write_text("//@ mode: run-pass\npub fn main() {}\n", encoding="utf-8")
        try:
            parse_test_file(bad_run, root)
            print("[compiletest-selftest] FAIL: run-pass without expected-d2 accepted", file=sys.stderr)
            return 1
        except ValueError:
            pass

    print("[compiletest-selftest] PASS (directive parse, //~ ERROR match/reject, FileCheck pass/fail)")
    return 0


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    default_jobs = cli_util.default_jobs()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--suite-dir",
        type=Path,
        default=DEFAULT_SUITE_ROOT,
        help="Root directory of RustAuto compiletest suites (default: tests/compiletest).",
    )
    parser.add_argument(
        "--suite",
        action="append",
        default=[],
        help="Filter to specific suite(s): ui, codegen-llvm, assembly-llvm, run-pass.",
    )
    parser.add_argument(
        "--prefix",
        type=Path,
        default=None,
        help="Optional installed RustAuto toolchain prefix.",
    )
    parser.add_argument(
        "--json",
        type=Path,
        default=ROOT_DIR / "build" / "validation" / "compiletest_report.json",
        help="Output JSON report path.",
    )
    parser.add_argument(
        "-j",
        "--jobs",
        type=cli_util.positive_int,
        default=default_jobs,
        help=f"Maximum concurrent test workers (default: {default_jobs}).",
    )
    parser.add_argument(
        "--upstream",
        nargs="+",
        default=None,
        metavar="PATH_OR_CURATED",
        help="Invoke upstream/rust/x.py test --stage 1 --keep-stage 1 (pass 'curated' or paths).",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run offline directive/FileCheck self-tests and exit.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.self_test:
        return run_self_test()
    if args.upstream is not None:
        return run_upstream(args.upstream)

    specs = discover_tests(args.suite_dir.resolve(), args.suite)
    if not specs:
        print("ERROR: no compiletest .rs files matched.", file=sys.stderr)
        return 1

    prefix = args.prefix.resolve() if args.prefix else None
    rustc = _find_rustc(prefix)
    needs_fc = any(s.mode in ("codegen-llvm", "assembly-llvm") for s in specs)
    needs_qemu = any(s.mode == "run-pass" for s in specs)
    filecheck = _find_filecheck(prefix) if needs_fc else None
    dwarfdump = cli_util.resolve_dwarfdump()
    qemu_mod = None
    start_obj = ROOT_DIR / "build" / "bsp" / "tricore_start_qemu.o"
    ld_script = ROOT_DIR / "bsp" / "tricore-tc3xx" / "qemu-testboard.x"
    if needs_qemu:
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
        if not start_obj.is_file():
            print(
                f"ERROR: missing {start_obj}; build it first (e.g. make build/bsp/tricore_start_qemu.o).",
                file=sys.stderr,
            )
            return 1
        qemu_mod = _load_qemu_runner()

    tasks = [(spec, target) for spec in specs for target in spec.targets]
    results: list[CaseResult] = []
    if args.jobs == 1 or len(tasks) == 1:
        for spec, target in tasks:
            results.append(
                _run_single_case(
                    spec,
                    target,
                    rustc=rustc,
                    prefix=prefix,
                    filecheck=filecheck,
                    dwarfdump=dwarfdump,
                    qemu_mod=qemu_mod,
                    start_obj=start_obj,
                    ld_script=ld_script,
                )
            )
    else:
        with ThreadPoolExecutor(max_workers=min(args.jobs, len(tasks))) as pool:
            futs = [
                pool.submit(
                    _run_single_case,
                    spec,
                    target,
                    rustc=rustc,
                    prefix=prefix,
                    filecheck=filecheck,
                    dwarfdump=dwarfdump,
                    qemu_mod=qemu_mod,
                    start_obj=start_obj,
                    ld_script=ld_script,
                )
                for spec, target in tasks
            ]
            for fut in futs:
                results.append(fut.result())

    passed = sum(1 for r in results if r.passed)
    failed = len(results) - passed
    verdict = "PASS" if failed == 0 else "FAIL"
    suites_summary: dict[str, dict[str, int]] = {}
    for r in results:
        entry = suites_summary.setdefault(r.suite, {"passed": 0, "failed": 0})
        if r.passed:
            entry["passed"] += 1
        else:
            entry["failed"] += 1

    report = {
        "schema_version": "1.0",
        "standard": "ISO 26262-8:2018 Clause 11 (compiletest)",
        "verdict": verdict,
        "total": len(results),
        "passed": passed,
        "failed": failed,
        "suites": suites_summary,
        "cases": [asdict(r) for r in results],
    }
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")

    for r in results:
        tag = "PASS" if r.passed else "FAIL"
        print(f"[compiletest] {tag} {r.test} [{r.mode}, {r.target}]: {r.detail}")
    print(f"[compiletest] Summary: {passed}/{len(results)} passed ({verdict})")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
