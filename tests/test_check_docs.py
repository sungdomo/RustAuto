#!/usr/bin/env python3
"""Offline unit tests and negative mutation tests for scripts/check-docs.py."""

from __future__ import annotations

import contextlib
import importlib.util
import io
from pathlib import Path
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent


def _load_check_docs():
    spec = importlib.util.spec_from_file_location(
        "check_docs", ROOT / "scripts" / "check-docs.py"
    )
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class TestCheckDocs(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.mod = _load_check_docs()

    def _run_main_with_override(
        self,
        attr_name: str,
        mutator,
    ) -> tuple[int, str]:
        orig_path: Path = getattr(self.mod, attr_name)
        rel_path = orig_path.relative_to(ROOT)
        orig_text = orig_path.read_text(encoding="utf-8")
        mutated_text = mutator(orig_text)
        self.assertNotEqual(
            mutated_text,
            orig_text,
            f"Mutator did not modify {rel_path}",
        )

        # Create a temporary copy preserving relative_to(ROOT) by using a temp file
        # and checking the individual validator or patching ROOT only for relative_to?
        # Simpler: put a lightweight subclass or run main() with a symlinked temp root.
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp_root = Path(tmpdir)
            for child in ROOT.iterdir():
                if child.name == ".git":
                    continue
                if child.name == rel_path.parts[0]:
                    continue
                (tmp_root / child.name).symlink_to(child)

            # Mirror every ancestor directory along rel_path so sibling files remain visible
            cur_tmp = tmp_root
            cur_orig = ROOT
            for part in rel_path.parts[:-1]:
                cur_tmp = cur_tmp / part
                cur_orig = cur_orig / part
                cur_tmp.mkdir(parents=True, exist_ok=True)
                next_idx = len(cur_tmp.relative_to(tmp_root).parts)
                skip_name = rel_path.parts[next_idx]
                for sub in cur_orig.iterdir():
                    if sub.name == skip_name:
                        continue
                    (cur_tmp / sub.name).symlink_to(sub)
            mutated_path = tmp_root / rel_path
            mutated_path.write_text(mutated_text, encoding="utf-8")

            stdout = io.StringIO()
            stderr = io.StringIO()
            patches = [
                mock.patch.object(self.mod, "ROOT", tmp_root),
                mock.patch.object(self.mod, attr_name, mutated_path),
            ]
            # Rebind all Path module constants that start with ROOT so relative_to(tmp_root) works
            for name, val in vars(self.mod).items():
                if name in ("ROOT", attr_name):
                    continue
                if isinstance(val, Path):
                    try:
                        sub_rel = val.relative_to(ROOT)
                    except ValueError:
                        continue
                    patches.append(mock.patch.object(self.mod, name, tmp_root / sub_rel))

            with contextlib.ExitStack() as stack:
                for p in patches:
                    stack.enter_context(p)
                stack.enter_context(contextlib.redirect_stdout(stdout))
                stack.enter_context(contextlib.redirect_stderr(stderr))
                rc = self.mod.main([])

            return rc, stderr.getvalue()

    def test_main_passes_on_current_repo(self) -> None:
        stdout = io.StringIO()
        stderr = io.StringIO()
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            rc = self.mod.main([])
        self.assertEqual(rc, 0, stderr.getvalue())

    def test_ast_multilib_loader_extracts_all_eight_profiles(self) -> None:
        errors: list[str] = []
        profiles = self.mod.load_multilib_profiles(errors)
        self.assertEqual(errors, [])
        self.assertEqual(
            profiles,
            [
                "tricore/tc162",
                "tricore/tc18",
                "rh850/g3m",
                "rh850/g4mh",
                "rh850/g4mh-fxu",
                "rh850/g3m-ccrh",
                "rh850/g4mh-ccrh",
                "rh850/g4mh-fxu-ccrh",
            ],
        )

    def test_benchmark_loader_computes_tc4d9_o2_speedups(self) -> None:
        errors: list[str] = []
        speedups = self.mod.load_tc4d9_o2_speedups(errors)
        self.assertEqual(errors, [])
        self.assertEqual(speedups, ("1.62", "1.58"))

    def test_negative_reverted_multilib_count_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "QUAL_REPORT_DOC",
            lambda s: s.replace("Multilib Profiles (8,", "Multilib Profiles (5,"),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("QUALIFICATION_REPORT.md", err)
        self.assertIn("5", err)

    def test_negative_missing_multilib_profile_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "TCL_PLAN_DOC",
            lambda s: s.replace(", `rh850/g4mh-fxu-ccrh`", ""),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("TCL_PLAN.md", err)
        self.assertIn("rh850/g4mh-fxu-ccrh", err)

    def test_negative_safety_manual_four_targets_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "SAFETY_MANUAL_DOC",
            lambda s: s.replace(
                "Enabled on all 6 `#![no_std]` targets (and all 10 staged Rust targets total) (`+fpu`).",
                "Enabled on all four targets (`+fpu`).",
            ),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("SAFETY_MANUAL.md", err)
        self.assertIn("all four targets", err)

    def test_negative_roadmap_stale_benchmark_ratio_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "ROADMAP_DOC",
            lambda s: s.replace("1.62×/1.58×", "1.55×/1.51×"),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("ROADMAP.md", err)
        self.assertIn("1.55×/1.51×", err)
        self.assertIn("1.62×/1.58×", err)

    def test_negative_missing_with_cpu_in_cli_reference_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "CLI_REFERENCE_DOC",
            lambda s: s.replace("with_cpu(", "removed_method("),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("CLI_REFERENCE.md", err)
        self.assertIn("with_cpu", err)

    def test_negative_missing_rustauto_abi_in_readme_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "README_DOC",
            lambda s: s.replace("-DRUSTAUTO_ABI=ccrh", "-DRUSTAUTO_REMOVED=1"),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("README.md", err)
        self.assertIn("-DRUSTAUTO_ABI=ccrh", err)

    def test_qemu_runner_contract_loader_extracts_flash_flags_and_env_vars(self) -> None:
        errors: list[str] = []
        flags, env_vars = self.mod.load_qemu_runner_contract(errors)
        self.assertEqual(errors, [])
        for flag in ("--flash", "--flasher", "--flash-cmd", "--allow-confirmed-ucb"):
            self.assertIn(flag, flags)
        for var in ("RUSTAUTO_FLASHER", "RUSTAUTO_FLASH_CMD", "RUSTAUTO_QEMU_BIN"):
            self.assertIn(var, env_vars)

    def test_stack_analyzer_contract_loader_extracts_all_ten_config_keys(self) -> None:
        errors: list[str] = []
        flags, config_keys, help_body = self.mod.load_stack_analyzer_contract(errors)
        self.assertEqual(errors, [])
        self.assertIn("--config", flags)
        self.assertIn("--strict", flags)
        self.assertEqual(
            config_keys,
            [
                "entries",
                "isrs",
                "indirect_calls",
                "stack_overrides",
                "recursion_bounds",
                "isr_cores",
                "cores",
                "max_stack",
                "max_csa",
                "strict",
            ],
        )
        self.assertIn("recursion_bounds", help_body)

    def test_negative_missing_flash_flag_in_cli_reference_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "CLI_REFERENCE_DOC",
            lambda s: s.replace("--allow-confirmed-ucb", "--removed-ucb-flag"),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("CLI_REFERENCE.md", err)
        self.assertIn("--allow-confirmed-ucb", err)

    def test_negative_missing_flash_env_var_in_cli_reference_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "CLI_REFERENCE_DOC",
            lambda s: s.replace("RUSTAUTO_FLASHER", "RUSTAUTO_REMOVED_ENV"),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("CLI_REFERENCE.md", err)
        self.assertIn("RUSTAUTO_FLASHER", err)

    def test_negative_missing_stack_config_key_in_cli_reference_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "CLI_REFERENCE_DOC",
            lambda s: s.replace("recursion_bounds", "removed_config_key"),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("CLI_REFERENCE.md", err)
        self.assertIn("recursion_bounds", err)

    def test_negative_missing_stack_config_key_in_help_text_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "STACK_ANALYZER_MAIN_RS",
            lambda s: s.replace("isr_cores", "removed_help_key", 1),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("rustauto-stack-analyzer/src/main.rs", err)
        self.assertIn("isr_cores", err)

    def test_negative_missing_u2b24e_ram_loader_in_agents_doc_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "AGENTS_DOC",
            lambda s: s.replace(" build-u2b24e-ram-loader", ""),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("AGENTS.md", err)
        self.assertIn("build-u2b24e-ram-loader", err)

    def test_helper_scripts_loader_extracts_all_six_scripts(self) -> None:
        errors: list[str] = []
        scripts = self.mod.load_helper_scripts(errors)
        self.assertEqual(errors, [])
        self.assertEqual(
            scripts,
            [
                "audit-target-libs.py",
                "cargo-stack-check.sh",
                "clang-tidy-report.py",
                "clippy-report.py",
                "lsl-to-ld.py",
                "rlink-to-ld.py",
                "run-qkit.py",
                "test-core-alloc.py",
                "test-fls-validation.py",
                "verify-traceability.py",
                "verify-tricore-flash-elf.py",
            ],
        )

    def test_cargo_rustauto_new_contract_loader(self) -> None:
        errors: list[str] = []
        flags, templates, boards, debuggers = self.mod.load_cargo_rustauto_new_contract(errors)
        self.assertEqual(errors, [])
        for flag in ("-t", "--target", "--template", "--board", "--prefix", "--toolchain-dir", "--debuggers", "--force"):
            self.assertIn(flag, flags)
        self.assertEqual(templates, ["nostd", "std", "c-ffi", "cmake-cpp", "autosar-swc", "multicore", "workspace"])
        self.assertEqual(boards, ["qemu", "iss", "silicon", "ram-hil"])
        self.assertEqual(debuggers, ["trace32", "gdb", "ude", "winidea", "csplus", "e2studio"])

    def test_rustauto_image_contract_loader(self) -> None:
        errors: list[str] = []
        flags = self.mod.load_rustauto_image_contract(errors)
        self.assertEqual(errors, [])
        for flag in ("--hex", "--srec", "--bin", "--gap-fill", "--crc-range", "--crc-symbol", "--json", "--help"):
            self.assertIn(flag, flags)

    def test_python_ast_flag_loaders_for_qkit_and_rlink(self) -> None:
        errors: list[str] = []
        qkit_flags = self.mod.load_python_script_cli_flags(self.mod.RUN_QKIT_PY, errors)
        rlink_flags = self.mod.load_python_script_cli_flags(self.mod.RLINK_TO_LD_PY, errors)
        self.assertEqual(errors, [])
        for flag in ("--prefix", "--out-dir", "--target", "--opt-levels", "--skip-compile", "--qemu-tricore", "--source-date-epoch", "--self-test", "--help"):
            self.assertIn(flag, qkit_flags)
        for flag in ("-o", "-output", "--output", "-start", "--start", "-rom", "--rom", "-entry", "--entry", "-cpu", "--cpu", "--allow-unsupported", "--self-test", "--help"):
            self.assertIn(flag, rlink_flags)

    def test_negative_divergent_helper_scripts_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "RELEASE_COMMON_SH",
            lambda s: s.replace("  run-qkit.py\n", ""),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("HELPER_SCRIPTS", err)
        self.assertIn("run-qkit.py", err)

    def test_negative_missing_helper_script_in_primary_docs_fails(self) -> None:
        for attr_name in ("CLI_REFERENCE_DOC", "IDE_SETUP_DOC", "README_DOC"):
            with self.subTest(doc=attr_name):
                rc, err = self._run_main_with_override(
                    attr_name,
                    lambda s: s.replace("rlink-to-ld.py", "removed-helper.py"),
                )
                self.assertNotEqual(rc, 0)
                self.assertIn("rlink-to-ld.py", err)

    def test_negative_stale_board_or_debugger_count_in_cli_reference_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "CLI_REFERENCE_DOC",
            lambda s: s.replace("4 board profiles", "3 board profiles", 1),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("CLI_REFERENCE.md", err)
        self.assertIn("3 board profiles", err)

        rc2, err2 = self._run_main_with_override(
            "CLI_REFERENCE_DOC",
            lambda s: s.replace("6 debugger configs", "4 debugger configs", 1),
        )
        self.assertNotEqual(rc2, 0)
        self.assertIn("CLI_REFERENCE.md", err2)
        self.assertIn("4 debuggers", err2)

    def test_negative_missing_audited_cli_flags_in_cli_reference_fails(self) -> None:
        cases = (
            ("--vendor-crates", "cargo-rustauto-new"),
            ("--crc-symbol", "rustauto-image"),
            ("--source-date-epoch", "run-qkit.py"),
            ("--allow-unsupported", "rlink-to-ld.py"),
        )
        for flag, tool in cases:
            with self.subTest(tool=tool, flag=flag):
                rc, err = self._run_main_with_override(
                    "CLI_REFERENCE_DOC",
                    lambda s, f=flag: s.replace(f, "--removed-flag"),
                )
                self.assertNotEqual(rc, 0)
                self.assertIn("CLI_REFERENCE.md", err)
                self.assertIn(flag, err)

    def test_negative_missing_qualification_doc_in_readme_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "README_DOC",
            lambda s: s.replace("qualification/TOOL_CLASSIFICATION.md", "qualification/REMOVED.md"),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("README.md", err)
        self.assertIn("qualification/TOOL_CLASSIFICATION.md", err)

    def test_negative_missing_template_or_debugger_in_ide_setup_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "IDE_SETUP_DOC",
            lambda s: s.replace("autosar-swc", "removed-template"),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("IDE_SETUP.md", err)
        self.assertIn("autosar-swc", err)

        rc2, err2 = self._run_main_with_override(
            "IDE_SETUP_DOC",
            lambda s: s.replace("e2studio", "removed_dbg"),
        )
        self.assertNotEqual(rc2, 0)
        self.assertIn("IDE_SETUP.md", err2)
        self.assertIn("e2studio", err2)

    def test_negative_env_prefixed_clang_example_missing_stack_size_flag_fails(self) -> None:
        rc, err = self._run_main_with_override(
            "CLI_REFERENCE_DOC",
            lambda s: s.replace("-fstack-size-section ", "", 1),
        )
        self.assertNotEqual(rc, 0)
        self.assertIn("CLI_REFERENCE.md", err)
        self.assertIn("-fstack-size-section", err)


if __name__ == "__main__":
    unittest.main()
