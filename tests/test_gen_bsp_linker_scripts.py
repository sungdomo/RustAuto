#!/usr/bin/env python3
"""Unit tests for scripts/gen-bsp-linker-scripts.py."""

from __future__ import annotations

import importlib.util
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
GEN_SCRIPT = ROOT / "scripts" / "gen-bsp-linker-scripts.py"
SCRIPTS_DIR = str(ROOT / "scripts")
if SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, SCRIPTS_DIR)

import elf32_util  # noqa: E402

GENERATED_SCRIPTS = (
    "bsp/tricore-tc3xx/aurix-tc3xx-illd.ld",
    "bsp/tricore-tc4xx/aurix-tc4dx-illd.ld",
    "bsp/tricore-tc3xx/memory.x",
    "bsp/tricore-tc4xx/memory.x",
    "bsp/rh850-u2x/ram-hil-u2b.x",
    "bsp/rh850-u2x/ram-hil-u2b-std.x",
    "bsp/tricore-tc4xx/ram-hil.x",
    "bsp/tricore-tc4xx/ram-hil-std.x",
    "bsp/tricore-tc3xx/qemu-testboard.x",
    "runtime/c/ld/tricore_default.ld",
    "bsp/rh850-u2x/memory.x",
    "runtime/c/ld/rh850_default.ld",
)


