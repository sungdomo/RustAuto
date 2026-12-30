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
from collections.abc import Callable, Sequence
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, dataclass
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import threading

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


CObjectKey = tuple[str, str, str, tuple[str, ...]]


class CObjectCache:
    """Thread-safe single-flight cache for compiled abi_torture_c.c objects."""

    def __init__(
        self,
        cache_dir: Path,
        compile_fn: Callable[[Path, str, str, str, tuple[str, ...]], tuple[bool, str]],
    ) -> None:
        self._cache_dir = cache_dir
        self._compile_fn = compile_fn
        self._lock = threading.Lock()
        self._inflight: dict[CObjectKey, threading.Event] = {}
        self._results: dict[CObjectKey, tuple[Path | None, str]] = {}
        self._errors: dict[CObjectKey, BaseException] = {}
        self._next_id = 0
        self.compile_count = 0

    def get_or_compile(
        self,
        c_triple: str,
        cpu: str,
        c_opt: str,
        extra_c: Sequence[str] | None = None,
    ) -> tuple[Path | None, str]:
        key: CObjectKey = (c_triple, cpu, c_opt, tuple(extra_c or ()))
        with self._lock:
            if key in self._results:
                return self._results[key]
            if key in self._errors:
                raise self._errors[key]
            event = self._inflight.get(key)
            if event is None:
                event = threading.Event()
                self._inflight[key] = event
                obj_id = self._next_id
                self._next_id += 1
                owner = True
            else:
                owner = False
        if not owner:
            event.wait()
            with self._lock:
                if key in self._errors:
                    raise self._errors[key]
                return self._results[key]

        obj_dir = self._cache_dir / f"cobj_{obj_id}"
        obj_dir.mkdir(parents=True, exist_ok=True)
        obj_path = obj_dir / "abi_c.o"
        try:
            ok, err = self._compile_fn(obj_path, c_triple, cpu, c_opt, key[3])
            result: tuple[Path | None, str] = (obj_path, "") if ok else (None, err)
        except BaseException as exc:
            with self._lock:
                self._errors[key] = exc
                self._inflight.pop(key, None)
            event.set()
            raise
        with self._lock:
            self.compile_count += 1
            self._results[key] = result
            self._inflight.pop(key, None)
        event.set()
        return result
def _run_self_test() -> int:
    assert build_opt_matrix(["0", "2", "z"]) == [
        ("0", "0"),
        ("2", "2"),
        ("z", "z"),
        ("0", "2"),
        ("2", "z"),
    ]
    assert build_opt_matrix(["2"]) == [("2", "2"), ("0", "2"), ("2", "z")]

    # Verify CObjectCache compiles abi_torture_c.c once per unique (triple, cpu, c_opt, extra_c)
    # key: 5 TriCore TC1.6.2 pairs -> 3 C compiles, plus distinct targets remain separate.
    with tempfile.TemporaryDirectory(prefix="rustauto-abi-selftest-") as td:
        compiled_keys: list[CObjectKey] = []

        def fake_compile(
            obj_path: Path,
            c_triple: str,
            cpu: str,
            c_opt: str,
            extra_c: tuple[str, ...],
        ) -> tuple[bool, str]:
            compiled_keys.append((c_triple, cpu, c_opt, extra_c))
            obj_path.write_bytes(b"\x7fELF")
            return True, ""

        cache = CObjectCache(Path(td) / "cache", fake_compile)
        tc_paths: dict[tuple[str, str], Path | None] = {}
        with ThreadPoolExecutor(max_workers=5) as pool:
            futs = [
                (
                    pair,
                    pool.submit(
                        cache.get_or_compile,
                        "tricore-unknown-none-eabi",
                        "tc37x",
                        pair[0],
                        None,
                    ),
                )
                for pair in build_opt_matrix(["0", "2", "z"])
            ]
            for pair, fut in futs:
                path, err = fut.result()
                assert err == "" and path is not None and path.is_file()
                tc_paths[pair] = path

        assert cache.compile_count == 3, f"expected 3 TC1.6.2 C compiles, got {cache.compile_count}"
        assert tc_paths[("0", "0")] == tc_paths[("0", "2")]
        assert tc_paths[("2", "2")] == tc_paths[("2", "z")]
        assert tc_paths[("0", "0")] != tc_paths[("2", "2")]

        # Distinct CPU and extra flags must not alias cached TC1.6.2 objects.
        p_tc18, _ = cache.get_or_compile("tricore-unknown-none-eabi", "tc49x", "2", [])
        p_rh_eabi, _ = cache.get_or_compile("rh850-unknown-none-eabi", "rh850g4mh", "2", [])
        p_rh_ccrh, _ = cache.get_or_compile(
            "rh850-unknown-none-ccrh", "rh850g4mh", "2", ["-mabi=ccrh"]
        )
        assert cache.compile_count == 6
        assert len({tc_paths[("2", "2")], p_tc18, p_rh_eabi, p_rh_ccrh}) == 4

    print("[abi-torture-selftest] PASS")
    return 0


