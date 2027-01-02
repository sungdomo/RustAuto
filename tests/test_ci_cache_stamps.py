#!/usr/bin/env python3
"""Offline regression tests for CI cache stamps, upstream sync, and parallel Make."""

from __future__ import annotations

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import tomllib
import unittest
from unittest import mock

ROOT_DIR = Path(__file__).resolve().parent.parent
SCRIPTS_DIR = ROOT_DIR / "scripts"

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
    "test-cargo-multicore",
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


CACHE_STAMPS_MOD = _load_module("cache-stamps.py", "cache_stamps")
SAFETY_TOOL_BINS = CACHE_STAMPS_MOD.SAFETY_TOOL_BINS
SAFETY_TOOL_CRATES = CACHE_STAMPS_MOD.SAFETY_TOOL_CRATES


def _join_make_continuations(lines: list[str], start_idx: int) -> str:
    """Join a Make line and any subsequent backslash-continued lines."""
    parts: list[str] = []
    idx = start_idx
    while idx < len(lines):
        line = lines[idx]
        continued = line.rstrip().endswith("\\")
        parts.append(line.rstrip()[:-1] if continued else line)
        if not continued:
            break
        idx += 1
    return " ".join(parts)


def _parse_safety_tools_packages(build_mk_text: str) -> list[str]:
    """Extract `-p <package>` arguments from the `$(STAMP_DIR)/safety-tools.stamp` recipe."""
    lines = build_mk_text.splitlines()
    target_idx = None
    for idx, line in enumerate(lines):
        if line.startswith("$(STAMP_DIR)/safety-tools.stamp:"):
            target_idx = idx
            break
    if target_idx is None:
        raise AssertionError("Could not find $(STAMP_DIR)/safety-tools.stamp target in mk/build.mk")

    recipe_lines: list[str] = []
    idx = target_idx + 1
    while idx < len(lines):
        line = lines[idx]
        if line.startswith("\t"):
            recipe_lines.append(line.lstrip("\t"))
            idx += 1
        elif not line.strip():
            break
        else:
            break

    joined = re.sub(r"\\\s*\n\s*", " ", "\n".join(recipe_lines))
    packages = re.findall(r"(?:^|\s)-p\s+([A-Za-z0-9_-]+)", joined)
    if not packages:
        raise AssertionError("No -p <package> arguments found in safety-tools.stamp recipe")
    return packages


def _resolve_safety_tools_from_manifests(
    root_dir: Path,
    packages: list[str],
) -> tuple[set[str], set[str]]:
    """Resolve all safety-tool binary paths and transitive local path crate names via Cargo.toml."""
    workspace_manifest = tomllib.loads((root_dir / "Cargo.toml").read_text(encoding="utf-8"))
    members = workspace_manifest.get("workspace", {}).get("members", [])

    pkg_by_name: dict[str, tuple[Path, dict]] = {}
    pkg_by_dir: dict[Path, tuple[str, dict]] = {}
    for member in members:
        member_dir = (root_dir / member).resolve()
        manifest = tomllib.loads((member_dir / "Cargo.toml").read_text(encoding="utf-8"))
        pkg_name = manifest["package"]["name"]
        pkg_by_name[pkg_name] = (member_dir, manifest)
        pkg_by_dir[member_dir] = (pkg_name, manifest)

    def _collect_dep_tables(manifest: dict) -> list[dict]:
        tables: list[dict] = []
        for section in ("dependencies", "build-dependencies"):
            tbl = manifest.get(section)
            if isinstance(tbl, dict):
                tables.append(tbl)
        target_tbl = manifest.get("target")
        if isinstance(target_tbl, dict):
            for cfg_tbl in target_tbl.values():
                if not isinstance(cfg_tbl, dict):
                    continue
                for section in ("dependencies", "build-dependencies"):
                    tbl = cfg_tbl.get(section)
                    if isinstance(tbl, dict):
                        tables.append(tbl)
        return tables

    # BFS over transitive local path dependencies (excluding dev-dependencies).
    crates_root = (root_dir / "crates").resolve()
    resolved_crates: set[str] = set()
    queue = list(packages)
    visited: set[str] = set()
    while queue:
        pkg_name = queue.pop(0)
        if pkg_name in visited:
            continue
        visited.add(pkg_name)
        if pkg_name not in pkg_by_name:
            raise AssertionError(f"Package '{pkg_name}' not found in workspace Cargo.toml members")
        pkg_dir, manifest = pkg_by_name[pkg_name]
        rel_crate = pkg_dir.relative_to(crates_root).as_posix()
        resolved_crates.add(rel_crate)

        for dep_table in _collect_dep_tables(manifest):
            for dep_spec in dep_table.values():
                if isinstance(dep_spec, dict) and "path" in dep_spec:
                    dep_dir = (pkg_dir / dep_spec["path"]).resolve()
                    if dep_dir in pkg_by_dir:
                        dep_pkg_name, _ = pkg_by_dir[dep_dir]
                    else:
                        dep_manifest = tomllib.loads(
                            (dep_dir / "Cargo.toml").read_text(encoding="utf-8")
                        )
                        dep_pkg_name = dep_manifest["package"]["name"]
                        pkg_by_name[dep_pkg_name] = (dep_dir, dep_manifest)
                        pkg_by_dir[dep_dir] = (dep_pkg_name, dep_manifest)
                    if dep_pkg_name not in visited:
                        queue.append(dep_pkg_name)

    # Resolve all binary targets (explicit [[bin]] + Cargo autobins) for the -p packages.
    resolved_bins: set[str] = set()
    for pkg_name in packages:
        pkg_dir, manifest = pkg_by_name[pkg_name]
        explicit_paths: set[str] = set()
        for bin_entry in manifest.get("bin", []):
            bin_name = bin_entry["name"]
            resolved_bins.add(f"target/release/{bin_name}")
            if "path" in bin_entry:
                explicit_paths.add(Path(bin_entry["path"]).as_posix())
            else:
                explicit_paths.add(f"src/bin/{bin_name}.rs")
                explicit_paths.add(f"src/bin/{bin_name}/main.rs")
                if bin_name == pkg_name:
                    explicit_paths.add("src/main.rs")

        if manifest.get("package", {}).get("autobins", True):
            if (pkg_dir / "src/main.rs").is_file() and "src/main.rs" not in explicit_paths:
                resolved_bins.add(f"target/release/{pkg_name}")
            src_bin_dir = pkg_dir / "src/bin"
            if src_bin_dir.is_dir():
                for rs_file in sorted(src_bin_dir.glob("*.rs")):
                    rel = f"src/bin/{rs_file.name}"
                    if rel not in explicit_paths:
                        resolved_bins.add(f"target/release/{rs_file.stem}")
                for main_rs in sorted(src_bin_dir.glob("*/main.rs")):
                    rel = f"src/bin/{main_rs.parent.name}/main.rs"
                    if rel not in explicit_paths:
                        resolved_bins.add(f"target/release/{main_rs.parent.name}")

    return resolved_bins, resolved_crates


def _parse_safety_tools_srcs_crates(common_mk_text: str) -> tuple[set[str], set[str]]:
    """Return (cargo_toml_crates, src_dir_crates) listed in SAFETY_TOOLS_SRCS in mk/common.mk."""
    lines = common_mk_text.splitlines()
    for idx, line in enumerate(lines):
        if line.startswith("SAFETY_TOOLS_SRCS"):
            definition = _join_make_continuations(lines, idx)
            cargo_toml_crates = set(
                re.findall(r"crates/([A-Za-z0-9_-]+)/Cargo\.toml", definition)
            )
            src_dir_crates = set(re.findall(r"crates/([A-Za-z0-9_-]+)/src\b", definition))
            return cargo_toml_crates, src_dir_crates
    raise AssertionError("Could not find SAFETY_TOOLS_SRCS definition in mk/common.mk")