class TestGenBspLinkerScripts(unittest.TestCase):
    @staticmethod
    def _load_gen_module():
        spec = importlib.util.spec_from_file_location("gen_bsp_linker_scripts", GEN_SCRIPT)
        assert spec is not None and spec.loader is not None
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module

    def _run_gen(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(GEN_SCRIPT), *args],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=False,
        )

    def test_check_passes_on_clean_repo(self) -> None:
        proc = self._run_gen("--check")
        self.assertEqual(proc.returncode, 0, msg=proc.stderr + proc.stdout)
        self.assertIn("OK: all 12 generated BSP linker scripts match templates.", proc.stdout)

    def test_generated_headers_present(self) -> None:
        for rel in GENERATED_SCRIPTS:
            text = (ROOT / rel).read_text(encoding="utf-8")
            self.assertTrue(
                text.startswith("/* GENERATED FILE -- DO NOT EDIT DIRECTLY."),
                msg=f"{rel}: missing generated-file header comment",
            )
            self.assertIn("Template:   bsp/common/ld/", text, msg=f"{rel}: missing template reference")
            self.assertIn(
                "Regenerate: python3 scripts/gen-bsp-linker-scripts.py",
                text,
                msg=f"{rel}: missing regeneration command",
            )

    def test_check_detects_drift_and_write_mode_restores(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-gen-ld-test-") as td:
            tmp_root = Path(td)
            shutil.copytree(ROOT / "bsp", tmp_root / "bsp")
            shutil.copytree(ROOT / "runtime" / "c" / "ld", tmp_root / "runtime" / "c" / "ld")

            # Clean copy passes --check
            clean_proc = self._run_gen("--check", "--root", str(tmp_root))
            self.assertEqual(clean_proc.returncode, 0, msg=clean_proc.stderr + clean_proc.stdout)

            # Manual edits in both bsp/ and runtime/c/ld/ trigger nonzero exit with template + regeneration command
            for rel, template_rel, old, new in (
                ("bsp/rh850-u2x/ram-hil-u2b-std.x", "bsp/common/ld/rh850-ram-hil.x.in", "24K", "32K"),
                ("runtime/c/ld/tricore_default.ld", "bsp/common/ld/tricore-qemu.x.in", "16K", "24K"),
                ("runtime/c/ld/rh850_default.ld", "bsp/common/ld/rh850-flash.x.in", "64K", "80K"),
            ):
                target = tmp_root / rel
                orig = target.read_text(encoding="utf-8")
                target.write_text(orig.replace(old, new, 1), encoding="utf-8")

                drift_proc = self._run_gen("--check", "--root", str(tmp_root))
                self.assertNotEqual(drift_proc.returncode, 0)
                self.assertIn(rel, drift_proc.stderr)
                self.assertIn(template_rel, drift_proc.stderr)
                self.assertIn("python3 scripts/gen-bsp-linker-scripts.py", drift_proc.stderr)

                # Write mode regenerates deterministically and restores exact match
                write_proc = self._run_gen("--root", str(tmp_root))
                self.assertEqual(write_proc.returncode, 0, msg=write_proc.stderr + write_proc.stdout)
                self.assertEqual(target.read_text(encoding="utf-8"), orig)

                recheck_proc = self._run_gen("--check", "--root", str(tmp_root))
                self.assertEqual(recheck_proc.returncode, 0, msg=recheck_proc.stderr + recheck_proc.stdout)

    @staticmethod
    def _find_ld_lld() -> Path | None:
        direct = shutil.which("ld.lld")
        if direct:
            return Path(direct)
        rustc = shutil.which("rustc")
        if rustc:
            proc = subprocess.run(
                [rustc, "--print", "sysroot"],
                text=True,
                capture_output=True,
                check=False,
            )
            if proc.returncode == 0:
                sysroot = Path(proc.stdout.strip())
                for candidate in sysroot.glob("lib/rustlib/*/bin/gcc-ld/ld.lld"):
                    if candidate.is_file():
                        return candidate
        return None

    @staticmethod
    def _build_minimal_elf32_relocatable(*, include_hvtab: bool) -> bytes:
        """Build a minimal 32-bit little-endian ELF relocatable object for linker-script probing."""
        exec_flags = elf32_util.SHF_ALLOC | elf32_util.SHF_EXECINSTR
        sections = [
            elf32_util.Elf32SectionSpec(
                ".text._start", data=b"\x90" * 32, sh_flags=exec_flags, sh_addralign=4
            ),
            elf32_util.Elf32SectionSpec(
                ".traptab_tc0", data=b"\x90" * 256, sh_flags=exec_flags, sh_addralign=256
            ),
            elf32_util.Elf32SectionSpec(
                ".inttab_tc0", data=b"\x90" * 256, sh_flags=exec_flags, sh_addralign=8192
            ),
        ]
        if include_hvtab:
            sections.append(
                elf32_util.Elf32SectionSpec(
                    ".hvtab_tc0", data=b"\x90" * 256, sh_flags=exec_flags, sh_addralign=256
                )
            )
        sections.append(
            elf32_util.Elf32SectionSpec(
                ".text", data=b"\x90" * 16, sh_flags=exec_flags, sh_addralign=4
            )
        )
        return elf32_util.build_elf32(
            e_type=elf32_util.ET_REL,
            e_machine=elf32_util.EM_386,
            sections=sections,
            symbols=(
                elf32_util.Elf32SymbolSpec(
                    name="_start", st_value=0, st_size=32, st_info=0x12, st_shndx=1
                ),
            ),
        )

    def test_tricore_flash_scripts_place_start_at_pflash_origin(self) -> None:
        cases = (
            ("bsp/tricore-tc3xx/memory.x", "PFLASH0", False),
            ("bsp/tricore-tc4xx/memory.x", "PFLASH00", True),
        )
        ld_lld = self._find_ld_lld()

        for rel, region, has_hvtab in cases:
            text = (ROOT / rel).read_text(encoding="utf-8")
            start_m = re.search(
                rf"\.text\._start\s+ORIGIN\({region}\)\s*:\s*ALIGN\(4\)\s*\{{[^}}]*KEEP\(\*\(\.text\._start\)\)",
                text,
                re.S,
            )
            self.assertIsNotNone(start_m, msg=f"{rel}: missing .text._start at ORIGIN({region})")
            trap_pos = text.find(".traptab_tc0 : ALIGN(256)")
            int_pos = text.find(".inttab_tc0 : ALIGN(8192)")
            self.assertGreater(trap_pos, start_m.start(), msg=f"{rel}: .traptab_tc0 must follow .text._start")
            self.assertGreater(int_pos, trap_pos, msg=f"{rel}: .inttab_tc0 must follow .traptab_tc0")
            if has_hvtab:
                hv_pos = text.find(".hvtab_tc0 : ALIGN(256)")
                self.assertGreater(hv_pos, int_pos, msg=f"{rel}: .hvtab_tc0 must follow .inttab_tc0")

            if ld_lld is not None:
                with tempfile.TemporaryDirectory(prefix="rustauto-tricore-ld-probe-") as td:
                    td_path = Path(td)
                    obj_path = td_path / "probe.o"
                    elf_path = td_path / "probe.elf"
                    obj_path.write_bytes(self._build_minimal_elf32_relocatable(include_hvtab=has_hvtab))
                    proc = subprocess.run(
                        [str(ld_lld), "-T", str(ROOT / rel), "-o", str(elf_path), str(obj_path)],
                        text=True,
                        capture_output=True,
                        check=False,
                    )
                    self.assertEqual(proc.returncode, 0, msg=f"{rel}: ld.lld failed: {proc.stderr}")
                    elf = elf32_util.parse_elf32_bytes(elf_path.read_bytes(), path=str(elf_path))
                    syms = elf.symbols()
                    self.assertEqual(elf.e_entry, 0x80000000, msg=f"{rel}: e_entry != 0x80000000")
                    self.assertEqual(syms["_start"], 0x80000000, msg=f"{rel}: _start != 0x80000000")
                    self.assertGreater(syms["__TRAPTAB_CPU0"], 0x80000000)
                    self.assertEqual(syms["__TRAPTAB_CPU0"] % 256, 0)
                    self.assertGreater(syms["__INTTAB_CPU0"], syms["__TRAPTAB_CPU0"])
                    self.assertEqual(syms["__INTTAB_CPU0"] % 8192, 0)
                    if has_hvtab:
                        self.assertGreater(syms["__HVTAB_CPU0"], syms["__INTTAB_CPU0"])
                        self.assertEqual(syms["__HVTAB_CPU0"] % 256, 0)

    def test_for_loop_expansion_and_empty_list(self) -> None:
        mod = self._load_gen_module()
        with tempfile.TemporaryDirectory(prefix="rustauto-gen-ld-loop-") as td:
            tmp_root = Path(td)
            tpl_rel = "tpl.x.in"
            (tmp_root / tpl_rel).write_text(
                "{{HEADER_COMMENTS}}\n"
                "{{@for CORE in cores}}\n"
                "PROVIDE(__SYM{{CORE}} = {{VAL}});\n"
                "{{@endfor}}\n"
                "END\n",
                encoding="utf-8",
            )
            rendered = mod.render_target(
                tmp_root,
                {
                    "output": "out.ld",
                    "template": tpl_rel,
                    "header_comments": ["/* test */"],
                    "vars": {"VAL": "4K"},
                    "loops": {"cores": ["1", "2", "3"]},
                },
            )
            self.assertIn("PROVIDE(__SYM1 = 4K);\nPROVIDE(__SYM2 = 4K);\nPROVIDE(__SYM3 = 4K);\nEND\n", rendered)

            rendered_empty = mod.render_target(
                tmp_root,
                {
                    "output": "out.ld",
                    "template": tpl_rel,
                    "header_comments": ["/* test */"],
                    "vars": {"VAL": "4K"},
                    "loops": {"cores": []},
                },
            )
            self.assertNotIn("PROVIDE(__SYM", rendered_empty)
            self.assertTrue(rendered_empty.endswith("/* test */\nEND\n"))

    def test_for_loop_interactions_with_if_and_blocks(self) -> None:
        mod = self._load_gen_module()
        with tempfile.TemporaryDirectory(prefix="rustauto-gen-ld-interact-") as td:
            tmp_root = Path(td)
            tpl_rel = "interact.x.in"
            (tmp_root / tpl_rel).write_text(
                "{{HEADER_COMMENTS}}\n"
                "{{@if include_opt}}\n"
                "{{@for PE in pes}}\n"
                "OPT_PE{{PE}}\n"
                "{{@endfor}}\n"
                "{{@endif}}\n"
                "{{@blocks order}}\n"
                "{{@block alpha}}\n"
                "ALPHA_START\n"
                "{{@for CORE in cores}}\n"
                "{{@if extra}}\n"
                "EXTRA_{{CORE}}\n"
                "{{@endif}}\n"
                "CORE_{{CORE}} {{REGION}}\n"
                "{{@endfor}}\n"
                "ALPHA_END\n"
                "{{@endblock}}\n"
                "{{@block beta}}\n"
                "BETA\n"
                "{{@endblock}}\n"
                "{{@endblocks}}\n",
                encoding="utf-8",
            )

            rendered_on = mod.render_target(
                tmp_root,
                {
                    "output": "on.ld",
                    "template": tpl_rel,
                    "header_comments": ["/* on */"],
                    "vars": {"REGION": "PFLASH0"},
                    "flags": {"include_opt": True, "extra": True},
                    "loops": {"pes": ["0", "1"], "cores": ["1", "2"]},
                    "blocks": {"order": ["beta", "alpha"]},
                },
            )
            expected_body_on = (
                "/* on */\n"
                "OPT_PE0\n"
                "OPT_PE1\n"
                "BETA\n\n"
                "ALPHA_START\n"
                "EXTRA_1\n"
                "CORE_1 PFLASH0\n"
                "EXTRA_2\n"
                "CORE_2 PFLASH0\n"
                "ALPHA_END\n"
            )
            self.assertTrue(rendered_on.endswith(expected_body_on), msg=rendered_on)

            # When include_opt is False, 'pes' loop is stripped by _expand_conditionals
            # before _expand_loops runs, so omitting 'pes' from loops must succeed.
            rendered_off = mod.render_target(
                tmp_root,
                {
                    "output": "off.ld",
                    "template": tpl_rel,
                    "header_comments": ["/* off */"],
                    "vars": {"REGION": "PFLASH00"},
                    "flags": {"include_opt": False, "extra": False},
                    "loops": {"cores": ["1"]},
                    "blocks": {"order": ["alpha", "beta"]},
                },
            )
            expected_body_off = (
                "/* off */\n"
                "ALPHA_START\n"
                "CORE_1 PFLASH00\n"
                "ALPHA_END\n\n"
                "BETA\n"
            )
            self.assertTrue(rendered_off.endswith(expected_body_off), msg=rendered_off)

    def test_for_loop_error_handling(self) -> None:
        mod = self._load_gen_module()
        with tempfile.TemporaryDirectory(prefix="rustauto-gen-ld-err-") as td:
            tmp_root = Path(td)

            # Unknown loop key
            tpl_missing = "missing.x.in"
            (tmp_root / tpl_missing).write_text(
                "{{@for X in missing_key}}\n{{X}}\n{{@endfor}}\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "Unknown template loop: missing_key"):
                mod.render_target(
                    tmp_root,
                    {"output": "err.ld", "template": tpl_missing, "loops": {}},
                )

            # Non-list or non-string loop configuration
            for bad_loops in (
                {"cores": "123"},
                {"cores": [1, 2]},
                ["1", "2"],
                None,
            ):
                with self.assertRaises(ValueError):
                    mod.render_target(
                        tmp_root,
                        {"output": "err.ld", "template": tpl_missing, "loops": bad_loops},
                    )

            # Direct _expand_loops validation for non-list-of-strings
            with self.assertRaisesRegex(ValueError, "must be a list of strings"):
                mod._expand_loops("{{@for X in k}}\n{{X}}\n{{@endfor}}\n", {"k": [1, 2]})

            # Unclosed {{@for}}
            with self.assertRaisesRegex(ValueError, "Unclosed"):
                mod._expand_loops("{{@for X in k}}\n{{X}}\n", {"k": ["1"]})

            # Unmatched {{@endfor}}
            with self.assertRaisesRegex(ValueError, "Unexpected"):
                mod._expand_loops("hello\n{{@endfor}}\n", {"k": ["1"]})

            # Nested {{@for}}
            nested_tpl = (
                "{{@for A in outer}}\n"
                "{{@for B in inner}}\n"
                "{{A}}_{{B}}\n"
                "{{@endfor}}\n"
                "{{@endfor}}\n"
            )
            with self.assertRaisesRegex(ValueError, "Nested"):
                mod._expand_loops(nested_tpl, {"outer": ["1"], "inner": ["a"]})


if __name__ == "__main__":
    unittest.main()
