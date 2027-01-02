#!/usr/bin/env python3
"""Offline CLI contract tests for RustAuto developer scripts and cli_util."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

ROOT_DIR = Path(__file__).resolve().parent.parent
SCRIPTS_DIR = ROOT_DIR / "scripts"
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import cli_util  # noqa: E402

ALL_NINE_SCRIPTS: tuple[tuple[str, list[str]], ...] = (
    ("test-standalone-c.py", [sys.executable, str(SCRIPTS_DIR / "test-standalone-c.py")]),
    ("test-isa.py", [sys.executable, str(SCRIPTS_DIR / "test-isa.py")]),
    ("c-differential-qemu.py", [sys.executable, str(SCRIPTS_DIR / "c-differential-qemu.py")]),
    ("test-mcdc.py", [sys.executable, str(SCRIPTS_DIR / "test-mcdc.py")]),
    ("c-fuzz-qemu.py", [sys.executable, str(SCRIPTS_DIR / "c-fuzz-qemu.py")]),
    ("check-docs.py", [sys.executable, str(SCRIPTS_DIR / "check-docs.py")]),
    ("run-qemu-check.py", [sys.executable, str(SCRIPTS_DIR / "run-qemu-check.py")]),
    ("sync-upstream.sh", ["bash", str(SCRIPTS_DIR / "sync-upstream.sh")]),
    ("cargo-stack-check.sh", ["bash", str(SCRIPTS_DIR / "cargo-stack-check.sh")]),
)


def _run(
    cmd: list[str],
    *,
    env_overrides: dict[str, str] | None = None,
) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    if env_overrides:
        env.update(env_overrides)
    return subprocess.run(
        cmd,
        cwd=ROOT_DIR,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )


def _load_script_module(filename: str, module_name: str):
    spec = importlib.util.spec_from_file_location(module_name, SCRIPTS_DIR / filename)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class TestCliUtil(unittest.TestCase):
    def test_resolve_tool_explicit_paths_and_which(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            exe = bin_dir / "fake-tool"
            exe.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            exe.chmod(exe.stat().st_mode | stat.S_IXUSR)

            non_exe = bin_dir / "not-exe"
            non_exe.write_text("data\n", encoding="utf-8")
            non_exe.chmod(0o644)

            self.assertEqual(cli_util.resolve_tool(exe), str(exe))
            self.assertEqual(cli_util.resolve_tool("bin/fake-tool", root=root), str(exe))
            self.assertIsNone(cli_util.resolve_tool(non_exe))
            self.assertIsNone(cli_util.resolve_tool(bin_dir))
            self.assertIsNone(cli_util.resolve_tool(bin_dir / "missing"))
            self.assertIsNotNone(cli_util.resolve_tool("sh"))
            self.assertIsNone(cli_util.resolve_tool("definitely-not-a-real-cmd-99999"))

    def test_require_tools_exits_with_recovery_hint(self) -> None:
        specs = [
            cli_util.ToolSpec(
                "llvm-mc",
                "/nonexistent/rustauto/llvm-mc",
                "Run 'make build-llvm' first.",
            ),
        ]
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            with self.assertRaises(SystemExit) as ctx:
                cli_util.require_tools(specs)
        self.assertEqual(ctx.exception.code, 1)
        msg = stderr.getvalue()
        self.assertIn("Missing required tool(s):", msg)
        self.assertIn("/nonexistent/rustauto/llvm-mc", msg)
        self.assertIn("make build-llvm", msg)

    def test_resolve_dwarfdump_env_and_path_without_subprocess(self) -> None:
        with mock.patch("subprocess.call", side_effect=AssertionError("must not spawn subprocess")):
            with mock.patch.dict(os.environ, {"LLVM_DWARFDUMP": "/custom/llvm-dwarfdump"}, clear=False):
                self.assertEqual(cli_util.resolve_dwarfdump(), "/custom/llvm-dwarfdump")

            with mock.patch.dict(os.environ, {"LLVM_DWARFDUMP": ""}, clear=False):
                with mock.patch("shutil.which", side_effect=lambda name: "/usr/bin/llvm-dwarfdump-22" if name == "llvm-dwarfdump-22" else None):
                    self.assertEqual(cli_util.resolve_dwarfdump(), "llvm-dwarfdump-22")
                with mock.patch("shutil.which", return_value=None):
                    self.assertEqual(cli_util.resolve_dwarfdump(), "llvm-dwarfdump")

    def test_die_prints_error_and_exits(self) -> None:
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            with self.assertRaises(SystemExit) as ctx:
                cli_util.die("broken input", code=2)
        self.assertEqual(ctx.exception.code, 2)
        self.assertIn("ERROR: broken input", stderr.getvalue())

    def test_find_tool_override_default_and_path_fallback(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            default_exe = root / "default-tool"
            default_exe.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            default_exe.chmod(0o755)
            override_exe = root / "override-tool"
            override_exe.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            override_exe.chmod(0o755)

            self.assertEqual(
                cli_util.find_tool(str(override_exe), str(default_exe), "sh"),
                str(override_exe),
            )
            # Non-existent override must return None rather than falling back
            self.assertIsNone(
                cli_util.find_tool(str(root / "missing"), str(default_exe), "sh"),
            )
            # Default path hit when override is None
            self.assertEqual(
                cli_util.find_tool(None, str(default_exe), "sh"),
                str(default_exe),
            )
            # PATH fallback when default_path does not exist
            self.assertIsNotNone(
                cli_util.find_tool(None, str(root / "missing"), "sh"),
            )
            self.assertIsNone(
                cli_util.find_tool(None, str(root / "missing"), "definitely-not-a-real-cmd-99999"),
            )

    def test_run_checked_success_failure_and_allow_fail(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            ok = cli_util.run_checked([sys.executable, "-c", "print('hello')"], cwd=td)
            self.assertEqual(ok.returncode, 0)
            self.assertEqual(ok.stdout.strip(), "hello")

            fail_cmd = [sys.executable, "-c", "import sys; print('out'); print('err', file=sys.stderr); sys.exit(7)"]
            with self.assertRaises(RuntimeError) as ctx:
                cli_util.run_checked(fail_cmd, cwd=td)
            msg = str(ctx.exception)
            self.assertIn("Command failed (7):", msg)
            self.assertIn("STDOUT:\nout\n", msg)
            self.assertIn("STDERR:\nerr\n", msg)

            allowed = cli_util.run_checked(fail_cmd, cwd=td, allow_fail=True)
            self.assertEqual(allowed.returncode, 7)
            self.assertEqual(allowed.stdout.strip(), "out")
            self.assertEqual(allowed.stderr.strip(), "err")

    def test_find_rustc_precedence_and_missing_handling(self) -> None:
        def _mk_exec(path: Path) -> Path:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            path.chmod(0o755)
            return path

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "prefix"
            stage1 = (
                root
                / "upstream"
                / "rust"
                / "build"
                / "x86_64-unknown-linux-gnu"
                / "stage1"
                / "bin"
                / "rustc"
            )
            toolchain = root / "build" / "toolchain" / "bin" / "rustc"
            prefix_bin = prefix / "bin" / "rustc"

            # Missing tool: required=False returns None, required=True raises RuntimeError.
            self.assertIsNone(cli_util.find_rustc(root, required=False))
            with self.assertRaises(RuntimeError) as ctx:
                cli_util.find_rustc(root)
            self.assertIn("Could not locate RustAuto rustc", str(ctx.exception))

            # Non-executable file is ignored.
            toolchain.parent.mkdir(parents=True, exist_ok=True)
            toolchain.write_text("not executable", encoding="utf-8")
            toolchain.chmod(0o644)
            self.assertIsNone(cli_util.find_rustc(root, required=False))

            # Executable stage1 and toolchain: default prefers toolchain, prefer_stage1 prefers stage1.
            _mk_exec(stage1)
            _mk_exec(toolchain)
            self.assertEqual(cli_util.find_rustc(root), toolchain)
            self.assertEqual(cli_util.find_rustc(root, prefer_stage1=True), stage1)

            # Explicit prefix takes highest precedence even when prefer_stage1=True.
            _mk_exec(prefix_bin)
            self.assertEqual(cli_util.find_rustc(root, prefix), prefix_bin)
            self.assertEqual(cli_util.find_rustc(root, prefix, prefer_stage1=True), prefix_bin)

    def test_find_host_rustc_env_path_cargo_and_custom_error(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            fake_home = Path(td) / "home"
            cargo_rustc = fake_home / ".cargo" / "bin" / "rustc"
            cargo_rustc.parent.mkdir(parents=True, exist_ok=True)
            cargo_rustc.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            cargo_rustc.chmod(0o755)

            # 1. RUSTC env override wins when resolvable via shutil.which.
            with mock.patch.dict(os.environ, {"RUSTC": "/custom/rustc"}, clear=False):
                with mock.patch("shutil.which", side_effect=lambda name: name if name == "/custom/rustc" else None):
                    self.assertEqual(cli_util.find_host_rustc(), "/custom/rustc")

            # 2. PATH fallback when RUSTC unset.
            with mock.patch.dict(os.environ, {"RUSTC": ""}, clear=False):
                with mock.patch("shutil.which", side_effect=lambda name: "/usr/bin/rustc" if name == "rustc" else None):
                    self.assertEqual(cli_util.find_host_rustc(), "/usr/bin/rustc")

            # 3. ~/.cargo/bin/rustc fallback when PATH has no rustc.
            with mock.patch.dict(os.environ, {"RUSTC": ""}, clear=False):
                with mock.patch("shutil.which", return_value=None):
                    with mock.patch("pathlib.Path.home", return_value=fake_home):
                        self.assertEqual(cli_util.find_host_rustc(), str(cargo_rustc))

            # 4. Missing everywhere: purpose and custom error_message.
            empty_home = Path(td) / "empty_home"
            empty_home.mkdir()
            with mock.patch.dict(os.environ, {"RUSTC": ""}, clear=False):
                with mock.patch("shutil.which", return_value=None):
                    with mock.patch("pathlib.Path.home", return_value=empty_home):
                        with self.assertRaises(RuntimeError) as ctx_purpose:
                            cli_util.find_host_rustc(purpose="for differential oracle")
                        self.assertEqual(
                            str(ctx_purpose.exception),
                            "Could not locate host rustc for differential oracle.",
                        )
                        with self.assertRaises(RuntimeError) as ctx_custom:
                            cli_util.find_host_rustc(error_message="custom host rustc error")
                        self.assertEqual(str(ctx_custom.exception), "custom host rustc error")

    def test_find_sysroot_precedence_extra_rlibs_and_missing_handling(self) -> None:
        target = "tricore-tc18-unknown-none-eabi"

        def _populate_sysroot(path: Path, rlibs: tuple[str, ...]) -> Path:
            path.mkdir(parents=True, exist_ok=True)
            for name in rlibs:
                (path / name).write_bytes(b"rlib")
            return path

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            prefix = root / "prefix"
            tc_sys = root / "build" / "toolchain" / "lib" / "rustlib" / target / "lib"
            build_sys = root / "build" / "sysroot" / target
            prefix_sys = prefix / "lib" / "rustlib" / target / "lib"

            self.assertIsNone(cli_util.find_sysroot(root, target, required=False))
            with self.assertRaises(RuntimeError) as ctx:
                cli_util.find_sysroot(root, target)
            self.assertIn(f"Could not locate sysroot for {target}", str(ctx.exception))

            # Incomplete sysroot (missing libcompiler_builtins.rlib) is rejected.
            _populate_sysroot(tc_sys, ("libcore.rlib",))
            self.assertIsNone(cli_util.find_sysroot(root, target, required=False))

            # Complete toolchain and build sysroots: default prefers toolchain, prefer_build_sysroot prefers build/sysroot.
            _populate_sysroot(tc_sys, ("libcore.rlib", "libcompiler_builtins.rlib"))
            _populate_sysroot(build_sys, ("libcore.rlib", "libcompiler_builtins.rlib", "liballoc.rlib"))
            self.assertEqual(cli_util.find_sysroot(root, target), tc_sys)
            self.assertEqual(cli_util.find_sysroot(root, target, prefer_build_sysroot=True), build_sys)

            # require_alloc=True skips tc_sys (no liballoc.rlib) and selects build_sys.
            self.assertEqual(cli_util.find_sysroot(root, target, require_alloc=True), build_sys)

            # extra_rlibs enforces arbitrary additional archive requirements.
            self.assertIsNone(
                cli_util.find_sysroot(root, target, extra_rlibs=("libstd.rlib",), required=False)
            )
            with self.assertRaises(RuntimeError) as ctx_alloc:
                cli_util.find_sysroot(
                    root,
                    "rh850-g4mh-unknown-none-eabi",
                    require_alloc=True,
                )
            self.assertIn("core/alloc sysroot", str(ctx_alloc.exception))

            # Explicit prefix wins over both build/toolchain and build/sysroot.
            _populate_sysroot(prefix_sys, ("libcore.rlib", "libcompiler_builtins.rlib"))
            self.assertEqual(cli_util.find_sysroot(root, target, prefix), prefix_sys)
            self.assertEqual(
                cli_util.find_sysroot(root, target, prefix, prefer_build_sysroot=True),
                prefix_sys,
            )

    def test_find_binary_env_candidates_path_and_post_path(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            env_bin = root / "env_tool"
            env_bin.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            env_bin.chmod(0o755)
            cand_bin = root / "cand_tool"
            cand_bin.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            cand_bin.chmod(0o755)
            post_bin = root / "post_tool"
            post_bin.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            post_bin.chmod(0o755)

            # 1. env_var file override takes precedence over explicit candidates.
            with mock.patch.dict(os.environ, {"TEST_TOOL_BIN": str(env_bin)}, clear=False):
                self.assertEqual(
                    cli_util.find_binary("mytool", env_var="TEST_TOOL_BIN", candidates=[cand_bin]),
                    env_bin,
                )

            # 2. Explicit candidate takes precedence over PATH.
            with mock.patch("shutil.which", return_value="/usr/bin/mytool"):
                self.assertEqual(cli_util.find_binary("mytool", candidates=[cand_bin]), cand_bin)

            # 3. PATH fallback via path_names.
            with mock.patch(
                "shutil.which",
                side_effect=lambda name: "/usr/bin/FileCheck-22" if name == "FileCheck-22" else None,
            ):
                self.assertEqual(
                    cli_util.find_binary(
                        "FileCheck",
                        candidates=[root / "missing"],
                        path_names=("FileCheck", "FileCheck-22"),
                        post_path_candidates=[post_bin],
                    ),
                    Path("/usr/bin/FileCheck-22"),
                )

            # 4. post_path_candidates fallback when PATH lookup fails.
            with mock.patch("shutil.which", return_value=None):
                self.assertEqual(
                    cli_util.find_binary(
                        "FileCheck",
                        candidates=[root / "missing"],
                        path_names=("FileCheck", "FileCheck-22"),
                        post_path_candidates=[post_bin],
                    ),
                    post_bin,
                )

            # 5. Missing binary: required=False returns None; required=True raises custom message.
            with mock.patch("shutil.which", return_value=None):
                self.assertIsNone(
                    cli_util.find_binary("missing-tool", candidates=[root / "missing"], required=False)
                )
                with self.assertRaises(RuntimeError) as ctx:
                    cli_util.find_binary(
                        "missing-tool",
                        candidates=[root / "missing"],
                        error_message="custom missing binary",
                    )
                self.assertEqual(str(ctx.exception), "custom missing binary")

    def test_verify_dwarf_pass_and_configurable_truncation(self) -> None:
        long_err = "E" * 500
        with mock.patch.object(
            cli_util,
            "run_captured",
            return_value=subprocess.CompletedProcess(["llvm-dwarfdump"], 0, stdout="", stderr=""),
        ):
            self.assertIsNone(cli_util.verify_dwarf("llvm-dwarfdump", Path("/tmp/ok.elf")))

        with mock.patch.object(
            cli_util,
            "run_captured",
            return_value=subprocess.CompletedProcess(["llvm-dwarfdump"], 1, stdout=long_err, stderr=""),
        ):
            err_300 = cli_util.verify_dwarf("llvm-dwarfdump", Path("/tmp/bad.elf"))
            err_400 = cli_util.verify_dwarf(
                "llvm-dwarfdump",
                Path("/tmp/bad.elf"),
                max_output_chars=400,
            )
            assert err_300 is not None and err_400 is not None
            self.assertEqual(err_300, f"llvm-dwarfdump --verify failed: {'E' * 300}")
            self.assertEqual(err_400, f"llvm-dwarfdump --verify failed: {'E' * 400}")

    def test_sha256_file_streams_empty_and_multichunk_files(self) -> None:
        import hashlib

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            empty = root / "empty.bin"
            empty.write_bytes(b"")
            self.assertEqual(cli_util.sha256_file(empty), hashlib.sha256(b"").hexdigest())

            # Larger than 1 MiB to exercise multiple streaming chunks.
            payload = (b"RustAuto-SHA256-Stream-" * 60000)
            self.assertGreater(len(payload), 1 << 20)
            large = root / "large.bin"
            large.write_bytes(payload)
            self.assertEqual(cli_util.sha256_file(large), hashlib.sha256(payload).hexdigest())

    def test_cached_sha256_file_and_prefetch_deduplicate_symlinks_str_and_path(self) -> None:
        import hashlib

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            target_a = root / "tool-a"
            target_b = root / "tool-b"
            payload_a = b"tool-a-payload\n"
            payload_b = b"tool-b-payload\n"
            target_a.write_bytes(payload_a)
            target_b.write_bytes(payload_b)
            expected_a = hashlib.sha256(payload_a).hexdigest()
            expected_b = hashlib.sha256(payload_b).hexdigest()

            link_a1 = root / "link-a1"
            link_a2 = root / "link-a2"
            link_a1.symlink_to("tool-a")
            link_a2.symlink_to("tool-a")

            # 1. Path cache keys (default normalize_key) deduplicate symlinks.
            path_cache: dict[Path, str] = {}
            path_calls: list[Path] = []

            def path_hasher(p: Path) -> str:
                path_calls.append(p)
                return cli_util.sha256_file(p)

            self.assertEqual(
                cli_util.cached_sha256_file(link_a1, path_cache, hasher=path_hasher),
                expected_a,
            )
            self.assertEqual(
                cli_util.cached_sha256_file(link_a2, path_cache, hasher=path_hasher),
                expected_a,
            )
            self.assertEqual(path_calls, [target_a.resolve()])
            self.assertEqual(list(path_cache.keys()), [target_a.resolve()])

            # 2. str cache keys (os.path.realpath) deduplicate symlinks.
            str_cache: dict[str, str] = {}
            str_calls: list[str] = []

            def str_hasher(p: str) -> str:
                str_calls.append(p)
                return cli_util.sha256_file(p)

            self.assertEqual(
                cli_util.cached_sha256_file(
                    str(link_a1),
                    str_cache,
                    hasher=str_hasher,
                    normalize_key=os.path.realpath,
                ),
                expected_a,
            )
            self.assertEqual(
                cli_util.cached_sha256_file(
                    str(link_a2),
                    str_cache,
                    hasher=str_hasher,
                    normalize_key=os.path.realpath,
                ),
                expected_a,
            )
            self.assertEqual(str_calls, [os.path.realpath(str(target_a))])
            self.assertEqual(list(str_cache.keys()), [os.path.realpath(str(target_a))])

            # 3. prefetch_sha256 deduplicates symlinks, skips cached/missing/dirs, and handles OSError.
            prefetch_cache: dict[Path, str] = {}
            prefetch_calls: list[Path] = []

            def prefetch_hasher(p: Path) -> str:
                prefetch_calls.append(p)
                return cli_util.sha256_file(p)

            def flaky_resolve(p: Path) -> Path:
                if p.name == "unresolvable":
                    raise OSError("simulated resolve failure")
                return p.resolve()

            cli_util.prefetch_sha256(
                [link_a1, link_a2, target_b, root / "missing", root, root / "unresolvable"],
                prefetch_cache,
                workers=4,
                hasher=prefetch_hasher,
                normalize_key=flaky_resolve,
                ignore_resolve_errors=True,
            )
            self.assertEqual(prefetch_cache[target_a.resolve()], expected_a)
            self.assertEqual(prefetch_cache[target_b.resolve()], expected_b)
            self.assertEqual(len(prefetch_cache), 2)
            self.assertEqual(len(prefetch_calls), 2)

            # Re-prefetching cached paths performs zero additional hashing.
            cli_util.prefetch_sha256(
                [link_a1, target_b],
                prefetch_cache,
                workers=1,
                hasher=prefetch_hasher,
                normalize_key=Path.resolve,
            )
            self.assertEqual(len(prefetch_calls), 2)

            # ignore_resolve_errors=False propagates OSError from normalize_key.
            with self.assertRaises(OSError):
                cli_util.prefetch_sha256(
                    [root / "unresolvable"],
                    {},
                    workers=1,
                    normalize_key=flaky_resolve,
                    ignore_resolve_errors=False,
                )

    def test_run_captured_forwards_env_and_cwd(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            proc = cli_util.run_captured(
                [
                    sys.executable,
                    "-c",
                    "import os, sys; print(os.getcwd()); print(os.environ.get('TEST_KEY', '')); sys.stderr.write('err\\n'); sys.exit(3)",
                ],
                env={**os.environ, "TEST_KEY": "ok-val"},
                cwd=work,
            )
            self.assertEqual(proc.returncode, 3)
            lines = proc.stdout.splitlines()
            self.assertEqual(Path(lines[0]).resolve(), work.resolve())
            self.assertEqual(lines[1], "ok-val")
            self.assertEqual(proc.stderr.strip(), "err")

    def test_clean_safety_env_scrubs_all_canonical_vars_and_applies_extra(self) -> None:
        self.assertEqual(
            cli_util.SAFETY_ENV_VARS,
            (
                "RUSTAUTO_SAFETY_PROFILE",
                "RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS",
                "RUSTAUTO_ACK_HOST_ONLY_TARGET",
                "RUSTAUTO_AUDIT_MANIFEST",
                "RUSTAUTO_AUDIT_MANIFEST_DIR",
                "RUSTAUTO_AUDIT_CACHE",
            ),
        )
        dirty = {
            "KEEP_ME": "1",
            "RUSTAUTO_SAFETY_PROFILE": "dev",
            "RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS": "1",
            "RUSTAUTO_ACK_HOST_ONLY_TARGET": "1",
            "RUSTAUTO_AUDIT_MANIFEST": "/tmp/m.json",
            "RUSTAUTO_AUDIT_MANIFEST_DIR": "/tmp/audit-dir",
            "RUSTAUTO_AUDIT_CACHE": "1",
        }
        cleaned = cli_util.clean_safety_env(
            {"RUSTAUTO_SAFETY_PROFILE": "release"},
            base_env=dirty,
        )
        self.assertEqual(cleaned["KEEP_ME"], "1")
        self.assertEqual(cleaned["RUSTAUTO_SAFETY_PROFILE"], "release")
        for key in cli_util.SAFETY_ENV_VARS[1:]:
            self.assertNotIn(key, cleaned)
        # Original mapping must not be mutated.
        self.assertEqual(dirty["RUSTAUTO_SAFETY_PROFILE"], "dev")


class TestCliContracts(unittest.TestCase):
    def test_help_exits_zero_for_all_nine_scripts(self) -> None:
        for name, base_cmd in ALL_NINE_SCRIPTS:
            with self.subTest(script=name):
                proc = _run([*base_cmd, "--help"])
                self.assertEqual(
                    proc.returncode,
                    0,
                    msg=f"{name} --help failed:\nSTDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}",
                )
                self.assertIn("usage:", proc.stdout.lower(), msg=f"{name} --help missing usage text")
                self.assertNotIn("Traceback", proc.stderr)

        # Verify key script-specific help documentation
        stack_help = _run(["bash", str(SCRIPTS_DIR / "cargo-stack-check.sh"), "--help"])
        for var in (
            "RUSTAUTO_STACK_ANALYZER",
            "RUSTAUTO_STACK_CONFIG",
            "RUSTAUTO_STACK_CSV",
            "RUSTAUTO_STACK_SARIF",
            "RUSTAUTO_STACK_ARGS",
        ):
            self.assertIn(var, stack_help.stdout)

        sync_help = _run(["bash", str(SCRIPTS_DIR / "sync-upstream.sh"), "--help"])
        self.assertIn("--confirm", sync_help.stdout)

    def test_bogus_flag_rejected_by_all_nine_scripts(self) -> None:
        for name, base_cmd in ALL_NINE_SCRIPTS:
            with self.subTest(script=name):
                proc = _run([*base_cmd, "--bogus-flag"])
                self.assertNotEqual(
                    proc.returncode,
                    0,
                    msg=f"{name} --bogus-flag unexpectedly exited 0:\nSTDOUT:\n{proc.stdout}",
                )
                self.assertNotIn("Traceback", proc.stderr)
                self.assertTrue(
                    proc.stderr.strip(),
                    msg=f"{name} --bogus-flag produced empty stderr",
                )

    def test_missing_toolchain_binaries_report_actionable_error_without_traceback(self) -> None:
        nonexistent = "/nonexistent/rustauto-missing-bin"
        cases: list[tuple[str, list[str], dict[str, str]]] = [
            (
                "test-isa.py (rh850)",
                [sys.executable, str(SCRIPTS_DIR / "test-isa.py"), "--arch", "rh850"],
                {"LLVM_MC": f"{nonexistent}/llvm-mc"},
            ),
            (
                "test-isa.py (tricore)",
                [sys.executable, str(SCRIPTS_DIR / "test-isa.py"), "--arch", "tricore"],
                {"LLVM_MC": f"{nonexistent}/llvm-mc"},
            ),
            (
                "test-standalone-c.py",
                [sys.executable, str(SCRIPTS_DIR / "test-standalone-c.py")],
                {"TOOLCHAIN_BIN": f"{nonexistent}/toolchain/bin"},
            ),
            (
                "c-differential-qemu.py",
                [sys.executable, str(SCRIPTS_DIR / "c-differential-qemu.py")],
                {"LLVM_MC": f"{nonexistent}/llvm-mc"},
            ),
            (
                "test-mcdc.py",
                [sys.executable, str(SCRIPTS_DIR / "test-mcdc.py")],
                {"CLANG": f"{nonexistent}/clang", "LLVM_MC": f"{nonexistent}/llvm-mc"},
            ),
            (
                "c-fuzz-qemu.py",
                [sys.executable, str(SCRIPTS_DIR / "c-fuzz-qemu.py"), "--count", "1"],
                {"LLVM_MC": f"{nonexistent}/llvm-mc"},
            ),
        ]
        for label, cmd, env_overrides in cases:
            with self.subTest(case=label):
                proc = _run(cmd, env_overrides=env_overrides)
                self.assertNotEqual(proc.returncode, 0, msg=f"{label} unexpectedly succeeded")
                self.assertNotIn("Traceback", proc.stderr)
                self.assertIn("Missing required tool(s):", proc.stderr)
                self.assertIn("make ", proc.stderr)

    def test_c_differential_qemu_has_no_import_time_subprocess(self) -> None:
        with (
            mock.patch("subprocess.call", side_effect=AssertionError("import-time subprocess.call")),
            mock.patch("subprocess.run", side_effect=AssertionError("import-time subprocess.run")),
            mock.patch("subprocess.Popen", side_effect=AssertionError("import-time subprocess.Popen")),
            mock.patch("subprocess.check_call", side_effect=AssertionError("import-time subprocess.check_call")),
            mock.patch("subprocess.check_output", side_effect=AssertionError("import-time subprocess.check_output")),
        ):
            mod = _load_script_module("c-differential-qemu.py", "test_cdiff_no_subproc")
            self.assertTrue(callable(mod.get_dwarfdump))
            self.assertTrue(callable(mod.find_symbol))

    def test_standalone_c_resolves_runtime_archives_from_toolchain_bin_parent(self) -> None:
        mod = _load_script_module("test-standalone-c.py", "test_standalone_c_paths")
        custom_bin = Path("/opt/custom-rustauto/bin")
        for _cpu, rel_archive, _pat in mod.RUNTIME_CHECKS:
            self.assertFalse(rel_archive.startswith("build/toolchain/"))
            resolved = mod.runtime_archive_path(custom_bin, rel_archive)
            self.assertEqual(resolved, Path("/opt/custom-rustauto") / rel_archive)
        for rel_archive in mod.ATOMIC_FREE_ARCHIVES:
            self.assertFalse(rel_archive.startswith("build/toolchain/"))
            resolved = mod.runtime_archive_path(custom_bin, rel_archive)
            self.assertEqual(resolved, Path("/opt/custom-rustauto") / rel_archive)

    def test_run_qemu_check_malformed_specs_exit_cleanly(self) -> None:
        for bad_spec in ("badspec", "=42", "foo.elf=", "foo.elf=notanint:label", "foo.elf=@exit:"):
            with self.subTest(spec=bad_spec):
                proc = _run([sys.executable, str(SCRIPTS_DIR / "run-qemu-check.py"), bad_spec])
                self.assertNotEqual(proc.returncode, 0)
                self.assertNotIn("Traceback", proc.stderr)
                self.assertIn("usage:", proc.stderr.lower())

    def test_cargo_stack_check_missing_analyzer_not_exit_127(self) -> None:
        for bad_analyzer in (
            "/nonexistent/rustauto-stack-analyzer",
            "nonexistent-rustauto-stack-analyzer-99999",
        ):
            with self.subTest(analyzer=bad_analyzer):
                proc = _run(
                    ["bash", str(SCRIPTS_DIR / "cargo-stack-check.sh"), "dummy.elf"],
                    env_overrides={"RUSTAUTO_STACK_ANALYZER": bad_analyzer},
                )
                self.assertNotEqual(proc.returncode, 0)
                self.assertNotEqual(proc.returncode, 127)
                self.assertIn("ERROR:", proc.stderr)
                self.assertIn("RUSTAUTO_STACK_ANALYZER", proc.stderr)

        no_args = _run(["bash", str(SCRIPTS_DIR / "cargo-stack-check.sh")])
        self.assertEqual(no_args.returncode, 2)
        self.assertIn("Usage:", no_args.stderr)

    def test_cargo_stack_check_cleanroom_resolution_and_no_cargo_build(self) -> None:
        script_src = (SCRIPTS_DIR / "cargo-stack-check.sh").read_text(encoding="utf-8")
        stub_analyzer = '#!/bin/sh\nprintf "STUB_ANALYZER:%s\\n" "$*"\n'
        stub_cargo = '#!/bin/sh\necho "UNEXPECTED_CARGO_BUILD" >&2\nexit 99\n'

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)

            # 1. Installed prefix layout (<prefix>/scripts/cargo-stack-check.sh + <prefix>/bin/rustauto-stack-analyzer)
            prefix = root / "prefix"
            (prefix / "scripts").mkdir(parents=True)
            (prefix / "bin").mkdir(parents=True)
            prefix_script = prefix / "scripts" / "cargo-stack-check.sh"
            prefix_script.write_text(script_src, encoding="utf-8")
            prefix_script.chmod(0o755)
            prefix_bin = prefix / "bin" / "rustauto-stack-analyzer"
            prefix_bin.write_text(stub_analyzer, encoding="utf-8")
            prefix_bin.chmod(0o755)

            proc = subprocess.run(
                ["bash", str(prefix_script), "fw.elf"],
                cwd=root,
                env={"PATH": "/usr/bin:/bin"},
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            self.assertIn("STUB_ANALYZER:fw.elf --strict", proc.stdout)

            # 2. Extracted archive layout (<pkg>/scripts/cargo-stack-check.sh + <pkg>/toolchain/bin/rustauto-stack-analyzer)
            archive = root / "archive"
            (archive / "scripts").mkdir(parents=True)
            (archive / "toolchain" / "bin").mkdir(parents=True)
            archive_script = archive / "scripts" / "cargo-stack-check.sh"
            archive_script.write_text(script_src, encoding="utf-8")
            archive_script.chmod(0o755)
            archive_bin = archive / "toolchain" / "bin" / "rustauto-stack-analyzer"
            archive_bin.write_text(stub_analyzer, encoding="utf-8")
            archive_bin.chmod(0o755)

            proc = subprocess.run(
                ["bash", str(archive_script), "fw.elf"],
                cwd=root,
                env={"PATH": "/usr/bin:/bin"},
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            self.assertIn("STUB_ANALYZER:fw.elf --strict", proc.stdout)

            # 3. Missing analyzer outside source checkout: must fail cleanly without calling cargo build
            isolated = root / "isolated"
            (isolated / "scripts").mkdir(parents=True)
            (isolated / "fake-path").mkdir(parents=True)
            iso_script = isolated / "scripts" / "cargo-stack-check.sh"
            iso_script.write_text(script_src, encoding="utf-8")
            iso_script.chmod(0o755)
            fake_cargo = isolated / "fake-path" / "cargo"
            fake_cargo.write_text(stub_cargo, encoding="utf-8")
            fake_cargo.chmod(0o755)

            proc = subprocess.run(
                ["bash", str(iso_script), "fw.elf"],
                cwd=root,
                env={"PATH": f"{isolated / 'fake-path'}:/usr/bin:/bin"},
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 1, msg=proc.stderr)
            self.assertNotIn("UNEXPECTED_CARGO_BUILD", proc.stderr)
            self.assertIn("ERROR:", proc.stderr)
            self.assertIn("RUSTAUTO_STACK_ANALYZER", proc.stderr)

            # 4. PATH fallback outside source checkout
            path_bin = isolated / "fake-path" / "rustauto-stack-analyzer"
            path_bin.write_text(stub_analyzer, encoding="utf-8")
            path_bin.chmod(0o755)
            proc = subprocess.run(
                ["bash", str(iso_script), "fw.elf"],
                cwd=root,
                env={"PATH": f"{isolated / 'fake-path'}:/usr/bin:/bin"},
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            self.assertIn("STUB_ANALYZER:fw.elf --strict", proc.stdout)

    def test_cargo_stack_check_outside_source_tree_prints_recovery_hint(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            isolated = Path(td)
            scripts_dir = isolated / "scripts"
            scripts_dir.mkdir()
            copied = scripts_dir / "cargo-stack-check.sh"
            copied.write_text(
                (SCRIPTS_DIR / "cargo-stack-check.sh").read_text(encoding="utf-8"),
                encoding="utf-8",
            )
            copied.chmod(0o755)

            proc = subprocess.run(
                ["bash", str(copied), "dummy.elf"],
                cwd=isolated,
                env={"PATH": "/usr/bin:/bin"},
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 1)
            self.assertIn("rustauto-self-test", proc.stderr)
            self.assertIn("RUSTAUTO_STACK_ANALYZER", proc.stderr)
            self.assertNotIn("manifest-path", proc.stderr)

    def test_sync_upstream_dry_run_and_unexpected_arg(self) -> None:
        dry_run = _run(["bash", str(SCRIPTS_DIR / "sync-upstream.sh")])
        self.assertEqual(dry_run.returncode, 0, msg=dry_run.stderr)
        self.assertIn("Dry-run mode", dry_run.stdout)

        bad_pos = _run(["bash", str(SCRIPTS_DIR / "sync-upstream.sh"), "extra-arg"])
        self.assertNotEqual(bad_pos.returncode, 0)
        self.assertIn("ERROR:", bad_pos.stderr)

    def test_hil_u2b24e_gdb_backend_pass_fail_and_ram_only_guard(self) -> None:
        import elf32_util

        def build_rh850_elf(load_paddr: int) -> bytes:
            code = b"\x00" * 12
            return elf32_util.build_elf32(
                e_type=elf32_util.ET_EXEC,
                e_machine=elf32_util.EM_V800,
                e_entry=load_paddr,
                e_flags=0x301501,
                segments=(
                    elf32_util.Elf32SegmentSpec(
                        p_vaddr=load_paddr,
                        p_paddr=load_paddr,
                        data=code,
                        p_memsz=len(code) + 16,  # verify zero-padding memsz > filesz
                        p_align=0x100,
                    ),
                ),
                sections=(
                    elf32_util.Elf32SectionSpec(
                        name=".text",
                        sh_flags=elf32_util.SHF_ALLOC | elf32_util.SHF_EXECINSTR,
                        sh_addr=load_paddr,
                        sh_addralign=4,
                        segment_index=0,
                    ),
                ),
                symbols=(
                    elf32_util.Elf32SymbolSpec("_start", load_paddr, 4),
                    elf32_util.Elf32SymbolSpec("rust_main", load_paddr + 4, 4),
                    elf32_util.Elf32SymbolSpec("_halt", load_paddr + 8, 4),
                    elf32_util.Elf32SymbolSpec("HIL_MAILBOX", 0xFDE00000, 4),
                ),
            )

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            ram_elf = root / "ram_hil.elf"
            ram_elf.write_bytes(build_rh850_elf(0xFE000000))
            flash_elf = root / "flash_bad.elf"
            flash_elf.write_bytes(build_rh850_elf(0x00000000))

            mock_gdb = root / "mock-gdb.py"
            mock_gdb.write_text(
                f"#!{sys.executable}\n"
                "import os, re, struct, sys\n"
                "args = sys.argv[1:]\n"
                "assert '-batch' in args and '-x' in args, f'unexpected args: {args}'\n"
                "script = open(args[args.index('-x') + 1], encoding='utf-8').read()\n"
                "assert 'target remote localhost:2331' in script, script\n"
                "assert 'binary 0xfde00000' in script, script\n"
                "assert 'binary 0xfe000000' in script, script\n"
                "assert 'set $pc = 0xfe000000' in script, script\n"
                "assert 'break *0xfe000008' in script, script\n"
                "assert 'continue' in script, script\n"
                "m = re.search(r'dump binary memory (\\S+) 0xfde00000 0xfde00040', script)\n"
                "assert m is not None, script\n"
                "status = int(os.environ.get('MOCK_MB_STATUS', '1'))\n"
                "payload = struct.pack('<11I', 0x52483835, 1, 0, 55, 1, 0, 0, 0, 0, 0x1234, status)\n"
                "payload += b'\\x00' * (64 - len(payload))\n"
                "open(m.group(1), 'wb').write(payload)\n",
                encoding="utf-8",
            )
            mock_gdb.chmod(mock_gdb.stat().st_mode | stat.S_IXUSR)

            # 1. Valid RAM-only ELF + passing mailbox via --gdb-bin
            ok_proc = _run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "hil-u2b24e.py"),
                    "--elf",
                    str(ram_elf),
                    "--mode",
                    "base",
                    "--backend",
                    "gdb",
                    "--gdb-bin",
                    str(mock_gdb),
                    "--gdb-target",
                    "localhost:2331",
                ]
            )
            self.assertEqual(
                ok_proc.returncode,
                0,
                msg=f"hil-u2b24e GDB PASS failed:\nSTDOUT:\n{ok_proc.stdout}\nSTDERR:\n{ok_proc.stderr}",
            )
            self.assertIn("[hil-u2b24e] PASS", ok_proc.stdout)
            self.assertIn("magic=0x52483835", ok_proc.stdout)

            # 2. Failing mailbox status via RH850_GDB env var
            fail_proc = _run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "hil-u2b24e.py"),
                    "--elf",
                    str(ram_elf),
                    "--mode",
                    "base",
                    "--backend",
                    "gdb",
                ],
                env_overrides={"RH850_GDB": str(mock_gdb), "MOCK_MB_STATUS": "0"},
            )
            self.assertNotEqual(fail_proc.returncode, 0)
            self.assertIn("FAIL: mailbox verification failed", fail_proc.stderr)

            # 3. Code Flash PT_LOAD segment must be rejected before GDB is invoked
            flash_proc = _run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "hil-u2b24e.py"),
                    "--elf",
                    str(flash_elf),
                    "--mode",
                    "base",
                    "--backend",
                    "gdb",
                    "--gdb-bin",
                    "/nonexistent/must-not-be-invoked",
                ]
            )
            self.assertNotEqual(flash_proc.returncode, 0)
            self.assertIn("Refusing non-RAM PT_LOAD segment", flash_proc.stderr)

            # 4. Malformed --gdb-target values must be rejected before GDB is invoked
            for bad_target in (
                "127.0.0.1:2331\nquit",
                "127.0.0.1:2331\rquit",
                "|sh -c id",
                "127.0.0.1:2331 extra",
            ):
                bad_proc = _run(
                    [
                        sys.executable,
                        str(SCRIPTS_DIR / "hil-u2b24e.py"),
                        "--elf",
                        str(ram_elf),
                        "--mode",
                        "base",
                        "--backend",
                        "gdb",
                        "--gdb-target",
                        bad_target,
                        "--gdb-bin",
                        "/nonexistent/must-not-be-invoked",
                    ]
                )
                self.assertNotEqual(bad_proc.returncode, 0, msg=f"accepted {bad_target!r}")
                self.assertIn("Invalid --gdb-target", bad_proc.stderr)


class TestInstallToolchainLifecycle(unittest.TestCase):
    REQUIRED_TOOLS = (
        "rustc",
        "cargo",
        "llvm-profdata",
        "llvm-cov",
        "rustauto-self-test",
        "rustauto-up",
        "rustauto-safety-check",
        "rustauto-stack-analyzer",
        "cargo-rustauto-cov",
        "cargo-rustauto-new",
        "rustauto-runner",
        "rustauto-image",
        "rustauto-size",
        "rustauto-prof",
        "rustauto-a2l",
        "clangd",
        "clang-tidy",
        "clippy-driver",
        "cargo-clippy",
        "rustfmt",
        "cargo-fmt",
        "bindgen",
        "cbindgen",
        "rust-analyzer-proc-macro-srv",
        "rust-gdb",
    )
    REQUIRED_HELPERS = (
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
    )

    def _create_mock_archive(self, archive_dir: Path, version: str) -> None:
        installer_src = (SCRIPTS_DIR / "install-toolchain.sh").read_text(encoding="utf-8")
        (archive_dir / "scripts").mkdir(parents=True)
        (archive_dir / "toolchain" / "bin").mkdir(parents=True)
        (archive_dir / "toolchain" / "lib").mkdir(parents=True)
        (archive_dir / "toolchain" / "scripts").mkdir(parents=True)

        installer_dst = archive_dir / "scripts" / "install-toolchain.sh"
        installer_dst.write_text(installer_src, encoding="utf-8")
        installer_dst.chmod(0o755)

        for helper in self.REQUIRED_HELPERS:
            for base in (archive_dir / "scripts", archive_dir / "toolchain" / "scripts"):
                p = base / helper
                p.write_text(f"#!/bin/sh\necho {helper} {version}\n", encoding="utf-8")
                p.chmod(0o755)

        for base in (archive_dir / "scripts", archive_dir / "toolchain" / "scripts"):
            (base / "cli_util.py").write_text(f"# cli_util {version}\n", encoding="utf-8")
            (base / "qemu_util.py").write_text(f"# qemu_util {version}\n", encoding="utf-8")
            (base / "elf32_util.py").write_text(f"# elf32_util {version}\n", encoding="utf-8")
            (base / "rustauto_tools").mkdir(parents=True, exist_ok=True)
            (base / "rustauto_tools" / "__init__.py").write_text(f"# rustauto_tools {version}\n", encoding="utf-8")
            (base / "rustauto_tools" / "compliance.py").write_text(f"# compliance {version}\n", encoding="utf-8")

        for tool in self.REQUIRED_TOOLS:
            p = archive_dir / "toolchain" / "bin" / tool
            p.write_text(f"#!/bin/sh\necho {tool} {version}\n", encoding="utf-8")
            p.chmod(0o755)

        (archive_dir / "toolchain" / "lib" / f"librustc_driver-{version}.so").write_text(
            f"driver-{version}\n",
            encoding="utf-8",
        )
        (archive_dir / "toolchain" / "lib" / "libclang.so").write_bytes(b"\x7fELFmock-libclang")

        metadata = (
            "Product: RustAuto Compiler Distribution\n"
            f"Version: {version}\n"
            "LLVM_Baseline: llvmorg-22.1.8\n"
            "Rust_Baseline: 1.101.0\n"
        )
        (archive_dir / "BUILD_METADATA.txt").write_text(metadata, encoding="utf-8")
        (archive_dir / "toolchain" / "BUILD_METADATA.txt").write_text(metadata, encoding="utf-8")

        manifest_proc = subprocess.run(
            [
                "bash",
                "-c",
                "find . -type f ! -name MANIFEST.sha256 | LC_ALL=C sort | xargs sha256sum > MANIFEST.sha256",
            ],
            cwd=archive_dir,
            text=True,
            capture_output=True,
            check=True,
        )
        self.assertEqual(manifest_proc.returncode, 0)

    def _create_mock_rustup(self, bin_dir: Path, state_dir: Path) -> None:
        bin_dir.mkdir(parents=True, exist_ok=True)
        state_dir.mkdir(parents=True, exist_ok=True)
        mock_rustup = bin_dir / "rustup"
        mock_rustup.write_text(
            f"#!{sys.executable}\n"
            "import os, pathlib, sys\n"
            "state = pathlib.Path(os.environ['MOCK_RUSTUP_STATE'])\n"
            "args = sys.argv[1:]\n"
            "if args[:2] == ['toolchain', 'link']:\n"
            "    name, target = args[2], args[3]\n"
            "    (state / name).write_text(target, encoding='utf-8')\n"
            "elif args[:2] == ['toolchain', 'uninstall']:\n"
            "    p = state / args[2]\n"
            "    if p.exists():\n"
            "        p.unlink()\n"
            "elif args[:2] == ['toolchain', 'list']:\n"
            "    for p in sorted(state.iterdir()):\n"
            "        print(p.name)\n"
            "else:\n"
            "    sys.stderr.write(f'unexpected rustup args: {args}\\n')\n"
            "    sys.exit(2)\n",
            encoding="utf-8",
        )
        mock_rustup.chmod(0o755)

    def test_install_toolchain_help_and_version_validation(self) -> None:
        proc = _run(["bash", str(SCRIPTS_DIR / "install-toolchain.sh"), "--help"])
        self.assertEqual(proc.returncode, 0, msg=proc.stderr)
        for flag in ("--version", "--list", "--activate", "--rollback", "--verify", "--uninstall"):
            self.assertIn(flag, proc.stdout)

        bad_ver = _run(["bash", str(SCRIPTS_DIR / "install-toolchain.sh"), "--version", "../evil"])
        self.assertNotEqual(bad_ver.returncode, 0)
        self.assertIn("invalid RustAuto version", bad_ver.stderr)

    def test_versioned_lifecycle_atomic_swap_rollback_and_uninstall(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            fake_home = root / "home"
            fake_home.mkdir()
            mock_bin = root / "mock-bin"
            rustup_state = root / "rustup-state"
            self._create_mock_rustup(mock_bin, rustup_state)

            archive_030 = root / "rustauto-0.3.0"
            archive_040 = root / "rustauto-0.4.0"
            self._create_mock_archive(archive_030, "0.3.0")
            self._create_mock_archive(archive_040, "0.4.0")

            env = {
                "HOME": str(fake_home),
                "PATH": f"{mock_bin}:/usr/bin:/bin",
                "MOCK_RUSTUP_STATE": str(rustup_state),
            }

            def run_installer(archive: Path, *args: str) -> subprocess.CompletedProcess[str]:
                return subprocess.run(
                    ["bash", str(archive / "scripts" / "install-toolchain.sh"), *args],
                    cwd=root,
                    env=env,
                    text=True,
                    capture_output=True,
                    check=False,
                )

            # 1. Install 0.3.0 with --link
            p1 = run_installer(archive_030, "--link")
            self.assertEqual(p1.returncode, 0, msg=f"STDOUT:\n{p1.stdout}\nSTDERR:\n{p1.stderr}")
            tc_030 = fake_home / ".local" / "rustauto" / "toolchains" / "0.3.0"
            persistent_up = fake_home / ".local" / "rustauto" / "bin" / "rustauto-up"
            self.assertTrue((tc_030 / "BUILD_METADATA.txt").is_file())
            self.assertTrue((tc_030 / "MANIFEST.sha256").is_file())
            self.assertTrue((tc_030 / "bin" / "rustauto-up").is_file())
            self.assertTrue(persistent_up.is_file())
            self.assertIn(f"{fake_home}/.local/rustauto/bin", p1.stdout)
            self.assertIn("rustauto-up list", p1.stdout)
            self.assertEqual(
                os.readlink(fake_home / ".local" / "rustauto" / "current"),
                "toolchains/0.3.0",
            )
            self.assertEqual((rustup_state / "rustauto-0.3.0").read_text(encoding="utf-8"), str(tc_030))
            self.assertEqual((rustup_state / "rustauto").read_text(encoding="utf-8"), str(tc_030))

            # 2. Install 0.4.0 side-by-side with --link
            p2 = run_installer(archive_040, "--link")
            self.assertEqual(p2.returncode, 0, msg=f"STDOUT:\n{p2.stdout}\nSTDERR:\n{p2.stderr}")
            tc_040 = fake_home / ".local" / "rustauto" / "toolchains" / "0.4.0"
            self.assertTrue(tc_030.is_dir())
            self.assertTrue(tc_040.is_dir())
            self.assertTrue((tc_040 / "BUILD_METADATA.txt").is_file())
            self.assertTrue((tc_040 / "MANIFEST.sha256").is_file())
            self.assertEqual(
                os.readlink(fake_home / ".local" / "rustauto" / "current"),
                "toolchains/0.4.0",
            )
            self.assertEqual(
                (fake_home / ".local" / "rustauto" / "previous").read_text(encoding="utf-8").strip(),
                "0.3.0",
            )
            self.assertEqual((rustup_state / "rustauto-0.4.0").read_text(encoding="utf-8"), str(tc_040))
            self.assertEqual((rustup_state / "rustauto").read_text(encoding="utf-8"), str(tc_040))

            # 3. --list and --verify
            lst = run_installer(archive_040, "--list")
            self.assertEqual(lst.returncode, 0, msg=lst.stderr)
            self.assertIn("* 0.4.0 (active)", lst.stdout)
            self.assertIn("  0.3.0", lst.stdout)

            ver_ok = run_installer(archive_040, "--verify")
            self.assertEqual(ver_ok.returncode, 0, msg=ver_ok.stderr)
            ver_030 = run_installer(archive_040, "--verify", "0.3.0")
            self.assertEqual(ver_030.returncode, 0, msg=ver_030.stderr)

            # 4. Atomic re-install over existing 0.4.0 removes stale driver/rlib/rmeta files
            stale_so = tc_040 / "lib" / "librustc_driver-stale.so"
            stale_rlib = tc_040 / "lib" / "libstale.rlib"
            stale_rmeta = tc_040 / "lib" / "libstale.rmeta"
            stale_so.write_text("stale", encoding="utf-8")
            stale_rlib.write_text("stale", encoding="utf-8")
            stale_rmeta.write_text("stale", encoding="utf-8")

            reinstall = run_installer(archive_040, "--link")
            self.assertEqual(reinstall.returncode, 0, msg=reinstall.stderr)
            self.assertFalse(stale_so.exists())
            self.assertFalse(stale_rlib.exists())
            self.assertFalse(stale_rmeta.exists())
            self.assertEqual(
                (fake_home / ".local" / "rustauto" / "previous").read_text(encoding="utf-8").strip(),
                "0.3.0",
            )

            # 5. Corrupted archive leaves active 0.4.0 untouched
            corrupt_archive = root / "rustauto-corrupt"
            self._create_mock_archive(corrupt_archive, "0.4.0")
            with open(corrupt_archive / "toolchain" / "bin" / "rustc", "a", encoding="utf-8") as fh:
                fh.write("# corrupt\n")
            bad_install = run_installer(corrupt_archive, "--link")
            self.assertNotEqual(bad_install.returncode, 0)
            self.assertEqual(run_installer(archive_040, "--verify").returncode, 0)

            # 6. Tampered installed file causes --verify to fail
            tampered = tc_040 / "BUILD_METADATA.txt"
            orig_meta = tampered.read_text(encoding="utf-8")
            tampered.write_text(orig_meta + "tampered\n", encoding="utf-8")
            ver_fail = run_installer(archive_040, "--verify", "0.4.0")
            self.assertNotEqual(ver_fail.returncode, 0)
            tampered.write_text(orig_meta, encoding="utf-8")

            # 7. --rollback restores 0.3.0 and updates rustauto link
            rb = run_installer(archive_040, "--rollback")
            self.assertEqual(rb.returncode, 0, msg=rb.stderr)
            self.assertEqual(
                os.readlink(fake_home / ".local" / "rustauto" / "current"),
                "toolchains/0.3.0",
            )
            self.assertEqual((rustup_state / "rustauto").read_text(encoding="utf-8"), str(tc_030))

            # 8. --activate 0.4.0 switches forward again
            act = run_installer(archive_040, "--activate", "0.4.0")
            self.assertEqual(act.returncode, 0, msg=act.stderr)
            self.assertEqual(
                os.readlink(fake_home / ".local" / "rustauto" / "current"),
                "toolchains/0.4.0",
            )
            self.assertEqual((rustup_state / "rustauto").read_text(encoding="utf-8"), str(tc_040))

            # 9. --uninstall 0.3.0 removes directory and rustup link
            un = run_installer(archive_040, "--uninstall", "0.3.0")
            self.assertEqual(un.returncode, 0, msg=un.stderr)
            self.assertFalse(tc_030.exists())
            self.assertFalse((rustup_state / "rustauto-0.3.0").exists())
            self.assertTrue((rustup_state / "rustauto-0.4.0").exists())

            # 10. Explicit --prefix + --link custom preserves backward compatibility without mutating current
            custom_prefix = root / "custom-prefix"
            cust = run_installer(archive_040, "--prefix", str(custom_prefix), "--link", "custom-tc")
            self.assertEqual(cust.returncode, 0, msg=cust.stderr)
            self.assertTrue((custom_prefix / "BUILD_METADATA.txt").is_file())
            self.assertTrue((custom_prefix / "MANIFEST.sha256").is_file())
            self.assertEqual(
                (rustup_state / "custom-tc").read_text(encoding="utf-8"),
                str(custom_prefix),
            )
            self.assertEqual(
                os.readlink(fake_home / ".local" / "rustauto" / "current"),
                "toolchains/0.4.0",
            )
            self.assertEqual(
                run_installer(archive_040, "--verify", "--prefix", str(custom_prefix)).returncode,
                0,
            )

    @staticmethod
    def _discover_bundled_cargo_demos(examples_dir: Path) -> list[str]:
        return sorted(
            manifest.parent.name
            for manifest in examples_dir.glob("cargo-*/Cargo.toml")
            if manifest.is_file()
        )

    @staticmethod
    def _parse_bash_array(script_path: Path, array_name: str) -> list[str]:
        text = script_path.read_text(encoding="utf-8")
        match = re.search(rf"\b{re.escape(array_name)}=\((.*?)\)", text, re.DOTALL)
        if not match:
            raise AssertionError(f"{script_path} missing {array_name}=(...)")
        body = re.sub(r"#.*", "", match.group(1))
        return [tok.strip("\"'") for tok in body.split() if tok.strip("\"'")]

    @staticmethod
    def _parse_packaging_standalone_demos(packaging_mk: Path) -> set[str]:
        text = packaging_mk.read_text(encoding="utf-8")
        var_to_demo: dict[str, str] = {}
        for match in re.finditer(
            r"^(PACKAGE_STANDALONE_[A-Z0-9_]+_ELFS)\s*:=\s*.*build/package-standalone/(cargo-[a-z0-9-]+)/",
            text,
            re.MULTILINE,
        ):
            var_to_demo[match.group(1)] = match.group(2)
        agg_match = re.search(r"^PACKAGE_STANDALONE_ELFS\s*:=\s*(.+)$", text, re.MULTILINE)
        if not agg_match:
            raise AssertionError(f"{packaging_mk} missing PACKAGE_STANDALONE_ELFS")
        referenced_vars = re.findall(r"\$\((PACKAGE_STANDALONE_[A-Z0-9_]+_ELFS)\)", agg_match.group(1))
        return {var_to_demo[v] for v in referenced_vars if v in var_to_demo}

    def _assert_bundled_cargo_demo_catalog_parity(
        self,
        *,
        examples_dir: Path,
        release_common: Path,
        packaging_mk: Path,
        check_docs_nostd_demos: list[str],
    ) -> None:
        discovered = self._discover_bundled_cargo_demos(examples_dir)
        self.assertTrue(discovered, f"no examples/cargo-*/Cargo.toml found under {examples_dir}")

        nostd_demos = self._parse_bash_array(release_common, "BUNDLED_NOSTD_CARGO_DEMOS")
        std_demos = self._parse_bash_array(release_common, "BUNDLED_STD_CARGO_DEMOS")
        self.assertEqual(
            set(nostd_demos) & set(std_demos),
            set(),
            "BUNDLED_NOSTD_CARGO_DEMOS and BUNDLED_STD_CARGO_DEMOS must be disjoint",
        )
        self.assertEqual(
            set(nostd_demos) | set(std_demos),
            set(discovered),
            f"scripts/release-common.sh demo catalog drift vs {examples_dir}",
        )

        standalone_demos = self._parse_packaging_standalone_demos(packaging_mk)
        self.assertEqual(
            standalone_demos,
            set(discovered),
            f"mk/packaging.mk PACKAGE_STANDALONE_ELFS drift vs {examples_dir}",
        )

        self.assertEqual(
            set(check_docs_nostd_demos),
            set(nostd_demos),
            "scripts/check-docs.py #![no_std] demo list drift vs scripts/release-common.sh",
        )

    def test_bundled_examples_pin_rust_toolchain_toml(self) -> None:
        discovered = self._discover_bundled_cargo_demos(ROOT_DIR / "examples")
        self.assertIn("cargo-multicore-demo", discovered)
        self.assertGreaterEqual(len(discovered), 4)
        for demo in discovered:
            manifest = ROOT_DIR / "examples" / demo / "rust-toolchain.toml"
            self.assertTrue(manifest.is_file(), msg=f"missing {manifest}")
            text = manifest.read_text(encoding="utf-8")
            self.assertIn("[toolchain]", text)
            self.assertIn('channel = "rustauto-0.4.0"', text)

    def test_bundled_cargo_demo_catalog_parity(self) -> None:
        check_docs = _load_script_module("check-docs.py", "rustauto_check_docs_demo_parity")
        errors: list[str] = []
        check_docs_nostd = check_docs.load_bundled_nostd_cargo_demos(errors)
        self.assertEqual(errors, [], msg=f"unexpected check-docs errors: {errors}")

        self._assert_bundled_cargo_demo_catalog_parity(
            examples_dir=ROOT_DIR / "examples",
            release_common=SCRIPTS_DIR / "release-common.sh",
            packaging_mk=ROOT_DIR / "mk" / "packaging.mk",
            check_docs_nostd_demos=check_docs_nostd,
        )

        discovered_nostd = [
            demo
            for demo in self._discover_bundled_cargo_demos(ROOT_DIR / "examples")
            if "#![no_std]" in (ROOT_DIR / "examples" / demo / "src" / "main.rs").read_text(encoding="utf-8")
        ]
        self.assertEqual(set(check_docs_nostd), set(discovered_nostd))

    def test_bundled_cargo_demo_catalog_parity_detects_uncataloged_demo(self) -> None:
        check_docs = _load_script_module("check-docs.py", "rustauto_check_docs_demo_parity_neg")
        errors: list[str] = []
        check_docs_nostd = check_docs.load_bundled_nostd_cargo_demos(errors)
        self.assertEqual(errors, [])

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            examples_dir = root / "examples"
            examples_dir.mkdir()
            for demo in self._discover_bundled_cargo_demos(ROOT_DIR / "examples"):
                (examples_dir / demo).symlink_to(ROOT_DIR / "examples" / demo)

            synthetic = examples_dir / "cargo-uncataloged-demo"
            synthetic.mkdir()
            (synthetic / "Cargo.toml").write_text('[package]\nname = "cargo-uncataloged-demo"\n', encoding="utf-8")

            # Missing from scripts/release-common.sh must fail.
            with self.assertRaises(AssertionError):
                self._assert_bundled_cargo_demo_catalog_parity(
                    examples_dir=examples_dir,
                    release_common=SCRIPTS_DIR / "release-common.sh",
                    packaging_mk=ROOT_DIR / "mk" / "packaging.mk",
                    check_docs_nostd_demos=check_docs_nostd,
                )

            # Present in release-common.sh but missing from mk/packaging.mk must also fail.
            tmp_release_common = root / "release-common.sh"
            rc_text = (SCRIPTS_DIR / "release-common.sh").read_text(encoding="utf-8")
            rc_text = rc_text.replace(
                "  cargo-multicore-demo\n)",
                "  cargo-multicore-demo\n  cargo-uncataloged-demo\n)",
            )
            tmp_release_common.write_text(rc_text, encoding="utf-8")
            with self.assertRaises(AssertionError):
                self._assert_bundled_cargo_demo_catalog_parity(
                    examples_dir=examples_dir,
                    release_common=tmp_release_common,
                    packaging_mk=ROOT_DIR / "mk" / "packaging.mk",
                    check_docs_nostd_demos=[*check_docs_nostd, "cargo-uncataloged-demo"],
                )


if __name__ == "__main__":
    unittest.main()
