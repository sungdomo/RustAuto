#!/usr/bin/env python3
"""Offline regression tests for CI cache stamps, upstream sync, and parallel Make."""

from __future__ import annotations

import importlib.util
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import unittest

SCRIPTS_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPTS_DIR.parent

SYSROOT_TARGETS = (
    "tricore-tc162-unknown-none-eabi",
    "tricore-tc18-unknown-none-eabi",
    "rh850-g3m-unknown-none-eabi",
    "rh850-g4mh-unknown-none-eabi",
    "rh850-g3m-unknown-none-ccrh",
    "rh850-g4mh-unknown-none-ccrh",
)
TRICORE_TARGETS = (
    "tricore-tc162-unknown-none-eabi",
    "tricore-tc18-unknown-none-eabi",
)
RH850_TARGETS = (
    "rh850-g3m-unknown-none-eabi",
    "rh850-g4mh-unknown-none-eabi",
    "rh850-g3m-unknown-none-ccrh",
    "rh850-g4mh-unknown-none-ccrh",
)
SAFETY_TOOL_BINS = (
    "target/release/rustauto-targets",
    "target/release/rustauto-safety-check",
    "target/release/rustauto-self-test",
    "target/release/rustauto-stack-analyzer",
    "target/release/cargo-rustauto-cov",
    "target/release/cargo-rustauto-new",
    "target/release/rustauto-runner",
)

VALIDATE_RUSTC_TARGETS = [
    "test-codegen",
    "test-rustc",
    "test-core",
    "test-link",
    "test-alloc",
    "test-abi",
    "test-fpu",
    "test-opt-levels",
    "test-opt-size",
    "test-safety",
    "test-validation",
    "test-isa-ext",
    "test-rh850-isa",
    "test-tricore-isa",
    "build-u2b24e-hil",
    "build-u2b24e-hil-ext",
    "build-u2b24e-hil-hv",
]

VALIDATE_CLANG_TARGETS = [
    "test-lit",
    "test-clang",
    "test-c-ffi",
    "test-c-diff",
    "test-installed-c-ffi",
    "test-standalone-c",
    "test-startup-parity",
    "test-std",
    "test-std-cpp-interop",
    "test-cmake-example",
    "test-cargo-example",
    "test-cargo-std-example",
    "test-cargo-c-ffi",
    "test-lto",
    "test-c-fuzz",
    "test-illd-interop",
    "test-mcdc",
    "test-stack-analyzer",
]

PACKAGE_TARGETS = [
    "build-safety-tools",
    "package-release",
    "package-toolchain",
    "test-package-standalone",
]


def _write_file(path: Path, content: bytes = b"stub\n", executable: bool = False) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content)
    if executable:
        path.chmod(path.stat().st_mode | stat.S_IXUSR)


def _set_tree_mtime(root: Path, ts_ns: int) -> None:
    if root.is_file():
        os.utime(root, ns=(ts_ns, ts_ns))
        return
    if not root.is_dir():
        return
    for dirpath, _dirnames, filenames in os.walk(root):
        dp = Path(dirpath)
        for name in filenames:
            p = dp / name
            if p.is_file() and not p.is_symlink():
                os.utime(p, ns=(ts_ns, ts_ns))


