#!/usr/bin/env python3
"""Unit tests for scripts/generate-sbom.py deterministic SPDX 2.3 SBOM generation."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
import unittest

ROOT_DIR = Path(__file__).resolve().parent.parent
GENERATE_SBOM = ROOT_DIR / "scripts" / "generate-sbom.py"


class TestGenerateSbom(unittest.TestCase):
    def _run_generator(
        self,
        output_path: Path,
        epoch: int = 1735689600,
        root: Path = ROOT_DIR,
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [
                sys.executable,
                str(GENERATE_SBOM),
                "--root",
                str(root),
                "--version",
                "0.4.0",
                "--pkg-name",
                "rustauto-0.4.0-linux-x86_64",
                "--source-date-epoch",
                str(epoch),
                "--output",
                str(output_path),
            ],
            check=False,
            text=True,
            capture_output=True,
        )

    def test_spdx_2_3_schema_contents_and_determinism(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            out_a = Path(td) / "SBOM_a.spdx.json"
            out_b = Path(td) / "SBOM_b.spdx.json"

            res_a = self._run_generator(out_a, epoch=1735689600)
            self.assertEqual(res_a.returncode, 0, msg=res_a.stderr)
            res_b = self._run_generator(out_b, epoch=1735689600)
            self.assertEqual(res_b.returncode, 0, msg=res_b.stderr)

            bytes_a = out_a.read_bytes()
            bytes_b = out_b.read_bytes()
            self.assertEqual(bytes_a, bytes_b, "SBOM.spdx.json must be byte-identical for same SOURCE_DATE_EPOCH")

            raw_text = bytes_a.decode("utf-8")
            self.assertNotIn(str(ROOT_DIR), raw_text, "SBOM must not leak absolute host paths")

            doc = json.loads(raw_text)
            self.assertEqual(doc["spdxVersion"], "SPDX-2.3")
            self.assertEqual(doc["dataLicense"], "CC0-1.0")
            self.assertEqual(doc["SPDXID"], "SPDXRef-DOCUMENT")
            self.assertEqual(doc["name"], "rustauto-0.4.0-linux-x86_64")
            self.assertEqual(doc["creationInfo"]["created"], "2025-01-01T00:00:00Z")
            self.assertTrue(doc["creationInfo"]["creators"])
            self.assertEqual(doc["documentDescribes"], ["SPDXRef-Package-RustAuto"])

            pkgs = {p["name"]: p for p in doc["packages"]}
            self.assertIn("RustAuto", pkgs)
            self.assertEqual(pkgs["RustAuto"]["versionInfo"], "0.4.0")
            self.assertEqual(pkgs["RustAuto"]["licenseDeclared"], "Apache-2.0 OR MIT")

            self.assertIn("llvm-project", pkgs)
            self.assertEqual(pkgs["llvm-project"]["versionInfo"], "llvmorg-22.1.8")
            self.assertEqual(pkgs["llvm-project"]["licenseDeclared"], "Apache-2.0 WITH LLVM-exception")

            self.assertIn("rust", pkgs)
            self.assertEqual(pkgs["rust"]["versionInfo"], "1.101.0")
            self.assertEqual(pkgs["rust"]["licenseDeclared"], "Apache-2.0 OR MIT")

            self.assertIn("libclang", pkgs)
            self.assertEqual(pkgs["libclang"]["SPDXID"], "SPDXRef-Package-libclang")
            self.assertEqual(pkgs["libclang"]["versionInfo"], "llvmorg-22.1.8")
            self.assertEqual(
                pkgs["libclang"]["licenseDeclared"], "Apache-2.0 WITH LLVM-exception"
            )

            self.assertIn("bindgen-cli", pkgs)
            self.assertEqual(pkgs["bindgen-cli"]["SPDXID"], "SPDXRef-Package-bindgen-cli")
            self.assertEqual(pkgs["bindgen-cli"]["versionInfo"], "0.72.1")
            self.assertEqual(pkgs["bindgen-cli"]["licenseDeclared"], "BSD-3-Clause")

            self.assertIn("cbindgen", pkgs)
            self.assertEqual(pkgs["cbindgen"]["SPDXID"], "SPDXRef-Package-cbindgen")
            self.assertEqual(pkgs["cbindgen"]["versionInfo"], "0.29.2")
            self.assertEqual(pkgs["cbindgen"]["licenseDeclared"], "MPL-2.0")

            for ffi_spdx_id in (
                "SPDXRef-Package-libclang",
                "SPDXRef-Package-bindgen-cli",
                "SPDXRef-Package-cbindgen",
            ):
                self.assertIn(
                    {
                        "spdxElementId": "SPDXRef-Package-RustAuto",
                        "relationshipType": "CONTAINS",
                        "relatedSpdxElement": ffi_spdx_id,
                    },
                    doc["relationships"],
                )

            cargo_data = tomllib.loads((ROOT_DIR / "Cargo.toml").read_text(encoding="utf-8"))
            for member in cargo_data["workspace"]["members"]:
                crate_name = Path(member).name
                self.assertIn(crate_name, pkgs, f"workspace crate {crate_name} missing from SBOM")
            for excluded in cargo_data["workspace"].get("exclude", []):
                if excluded.startswith("crates/"):
                    crate_name = Path(excluded).name
                    self.assertIn(crate_name, pkgs, f"shipped crate {crate_name} missing from SBOM")

            self.assertIn("rustauto-profiler-builtins", pkgs)
            profiler_pkg = pkgs["rustauto-profiler-builtins"]
            self.assertEqual(profiler_pkg["SPDXID"], "SPDXRef-Package-Crate-rustauto-profiler-builtins")
            self.assertEqual(profiler_pkg["versionInfo"], "0.4.0")
            self.assertEqual(profiler_pkg["licenseDeclared"], "Apache-2.0 OR MIT")
            self.assertIn(
                {
                    "spdxElementId": "SPDXRef-Package-RustAuto",
                    "relationshipType": "CONTAINS",
                    "relatedSpdxElement": "SPDXRef-Package-Crate-rustauto-profiler-builtins",
                },
                doc["relationships"],
            )

            files = {f["fileName"]: f for f in doc["files"]}
            for patch_path in sorted((ROOT_DIR / "patches").glob("*.patch")):
                rel_name = f"./patches/{patch_path.name}"
                self.assertIn(rel_name, files)
                expected_sha = hashlib.sha256(patch_path.read_bytes()).hexdigest()
                checksums = files[rel_name]["checksums"]
                self.assertEqual(
                    checksums,
                    [{"algorithm": "SHA256", "checksumValue": expected_sha}],
                )

    def test_manifestless_excluded_main_rs_crate(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            fake_root = Path(td) / "repo"
            (fake_root / "crates" / "rustauto-bin-shim" / "src").mkdir(parents=True)
            (fake_root / "crates" / "rustauto-bin-shim" / "src" / "main.rs").write_text(
                "fn main() {}\n", encoding="utf-8"
            )
            (fake_root / "Cargo.toml").write_text(
                '[workspace]\n'
                'members = []\n'
                'exclude = ["crates/rustauto-bin-shim"]\n\n'
                '[workspace.package]\n'
                'version = "0.1.0"\n'
                'license = "Apache-2.0 OR MIT"\n',
                encoding="utf-8",
            )
            out = Path(td) / "SBOM.spdx.json"
            res = self._run_generator(out, root=fake_root)
            self.assertEqual(res.returncode, 0, msg=res.stderr)

            doc = json.loads(out.read_text(encoding="utf-8"))
            pkgs = {p["name"]: p for p in doc["packages"]}
            self.assertIn("rustauto-bin-shim", pkgs)
            self.assertEqual(pkgs["rustauto-bin-shim"]["versionInfo"], "0.4.0")
            self.assertEqual(pkgs["rustauto-bin-shim"]["licenseDeclared"], "Apache-2.0 OR MIT")
            self.assertIn(
                {
                    "spdxElementId": "SPDXRef-Package-RustAuto",
                    "relationshipType": "CONTAINS",
                    "relatedSpdxElement": "SPDXRef-Package-Crate-rustauto-bin-shim",
                },
                doc["relationships"],
            )

    def test_empty_excluded_crate_directory_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            fake_root = Path(td) / "repo"
            (fake_root / "crates" / "rustauto-empty").mkdir(parents=True)
            (fake_root / "Cargo.toml").write_text(
                '[workspace]\n'
                'members = []\n'
                'exclude = ["crates/rustauto-empty"]\n\n'
                '[workspace.package]\n'
                'version = "0.1.0"\n'
                'license = "Apache-2.0 OR MIT"\n',
                encoding="utf-8",
            )
            out = Path(td) / "SBOM.spdx.json"
            res = self._run_generator(out, root=fake_root)
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("crates/rustauto-empty", res.stderr)
            self.assertFalse(out.exists())

    def test_workspace_member_missing_cargo_toml_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            fake_root = Path(td) / "repo"
            (fake_root / "crates" / "rustauto-no-manifest" / "src").mkdir(parents=True)
            (fake_root / "crates" / "rustauto-no-manifest" / "src" / "lib.rs").write_text(
                "pub fn f() {}\n", encoding="utf-8"
            )
            (fake_root / "Cargo.toml").write_text(
                '[workspace]\n'
                'members = ["crates/rustauto-no-manifest"]\n'
                'exclude = []\n\n'
                '[workspace.package]\n'
                'version = "0.1.0"\n'
                'license = "Apache-2.0 OR MIT"\n',
                encoding="utf-8",
            )
            out = Path(td) / "SBOM.spdx.json"
            res = self._run_generator(out, root=fake_root)
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("crates/rustauto-no-manifest", res.stderr)
            self.assertFalse(out.exists())


if __name__ == "__main__":
    unittest.main()