def main(argv: list[str] | None = None) -> int:
    default_jobs = cli_util.default_jobs()
    parser = argparse.ArgumentParser(
        description="Differential bidirectional ABI & C-interop torture suite"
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

    rustc_target = cli_util.find_binary(
        "rustc",
        candidates=[
            ROOT_DIR / "build" / "toolchain" / "bin" / "rustc",
            ROOT_DIR / "build" / "llvm-rustc" / "bin" / "rustc",
        ],
    )
    clang_target = cli_util.find_binary(
        "clang",
        env_var="CLANG_CC",
        candidates=[
            ROOT_DIR / "build" / "toolchain" / "bin" / "clang",
            ROOT_DIR / "build" / "llvm-rustc" / "bin" / "clang",
        ],
    )
    host_cc = str(
        cli_util.find_binary(
            "clang",
            env_var="HOST_CC",
            path_names=("clang", "cc", "gcc"),
            env_requires_which=True,
            check_cargo_bin=True,
            error_message="Could not locate host tool (clang, cc, gcc)",
        )
    )
    host_rustc = str(
        cli_util.find_binary(
            "rustc",
            env_var="RUSTC",
            path_names=("rustc",),
            env_requires_which=True,
            check_cargo_bin=True,
            error_message="Could not locate host tool (rustc)",
        )
    )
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
        TC162_TARGET: cli_util.find_sysroot(ROOT_DIR, TC162_TARGET),
        TC18_TARGET: cli_util.find_sysroot(ROOT_DIR, TC18_TARGET),
        RH850_TARGET: cli_util.find_sysroot(ROOT_DIR, RH850_TARGET),
        RH850_CCRH_TARGET: cli_util.find_sysroot(ROOT_DIR, RH850_CCRH_TARGET),
    }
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

        def compile_c_obj(
            c_obj: Path,
            c_triple: str,
            cpu: str,
            c_opt: str,
            extra_c: tuple[str, ...],
        ) -> tuple[bool, str]:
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
                *extra_c,
                "-c",
                str(c_src),
                "-o",
                str(c_obj),
            ]
            cp = subprocess.run(c_cmd, cwd=c_obj.parent, text=True, capture_output=True, check=False)
            if cp.returncode != 0:
                return False, cp.stderr.strip()[:500]
            return True, ""

        c_obj_cache = CObjectCache(work / "c_obj_cache", compile_c_obj)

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
        ) -> tuple[Path | None, CaseResult | None]:
            sub = work / case_id
            sub.mkdir(parents=True, exist_ok=True)
            elf = sub / f"{case_id}.elf"
            c_obj, c_err = c_obj_cache.get_or_compile(c_triple, cpu, c_opt, extra_c)
            if c_obj is None:
                return None, CaseResult(case_id, r_target, f"O{c_opt}", f"O{r_opt}", False, c_err)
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
                return None, CaseResult(
                    case_id, r_target, f"O{c_opt}", f"O{r_opt}", False, rp.stderr.strip()[:500]
                )
            return elf, None

        # 2. TriCore tc37x QEMU across matched and cross-opt pairs.
        tc162_lds = ROOT_DIR / "bsp" / "tricore-tc3xx" / "qemu-testboard.x"
        qemu_rh = find_qemu_rh850()

        def run_tc162_case(c_opt: str, r_opt: str) -> CaseResult:
            cid = f"tc162-cO{c_opt}-rO{r_opt}"
            elf, err_res = build_pair(
                cid, "tricore-unknown-none-eabi", "tc37x", TC162_TARGET, c_opt, r_opt, tc162_lds, tc_start
            )
            if err_res is not None or elf is None:
                assert err_res is not None
                return err_res
            derr = cli_util.verify_dwarf(dwarfdump, elf)
            if derr:
                return CaseResult(cid, TC162_TARGET, f"O{c_opt}", f"O{r_opt}", False, derr)
            halt_pc = find_symbol(str(elf), "_halt")
            got = run_qemu_tricore(str(elf), halt_pc)
            ok = got == expected and expected != 0
            detail = (
                f"d2=0x{got:08x} == host=0x{expected:08x}"
                if ok
                else f"d2=0x{got:08x} != host=0x{expected:08x}"
            )
            return CaseResult(cid, TC162_TARGET, f"O{c_opt}", f"O{r_opt}", ok, detail)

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

        def run_elf_check(
            cid: str,
            c_tri: str,
            cpu: str,
            r_tgt: str,
            lds: Path,
            start: Path,
            want_ef: int,
            exc: list[str],
            exr: list[str],
        ) -> CaseResult:
            elf, err_res = build_pair(cid, c_tri, cpu, r_tgt, "2", "2", lds, start, exc, exr)
            if err_res is not None or elf is None:
                assert err_res is not None
                return err_res
            ef = read_elf32_flags(str(elf))
            derr = cli_util.verify_dwarf(dwarfdump, elf)
            ok = ef == want_ef and derr is None
            detail = f"e_flags=0x{ef:x}" + (f" {derr}" if derr else " dwarf=ok")
            if ok and r_tgt in (RH850_TARGET, RH850_CCRH_TARGET) and qemu_rh is not None:
                halt_pc = find_symbol(str(elf), "_halt")
                got_rh = run_qemu_rh850(str(elf), halt_pc, qemu_bin=qemu_rh)
                ok = got_rh == expected and expected != 0
                detail += (
                    f" r10=0x{got_rh:08x} == host=0x{expected:08x}"
                    if ok
                    else f" r10=0x{got_rh:08x} != host=0x{expected:08x}"
                )
            return CaseResult(cid, r_tgt, "O2", "O2", ok, detail)

        tasks: list[Callable[[], CaseResult]] = [
            (lambda co=c_opt, ro=r_opt: run_tc162_case(co, ro)) for c_opt, r_opt in opt_matrix
        ]
        tasks.extend(
            (
                lambda c=cid, ct=c_tri, cp=cpu, rt=r_tgt, ld=lds, st=start, ef=want_ef, ec=exc, er=exr: (
                    run_elf_check(c, ct, cp, rt, ld, st, ef, ec, er)
                )
            )
            for cid, c_tri, cpu, r_tgt, lds, start, want_ef, exc, exr in elf_checks
        )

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