def _load_module(filename: str, module_name: str):
    spec = importlib.util.spec_from_file_location(module_name, SCRIPTS_DIR / filename)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _prepare_mock_workspace(workspace: Path) -> None:
    """Copy minimal repo build definitions and populate simulated cached artifacts."""
    shutil.copy2(ROOT_DIR / "Makefile", workspace / "Makefile")
    shutil.copytree(ROOT_DIR / "mk", workspace / "mk")
    shutil.copy2(ROOT_DIR / "Cargo.toml", workspace / "Cargo.toml")
    shutil.copy2(ROOT_DIR / "Cargo.lock", workspace / "Cargo.lock")

    (workspace / "scripts").mkdir(parents=True, exist_ok=True)
    for script_name in ("build-c-runtime.py", "install-toolchain.sh", "cache-stamps.py"):
        shutil.copy2(ROOT_DIR / "scripts" / script_name, workspace / "scripts" / script_name)

    for rel_dir in (
        "crates/rustauto-profiler-builtins/src",
        "crates/rustauto-atomic64/src",
        "crates/rustauto-rh850/src",
        "crates/rustauto-tricore/src",
        "crates/rustauto-targets",
        "crates/rustauto-stack-analyzer",
        "crates/cargo-rustauto-cov",
        "crates/cargo-rustauto-new",
        "crates/rustauto-qemu-runner",
        "crates/rustauto-elf",
        "runtime/c",
        "bsp",
    ):
        src = ROOT_DIR / rel_dir
        dst = workspace / rel_dir
        shutil.copytree(
            src,
            dst,
            ignore=shutil.ignore_patterns("target", "__pycache__"),
        )

    # Simulated compiler-cache artifacts (LLVM + stage1 rustc + lit)
    for tool in ("clang", "clang++", "llvm-mc", "llvm-ar", "lld", "llc"):
        _write_file(workspace / "build/llvm-rustc/bin" / tool, b"#!/bin/sh\nexit 0\n", executable=True)
    _write_file(
        workspace / "upstream/rust/build/x86_64-unknown-linux-gnu/stage1/bin/rustc",
        b"#!/bin/sh\nexit 0\n",
        executable=True,
    )
    _write_file(
        workspace
        / "upstream/rust/build/x86_64-unknown-linux-gnu/stage1/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld",
        b"#!/bin/sh\nexit 0\n",
        executable=True,
    )
    _write_file(workspace / "upstream/llvm-project/llvm/utils/lit/lit.py", b"# lit\n")

    # Simulated upstream sources present during build-compiler cache save
    _write_file(workspace / "upstream/rust/library/core/src/lib.rs", b"// core\n")
    _write_file(
        workspace / "upstream/rust/library/compiler-builtins/compiler-builtins/src/lib.rs",
        b"// cb\n",
    )
    _write_file(workspace / "upstream/rust/library/alloc/src/lib.rs", b"// alloc\n")
    _write_file(
        workspace / "upstream/llvm-project/compiler-rt/lib/builtins/CMakeLists.txt",
        b"set(GENERIC_SOURCES adddf3.c)\n",
    )

    # Simulated toolchain-cache artifacts (36 rlibs, C runtime, 6 CLIs, stamps)
    for tgt in SYSROOT_TARGETS:
        for lib in (
            "libcore.rlib",
            "libcompiler_builtins.rlib",
            "liballoc.rlib",
            "libprofiler_builtins.rlib",
            "librustauto_atomic64.rlib",
        ):
            _write_file(workspace / "build/sysroot" / tgt / lib, b"rlib-data")
    for tgt in RH850_TARGETS:
        _write_file(workspace / "build/sysroot" / tgt / "librustauto_rh850.rlib", b"rlib-data")
    for tgt in TRICORE_TARGETS:
        _write_file(workspace / "build/sysroot" / tgt / "librustauto_tricore.rlib", b"rlib-data")

    _write_file(workspace / "build/c-runtime/tricore/tc162/libc.a", b"archive")
    _write_file(workspace / "build/llvm-rustc/lib/clang-runtimes/multilib.yaml", b"MultilibVersion: 1.0\n")
    for cli in SAFETY_TOOL_BINS:
        _write_file(workspace / cli, b"elf-bin", executable=True)

    for stamp in (
        "sysroot.stamp",
        "atomic64.stamp",
        "rh850-hal.stamp",
        "tricore-hal.stamp",
        "c-runtime.stamp",
        "safety-tools.stamp",
        "install-toolchain.stamp",
    ):
        _write_file(workspace / "build/stamps" / stamp, b"")