def _parse_cached_release_bins(action_yml_text: str) -> set[str]:
    """Return all 'target/release/...' entries cached by toolchain-cache/action.yml."""
    return set(re.findall(r"'(target/release/[A-Za-z0-9_-]+)'", action_yml_text))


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
        "generate-sbom.py",
        "cache-stamps.py",
        "lsl-to-ld.py",
        "rlink-to-ld.py",
        "cargo-stack-check.sh",
        "verify-tricore-flash-elf.py",
        "clang-tidy-report.py",
        "clippy-report.py",
        "run-qkit.py",
        "verify-traceability.py",
        "test-fls-validation.py",
        "test-core-alloc.py",
        "audit-target-libs.py",
        "cli_util.py",
        "qemu_util.py",
        "elf32_util.py",
        "rustauto_tools/__init__.py",
        "rustauto_tools/compliance.py",
    ):
        dst = workspace / "scripts" / script_name
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT_DIR / "scripts" / script_name, dst)

    for val_file in (
        "val_fls_suite.rs",
        "val_fls_panic_abort.rs",
        "val_fls_stack_canary.rs",
        "val_compiler_builtins.rs",
        "val_core_alloc_suite.rs",
        "nostd_test_harness.rs",
    ):
        dst = workspace / "tests" / "validation" / val_file
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT_DIR / "tests" / "validation" / val_file, dst)

    for rel_dir in (
        "crates/rustauto-profiler-builtins/src",
        "crates/rustauto-atomic64/src",
        "crates/rustauto-rh850/src",
        "crates/rustauto-tricore/src",
        *(f"crates/{crate}" for crate in SAFETY_TOOL_CRATES),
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

    def test_editing_rustauto_bmhd_invalidates_safety_tools_and_triggers_rebuild(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-cache-bmhd-") as td:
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

            bmhd_src = ws / "crates/rustauto-bmhd/src/lib.rs"
            bmhd_src.write_text(
                bmhd_src.read_text(encoding="utf-8") + "\n// modified bmhd\n",
                encoding="utf-8",
            )

            rest = subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "restore", "--root", str(ws)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(rest.returncode, 0, msg=rest.stderr)
            self.assertIn("invalidated: safety-tools, install-toolchain", rest.stdout)

            safety_out = _run_make_dry_run(ws, ["build-safety-tools"])
            self.assertIn("cargo build --offline --release", safety_out)

            rh850_out = _run_make_dry_run(ws, ["build-rh850-hal"])
            self.assertNotIn("--crate-name rustauto_rh850", rh850_out)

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
        cache_idx = ci_text.index("id: compiler-cache")
        sync_idx = ci_text.index("bash scripts/sync-upstream.sh --confirm")
        self.assertLess(
            cache_idx,
            sync_idx,
            msg="compiler-cache must run before scripts/sync-upstream.sh --confirm in build-compiler",
        )
        self.assertIn(
            "- name: Sync Pinned Upstream LLVM 22.1.8 & Rust 1.101.0\n"
            "        if: steps.compiler-cache.outputs.cache-hit != 'true'\n"
            "        run: bash scripts/sync-upstream.sh --confirm",
            ci_text,
            msg="sync-upstream.sh must be gated on compiler-cache miss",
        )
        self.assertIn(
            'run: make -j"$(nproc)" all',
            ci_text,
            msg="host-fast should invoke parallel make -j\"$(nproc)\" all",
        )
        self.assertEqual(
            ci_text.count('make -j"$(nproc)" LLC=build/llvm-rustc/bin/llc'),
            5,
            msg="All five compiler/qualification/packaging make steps should invoke parallel make -j\"$(nproc)\"",
        )

        trigger_step_match = re.search(
            r"(?ms)^      - name: Detect Qualification Trigger\n(.*?)(?=^      - name:|^  \S|\Z)",
            ci_text,
        )
        self.assertIsNotNone(
            trigger_step_match,
            msg="Detect Qualification Trigger step missing in rustauto-ci.yml",
        )
        assert trigger_step_match is not None
        trigger_match = re.search(r"grep -qE '([^']+)'", trigger_step_match.group(1))
        self.assertIsNotNone(
            trigger_match,
            msg="Detect Qualification Trigger path filter regex missing in rustauto-ci.yml",
        )
        assert trigger_match is not None
        trigger_re = re.compile(trigger_match.group(1))
        for matched_path in (
            "scripts/install-toolchain.sh",
            "scripts/cache-stamps.py",
            "scripts/rustauto_tools/compliance.py",
            "scripts/rustauto_tools/__init__.py",
            "scripts/nested/helper.sh",
        ):
            self.assertIsNotNone(
                trigger_re.search(matched_path),
                msg=f"Qualification trigger regex must match {matched_path}",
            )
        for skipped_path in (
            "docs/README.md",
            "scripts/README.md",
            "scripts/__pycache__/compliance.cpython-312.pyc",
        ):
            self.assertIsNone(
                trigger_re.search(skipped_path),
                msg=f"Qualification trigger regex must not match {skipped_path}",
            )

        tc_action = (ROOT_DIR / ".github/actions/toolchain-cache/action.yml").read_text(encoding="utf-8")
        self.assertNotIn(
            "github.run_id",
            tc_action,
            msg="toolchain-cache/action.yml must not reference github.run_id in CACHE_KEY",
        )
        self.assertNotIn(
            "github.run_attempt",
            tc_action,
            msg="toolchain-cache/action.yml must not reference github.run_attempt in CACHE_KEY",
        )
        for needle in (
            "'build/stamps'",
            *(f"'{bin_path}'" for bin_path in SAFETY_TOOL_BINS),
            "outputs:",
            "cache-hit:",
            "cache|save|restore",
            "python3 scripts/cache-stamps.py key --compiler-key",
            "restore-keys:",
            "inputs.mode == 'cache' && steps.cache.outputs.cache-matched-key != ''",
            "fail-on-cache-miss: true",
            "python3 scripts/cache-stamps.py record",
            "python3 scripts/cache-stamps.py restore",
        ):
            self.assertIn(needle, tc_action)

        # Verify build-compiler checks compiler-cache and toolchain-cache before setup/disk/sccache/sync,
        # skips setup on double cache hit, and gates Make + save on cache-hit != 'true'.
        tc_restore_idx = ci_text.index("id: toolchain-cache")
        sccache_idx = ci_text.index("- name: Setup sccache")
        setup_idx = ci_text.index("- name: Install Build & Verification Dependencies")
        free_disk_idx = ci_text.index("- name: Free Runner Disk Space", cache_idx)
        make_build_idx = ci_text.index("- name: Build Shared Sysroot, C/C++ Runtime, Safety CLIs & Staged Toolchain")
        tc_save_idx = ci_text.index("- name: Save Staged Sysroot, C/C++ Runtime & Toolchain Cache")
        self.assertLess(cache_idx, tc_restore_idx)
        self.assertLess(tc_restore_idx, sccache_idx)
        self.assertLess(sccache_idx, setup_idx)
        self.assertLess(setup_idx, free_disk_idx)
        self.assertLess(free_disk_idx, sync_idx)
        self.assertLess(sync_idx, make_build_idx)
        self.assertLess(make_build_idx, tc_save_idx)
        self.assertIn(
            "- name: Restore Staged Sysroot, C/C++ Runtime & Toolchain Cache\n"
            "        id: toolchain-cache\n"
            "        if: steps.compiler-cache.outputs.cache-hit == 'true'\n"
            "        uses: ./.github/actions/toolchain-cache\n"
            "        with:\n"
            "          mode: cache",
            ci_text,
            msg="build-compiler toolchain-cache restore must run right after compiler-cache when compiler-cache hits",
        )
        miss_cond = "steps.compiler-cache.outputs.cache-hit != 'true' || steps.toolchain-cache.outputs.cache-hit != 'true'"
        self.assertIn(
            f"- name: Setup sccache\n        if: {miss_cond}",
            ci_text,
            msg="build-compiler Setup sccache must be skipped on double cache hit",
        )
        self.assertIn(
            "- name: Install Build & Verification Dependencies\n"
            f"        if: {miss_cond}\n"
            "        uses: ./.github/actions/setup-llvm-rust\n"
            "        with:\n"
            "          llvm-mode: ${{ steps.compiler-cache.outputs.cache-hit == 'true' && 'none' || 'full' }}\n"
            '          install-rust: "true"\n'
            '          install-clippy: "false"',
            ci_text,
            msg="build-compiler setup-llvm-rust must be skipped on double cache hit and use llvm-mode none on compiler-cache hit",
        )
        self.assertIn(
            f"- name: Free Runner Disk Space\n        if: {miss_cond}",
            ci_text,
            msg="build-compiler Free Runner Disk Space must be skipped on double cache hit",
        )
        self.assertIn(
            "- name: Build Shared Sysroot, C/C++ Runtime, Safety CLIs & Staged Toolchain\n"
            "        if: steps.toolchain-cache.outputs.cache-hit != 'true'\n"
            "        env:\n"
            "          SAFETY_TOOLS_RUSTC_WRAPPER: sccache",
            ci_text,
            msg="build-compiler Make step must be gated on toolchain-cache miss and enable sccache for safety-tools",
        )
        self.assertIn(
            "- name: Save Staged Sysroot, C/C++ Runtime & Toolchain Cache\n"
            "        if: steps.toolchain-cache.outputs.cache-hit != 'true'\n"
            "        uses: ./.github/actions/toolchain-cache\n"
            "        with:\n"
            "          mode: save",
            ci_text,
            msg="build-compiler toolchain-cache save must be gated on exact cache miss",
        )

        # Verify lint job caches Cargo lint artifacts with pinned actions/cache SHA and runs parallel make lint.
        lint_start = ci_text.index("  lint:")
        host_fast_start = ci_text.index("  host-fast:")
        lint_block = ci_text[lint_start:host_fast_start]
        self.assertIn('run: make -j"$(nproc)" lint', lint_block)
        self.assertIn("uses: actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0", lint_block)
        self.assertIn("target/", lint_block)
        self.assertIn("crates/rustauto-atomic64/target/", lint_block)
        self.assertNotIn(
            "~/.cargo/",
            lint_block,
            msg="lint cache must not include dead ~/.cargo/* paths (workspace has zero external crates)",
        )
        self.assertNotIn(
            "restore-keys:",
            lint_block,
            msg="lint cache must use exact-key caching without restore-keys to prevent unbounded target/ growth",
        )

        # Verify per-job setup-llvm-rust parameterization across host-fast and downstream jobs.
        build_compiler_start_idx = ci_text.index("  build-compiler:")
        validate_rustc_start_idx = ci_text.index("  validate-rustc-isa:")
        validate_clang_start_idx = ci_text.index("  validate-clang-runtime-and-fuzz:")
        package_start_idx = ci_text.index("  package-artifacts:")
        qual_suite_start_idx = ci_text.index("  qualification-suite:")

        host_fast_block = ci_text[host_fast_start:build_compiler_start_idx]
        self.assertIn('llvm-mode: full\n          install-rust: "true"\n          install-clippy: "false"', host_fast_block)

        validate_rustc_block = ci_text[validate_rustc_start_idx:validate_clang_start_idx]
        self.assertIn('llvm-mode: tools-only\n          install-rust: "true"\n          install-clippy: "false"', validate_rustc_block)

        validate_clang_block = ci_text[validate_clang_start_idx:package_start_idx]
        self.assertIn('llvm-mode: tools-only\n          install-rust: "true"\n          install-clippy: "false"', validate_clang_block)

        package_block = ci_text[package_start_idx:qual_suite_start_idx]
        self.assertIn('llvm-mode: tools-only\n          install-rust: "false"\n          install-clippy: "false"', package_block)

        cc_action = (ROOT_DIR / ".github/actions/compiler-cache/action.yml").read_text(encoding="utf-8")
        for needle in (
            "rustauto-compiler-v9-",
            "'scripts/sync-upstream.sh'",
            "'upstream/llvm-project/compiler-rt/lib/builtins'",
            "'upstream/llvm-project/llvm/utils/lit'",
            "'upstream/rust/library'",
            "'upstream/rust/src/etc'",
        ):
            self.assertIn(needle, cc_action)

        tc_ck_match = re.search(r"^\s*COMPILER_CACHE_KEY:\s*(.+)$", tc_action, re.MULTILINE)
        cc_ck_match = re.search(r"^\s*CACHE_KEY:\s*(.+)$", cc_action, re.MULTILINE)
        self.assertIsNotNone(tc_ck_match, msg="COMPILER_CACHE_KEY missing in toolchain-cache/action.yml")
        self.assertIsNotNone(cc_ck_match, msg="CACHE_KEY missing in compiler-cache/action.yml")
        assert tc_ck_match is not None and cc_ck_match is not None
        self.assertEqual(
            tc_ck_match.group(1).strip(),
            cc_ck_match.group(1).strip(),
            msg="COMPILER_CACHE_KEY in toolchain-cache must match CACHE_KEY in compiler-cache",
        )
        self.assertNotIn(
            "'rustauto-toolchain-v1-'",
            tc_action,
            msg="toolchain-cache restore-keys must not fall back across compiler keys",
        )

        # Verify build-compiler installs patchelf and provisions pinned FFI tools matching install-toolchain.sh.
        install_tc_text = (ROOT_DIR / "scripts/install-toolchain.sh").read_text(encoding="utf-8")
        bindgen_ver_match = re.search(r'^BINDGEN_CLI_VERSION="([^"]+)"$', install_tc_text, re.MULTILINE)
        cbindgen_ver_match = re.search(r'^CBINDGEN_VERSION="([^"]+)"$', install_tc_text, re.MULTILINE)
        self.assertIsNotNone(bindgen_ver_match, msg="BINDGEN_CLI_VERSION missing in scripts/install-toolchain.sh")
        self.assertIsNotNone(cbindgen_ver_match, msg="CBINDGEN_VERSION missing in scripts/install-toolchain.sh")
        assert bindgen_ver_match is not None and cbindgen_ver_match is not None
        bindgen_ver = bindgen_ver_match.group(1)
        cbindgen_ver = cbindgen_ver_match.group(1)

        build_compiler_start = ci_text.index("  build-compiler:")
        validate_rustc_start = ci_text.index("  validate-rustc-isa:")
        build_compiler_block = ci_text[build_compiler_start:validate_rustc_start]
        apt_match = re.search(r"^\s*extra-apt-packages:\s*(.+)$", build_compiler_block, re.MULTILINE)
        self.assertIsNotNone(apt_match, msg="extra-apt-packages missing in build-compiler")
        assert apt_match is not None
        self.assertIn(
            "patchelf",
            apt_match.group(1).split(),
            msg="build-compiler must install patchelf for set_relocatable_rpath",
        )

        cc_cache_uses_match = re.search(
            r"^\s*uses:\s*(actions/cache@[0-9a-f]{40})\b",
            cc_action,
            re.MULTILINE,
        )
        self.assertIsNotNone(cc_cache_uses_match, msg="Pinned actions/cache SHA missing in compiler-cache/action.yml")
        assert cc_cache_uses_match is not None
        pinned_cache_action = cc_cache_uses_match.group(1)

        expected_ffi_key = (
            f"rustauto-ffi-tools-v1-bindgen{bindgen_ver}-cbindgen{cbindgen_ver}"
            "-${{ runner.os }}-${{ runner.arch }}"
        )
        expected_ffi_cache_step = (
            f"      - name: Cache Pinned FFI Tools (bindgen {bindgen_ver} & cbindgen {cbindgen_ver})\n"
            "        id: ffi-tools-cache\n"
            "        if: steps.toolchain-cache.outputs.cache-hit != 'true'\n"
            f"        uses: {pinned_cache_action} # v6.1.0\n"
            "        with:\n"
            "          path: build/ffi-tools\n"
            f"          key: {expected_ffi_key}"
        )
        self.assertIn(
            expected_ffi_cache_step,
            build_compiler_block,
            msg="build-compiler must cache build/ffi-tools with pinned actions/cache SHA and matching FFI versions",
        )
        expected_ffi_install_step = (
            f"      - name: Install Pinned FFI Tools (bindgen {bindgen_ver} & cbindgen {cbindgen_ver})\n"
            "        if: steps.toolchain-cache.outputs.cache-hit != 'true' && steps.ffi-tools-cache.outputs.cache-hit != 'true'\n"
            "        run: |\n"
            "          mkdir -p build/ffi-tools\n"
            "          (\n"
            "            cd /tmp\n"
            '            RUSTFLAGS="-C link-arg=-Wl,-rpath,\\$ORIGIN/../lib" \\\n'
            f'              cargo install --locked --root "${{GITHUB_WORKSPACE}}/build/ffi-tools" --version {bindgen_ver} bindgen-cli\n'
            '            RUSTFLAGS="-C link-arg=-Wl,-rpath,\\$ORIGIN/../lib" \\\n'
            f'              cargo install --locked --root "${{GITHUB_WORKSPACE}}/build/ffi-tools" --version {cbindgen_ver} cbindgen\n'
            "          )"
        )
        self.assertIn(
            expected_ffi_install_step,
            build_compiler_block,
            msg="build-compiler must install pinned bindgen-cli and cbindgen into build/ffi-tools on cache miss",
        )

        ffi_cache_idx = ci_text.index("id: ffi-tools-cache")
        ffi_install_idx = ci_text.index(
            f"- name: Install Pinned FFI Tools (bindgen {bindgen_ver} & cbindgen {cbindgen_ver})"
        )
        self.assertLess(tc_restore_idx, ffi_cache_idx)
        self.assertLess(ffi_cache_idx, ffi_install_idx)
        self.assertLess(ffi_install_idx, make_build_idx)

        step_blocks = re.findall(
            r"(?ms)^      - name: ([^\n]+)\n(.*?)(?=^      - name:|^  \S|\Z)",
            ci_text,
        )
        upload_steps: dict[str, str] = {}
        for step_name, step_body in step_blocks:
            if re.search(r"^\s+uses:\s+actions/upload-artifact@", step_body, re.MULTILINE):
                upload_steps[step_name] = step_body
                retention_match = re.search(
                    r"^\s+retention-days:\s*(\d+)\s*(?:#.*)?$",
                    step_body,
                    re.MULTILINE,
                )
                self.assertIsNotNone(
                    retention_match,
                    msg=f"Upload step '{step_name}' must define an explicit integer retention-days",
                )
                assert retention_match is not None
                self.assertGreater(
                    int(retention_match.group(1)),
                    0,
                    msg=f"Upload step '{step_name}' retention-days must be positive",
                )

        self.assertEqual(
            set(upload_steps),
            {
                "Upload Reproducibility Artifacts",
                "Upload Qualification Artifacts",
                "Upload Release & Toolchain Artifacts",
            },
            msg="Unexpected set of actions/upload-artifact steps in rustauto-ci.yml",
        )
        release_upload_body = upload_steps["Upload Release & Toolchain Artifacts"]
        release_if_match = re.search(r"^\s+if:\s*(.+)$", release_upload_body, re.MULTILINE)
        self.assertIsNotNone(
            release_if_match,
            msg="Upload Release & Toolchain Artifacts must define an if: gate",
        )
        assert release_if_match is not None
        release_if_expr = release_if_match.group(1).strip()
        self.assertIn(
            "refs/tags/v",
            release_if_expr,
            msg="Upload Release & Toolchain Artifacts must gate on refs/tags/v",
        )
        self.assertIn(
            "workflow_dispatch",
            release_if_expr,
            msg="Upload Release & Toolchain Artifacts must allow workflow_dispatch",
        )

        # Verify free-runner-disk action defines min-free-gb input, binds it via env:,
        # avoids ${{ inside run:, and checks disk space before removing directories.
        free_disk_action = (ROOT_DIR / ".github/actions/free-runner-disk/action.yml").read_text(
            encoding="utf-8"
        )
        for needle in (
            "inputs:",
            "min-free-gb:",
            'default: "25"',
            "env:",
            "MIN_FREE_GB: ${{ inputs.min-free-gb }}",
            "/usr/share/dotnet",
            "/usr/local/lib/android",
            "/opt/ghc",
            "/opt/hostedtoolcache/CodeQL",
            "/usr/local/share/boost",
            "/usr/share/swift",
            "/usr/local/share/chromium",
        ):
            self.assertIn(needle, free_disk_action)
        run_block_match = re.search(r"(?ms)^\s+run:\s*\|\n(.*)$", free_disk_action)
        self.assertIsNotNone(run_block_match, msg="run: | block missing in free-runner-disk/action.yml")
        assert run_block_match is not None
        self.assertNotIn(
            "${{",
            run_block_match.group(1),
            msg="free-runner-disk/action.yml must not interpolate ${{ inside run:",
        )

        # Verify build-compiler runs free-runner-disk after compiler-cache and toolchain-cache
        # on either cache miss with min-free-gb 50 on compiler miss and 25 on toolchain-only miss.
        expected_build_free_disk = (
            "      - name: Free Runner Disk Space\n"
            "        if: steps.compiler-cache.outputs.cache-hit != 'true' || steps.toolchain-cache.outputs.cache-hit != 'true'\n"
            "        uses: ./.github/actions/free-runner-disk\n"
            "        with:\n"
            "          min-free-gb: ${{ steps.compiler-cache.outputs.cache-hit != 'true' && '50' || '25' }}"
        )
        self.assertIn(
            expected_build_free_disk,
            build_compiler_block,
            msg="build-compiler must gate free-runner-disk on compiler-cache or toolchain-cache miss with 50/25 min-free-gb",
        )
        build_cache_idx = build_compiler_block.index("id: compiler-cache")
        build_tc_cache_idx = build_compiler_block.index("id: toolchain-cache")
        build_free_disk_idx = build_compiler_block.index("- name: Free Runner Disk Space")
        build_sync_idx = build_compiler_block.index("bash scripts/sync-upstream.sh --confirm")
        self.assertLess(
            build_cache_idx,
            build_tc_cache_idx,
            msg="build-compiler must restore compiler-cache before toolchain-cache",
        )
        self.assertLess(
            build_tc_cache_idx,
            build_free_disk_idx,
            msg="build-compiler must restore toolchain-cache before Free Runner Disk Space",
        )
        self.assertLess(
            build_free_disk_idx,
            build_sync_idx,
            msg="build-compiler must run Free Runner Disk Space before sync-upstream.sh",
        )

        # Verify downstream jobs pass conservative min-free-gb thresholds.
        validate_clang_start = ci_text.index("  validate-clang-runtime-and-fuzz:")
        package_start = ci_text.index("  package-artifacts:")
        qual_suite_start = ci_text.index("  qualification-suite:")
        downstream_expectations = (
            ("validate-rustc-isa", ci_text[validate_rustc_start:validate_clang_start], "20"),
            (
                "validate-clang-runtime-and-fuzz",
                ci_text[validate_clang_start:package_start],
                "20",
            ),
            ("package-artifacts", ci_text[package_start:qual_suite_start], "25"),
        )
        for job_name, job_block, threshold in downstream_expectations:
            expected_step = (
                "      - name: Free Runner Disk Space\n"
                "        uses: ./.github/actions/free-runner-disk\n"
                "        with:\n"
                f'          min-free-gb: "{threshold}"'
            )
            self.assertIn(
                expected_step,
                job_block,
                msg=f"{job_name} must pass min-free-gb: {threshold} to free-runner-disk",
            )

    def test_free_runner_disk_action_script_behavior(self) -> None:
        free_disk_action = (ROOT_DIR / ".github/actions/free-runner-disk/action.yml").read_text(
            encoding="utf-8"
        )
        run_block_match = re.search(r"(?ms)^\s+run:\s*\|\n(.*)$", free_disk_action)
        self.assertIsNotNone(run_block_match)
        assert run_block_match is not None
        lines = run_block_match.group(1).splitlines()
        indents = [len(line) - len(line.lstrip(" ")) for line in lines if line.strip()]
        common_indent = min(indents)
        script = "\n".join(line[common_indent:] if len(line) >= common_indent else "" for line in lines)

        for bad_value in ("", "0", "-5", "abc", "05", "25.5"):
            with self.subTest(bad_value=bad_value):
                env = os.environ.copy()
                env["MIN_FREE_GB"] = bad_value
                proc = subprocess.run(
                    ["bash", "-c", script],
                    env=env,
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertNotEqual(proc.returncode, 0)
                self.assertIn("ERROR: min-free-gb must be a positive integer", proc.stderr)

        # Mock df and sudo so we deterministically verify early skip and no sudo invocation.
        with tempfile.TemporaryDirectory(prefix="rustauto-free-disk-") as td:
            bin_dir = Path(td)
            sudo_log = bin_dir / "sudo.log"
            mock_df = bin_dir / "df"
            mock_df.write_text(
                "#!/usr/bin/env bash\n"
                'if [[ "${1:-}" == "-Pk" ]]; then\n'
                '  echo "Filesystem 1024-blocks Used Available Capacity Mounted on"\n'
                '  echo "/dev/root 152043520 41943040 104857600 28% /"\n'
                "else\n"
                '  echo "Filesystem      Size  Used Avail Use% Mounted on"\n'
                '  echo "/dev/root       145G   40G  100G  28% /"\n'
                "fi\n",
                encoding="utf-8",
            )
            mock_df.chmod(0o755)
            mock_sudo = bin_dir / "sudo"
            mock_sudo.write_text(
                "#!/usr/bin/env bash\n"
                f'echo "$@" >> "{sudo_log}"\n'
                "exit 99\n",
                encoding="utf-8",
            )
            mock_sudo.chmod(0o755)

            env = os.environ.copy()
            env["PATH"] = f"{bin_dir}:{env.get('PATH', '')}"
            env["MIN_FREE_GB"] = "25"
            proc = subprocess.run(
                ["bash", "-c", script],
                env=env,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            self.assertIn("Skipping runner disk cleanup: 100 GiB free >= 25 GiB threshold.", proc.stdout)
            self.assertIn("/dev/root", proc.stdout)
            self.assertFalse(sudo_log.exists(), msg="sudo must not be invoked when free space meets threshold")

    def test_restored_downstream_caches_with_bundled_upstream_slices_trigger_zero_rebuilds(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-cache-bundled-") as td:
            ws = Path(td)
            _prepare_mock_workspace(ws)

            rec = subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "record", "--root", str(ws)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(rec.returncode, 0, msg=rec.stderr)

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

            # Simulate restored bundled upstream slices and fresh repo checkout having newer mtimes.
            fresh_ns = time.time_ns()
            for fresh_path in (
                ws / "Cargo.toml",
                ws / "Cargo.lock",
                ws / "crates",
                ws / "runtime",
                ws / "bsp",
                ws / "scripts",
                ws / "upstream/rust/library",
                ws / "upstream/llvm-project/compiler-rt/lib/builtins",
            ):
                _set_tree_mtime(fresh_path, fresh_ns)

            rest = subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "restore", "--root", str(ws)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(rest.returncode, 0, msg=rest.stderr)
            self.assertNotIn("invalidated:", rest.stdout)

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
                    self.assertNotIn("scripts/build-c-runtime.py", out)
                    self.assertNotIn("bash scripts/install-toolchain.sh", out)

        setup_action = (ROOT_DIR / ".github/actions/setup-llvm-rust/action.yml").read_text(
            encoding="utf-8"
        )
        for needle in (
            "--retry ",
            "--retry-delay ",
            "--retry-all-errors",
            "--connect-timeout ",
            "--max-time ",
            "Acquire::Retries=",
            "Acquire::http::Timeout=",
            "Acquire::https::Timeout=",
            "8b2a587ffd672c4687e7581dad4b2f6c1bb2ad6b480cd9771ba2ff48e0b8c75d  $llvm_key",
            "sha256sum -c -",
            "llvm-mode:",
            "install-rust:",
            "install-clippy:",
            "full|tools-only|none",
            "if ! dpkg -s ca-certificates curl gnupg >/dev/null 2>&1; then",
            "llvm_pkgs=(llvm-22 llvm-22-dev llvm-22-tools lld-22 clang-22 binutils python3)",
            "llvm_pkgs=(llvm-22 llvm-22-tools binutils python3)",
            'if [[ "${INSTALL_RUST}" == "true" ]]; then',
            'if [[ "${INSTALL_CLIPPY}" == "true" ]]; then',
        ):
            self.assertIn(needle, setup_action)
        apt_lines = [line.strip() for line in setup_action.splitlines() if "sudo apt-get" in line]
        self.assertGreaterEqual(len(apt_lines), 4)
        for apt_line in apt_lines:
            self.assertTrue(
                apt_line.startswith('sudo apt-get "${apt_opts[@]}"'),
                msg=f"Every apt-get invocation in setup-llvm-rust must pass apt_opts: {apt_line}",
            )

    def test_safety_tools_manifest_make_cache_and_action_parity(self) -> None:
        build_mk = (ROOT_DIR / "mk/build.mk").read_text(encoding="utf-8")
        common_mk = (ROOT_DIR / "mk/common.mk").read_text(encoding="utf-8")
        tc_action = (ROOT_DIR / ".github/actions/toolchain-cache/action.yml").read_text(
            encoding="utf-8"
        )

        packages = _parse_safety_tools_packages(build_mk)
        expected_bins, expected_crates = _resolve_safety_tools_from_manifests(ROOT_DIR, packages)
        make_toml_crates, make_src_crates = _parse_safety_tools_srcs_crates(common_mk)
        action_bins = _parse_cached_release_bins(tc_action)

        self.assertEqual(
            set(SAFETY_TOOL_BINS),
            expected_bins,
            msg="scripts/cache-stamps.py SAFETY_TOOL_BINS drifted from Cargo.toml [[bin]] targets",
        )
        self.assertEqual(
            action_bins,
            expected_bins,
            msg=".github/actions/toolchain-cache/action.yml cached binaries drifted from Cargo.toml",
        )
        self.assertEqual(
            set(SAFETY_TOOL_CRATES),
            expected_crates,
            msg="scripts/cache-stamps.py SAFETY_TOOL_CRATES drifted from transitive path dependencies",
        )
        self.assertEqual(
            make_toml_crates,
            expected_crates,
            msg="mk/common.mk SAFETY_TOOLS_SRCS Cargo.toml list drifted from transitive path dependencies",
        )
        self.assertEqual(
            make_src_crates,
            expected_crates,
            msg="mk/common.mk SAFETY_TOOLS_SRCS src dir list drifted from transitive path dependencies",
        )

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

    def test_parallel_make_target_decomposition(self) -> None:
        proc = subprocess.run(
            ["make", "-p", "-n", "help"],
            cwd=ROOT_DIR,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, msg=proc.stderr)

        prereqs: dict[str, list[str]] = {}
        for line in proc.stdout.splitlines():
            if not line or line.startswith(("#", "\t", " ")) or ":=" in line or "::=" in line:
                continue
            if ":" not in line:
                continue
            lhs, rhs = line.split(":", 1)
            if rhs.startswith("="):
                continue
            target = lhs.strip()
            if not target or " " in target or target.startswith("."):
                continue
            deps = [tok for tok in rhs.split("|", 1)[0].split() if tok]
            prereqs.setdefault(target, []).extend(deps)

        # 1. verify-tblgen: 16 .inc targets depending on single intrinsics stamp
        tblgen_deps = prereqs.get("verify-tblgen", [])
        expected_tblgen_modes = (
            "register-info",
            "callingconv",
            "instr-info",
            "subtarget",
            "asm-writer",
            "emitter",
            "dag-isel",
            "disasm",
        )
        expected_tblgen = [
            f"build/tblgen/{arch}/{arch}Gen{mode}.inc"
            for arch in ("TriCore", "RH850")
            for mode in expected_tblgen_modes
        ]
        for inc in expected_tblgen:
            self.assertIn(inc, tblgen_deps)
            self.assertIn("build/tblgen/inc/.intrinsics.stamp", prereqs.get(inc, []))

        # 2. test-opt-levels: 18 per-(target, opt) stamp targets
        opt_deps = prereqs.get("test-opt-levels", [])
        for tgt in SYSROOT_TARGETS:
            for opt in ("0", "2", "z"):
                self.assertIn(f"build/rustc/opt_matrix/.opt_{tgt}-O{opt}.stamp", opt_deps)

        # 3. test-validation: atomics, repro sha256 (18 fragments), 12 CoreMark objs, 5 ELFs
        val_deps = prereqs.get("test-validation", [])
        self.assertIn("build/validation/.val_atomics_tricore.stamp", val_deps)
        self.assertIn("build/validation/.val_atomics_rh850.stamp", val_deps)
        self.assertIn("build/validation/reproducibility.sha256", val_deps)
        repro_deps = prereqs.get("build/validation/reproducibility.sha256", [])
        expected_repro_fragments = [
            f"build/validation/val_sem_{tgt}_O{opt}.sha256"
            for tgt in SYSROOT_TARGETS
            for opt in ("0", "2", "z")
        ]
        self.assertEqual(repro_deps, expected_repro_fragments)
        for tgt in SYSROOT_TARGETS:
            self.assertIn(f"build/validation/val_coremark_{tgt}_O2.o", val_deps)
            self.assertIn(f"build/validation/val_coremark_{tgt}_Oz.o", val_deps)
        for opt in ("0", "2", "z"):
            self.assertIn(f"build/validation/val_core_semantics_O{opt}.elf", val_deps)
        for opt in ("2", "z"):
            self.assertIn(f"build/validation/val_coremark_O{opt}.elf", val_deps)

        # 4. Cargo demos: 22 independent per-target ELFs with isolated CARGO_TARGET_DIR
        std_targets = (
            "tricore-tc162-unknown-rustauto-eabi",
            "tricore-tc18-unknown-rustauto-eabi",
            "rh850-g3m-unknown-rustauto-eabi",
            "rh850-g4mh-unknown-rustauto-eabi",
        )
        for tgt in SYSROOT_TARGETS:
            self.assertIn(
                f"build/cargo-example/{tgt}/release/cargo-nostd-demo",
                prereqs.get("test-cargo-example", []),
            )
            self.assertIn(
                f"build/cargo-c-ffi/{tgt}/release/cargo-c-ffi-demo",
                prereqs.get("test-cargo-c-ffi", []),
            )
            self.assertIn(
                f"build/cargo-multicore/{tgt}/release/cargo-multicore-demo",
                prereqs.get("test-cargo-multicore", []),
            )
        for tgt in std_targets:
            self.assertIn(
                f"build/cargo-std-example/{tgt}/release/cargo-std-demo",
                prereqs.get("test-cargo-std-example", []),
            )

        # 5. test-cmake-example: 6 per-(cpu, abi) ELFs + host_demo, using -j1
        cmake_deps = prereqs.get("test-cmake-example", [])
        self.assertIn("build/cmake-demo/host_demo", cmake_deps)
        for bdir in ("tc37x", "tc49x", "rh850g3m", "rh850g4mh", "rh850g3m-ccrh", "rh850g4mh-ccrh"):
            self.assertIn(f"build/cmake-demo/{bdir}/cmake_cpp_demo.elf", cmake_deps)

        # 6. test-c-runtime-host: 18 per-test targets backed by 11 object targets
        crt_deps = prereqs.get("test-c-runtime-host", [])
        self.assertGreaterEqual(len(crt_deps), 18)
        for obj in (
            "stdlib.o",
            "stdio.o",
            "crt_start.o",
            "stdlib_irqhook.o",
            "stdio_irqhook.o",
            "cxxabi_irqhook.o",
            "math.o",
            "time.o",
            "fenv.o",
            "wchar.o",
            "mutex.o",
        ):
            self.assertIn(f"build/c-runtime-host/{obj}", prereqs)

        # 7. test-python-host: 10 per-suite Make prerequisites
        py_deps = prereqs.get("test-python-host", [])
        self.assertGreaterEqual(len(py_deps), 10)
        for dep in py_deps:
            self.assertTrue(dep.startswith("test-python-host-"))

        # 8. test-lto: 12 cross ELFs + 3 host binaries, with FFI .bc.o dependencies
        lto_deps = prereqs.get("test-lto", [])
        self.assertNotIn("test-link", lto_deps)
        self.assertIn("install-toolchain", lto_deps)
        expected_lto_c_cpp_elfs = [
            f"build/clang-lto/{stem}_{mode}.elf"
            for mode in ("flto", "fltothin")
            for stem in ("c_tc37", "c_tc49", "c_rh850", "cpp_tc37", "cpp_rh850")
        ]
        expected_lto_ffi_elfs = [
            "build/clang-lto/ffi_tc37_thinlto.elf",
            "build/clang-lto/ffi_rh850_thinlto.elf",
        ]
        expected_lto_host_bins = [
            "build/clang-lto/host_c",
            "build/clang-lto/host_cpp",
            "build/clang-lto/ffi_host",
        ]
        for dep in expected_lto_c_cpp_elfs + expected_lto_ffi_elfs + expected_lto_host_bins:
            self.assertIn(dep, lto_deps)
        for elf in expected_lto_c_cpp_elfs + expected_lto_ffi_elfs:
            self.assertIn("build/stamps/install-toolchain.stamp", prereqs.get(elf, []))
        self.assertIn(
            "build/clang-lto/ffi_c_tc37.bc.o",
            prereqs.get("build/clang-lto/ffi_tc37_thinlto.elf", []),
        )
        self.assertIn(
            "build/clang-lto/ffi_c_rh850.bc.o",
            prereqs.get("build/clang-lto/ffi_rh850_thinlto.elf", []),
        )
        self.assertIn(
            "build/stamps/install-toolchain.stamp",
            prereqs.get("build/clang-lto/ffi_c_tc37.bc.o", []),
        )
        self.assertIn(
            "build/stamps/install-toolchain.stamp",
            prereqs.get("build/clang-lto/ffi_c_rh850.bc.o", []),
        )

        # 9. test-package-standalone: 22 per-target ELFs depending on single unpack stamp
        pkg_standalone_deps = prereqs.get("test-package-standalone", [])
        self.assertIn("package-toolchain", pkg_standalone_deps)
        self.assertIn(
            "package-toolchain",
            prereqs.get("build/package-standalone/.unpacked.stamp", []),
        )
        expected_pkg_standalone_elfs = (
            [
                f"build/package-standalone/cargo-nostd-demo/{tgt}/release/cargo-nostd-demo"
                for tgt in SYSROOT_TARGETS
            ]
            + [
                f"build/package-standalone/cargo-c-ffi-demo/{tgt}/release/cargo-c-ffi-demo"
                for tgt in SYSROOT_TARGETS
            ]
            + [
                f"build/package-standalone/cargo-multicore-demo/{tgt}/release/cargo-multicore-demo"
                for tgt in SYSROOT_TARGETS
            ]
            + [
                f"build/package-standalone/cargo-std-demo/{tgt}/release/cargo-std-demo"
                for tgt in std_targets
            ]
        )
        self.assertEqual(len(expected_pkg_standalone_elfs), 22)
        for elf in expected_pkg_standalone_elfs:
            self.assertIn(elf, pkg_standalone_deps)
            self.assertIn("build/package-standalone/.unpacked.stamp", prereqs.get(elf, []))

        # 10. fmt-check and lint: parallel Make subtarget decomposition
        fmt_check_deps = prereqs.get("fmt-check", [])
        self.assertIn("fmt-check-workspace", fmt_check_deps)
        self.assertIn("fmt-check-profiler-builtins", fmt_check_deps)
        standalone_fmt_deps = [d for d in fmt_check_deps if d.startswith("fmt-check-manifest-")]
        self.assertEqual(len(standalone_fmt_deps), 9)
        self.assertIn("fmt-check-manifest-crates/rustauto-atomic64/Cargo.toml", standalone_fmt_deps)

        lint_deps = prereqs.get("lint", [])
        for expected_lint_dep in (
            "fmt-check",
            "lint-clippy-workspace",
            "lint-clippy-atomic64",
            "lint-ruff",
            "lint-shellcheck",
            "lint-hygiene",
        ):
            self.assertIn(expected_lint_dep, lint_deps)

        # Verify dry-run commands for Cargo target-dir isolation, CMake -j1, test-lto, and test-package-standalone
        with tempfile.TemporaryDirectory(prefix="rustauto-dryrun-decomp-") as td:
            ws = Path(td)
            _prepare_mock_workspace(ws)
            cargo_out = _run_make_dry_run(
                ws,
                [
                    "test-cargo-example",
                    "test-cargo-std-example",
                    "test-cargo-c-ffi",
                    "test-cargo-multicore",
                ],
                extra_args=["-j4"],
            )
            self.assertIn(".target/$t", cargo_out)
            self.assertIn("cargo-multicore-demo", cargo_out)
            cmake_out = _run_make_dry_run(ws, ["test-cmake-example"], extra_args=["-j4"])
            self.assertIn("cmake --build build/cmake-demo/tc37x -j1", cmake_out)
            self.assertNotIn("cmake --build build/cmake-demo/tc37x -j$", cmake_out)
            lto_out = _run_make_dry_run(ws, ["test-lto"], extra_args=["-j4"])
            self.assertIn("build/clang-lto/ffi_c_tc37.bc.o", lto_out)
            self.assertIn("build/clang-lto/ffi_tc37_thinlto.elf", lto_out)
            self.assertIn("scripts/run-qemu-check.py", lto_out)
            self.assertNotIn("tricore_exec_smoke.elf", lto_out)
            self.assertNotIn("rh850_exec_smoke.elf", lto_out)
            pkg_out = _run_make_dry_run(ws, ["test-package-standalone"], extra_args=["-j4"])
            for demo in ("cargo-nostd-demo", "cargo-c-ffi-demo", "cargo-multicore-demo", "cargo-std-demo"):
                self.assertIn(f"build/package-standalone/.target/{demo}/$t", pkg_out)

    def test_reproducibility_sha256_parallel_matches_serial(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-repro-par-") as td:
            ws = Path(td)
            _prepare_mock_workspace(ws)
            fake_rustc = ws / "fake-rustc.sh"
            _write_file(
                fake_rustc,
                (
                    "#!/bin/sh\n"
                    "out=''\n"
                    "tgt=''\n"
                    "opt=''\n"
                    "while [ $# -gt 0 ]; do\n"
                    "  case \"$1\" in\n"
                    "    --target) tgt=\"$2\"; shift 2 ;;\n"
                    "    -C) opt=\"$2\"; shift 2 ;;\n"
                    "    -o) out=\"$2\"; shift 2 ;;\n"
                    "    *) shift ;;\n"
                    "  esac\n"
                    "done\n"
                    "printf '%s:%s\\n' \"$tgt\" \"$opt\" > \"$out\"\n"
                ).encode("utf-8"),
                executable=True,
            )
            old_ns = time.time_ns() - 3600 * 1_000_000_000
            _set_tree_mtime(fake_rustc, old_ns)

            outputs = {}
            for jobs in (1, 4):
                val_dir = ws / "build/validation"
                if val_dir.exists():
                    shutil.rmtree(val_dir)
                proc = subprocess.run(
                    [
                        "make",
                        f"-j{jobs}",
                        f"RUSTC_STAGE1={fake_rustc}",
                        "build/validation/reproducibility.sha256",
                    ],
                    cwd=ws,
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertEqual(proc.returncode, 0, msg=proc.stderr)
                outputs[jobs] = (val_dir / "reproducibility.sha256").read_text(encoding="utf-8")

            self.assertEqual(outputs[4], outputs[1])
            lines = outputs[4].splitlines()
            self.assertEqual(len(lines), 18)
            expected_names = [
                f"val_sem_{tgt}_O{opt}_a.o"
                for tgt in SYSROOT_TARGETS
                for opt in ("0", "2", "z")
            ]
            actual_names = [line.split()[-1] for line in lines]
            self.assertEqual(actual_names, expected_names)

    def test_cache_key_content_addressing_and_invalidation(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-cache-key-") as td:
            ws = Path(td)
            _prepare_mock_workspace(ws)

            def _run_key(compiler_key: str) -> str:
                proc = subprocess.run(
                    [
                        sys.executable,
                        str(ws / "scripts/cache-stamps.py"),
                        "key",
                        "--root",
                        str(ws),
                        "--compiler-key",
                        compiler_key,
                    ],
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertEqual(proc.returncode, 0, msg=proc.stderr)
                digest = proc.stdout.strip()
                self.assertEqual(len(digest), 64)
                return digest

            key_a = _run_key("rustauto-compiler-v8-aaa")
            key_a_repeat = _run_key("rustauto-compiler-v8-aaa")
            self.assertEqual(key_a, key_a_repeat)

            # Changing compiler_key must change the digest.
            key_b = _run_key("rustauto-compiler-v8-bbb")
            self.assertNotEqual(key_a, key_b)

            # Unrelated files and bytecode/target artifacts must not change the digest.
            _write_file(ws / "docs/UNRELATED.md", b"unrelated doc change\n")
            _write_file(ws / "bsp/common/__pycache__/stale.cpython-312.pyc", b"pyc")
            self.assertEqual(_run_key("rustauto-compiler-v8-aaa"), key_a)

            # Modifying a tracked safety-tools source must change the digest.
            src = ws / "crates/rustauto-stack-analyzer/src/main.rs"
            src.write_text(src.read_text(encoding="utf-8") + "\n// change\n", encoding="utf-8")
            key_c = _run_key("rustauto-compiler-v8-aaa")
            self.assertNotEqual(key_c, key_a)

            # Omitting --compiler-key must fail with exit code 2.
            missing = subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "key", "--root", str(ws)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(missing.returncode, 2)

    def test_safety_tools_sccache_wrapper_isolation(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-sccache-iso-") as td:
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

            # Simulate editing one safety CLI crate after prefix-fallback restore.
            cli_src = ws / "crates/rustauto-size/src/main.rs"
            cli_src.write_text(cli_src.read_text(encoding="utf-8") + "\n// edit\n", encoding="utf-8")
            rest = subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "restore", "--root", str(ws)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(rest.returncode, 0, msg=rest.stderr)
            self.assertIn("invalidated: safety-tools, install-toolchain", rest.stdout)

            # Only safety-tools and install-toolchain rebuild, with RUSTC_WRAPPER="sccache" on Cargo.
            inc_out = _run_make_dry_run(
                ws,
                [
                    "build-sysroot",
                    "build-atomic64",
                    "build-rh850-hal",
                    "build-tricore-hal",
                    "build-c-runtime",
                    "build-safety-tools",
                    "install-toolchain",
                ],
                extra_args=["SAFETY_TOOLS_RUSTC_WRAPPER=sccache"],
            )
            self.assertNotIn("--crate-name core", inc_out)
            self.assertNotIn("scripts/build-c-runtime.py", inc_out)
            self.assertIn('RUSTC_WRAPPER="sccache"', inc_out)
            self.assertIn("cargo build --offline --release", inc_out)
            self.assertIn("bash scripts/install-toolchain.sh", inc_out)

            # Empty SAFETY_TOOLS_RUSTC_WRAPPER omits RUSTC_WRAPPER.
            no_wrap_out = _run_make_dry_run(
                ws,
                ["build-safety-tools"],
                extra_args=["SAFETY_TOOLS_RUSTC_WRAPPER="],
            )
            self.assertNotIn("RUSTC_WRAPPER=", no_wrap_out)
            self.assertIn("cargo build --offline --release", no_wrap_out)

            # Stage-1 rustc cross-compilation targets must NEVER set RUSTC_WRAPPER.
            sysroot_out = _run_make_dry_run(
                ws,
                ["build-sysroot", "build-atomic64", "build-rh850-hal", "build-tricore-hal"],
                extra_args=["FORCE=1", "SAFETY_TOOLS_RUSTC_WRAPPER=sccache"],
            )
            self.assertIn("--crate-name core", sysroot_out)
            self.assertNotIn("RUSTC_WRAPPER", sysroot_out)

    def test_mk_build_edit_invalidates_all_groups_and_unlinks_outputs(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-mk-inval-") as td:
            ws = Path(td)
            _prepare_mock_workspace(ws)
            _write_file(ws / "build/toolchain/bin/rustc", b"#!/bin/sh\n", executable=True)

            subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "record", "--root", str(ws)],
                check=True,
                capture_output=True,
            )

            build_mk = ws / "mk/build.mk"
            build_mk.write_text(build_mk.read_text(encoding="utf-8") + "\n# edit\n", encoding="utf-8")

            rest = subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "restore", "--root", str(ws)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(rest.returncode, 0, msg=rest.stderr)
            self.assertIn("Restored timestamps for 0/11 groups", rest.stdout)
            for rel in (
                "build/stamps/safety-tools.stamp",
                "build/stamps/sysroot.stamp",
                "build/stamps/install-toolchain.stamp",
                "target/release/rustauto-size",
            ):
                self.assertFalse((ws / rel).exists(), msg=f"{rel} must be unlinked when invalidated")
            self.assertFalse(
                (ws / "build/toolchain").exists(),
                msg="build/toolchain must be removed when install-toolchain is invalidated",
            )

    def test_embedded_targets_json_edit_invalidates_safety_tools_only(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-targets-json-") as td:
            ws = Path(td)
            _prepare_mock_workspace(ws)
            _write_file(ws / "build/toolchain/bin/rustc", b"#!/bin/sh\n", executable=True)

            def _key() -> str:
                proc = subprocess.run(
                    [
                        sys.executable,
                        str(ws / "scripts/cache-stamps.py"),
                        "key",
                        "--root",
                        str(ws),
                        "--compiler-key",
                        "rustauto-compiler-v8-test",
                    ],
                    text=True,
                    capture_output=True,
                    check=True,
                )
                return proc.stdout.strip()

            key_before = _key()
            subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "record", "--root", str(ws)],
                check=True,
                capture_output=True,
            )

            targets_json = ws / "bsp/common/ld/targets.json"
            targets_json.write_text(
                targets_json.read_text(encoding="utf-8") + "\n",
                encoding="utf-8",
            )

            self.assertNotEqual(_key(), key_before)
            rest = subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "restore", "--root", str(ws)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(rest.returncode, 0, msg=rest.stderr)
            self.assertIn("invalidated: c-runtime, safety-tools, install-toolchain", rest.stdout)
            self.assertIn("sysroot-core", rest.stdout.split("; invalidated:")[0])
            self.assertFalse((ws / "target/release/rustauto-size").exists())
            self.assertFalse((ws / "build/stamps/safety-tools.stamp").exists())
            self.assertFalse((ws / "build/toolchain").exists())
            self.assertTrue((ws / "build/stamps/sysroot.stamp").is_file())

    def test_build_rustc_sccache_wiring_and_deduplicated_x_py(self) -> None:
        embedded_targets = (
            "tricore-tc162-unknown-rustauto-eabi,"
            "tricore-tc18-unknown-rustauto-eabi,"
            "rh850-g3m-unknown-rustauto-eabi,"
            "rh850-g4mh-unknown-rustauto-eabi"
        )
        fake_x_py = (
            "import json, os, pathlib, shutil, sys\n"
            "log_path = pathlib.Path(os.environ['FAKE_XPY_LOG'])\n"
            "records = json.loads(log_path.read_text(encoding='utf-8')) if log_path.exists() else []\n"
            "records.append({\n"
            "    'argv': sys.argv[1:],\n"
            "    'RUSTC_WRAPPER': os.environ.get('RUSTC_WRAPPER'),\n"
            "    'CARGO_INCREMENTAL': os.environ.get('CARGO_INCREMENTAL'),\n"
            "    'BOOTSTRAP_SKIP_TARGET_SANITY': os.environ.get('BOOTSTRAP_SKIP_TARGET_SANITY'),\n"
            "})\n"
            "log_path.write_text(json.dumps(records), encoding='utf-8')\n"
            "stage1 = pathlib.Path('build/x86_64-unknown-linux-gnu/stage1')\n"
            "shutil.rmtree(stage1, ignore_errors=True)\n"
            "stage1.mkdir(parents=True, exist_ok=True)\n"
            "stage1_tools_bin = pathlib.Path('build/x86_64-unknown-linux-gnu/stage1-tools-bin')\n"
            "requested_tools = []\n"
            "if 'clippy' in sys.argv:\n"
            "    requested_tools.extend(('clippy-driver', 'cargo-clippy'))\n"
            "if 'rustfmt' in sys.argv:\n"
            "    requested_tools.extend(('rustfmt', 'cargo-fmt'))\n"
            "if 'rust-analyzer-proc-macro-srv' in sys.argv:\n"
            "    requested_tools.append('rust-analyzer-proc-macro-srv')\n"
            "for tool in requested_tools:\n"
            "    p = stage1_tools_bin / tool\n"
            "    p.parent.mkdir(parents=True, exist_ok=True)\n"
            "    p.write_text('#!/bin/sh\\n', encoding='utf-8')\n"
            "    p.chmod(0o755)\n"
            "targets = []\n"
            "if '--target' in sys.argv:\n"
            "    targets = sys.argv[sys.argv.index('--target') + 1].split(',')\n"
            "for tgt in targets:\n"
            "    lib = stage1 / 'lib/rustlib' / tgt / 'lib'\n"
            "    if 'library/std' in sys.argv:\n"
            "        lib.mkdir(parents=True, exist_ok=True)\n"
            "        (lib / 'libstd-stub.rlib').write_bytes(b'std')\n"
            "    if 'library/proc_macro' in sys.argv and tgt == 'x86_64-unknown-linux-gnu':\n"
            "        lib.mkdir(parents=True, exist_ok=True)\n"
            "        (lib / 'libproc_macro-stub.rlib').write_bytes(b'pm')\n"
        ).encode("utf-8")

        def _make_clean_bin(dest: Path) -> None:
            dest.mkdir(parents=True, exist_ok=True)
            (dest / "python3").symlink_to(sys.executable)
            for cmd in ("bash", "env", "mkdir", "cp", "dirname", "basename", "cat", "rm"):
                src = shutil.which(cmd)
                self.assertIsNotNone(src, msg=f"host utility '{cmd}' must exist")
                assert src is not None
                (dest / cmd).symlink_to(src)

        def _setup_build_rustc_ws(
            ws: Path,
            with_sccache: bool,
            with_ccache: bool = False,
            stats_exit_code: int = 0,
        ) -> tuple[Path, Path, Path, Path]:
            (ws / "scripts").mkdir(parents=True, exist_ok=True)
            shutil.copy2(ROOT_DIR / "scripts/build-rustc.sh", ws / "scripts/build-rustc.sh")
            _write_file(ws / "build/llvm-rustc/bin/llvm-config", b"#!/bin/sh\necho 22.1.8\n", executable=True)
            _write_file(ws / "build/llvm-rustc/bin/lld", b"lld-stub\n", executable=True)
            _write_file(ws / "upstream/rust/x.py", fake_x_py)
            fake_cc = ws / "tools/clang"
            fake_cxx = ws / "tools/clang++"
            _write_file(fake_cc, b"#!/bin/sh\nexit 0\n", executable=True)
            _write_file(fake_cxx, b"#!/bin/sh\nexit 0\n", executable=True)
            clean_bin = ws / "clean-bin"
            _make_clean_bin(clean_bin)
            stats_marker = ws / "sccache-stats.called"
            if with_sccache:
                _write_file(
                    clean_bin / "sccache",
                    (
                        "#!/bin/sh\n"
                        "if [ \"$1\" = \"--show-stats\" ]; then\n"
                        "  echo \"Compile requests 42\"\n"
                        "  echo \"Cache hits 37\"\n"
                        f"  : > \"{stats_marker}\"\n"
                        f"  exit {stats_exit_code}\n"
                        "fi\n"
                    ).encode("utf-8"),
                    executable=True,
                )
            if with_ccache:
                _write_file(clean_bin / "ccache", b"#!/bin/sh\nexit 1\n", executable=True)
            (ws / "home").mkdir(parents=True, exist_ok=True)
            return clean_bin, fake_cc, fake_cxx, stats_marker

        # 1. sccache on PATH (default CI behavior): wires bootstrap.toml ccache = "sccache"
        # without also setting outer RUSTC_WRAPPER (avoiding double-wrapping), plus stats.
        with tempfile.TemporaryDirectory(prefix="rustauto-build-rustc-sccache-") as td:
            ws = Path(td)
            clean_bin, fake_cc, fake_cxx, stats_marker = _setup_build_rustc_ws(ws, with_sccache=True)
            log_path = ws / "xpy-log.json"
            env = {
                "PATH": str(clean_bin),
                "HOME": str(ws / "home"),
                "CC": str(fake_cc),
                "CXX": str(fake_cxx),
                "FAKE_XPY_LOG": str(log_path),
            }
            proc = subprocess.run(
                ["bash", str(ws / "scripts/build-rustc.sh")],
                cwd=ws,
                env=env,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            cfg = tomllib.loads((ws / "upstream/rust/bootstrap.toml").read_text(encoding="utf-8"))
            self.assertEqual(cfg["build"].get("ccache"), "sccache")
            self.assertNotIn(
                "rustc-wrapper",
                cfg["build"],
                msg="Rust 1.101.0 bootstrap denies unknown [build] keys; rustc-wrapper must not be emitted",
            )
            self.assertIs(
                cfg["rust"].get("incremental"),
                False,
                msg="profile = 'compiler' defaults to incremental = true, which disables sccache in Rust 1.101.0 bootstrap",
            )
            records = json.loads(log_path.read_text(encoding="utf-8"))
            self.assertEqual(len(records), 2)
            for rec in records:
                self.assertIsNone(
                    rec["RUSTC_WRAPPER"],
                    msg="outer RUSTC_WRAPPER must be unset when bootstrap.toml sets ccache = 'sccache'",
                )
                self.assertEqual(rec["CARGO_INCREMENTAL"], "0")
                self.assertEqual(rec["BOOTSTRAP_SKIP_TARGET_SANITY"], "1")
            phase1_argv = records[0]["argv"]
            phase2_argv = records[1]["argv"]
            self.assertIn("compiler/rustc", phase1_argv)
            self.assertIn("clippy", phase1_argv)
            self.assertIn("rustfmt", phase1_argv)
            self.assertIn("rust-analyzer-proc-macro-srv", phase1_argv)
            self.assertNotIn("library/std", phase1_argv)
            self.assertNotIn("library/proc_macro", phase1_argv)
            self.assertEqual(phase1_argv[phase1_argv.index("--target") + 1], "x86_64-unknown-linux-gnu")
            self.assertIn("library/std", phase2_argv)
            self.assertIn("library/proc_macro", phase2_argv)
            self.assertEqual(
                phase2_argv[phase2_argv.index("--target") + 1],
                f"x86_64-unknown-linux-gnu,{embedded_targets}",
            )
            self.assertTrue(stats_marker.is_file(), msg="sccache --show-stats must run when sccache is active")
            self.assertIn("Compile requests 42", proc.stdout)
            self.assertTrue(
                (
                    ws
                    / "upstream/rust/build/x86_64-unknown-linux-gnu/stage1/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
                ).is_file()
            )

        # 2. Explicitly disabled via RUSTC_WRAPPER="" even when sccache is on PATH.
        with tempfile.TemporaryDirectory(prefix="rustauto-build-rustc-disabled-") as td:
            ws = Path(td)
            clean_bin, fake_cc, fake_cxx, stats_marker = _setup_build_rustc_ws(ws, with_sccache=True)
            log_path = ws / "xpy-log.json"
            env = {
                "PATH": str(clean_bin),
                "HOME": str(ws / "home"),
                "CC": str(fake_cc),
                "CXX": str(fake_cxx),
                "RUSTC_WRAPPER": "",
                "FAKE_XPY_LOG": str(log_path),
            }
            proc = subprocess.run(
                ["bash", str(ws / "scripts/build-rustc.sh")],
                cwd=ws,
                env=env,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            cfg = tomllib.loads((ws / "upstream/rust/bootstrap.toml").read_text(encoding="utf-8"))
            self.assertNotIn("ccache", cfg["build"])
            records = json.loads(log_path.read_text(encoding="utf-8"))
            self.assertEqual(len(records), 2)
            for rec in records:
                self.assertIsNone(rec["RUSTC_WRAPPER"])
                self.assertEqual(rec["CARGO_INCREMENTAL"], "0")
            self.assertFalse(stats_marker.exists())

        # 3. sccache absent from PATH even when ccache is installed (local contributor workstation):
        # must NOT fall back to ccache = "ccache" (bootstrap passes it to Cargo as RUSTC_WRAPPER=ccache).
        with tempfile.TemporaryDirectory(prefix="rustauto-build-rustc-ccache-only-") as td:
            ws = Path(td)
            clean_bin, fake_cc, fake_cxx, stats_marker = _setup_build_rustc_ws(
                ws, with_sccache=False, with_ccache=True
            )
            log_path = ws / "xpy-log.json"
            env = {
                "PATH": str(clean_bin),
                "HOME": str(ws / "home"),
                "CC": str(fake_cc),
                "CXX": str(fake_cxx),
                "FAKE_XPY_LOG": str(log_path),
            }
            proc = subprocess.run(
                ["bash", str(ws / "scripts/build-rustc.sh")],
                cwd=ws,
                env=env,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            cfg = tomllib.loads((ws / "upstream/rust/bootstrap.toml").read_text(encoding="utf-8"))
            self.assertNotIn("ccache", cfg["build"])
            records = json.loads(log_path.read_text(encoding="utf-8"))
            self.assertEqual(len(records), 2)
            for rec in records:
                self.assertIsNone(rec["RUSTC_WRAPPER"])
            self.assertFalse(stats_marker.exists())

        # 4. Explicit RUSTC_WRAPPER=sccache: passes outer RUSTC_WRAPPER without setting
        # bootstrap.toml ccache (no double-wrapping), and --show-stats failure does not fail the build.
        with tempfile.TemporaryDirectory(prefix="rustauto-build-rustc-explicit-wrapper-") as td:
            ws = Path(td)
            clean_bin, fake_cc, fake_cxx, stats_marker = _setup_build_rustc_ws(
                ws, with_sccache=True, stats_exit_code=2
            )
            log_path = ws / "xpy-log.json"
            env = {
                "PATH": str(clean_bin),
                "HOME": str(ws / "home"),
                "CC": str(fake_cc),
                "CXX": str(fake_cxx),
                "RUSTC_WRAPPER": "sccache",
                "FAKE_XPY_LOG": str(log_path),
            }
            proc = subprocess.run(
                ["bash", str(ws / "scripts/build-rustc.sh")],
                cwd=ws,
                env=env,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            cfg = tomllib.loads((ws / "upstream/rust/bootstrap.toml").read_text(encoding="utf-8"))
            self.assertNotIn("ccache", cfg["build"])
            self.assertIs(cfg["rust"].get("incremental"), False)
            records = json.loads(log_path.read_text(encoding="utf-8"))
            self.assertEqual(len(records), 2)
            for rec in records:
                self.assertEqual(rec["RUSTC_WRAPPER"], "sccache")
            self.assertTrue(stats_marker.is_file())

        # 5. mk/build.mk build-std-sysroot keeps host + embedded targets and CARGO_INCREMENTAL=0.
        with tempfile.TemporaryDirectory(prefix="rustauto-std-sysroot-mk-") as td:
            ws = Path(td)
            _prepare_mock_workspace(ws)
            std_out = _run_make_dry_run(ws, ["build-std-sysroot"])
            self.assertIn('CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"', std_out)
            self.assertIn("python3 x.py build --stage 1 library/std library/proc_macro", std_out)
            self.assertIn(f"--target x86_64-unknown-linux-gnu,{embedded_targets}", std_out)
            self.assertNotIn("RUSTC_WRAPPER", std_out)

    def test_build_c_runtime_atomic_writes_clean_up_temp_files_on_failure(self) -> None:
        mod = _load_module("build-c-runtime.py", "test_bcr_atomic_cleanup_mod")
        with tempfile.TemporaryDirectory(prefix="rustauto-bcr-atomic-") as td:
            root = Path(td)

            # 1. run_atomic_tool: non-zero exit cleans up partial temp output and preserves target.
            out_obj = root / "unit.o"
            out_obj.write_bytes(b"ORIGINAL-OBJ")
            fail_tool_cmd = [
                sys.executable,
                "-c",
                (
                    "import pathlib, sys; "
                    "out = sys.argv[sys.argv.index('-o') + 1]; "
                    "pathlib.Path(out).write_bytes(b'PARTIAL'); "
                    "print('tool-out'); print('tool-err', file=sys.stderr); sys.exit(3)"
                ),
            ]
            with self.assertRaises(RuntimeError) as ctx:
                mod.run_atomic_tool(fail_tool_cmd, str(out_obj))
            self.assertIn("FAILED (3):", str(ctx.exception))
            self.assertIn("stdout:\ntool-out\n", str(ctx.exception))
            self.assertIn("stderr:\ntool-err\n", str(ctx.exception))
            self.assertEqual(out_obj.read_bytes(), b"ORIGINAL-OBJ")
            self.assertEqual([p.name for p in root.iterdir()], ["unit.o"])

            # 2. run_atomic_tool: empty output cleans up 0-byte temp file.
            empty_tool_cmd = [
                sys.executable,
                "-c",
                (
                    "import pathlib, sys; "
                    "out = sys.argv[sys.argv.index('-o') + 1]; "
                    "pathlib.Path(out).write_bytes(b'')"
                ),
            ]
            with self.assertRaises(RuntimeError) as ctx:
                mod.run_atomic_tool(empty_tool_cmd, str(out_obj))
            self.assertIn("Tool produced missing or empty output:", str(ctx.exception))
            self.assertEqual(out_obj.read_bytes(), b"ORIGINAL-OBJ")
            self.assertEqual([p.name for p in root.iterdir()], ["unit.o"])

            # 3. archive_atomic: non-zero exit and empty archive clean up temp file.
            out_ar = root / "libc.a"
            out_ar.write_bytes(b"ORIGINAL-AR")
            fake_ar = root / "fake-ar.py"
            _write_file(
                fake_ar,
                (
                    "#!/usr/bin/env python3\n"
                    "import pathlib, sys\n"
                    "pathlib.Path(sys.argv[2]).write_bytes(b'')\n"
                ).encode("utf-8"),
                executable=True,
            )
            with mock.patch.object(mod, "LLVM_AR", str(fake_ar)):
                with self.assertRaises(RuntimeError) as ctx:
                    mod.archive_atomic(str(out_ar), [str(out_obj)])
            self.assertIn("llvm-ar produced missing or empty archive:", str(ctx.exception))
            self.assertEqual(out_ar.read_bytes(), b"ORIGINAL-AR")
            self.assertEqual(sorted(p.name for p in root.iterdir()), ["fake-ar.py", "libc.a", "unit.o"])

            # 4. save_digest_manifest, copy_file_if_newer, write_text_if_changed clean up on error.
            manifest = root / "digests.json"
            manifest.write_text('{"keep": "1"}\n', encoding="utf-8")
            with mock.patch.object(mod.os, "replace", side_effect=OSError("disk full")):
                with self.assertRaises(OSError):
                    mod.save_digest_manifest(str(manifest), {"new": "2"})
            self.assertEqual(manifest.read_text(encoding="utf-8"), '{"keep": "1"}\n')

            dst_copy = root / "copied.txt"
            dst_copy.write_text("old-copy", encoding="utf-8")
            with mock.patch.object(mod.os, "replace", side_effect=OSError("replace failed")):
                with self.assertRaises(OSError):
                    mod.copy_file_if_newer(str(out_obj), str(dst_copy), force=True)
            self.assertEqual(dst_copy.read_text(encoding="utf-8"), "old-copy")

            dst_text = root / "multilib.yaml"
            dst_text.write_text("old-yaml", encoding="utf-8")
            with mock.patch.object(mod.os, "replace", side_effect=OSError("replace failed")):
                with self.assertRaises(OSError):
                    mod.write_text_if_changed(str(dst_text), "new-yaml", force=True)
            self.assertEqual(dst_text.read_text(encoding="utf-8"), "old-yaml")

            leftover_tmps = [p.name for p in root.iterdir() if ".tmp." in p.name]
            self.assertEqual(leftover_tmps, [])

    def test_cli_util_edit_invalidates_c_runtime_cache_and_make_stamp(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-cli-util-crt-") as td:
            ws = Path(td)
            _prepare_mock_workspace(ws)
            _write_file(ws / "build/toolchain/bin/rustc", b"#!/bin/sh\n", executable=True)

            subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "record", "--root", str(ws)],
                check=True,
                capture_output=True,
            )

            cli_util_path = ws / "scripts/cli_util.py"
            cli_util_path.write_text(
                cli_util_path.read_text(encoding="utf-8") + "\n# invalidate c-runtime\n",
                encoding="utf-8",
            )

            rest = subprocess.run(
                [sys.executable, str(ws / "scripts/cache-stamps.py"), "restore", "--root", str(ws)],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(rest.returncode, 0, msg=rest.stderr)
            self.assertIn("invalidated: c-runtime, install-toolchain", rest.stdout)
            self.assertFalse((ws / "build/stamps/c-runtime.stamp").exists())

            crt_out = _run_make_dry_run(ws, ["build-c-runtime"])
            self.assertIn("python3 scripts/build-c-runtime.py", crt_out)


if __name__ == "__main__":
    unittest.main()
