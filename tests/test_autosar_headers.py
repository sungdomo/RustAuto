#!/usr/bin/env python3
"""Offline unit tests for opt-in AUTOSAR Classic header distribution."""

from __future__ import annotations

import importlib.util
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
BUILD_C_RUNTIME_PATH = ROOT / "scripts" / "build-c-runtime.py"
AUTOSAR_INC_DIR = ROOT / "runtime" / "c" / "include" / "autosar"
EXPECTED_AUTOSAR_HEADERS = (
    "Bsw_MemMap.h",
    "Compiler.h",
    "Compiler_Cfg.h",
    "Det.h",
    "MemMap.h",
    "Os.h",
    "Platform_Types.h",
    "Rte_MemMap.h",
    "Rte_Type.h",
    "Std_Types.h",
    "Swc_MemMap.h",
)


def _load_build_c_runtime():
    spec = importlib.util.spec_from_file_location("build_c_runtime_mod", BUILD_C_RUNTIME_PATH)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class TestAutosarHeaderDistribution(unittest.TestCase):
    def test_sync_headers_installs_autosar_headers_in_subdir_only(self) -> None:
        mod = _load_build_c_runtime()
        with tempfile.TemporaryDirectory() as td:
            dst_include = Path(td) / "include"
            copied = mod.sync_headers(str(dst_include), force=True)
            self.assertGreater(copied, 0)

            autosar_dir = dst_include / "autosar"
            self.assertTrue(autosar_dir.is_dir(), "expected include/autosar directory")

            for header in EXPECTED_AUTOSAR_HEADERS:
                self.assertTrue(
                    (autosar_dir / header).is_file(),
                    f"missing {header} in synced include/autosar/",
                )
                self.assertFalse(
                    (dst_include / header).exists(),
                    f"{header} must NOT be installed into top-level include/",
                )

            # Second sync without force must be a no-op
            copied_again = mod.sync_headers(str(dst_include), force=False)
            self.assertEqual(copied_again, 0)

    def _preprocess(self, src: str, extra_flags: list[str]) -> subprocess.CompletedProcess[str]:
        clang = shutil.which("clang")
        if clang is None:
            self.skipTest("host clang not available for preprocessor verification")
        return subprocess.run(
            [
                clang,
                "-E",
                "-P",
                "-std=c11",
                "-isystem",
                str(AUTOSAR_INC_DIR),
                *extra_flags,
                "-x",
                "c",
                "-",
            ],
            input=src,
            text=True,
            capture_output=True,
            check=False,
        )

    def test_memmap_pragmas_across_tasking_hightec_and_ccrh_styles(self) -> None:
        # (macro_base, expected_section, kind)
        cases = [
            ("CODE_FAST", ".text_fast.autosar_code_fast", "code"),
            ("CONST_FAST_32", ".srodata.autosar_const_fast", "const"),
            ("VAR_FAST_INIT_32", ".sdata.autosar_var_fast", "fast_data"),
            ("VAR_FAST_CLEARED_32", ".sbss.autosar_var_fast", "bss"),
            ("VAR_FAST_NO_INIT_32", ".noinit.autosar_var_fast", "noinit"),
            ("CALIB_UNSPECIFIED", ".cal_overlay", "const"),
            ("CALIB_8", ".cal_overlay", "const"),
            ("CALIB_16", ".cal_overlay", "const"),
            ("CALIB_32", ".cal_overlay", "const"),
        ]
        for core in range(6):
            cases.extend(
                [
                    (f"CODE_TC{core}", f".pspr_code_tc{core}", "code"),
                    (f"VAR_INIT_TC{core}_32", f".data_tc{core}", "data"),
                    (f"VAR_CLEARED_TC{core}_32", f".bss_tc{core}", "bss"),
                    (f"VAR_NO_INIT_TC{core}_32", f".noinit_tc{core}", "noinit"),
                ]
            )
        for pe in range(4):
            cases.extend(
                [
                    (f"VAR_INIT_PE{pe}_32", f".data_pe{pe}", "data"),
                    (f"VAR_CLEARED_PE{pe}_32", f".bss_pe{pe}", "bss"),
                ]
            )
        for p_u, p_l in (
            ("QM", "qm"),
            ("ASIL_A", "asil_a"),
            ("ASIL_B", "asil_b"),
            ("ASIL_C", "asil_c"),
            ("ASIL_D", "asil_d"),
        ):
            cases.extend(
                [
                    (f"CODE_{p_u}", f".autosar_code_{p_l}", "code"),
                    (f"CONST_{p_u}_32", f".autosar_const_{p_l}", "const"),
                    (f"VAR_INIT_{p_u}_32", f".autosar_data_{p_l}", "data"),
                    (f"VAR_CLEARED_{p_u}_32", f".autosar_bss_{p_l}", "bss"),
                    (f"VAR_NO_INIT_{p_u}_32", f".autosar_noinit_{p_l}", "noinit"),
                ]
            )

        styles = (
            (
                "tasking",
                ["-D__TRICORE__"],
                {
                    "code": ('#pragma section code "{sec}"', "#pragma section code restore"),
                    "const": ('#pragma section farrom "{sec}"', "#pragma section restore"),
                    "data": ('#pragma section fardata "{sec}"', "#pragma section restore"),
                    "fast_data": ('#pragma section fardata "{sec}"', "#pragma section restore"),
                    "bss": ('#pragma section farbss "{sec}"', "#pragma section restore"),
                    "noinit": ('#pragma section farbss "{sec}"', "#pragma section restore"),
                },
            ),
            (
                "hightec",
                ["-D__TRICORE__", "-DRUSTAUTO_MEMMAP_STYLE_HIGHTEC"],
                {
                    "code": ('#pragma section "{sec}" ax', "#pragma section"),
                    "const": ('#pragma section "{sec}" a', "#pragma section"),
                    "data": ('#pragma section "{sec}" aw', "#pragma section"),
                    "fast_data": ('#pragma section "{sec}" aws', "#pragma section"),
                    "bss": ('#pragma section "{sec}" awB', "#pragma section"),
                    "noinit": ('#pragma section "{sec}" awc', "#pragma section"),
                },
            ),
            (
                "ccrh",
                ["-D__RH850__"],
                {
                    "code": ("#pragma section text {sec}", "#pragma section text default"),
                    "const": ('#pragma section const "{sec}"', "#pragma section default"),
                    "data": ("#pragma section data {sec}", "#pragma section default"),
                    "fast_data": ("#pragma section gp_disp16 {sec}", "#pragma section default"),
                    "bss": ("#pragma section bss {sec}", "#pragma section default"),
                    "noinit": ("#pragma section bss {sec}", "#pragma section default"),
                },
            ),
        )

        wrappers = (
            ("", "MemMap.h"),
            ("SWC_", "Swc_MemMap.h"),
            ("BSW_", "Bsw_MemMap.h"),
            ("RTE_", "Rte_MemMap.h"),
        )

        for style_name, flags, templates in styles:
            for pfx, hdr in wrappers:
                lines: list[str] = []
                expected_lines: list[str] = []
                for suffix, sec, kind in cases:
                    lines.append(f"#define {pfx}START_SEC_{suffix}")
                    lines.append(f"#include <{hdr}>")
                    lines.append(f"#define {pfx}STOP_SEC_{suffix}")
                    lines.append(f"#include <{hdr}>")
                    start_tmpl, stop_tmpl = templates[kind]
                    expected_lines.append(start_tmpl.format(sec=sec))
                    expected_lines.append(stop_tmpl)

                proc = self._preprocess("\n".join(lines) + "\n", flags)
                self.assertEqual(
                    proc.returncode,
                    0,
                    msg=f"{style_name} + {hdr} preprocessing failed:\n{proc.stderr}",
                )
                actual_pragmas = [ln.strip() for ln in proc.stdout.splitlines() if ln.strip().startswith("#pragma")]
                self.assertEqual(
                    actual_pragmas,
                    expected_lines,
                    msg=f"{style_name} + {hdr} pragma mismatch",
                )

    def test_memmap_headers_match_generator(self) -> None:
        gen_script = ROOT / "scripts" / "gen-autosar-memmap.py"
        self.assertTrue(gen_script.is_file(), "missing scripts/gen-autosar-memmap.py")
        proc = subprocess.run(
            [sys.executable, str(gen_script), "--check", "--root", str(ROOT)],
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(
            proc.returncode,
            0,
            msg=f"gen-autosar-memmap.py --check failed:\n{proc.stderr}\n{proc.stdout}",
        )

    def test_unknown_macros_trigger_error_in_all_memmap_headers(self) -> None:
        for hdr, macro, err_substr in (
            ("MemMap.h", "START_SEC_UNKNOWN_SECTION", "MemMap.h: unknown or missing"),
            ("Swc_MemMap.h", "SWC_START_SEC_UNKNOWN_SECTION", "Swc_MemMap.h: unknown or missing"),
            ("Bsw_MemMap.h", "BSW_START_SEC_UNKNOWN_SECTION", "Bsw_MemMap.h: unknown or missing"),
            ("Rte_MemMap.h", "RTE_START_SEC_UNKNOWN_SECTION", "Rte_MemMap.h: unknown or missing"),
        ):
            proc = self._preprocess(f"#define {macro}\n#include <{hdr}>\n", ["-D__TRICORE__"])
            self.assertNotEqual(proc.returncode, 0, msg=f"{hdr} unexpectedly accepted {macro}")
            self.assertIn(err_substr, proc.stderr, msg=f"{hdr} missing expected #error message")


if __name__ == "__main__":
    unittest.main()