def _run_make_dry_run(workspace: Path, targets: list[str], extra_args: list[str] | None = None) -> str:
    cmd = ["make", "-n", "LLC=build/llvm-rustc/bin/llc"]
    if extra_args:
        cmd.extend(extra_args)
    cmd.extend(targets)
    proc = subprocess.run(
        cmd,
        cwd=workspace,
        text=True,
        capture_output=True,
        check=False,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"make -n failed ({proc.returncode}): {' '.join(cmd)}\n"
            f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    return proc.stdout


class TestCiCacheStamps(unittest.TestCase):
    def test_restored_downstream_caches_trigger_zero_rebuilds(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-cache-sim-") as td:
            ws = Path(td)
            _prepare_mock_workspace(ws)

            # 1. Record input digests as build-compiler does before saving toolchain-cache.
            rec = subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "record", "--root", str(ws)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(rec.returncode, 0, msg=rec.stderr)

            # 2. Simulate downstream runner: remove upstream source trees (no sync-upstream.sh),
            #    give cached outputs older mtimes, and give checked-out repo files fresh mtimes.
            shutil.rmtree(ws / "upstream/rust/library")
            shutil.rmtree(ws / "upstream/llvm-project/compiler-rt")

            old_ns = time.time_ns() - 3600 * 1_000_000_000
            for cached in (
                ws / "build/sysroot",
                ws / "build/c-runtime",
                ws / "build/llvm-rustc",
                ws / "build/stamps",
                ws / "target/release",
                ws / "upstream/rust/build",
            ):
                _set_tree_mtime(cached, old_ns)

            fresh_ns = time.time_ns()
            for repo_path in (
                ws / "Cargo.toml",
                ws / "Cargo.lock",
                ws / "crates",
                ws / "runtime",
                ws / "bsp",
                ws / "scripts",
            ):
                _set_tree_mtime(repo_path, fresh_ns)

            # 3. Restore timestamps via cache-stamps.py (as toolchain-cache restore does).
            rest = subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "restore", "--root", str(ws)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(rest.returncode, 0, msg=rest.stderr)
            self.assertNotIn("invalidated:", rest.stdout)

            # 4. Dry-run all three downstream CI jobs (including parallel -j4).
            for label, targets in (
                ("validate-rustc-isa", VALIDATE_RUSTC_TARGETS),
                ("validate-clang-runtime-and-fuzz", VALIDATE_CLANG_TARGETS),
                ("package-artifacts", PACKAGE_TARGETS),
            ):
                with self.subTest(job=label):
                    out = _run_make_dry_run(ws, targets, extra_args=["-j4"])
                    self.assertNotIn("--crate-name core", out)
                    self.assertNotIn("--crate-name compiler_builtins", out)
                    self.assertNotIn("--crate-name alloc", out)
                    self.assertNotIn("--crate-name profiler_builtins", out)
                    self.assertNotIn("--crate-name rustauto_atomic64 --crate-type rlib", out)
                    self.assertNotIn("--crate-name rustauto_rh850 --crate-type rlib", out)
                    self.assertNotIn("--crate-name rustauto_tricore --crate-type rlib", out)
                    self.assertNotIn("scripts/build-c-runtime.py", out)
                    self.assertNotIn("-p rustauto-targets -p rustauto-stack-analyzer", out)
                    self.assertNotIn("cargo build --release -p rustauto-stack-analyzer", out)
                    self.assertNotIn("bash scripts/install-toolchain.sh", out)

            # 5. Verify test-core uses build/sysroot rlibs and never reads upstream core.
            core_out = _run_make_dry_run(ws, ["test-core"])
            self.assertNotIn("upstream/rust/library/core/src/lib.rs", core_out)
            self.assertIn("build/sysroot/$tgt/libcore.rlib", core_out)
            self.assertIn("build/sysroot/$tgt/libcompiler_builtins.rlib", core_out)
            self.assertIn("tests/rustc/nostd_core_smoke.rs", core_out)

    def test_modifying_tracked_sources_invalidates_only_affected_stamps(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-cache-inval-") as td:
            ws = Path(td)
            _prepare_mock_workspace(ws)

            subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "record", "--root", str(ws)],
                check=True,
                capture_output=True,
            )

            old_ns = time.time_ns() - 3600 * 1_000_000_000
            for cached in (ws / "build", ws / "target/release"):
                _set_tree_mtime(cached, old_ns)

            # Modify tracked sources in atomic64, rustauto-stack-analyzer, and runtime/c.
            for rel in (
                "crates/rustauto-atomic64/src/lib.rs",
                "crates/rustauto-stack-analyzer/src/main.rs",
                "runtime/c/src/stdlib.c",
            ):
                p = ws / rel
                p.write_text(p.read_text(encoding="utf-8") + "\n// modified\n", encoding="utf-8")

            rest = subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "restore", "--root", str(ws)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(rest.returncode, 0, msg=rest.stderr)
            self.assertIn("invalidated:", rest.stdout)

            atomic_out = _run_make_dry_run(ws, ["build-atomic64"])
            self.assertEqual(atomic_out.count("--crate-name rustauto_atomic64"), len(SYSROOT_TARGETS))

            safety_out = _run_make_dry_run(ws, ["build-safety-tools"])
            self.assertIn("cargo build --offline --release", safety_out)

            crt_out = _run_make_dry_run(ws, ["build-c-runtime"])
            self.assertIn("python3 scripts/build-c-runtime.py", crt_out)

            install_out = _run_make_dry_run(ws, ["install-toolchain"])
            self.assertIn("bash scripts/install-toolchain.sh", install_out)

            # Unmodified rh850-hal remains fresh and does not rebuild.
            rh850_out = _run_make_dry_run(ws, ["build-rh850-hal"])
            self.assertNotIn("--crate-name rustauto_rh850", rh850_out)

            # FORCE=1 always rebuilds.
            force_out = _run_make_dry_run(ws, ["build-rh850-hal"], extra_args=["FORCE=1"])
            self.assertEqual(force_out.count("--crate-name rustauto_rh850"), len(RH850_TARGETS))

    def test_build_c_runtime_is_fresh_digest_fallback(self) -> None:
        mod = _load_module("build-c-runtime.py", "test_build_c_runtime_mod")
        with tempfile.TemporaryDirectory(prefix="rustauto-crt-fresh-") as td:
            obj = Path(td) / "stdlib.o"
            obj.write_bytes(b"ELF-obj")
            obj_mt = obj.stat().st_mtime_ns
            newer_dep_mt = obj_mt + 10_000_000

            # Fast path: mtime >= dep
            self.assertTrue(mod.is_fresh(str(obj), obj_mt, force=False))
            # Stale mtime without digest -> rebuild
            self.assertFalse(mod.is_fresh(str(obj), newer_dep_mt, force=False))
            # Stale mtime with matching digest -> fresh (checkout mtime preserved)
            self.assertTrue(
                mod.is_fresh(
                    str(obj),
                    newer_dep_mt,
                    force=False,
                    recorded_digest="abc123",
                    current_digest="abc123",
                )
            )
            # Stale mtime with changed digest -> rebuild
            self.assertFalse(
                mod.is_fresh(
                    str(obj),
                    newer_dep_mt,
                    force=False,
                    recorded_digest="abc123",
                    current_digest="def456",
                )
            )
            # --force always rebuilds
            self.assertFalse(
                mod.is_fresh(
                    str(obj),
                    obj_mt,
                    force=True,
                    recorded_digest="abc123",
                    current_digest="abc123",
                )
            )

    def test_ci_workflows_and_actions_configuration(self) -> None:
        ci_text = (ROOT_DIR / ".github/workflows/rustauto-ci.yml").read_text(encoding="utf-8")
        self.assertEqual(
            ci_text.count("scripts/sync-upstream.sh --confirm"),
            1,
            msg="Only build-compiler should run sync-upstream.sh --confirm",
        )
        self.assertEqual(
            ci_text.count('make -j"$(nproc)" LLC=build/llvm-rustc/bin/llc'),
            4,
            msg="All four qualification jobs should invoke parallel make -j\"$(nproc)\"",
        )

        tc_action = (ROOT_DIR / ".github/actions/toolchain-cache/action.yml").read_text(encoding="utf-8")
        for needle in (
            "'build/stamps'",
            "'target/release/rustauto-targets'",
            "'target/release/rustauto-safety-check'",
            "'target/release/rustauto-self-test'",
            "'target/release/rustauto-stack-analyzer'",
            "'target/release/cargo-rustauto-cov'",
            "'target/release/cargo-rustauto-new'",
            "'target/release/rustauto-runner'",
            "python3 scripts/cache-stamps.py record",
            "python3 scripts/cache-stamps.py restore",
        ):
            self.assertIn(needle, tc_action)

        cc_action = (ROOT_DIR / ".github/actions/compiler-cache/action.yml").read_text(encoding="utf-8")
        self.assertIn("'upstream/llvm-project/llvm/utils/lit'", cc_action)


if __name__ == "__main__":
    unittest.main()
