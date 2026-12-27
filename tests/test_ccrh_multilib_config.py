#!/usr/bin/env python3
"""Offline unit tests for RH850 CC-RH multilib definitions and runtime symbol contracts."""

from __future__ import annotations

import importlib.util
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parent.parent


def _load_build_c_runtime():
    spec = importlib.util.spec_from_file_location(
        "build_c_runtime", ROOT / "scripts" / "build-c-runtime.py"
    )
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _parse_multilib_yaml(yaml_text: str) -> tuple[list[tuple[str, list[str]]], list[tuple[str, list[str]]]]:
    """Minimal parser for scripts/build-c-runtime.py MULTILIB_YAML (no PyYAML dependency)."""
    variants: list[tuple[str, list[str]]] = []
    mappings: list[tuple[str, list[str]]] = []
    section = ""
    cur_key = ""
    for raw_line in yaml_text.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        if line == "Variants:":
            section = "variants"
            continue
        if line == "Mappings:":
            section = "mappings"
            continue
        if section == "variants":
            if line.startswith("- Dir:"):
                cur_key = line.split(":", 1)[1].strip()
            elif line.startswith("Flags:"):
                flags = [f.strip() for f in line.split("[", 1)[1].rstrip("]").split(",") if f.strip()]
                variants.append((cur_key, flags))
        elif section == "mappings":
            if line.startswith("- Match:"):
                cur_key = line.split(":", 1)[1].strip()
            elif line.startswith("Flags:"):
                flags = [f.strip() for f in line.split("[", 1)[1].rstrip("]").split(",") if f.strip()]
                mappings.append((cur_key, flags))
    return variants, mappings


def _select_multilibs(
    variants: list[tuple[str, list[str]]],
    mappings: list[tuple[str, list[str]]],
    driver_flags: list[str],
) -> list[str]:
    expanded = set(driver_flags)
    for pattern, mapped_flags in mappings:
        rx = re.compile(f"^(?:{pattern})$")
        if any(rx.match(flag) for flag in list(expanded)):
            expanded.update(mapped_flags)
    return [d for d, req_flags in variants if all(rf in expanded for rf in req_flags)]


class TestCcrhMultilibConfig(unittest.TestCase):
    def test_multilibs_include_isolated_ccrh_variants(self) -> None:
        mod = _load_build_c_runtime()
        by_dir = {entry["dir"]: entry for entry in mod.MULTILIBS}
        expected_ccrh = {
            "rh850/g3m-ccrh": "rh850g3m",
            "rh850/g4mh-ccrh": "rh850g4mh",
            "rh850/g4mh-fxu-ccrh": "rh850g4mh-fxu",
        }
        for subdir, cpu in expected_ccrh.items():
            self.assertIn(subdir, by_dir)
            entry = by_dir[subdir]
            self.assertEqual(entry["triple"], "rh850-unknown-none-ccrh")
            self.assertEqual(entry["cpu"], cpu)
            self.assertEqual(entry.get("abi"), "ccrh")

        for eabi_dir in ("rh850/g3m", "rh850/g4mh", "rh850/g4mh-fxu"):
            self.assertIn(eabi_dir, by_dir)
            self.assertEqual(by_dir[eabi_dir]["triple"], "rh850-unknown-none-eabi")
            self.assertNotEqual(by_dir[eabi_dir].get("abi"), "ccrh")

    def test_multilib_yaml_mutual_exclusion_and_selection(self) -> None:
        mod = _load_build_c_runtime()
        variants, mappings = _parse_multilib_yaml(mod.MULTILIB_YAML)

        cases = [
            (["--target=tricore-unknown-none-eabi", "-mcpu=tc37x"], ["tricore/tc162"]),
            (["--target=tricore-unknown-none-eabi", "-mcpu=tc49x"], ["tricore/tc18"]),
            (["--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-mabi=eabi"], ["rh850/g4mh"]),
            (["--target=rh850-unknown-none-eabi", "-mcpu=rh850g3m", "-mabi=eabi"], ["rh850/g3m"]),
            (["--target=rh850-unknown-none-eabi", "-mcpu=rh850g3kh", "-mabi=eabi"], ["rh850/g3m"]),
            (["--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh-fxu", "-mabi=eabi"], ["rh850/g4mh-fxu"]),
            (["--target=rh850-unknown-none-ccrh", "-mcpu=rh850g4mh", "-mabi=ccrh"], ["rh850/g4mh-ccrh"]),
            (["--target=rh850-unknown-none-ccrh", "-mcpu=rh850g3m", "-mabi=ccrh"], ["rh850/g3m-ccrh"]),
            (["--target=rh850-unknown-none-ccrh", "-mcpu=rh850g3kh", "-mabi=ccrh"], ["rh850/g3m-ccrh"]),
            (["--target=rh850-unknown-none-ccrh", "-mcpu=rh850g4mh-fxu", "-mabi=ccrh"], ["rh850/g4mh-fxu-ccrh"]),
            (["--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-mabi=ccrh"], ["rh850/g4mh-ccrh"]),
            (["--target=rh850-unknown-none-eabi", "-mcpu=rh850g3kh", "-mabi=ccrh"], ["rh850/g3m-ccrh"]),
            (["--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh-fxu", "-mabi=ccrh"], ["rh850/g4mh-fxu-ccrh"]),
            (["--target=rh850-unknown-none-ccrh", "-mcpu=rh850g4mh", "-mabi=eabi"], ["rh850/g4mh"]),
            (["--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-mabi=invalid"], []),
        ]
        for flags, expected in cases:
            self.assertEqual(
                _select_multilibs(variants, mappings, flags),
                expected,
                f"Unexpected multilib selection for {flags}",
            )

    def test_rh850_runtime_ccrh_symbol_mangling(self) -> None:
        crt0 = (ROOT / "runtime/c/crt/rh850_crt0.s").read_text(encoding="utf-8")
        self.assertIn(".ifdef RH850_CCRH", crt0)
        self.assertIn("jarl ___rustauto_crt_start, r31", crt0)
        self.assertIn("jarl __rustauto_crt_start, r31", crt0)

        setjmp_s = (ROOT / "runtime/c/crt/rh850_setjmp.s").read_text(encoding="utf-8")
        for sym in ("_setjmp", "setjmp", "_longjmp", "longjmp"):
            self.assertIn(f".globl {sym}", setjmp_s)

        unwind_s = (ROOT / "runtime/c/crt/rh850_unwind.s").read_text(encoding="utf-8")
        for sym in (
            ".globl __Unwind_RaiseException",
            ".globl _Unwind_RaiseException",
            ".globl __Unwind_Resume",
            ".globl _Unwind_Resume",
            "jarl __rustauto_rh850_unwind, r31",
            "jarl _rustauto_rh850_unwind, r31",
        ):
            self.assertIn(sym, unwind_s)

        ld_txt = (ROOT / "runtime/c/ld/rh850_default.ld").read_text(encoding="utf-8")
        for sym in (
            "___init_array_start",
            "___init_array_end",
            "___fini_array_start",
            "___fini_array_end",
            "___eh_frame_hdr_start",
            "___eh_frame_hdr_end",
            "___eh_frame_start",
            "___eh_frame_end",
            "___HEAP_BEGIN",
            "___HEAP_END",
            "___STACK_BEGIN",
            "___STACK_END",
        ):
            self.assertIn(sym, ld_txt)


if __name__ == "__main__":
    unittest.main()
