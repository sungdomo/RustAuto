#!/usr/bin/env python3
"""Offline regression tests for CI cache stamps, upstream sync, and parallel Make."""

from __future__ import annotations

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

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
    "target/release/rustauto-up",
    "target/release/rustauto-stack-analyzer",
    "target/release/cargo-rustauto-cov",
    "target/release/cargo-rustauto-new",
    "target/release/rustauto-runner",
    "target/release/rustauto-image",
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
    for script_name in (
        "build-c-runtime.py",
        "install-toolchain.sh",
        "cache-stamps.py",
        "lsl-to-ld.py",
        "cargo-stack-check.sh",
        "verify-tricore-flash-elf.py",
        "clang-tidy-report.py",
        "elf32_util.py",
    ):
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
        "crates/rustauto-image",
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
                    self.assertNotIn("-o build/sysroot/tricore-tc162-unknown-none-eabi/librustauto_tricore.rlib", out)
                    self.assertNotIn("-o build/sysroot/tricore-tc18-unknown-none-eabi/librustauto_tricore.rlib", out)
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
            "'target/release/rustauto-image'",
            "python3 scripts/cache-stamps.py record",
            "python3 scripts/cache-stamps.py restore",
        ):
            self.assertIn(needle, tc_action)

        cc_action = (ROOT_DIR / ".github/actions/compiler-cache/action.yml").read_text(encoding="utf-8")
        self.assertIn("'upstream/llvm-project/llvm/utils/lit'", cc_action)

    def test_sha256_file_deduplicates_symlinked_clang_binaries(self) -> None:
        bcr_mod = _load_module("build-c-runtime.py", "test_bcr_symlink_mod")
        cs_mod = _load_module("cache-stamps.py", "test_cs_symlink_mod")
        with tempfile.TemporaryDirectory(prefix="rustauto-symlink-hash-") as td:
            bin_dir = Path(td)
            clang22 = bin_dir / "clang-22"
            payload = b"clang-22-binary-payload\n" * 64
            clang22.write_bytes(payload)
            expected = hashlib.sha256(payload).hexdigest()

            clang = bin_dir / "clang"
            clangxx = bin_dir / "clang++"
            clang.symlink_to("clang-22")
            clangxx.symlink_to("clang-22")

            bcr_cache: dict[str, str] = {}
            with mock.patch.object(
                bcr_mod, "_sha256_file_uncached", wraps=bcr_mod._sha256_file_uncached
            ) as bcr_uncached:
                d1 = bcr_mod._sha256_file(str(clang), bcr_cache)
                d2 = bcr_mod._sha256_file(str(clangxx), bcr_cache)
                self.assertEqual(d1, expected)
                self.assertEqual(d2, expected)
                self.assertEqual(len(bcr_cache), 1)
                self.assertIn(os.path.realpath(str(clang22)), bcr_cache)
                self.assertEqual(bcr_uncached.call_count, 1)

            cs_cache: dict[Path, str] = {}
            with mock.patch.object(
                cs_mod, "_sha256_file_uncached", wraps=cs_mod._sha256_file_uncached
            ) as cs_uncached:
                d3 = cs_mod._sha256_file(clang, cs_cache)
                d4 = cs_mod._sha256_file(clangxx, cs_cache)
                self.assertEqual(d3, expected)
                self.assertEqual(d4, expected)
                self.assertEqual(len(cs_cache), 1)
                self.assertIn(clang22.resolve(), cs_cache)
                self.assertEqual(cs_uncached.call_count, 1)

    def test_cache_stamps_parallel_and_symlink_manifest_parity(self) -> None:
        cs_mod = _load_module("cache-stamps.py", "test_cs_parity_mod")
        with tempfile.TemporaryDirectory(prefix="rustauto-cache-parity-") as td:
            ws = Path(td)
            _prepare_mock_workspace(ws)

            bin_dir = ws / "build/llvm-rustc/bin"
            clang_payload = b"#!/bin/sh\n# clang-22 payload\nexit 0\n"
            clang22 = bin_dir / "clang-22"
            _write_file(clang22, clang_payload, executable=True)
            (bin_dir / "clang").unlink()
            (bin_dir / "clang++").unlink()
            (bin_dir / "clang").symlink_to("clang-22")
            (bin_dir / "clang++").symlink_to("clang-22")

            # Compute serial reference manifest digests using raw relative paths.
            expected_groups: dict[str, dict] = {}
            for spec in cs_mod._group_specs():
                repo_files = cs_mod._collect_files(ws, spec["repo_inputs"])
                if spec.get("include_std_rlibs"):
                    repo_files = sorted(set(repo_files) | set(cs_mod._collect_std_sysroot_rlibs(ws)))
                upstream_files = cs_mod._collect_files(ws, spec["optional_upstream_inputs"])

                def _ref_digest(files: list[Path]) -> str:
                    h = hashlib.sha256()
                    for p in files:
                        h.update(p.relative_to(ws).as_posix().encode("utf-8"))
                        h.update(b"\0")
                        h.update(hashlib.sha256(p.read_bytes()).hexdigest().encode("ascii"))
                        h.update(b"\n")
                    return h.hexdigest()

                expected_groups[spec["name"]] = {
                    "repo_digest": _ref_digest(repo_files),
                    "repo_file_count": len(repo_files),
                    "upstream_digest": _ref_digest(upstream_files) if upstream_files else None,
                    "upstream_file_count": len(upstream_files),
                }

            manifest_path = cs_mod.record_manifest(ws, workers=4)
            parallel_manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            self.assertEqual(parallel_manifest["groups"], expected_groups)

            serial_manifest_path = cs_mod.record_manifest(ws, workers=1)
            serial_manifest = json.loads(serial_manifest_path.read_text(encoding="utf-8"))
            self.assertEqual(parallel_manifest, serial_manifest)

            matched, mismatched = cs_mod.restore_timestamps(ws, workers=4)
            self.assertEqual(mismatched, [])
            self.assertIn("c-runtime", matched)

    def test_build_c_runtime_skips_hashing_on_fresh_incremental_run(self) -> None:
        mod = _load_module("build-c-runtime.py", "test_bcr_defer_mod")
        with tempfile.TemporaryDirectory(prefix="rustauto-bcr-defer-") as td:
            ws = Path(td)
            shutil.copytree(ROOT_DIR / "runtime/c", ws / "runtime/c")
            shutil.copytree(ROOT_DIR / "bsp/common", ws / "bsp/common")
            builtins = ws / "upstream/llvm-project/compiler-rt/lib/builtins"
            builtins.mkdir(parents=True)
            (builtins / "CMakeLists.txt").write_text("set(GENERIC_SOURCES adddf3.c)\n", encoding="utf-8")
            (builtins / "adddf3.c").write_text("int adddf3(void) { return 0; }\n", encoding="utf-8")

            bin_dir = ws / "build/llvm-rustc/bin"
            bin_dir.mkdir(parents=True)
            _write_file(bin_dir / "clang-22", b"clang-22-stub\n", executable=True)
            (bin_dir / "clang").symlink_to("clang-22")
            (bin_dir / "clang++").symlink_to("clang-22")
            _write_file(bin_dir / "llvm-mc", b"llvm-mc-stub\n", executable=True)
            _write_file(bin_dir / "llvm-ar", b"llvm-ar-stub\n", executable=True)

            mod.ROOT = str(ws)
            mod.LLVM_BIN = str(bin_dir)
            mod.CLANG = str(bin_dir / "clang")
            mod.CLANGXX = str(bin_dir / "clang++")
            mod.LLVM_MC = str(bin_dir / "llvm-mc")
            mod.LLVM_AR = str(bin_dir / "llvm-ar")
            mod.BUILTINS_DIR = str(builtins)
            mod.RUNTIME_DIR = str(ws / "runtime/c")
            mod.BSP_COMMON_DIR = str(ws / "bsp/common")
            mod.OUT_ROOT = str(ws / "build/c-runtime")
            mod.CLANG_RT_ROOT = str(ws / "build/llvm-rustc/lib/clang/22/lib")
            mod.RUNTIMES_ROOT = str(ws / "build/llvm-rustc/lib/clang-runtimes")
            mod.MULTILIBS = [
                {
                    "dir": "tricore/tc162",
                    "triple": "tricore-unknown-none-eabi",
                    "cpu": "tc37x",
                    "crt0": str(ws / "runtime/c/crt/tricore_crt0.s"),
                    "setjmp": str(ws / "runtime/c/crt/tricore_setjmp.s"),
                    "unwind_asm": str(ws / "runtime/c/crt/tricore_unwind.s"),
                    "ld": str(ws / "runtime/c/ld/tricore_default.ld"),
                    "default_for_triple": True,
                }
            ]

            def fake_tool(_cmd_prefix: list[str], out_path: str) -> str:
                Path(out_path).write_bytes(b"ELF-OBJ")
                return out_path

            def fake_ar(lib_path: str, _objs: list[str]) -> str:
                Path(lib_path).write_bytes(b"!<arch>\n")
                return lib_path

            with (
                mock.patch.object(mod, "run_atomic_tool", side_effect=fake_tool) as tool_mock,
                mock.patch.object(mod, "archive_atomic", side_effect=fake_ar) as ar_mock,
                mock.patch.object(sys, "argv", ["build-c-runtime.py", "--workers", "4"]),
            ):
                # 1. Cold build populates outputs and .digests.json.
                mod.main()
                self.assertGreater(tool_mock.call_count, 0)
                self.assertGreater(ar_mock.call_count, 0)
                digests_path = ws / "build/c-runtime/.digests.json"
                self.assertTrue(digests_path.is_file())
                initial_digests = json.loads(digests_path.read_text(encoding="utf-8"))
                self.assertGreater(len(initial_digests), 0)

                # 2. Fresh incremental run skips all SHA-256 hashing and .digests.json writes.
                tool_mock.reset_mock()
                ar_mock.reset_mock()
                with (
                    mock.patch.object(mod, "_sha256_file", wraps=mod._sha256_file) as sha_mock,
                    mock.patch.object(
                        mod, "_sha256_file_uncached", wraps=mod._sha256_file_uncached
                    ) as uncached_mock,
                    mock.patch.object(
                        mod, "save_digest_manifest", wraps=mod.save_digest_manifest
                    ) as save_mock,
                ):
                    mod.main()
                    self.assertEqual(sha_mock.call_count, 0)
                    self.assertEqual(uncached_mock.call_count, 0)
                    self.assertEqual(save_mock.call_count, 0)
                    self.assertEqual(tool_mock.call_count, 0)
                    self.assertEqual(ar_mock.call_count, 0)

                # 3. Missing .digests.json entry falls back to hashing without recompiling fresh outputs.
                partial_digests = dict(initial_digests)
                removed_key = next(iter(partial_digests))
                del partial_digests[removed_key]
                digests_path.write_text(json.dumps(partial_digests), encoding="utf-8")
                with mock.patch.object(mod, "_sha256_file", wraps=mod._sha256_file) as sha_mock:
                    mod.main()
                    self.assertGreater(sha_mock.call_count, 0)
                    self.assertEqual(tool_mock.call_count, 0)
                    self.assertEqual(ar_mock.call_count, 0)
                repopulated = json.loads(digests_path.read_text(encoding="utf-8"))
                self.assertEqual(repopulated, initial_digests)


if __name__ == "__main__":
    unittest.main()
