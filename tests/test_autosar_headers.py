#!/usr/bin/env python3
"""Offline unit tests for opt-in AUTOSAR Classic header distribution."""

from __future__ import annotations

import importlib.util
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
BUILD_C_RUNTIME_PATH = ROOT / "scripts" / "build-c-runtime.py"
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


if __name__ == "__main__":
    unittest.main()
