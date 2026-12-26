#!/usr/bin/env python3
"""Offline CLI contract tests for RustAuto developer scripts and cli_util."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import cli_util

SCRIPTS_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPTS_DIR.parent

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


if __name__ == "__main__":
    unittest.main()
