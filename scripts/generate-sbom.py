#!/usr/bin/env python3
"""Generate a deterministic SPDX 2.3 JSON SBOM for RustAuto releases."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import re
import sys
import tomllib

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402

LLVM_BASELINE = "llvmorg-22.1.8"
RUST_BASELINE = "1.101.0"
LIBCLANG_VERSION = LLVM_BASELINE
LIBCLANG_LICENSE = "Apache-2.0 WITH LLVM-exception"
BINDGEN_CLI_VERSION = "0.72.1"
BINDGEN_CLI_LICENSE = "BSD-3-Clause"
CBINDGEN_VERSION = "0.29.2"
CBINDGEN_LICENSE = "MPL-2.0"
SPDX_VERSION = "SPDX-2.3"
SPDX_DATA_LICENSE = "CC0-1.0"
SPDX_LICENSE_LIST_VERSION = "3.24"
DEFAULT_LICENSE = "Apache-2.0 OR MIT"


def _sanitize_spdx_id(raw: str) -> str:
    """Return an SPDX-2.3-compliant identifier fragment ([A-Za-z0-9.-]+)."""
    sanitized = re.sub(r"[^A-Za-z0-9.-]+", "-", raw).strip("-")
    return sanitized or "unknown"


def _resolve_workspace_field(
    pkg_table: dict,
    ws_pkg_table: dict,
    key: str,
    default: str,
) -> str:
    val = pkg_table.get(key)
    if isinstance(val, str) and val.strip():
        return val.strip()
    if isinstance(val, dict) and val.get("workspace") is True:
        ws_val = ws_pkg_table.get(key)
        if isinstance(ws_val, str) and ws_val.strip():
            return ws_val.strip()
    return default


def load_workspace_crates(
    root: Path,
    version: str | None = None,
) -> list[dict[str, str]]:
    """Read workspace member and excluded crates deterministically from Cargo.toml."""
    cargo_toml = root / "Cargo.toml"
    data = tomllib.loads(cargo_toml.read_text(encoding="utf-8"))
    workspace = data.get("workspace", {})
    ws_pkg = workspace.get("package", {})
    ws_default_version = str(ws_pkg.get("version", "0.1.0"))
    ws_default_license = str(ws_pkg.get("license", DEFAULT_LICENSE))
    fallback_version = (
        version.strip()
        if isinstance(version, str) and version.strip()
        else ws_default_version
    )

    members = [str(m) for m in workspace.get("members", [])]
    excluded_crates = [
        str(excluded)
        for excluded in workspace.get("exclude", [])
        if str(excluded).startswith("crates/")
    ]
    member_set = set(members)
    candidates = sorted(member_set | set(excluded_crates))

    crates: list[dict[str, str]] = []
    for member in candidates:
        member_dir = root / member
        member_toml = member_dir / "Cargo.toml"
        if member_toml.is_file():
            mdata = tomllib.loads(member_toml.read_text(encoding="utf-8"))
            pkg = mdata.get("package", {})
            name = str(pkg.get("name") or Path(member).name)
            crate_version = _resolve_workspace_field(
                pkg, ws_pkg, "version", ws_default_version
            )
            license_expr = _resolve_workspace_field(
                pkg, ws_pkg, "license", ws_default_license
            )
            crates.append(
                {
                    "name": name,
                    "version": crate_version,
                    "license": license_expr,
                    "path": f"./{member}",
                }
            )
            continue

        if member in member_set:
            raise ValueError(
                f"Workspace member '{member}' is missing Cargo.toml ({member_toml})"
            )

        has_rust_entrypoint = (member_dir / "src" / "lib.rs").is_file() or (
            member_dir / "src" / "main.rs"
        ).is_file()
        if not has_rust_entrypoint:
            raise ValueError(
                f"Excluded crate '{member}' has neither Cargo.toml nor "
                "src/lib.rs or src/main.rs"
            )

        crates.append(
            {
                "name": Path(member).name,
                "version": fallback_version,
                "license": ws_default_license,
                "path": f"./{member}",
            }
        )

    crates.sort(key=lambda c: c["name"])
    return crates


def load_patch_files(root: Path) -> list[dict[str, str]]:
    """Collect sorted patches/*.patch files and their SHA-256 digests."""
    patches_dir = root / "patches"
    if not patches_dir.is_dir():
        return []

    patches: list[dict[str, str]] = []
    for patch_path in sorted(patches_dir.glob("*.patch"), key=lambda p: p.name):
        if not patch_path.is_file():
            continue
        patches.append(
            {
                "name": patch_path.name,
                "rel_path": f"./patches/{patch_path.name}",
                "sha256": cli_util.sha256_file(patch_path),
            }
        )
    return patches


def build_sbom_document(
    *,
    root: Path,
    version: str,
    pkg_name: str,
    source_date_epoch: int,
) -> dict:
    """Build a deterministic SPDX 2.3 JSON document dictionary."""
    created_utc = datetime.fromtimestamp(
        source_date_epoch, tz=timezone.utc
    ).strftime("%Y-%m-%dT%H:%M:%SZ")

    doc_namespace = (
        f"https://github.com/sungdomo/RustAuto/spdx/{pkg_name}-{source_date_epoch}"
    )

    root_spdx_id = "SPDXRef-Package-RustAuto"
    llvm_spdx_id = "SPDXRef-Package-LLVM"
    rust_spdx_id = "SPDXRef-Package-Rust"
    libclang_spdx_id = "SPDXRef-Package-libclang"
    bindgen_spdx_id = "SPDXRef-Package-bindgen-cli"
    cbindgen_spdx_id = "SPDXRef-Package-cbindgen"

    packages: list[dict] = [
        {
            "SPDXID": root_spdx_id,
            "name": "RustAuto",
            "versionInfo": version,
            "downloadLocation": "https://github.com/sungdomo/RustAuto",
            "filesAnalyzed": False,
            "licenseConcluded": DEFAULT_LICENSE,
            "licenseDeclared": DEFAULT_LICENSE,
            "copyrightText": "NOASSERTION",
            "supplier": "Organization: RustAuto",
        },
        {
            "SPDXID": llvm_spdx_id,
            "name": "llvm-project",
            "versionInfo": LLVM_BASELINE,
            "downloadLocation": (
                f"https://github.com/llvm/llvm-project/releases/tag/{LLVM_BASELINE}"
            ),
            "filesAnalyzed": False,
            "licenseConcluded": "Apache-2.0 WITH LLVM-exception",
            "licenseDeclared": "Apache-2.0 WITH LLVM-exception",
            "copyrightText": "NOASSERTION",
            "supplier": "Organization: LLVM Project",
        },
        {
            "SPDXID": rust_spdx_id,
            "name": "rust",
            "versionInfo": RUST_BASELINE,
            "downloadLocation": (
                f"https://github.com/rust-lang/rust/releases/tag/{RUST_BASELINE}"
            ),
            "filesAnalyzed": False,
            "licenseConcluded": DEFAULT_LICENSE,
            "licenseDeclared": DEFAULT_LICENSE,
            "copyrightText": "NOASSERTION",
            "supplier": "Organization: The Rust Project Developers",
        },
        {
            "SPDXID": libclang_spdx_id,
            "name": "libclang",
            "versionInfo": LIBCLANG_VERSION,
            "downloadLocation": (
                f"https://github.com/llvm/llvm-project/releases/tag/{LIBCLANG_VERSION}"
            ),
            "filesAnalyzed": False,
            "licenseConcluded": LIBCLANG_LICENSE,
            "licenseDeclared": LIBCLANG_LICENSE,
            "copyrightText": "NOASSERTION",
            "supplier": "Organization: LLVM Project",
        },
        {
            "SPDXID": bindgen_spdx_id,
            "name": "bindgen-cli",
            "versionInfo": BINDGEN_CLI_VERSION,
            "downloadLocation": (
                f"https://crates.io/crates/bindgen-cli/{BINDGEN_CLI_VERSION}"
            ),
            "filesAnalyzed": False,
            "licenseConcluded": BINDGEN_CLI_LICENSE,
            "licenseDeclared": BINDGEN_CLI_LICENSE,
            "copyrightText": "NOASSERTION",
            "supplier": "Organization: rust-bindgen Contributors",
        },
        {
            "SPDXID": cbindgen_spdx_id,
            "name": "cbindgen",
            "versionInfo": CBINDGEN_VERSION,
            "downloadLocation": (
                f"https://crates.io/crates/cbindgen/{CBINDGEN_VERSION}"
            ),
            "filesAnalyzed": False,
            "licenseConcluded": CBINDGEN_LICENSE,
            "licenseDeclared": CBINDGEN_LICENSE,
            "copyrightText": "NOASSERTION",
            "supplier": "Organization: Mozilla",
        },
    ]

    relationships: list[dict[str, str]] = [
        {
            "spdxElementId": "SPDXRef-DOCUMENT",
            "relationshipType": "DESCRIBES",
            "relatedSpdxElement": root_spdx_id,
        },
        {
            "spdxElementId": root_spdx_id,
            "relationshipType": "DEPENDS_ON",
            "relatedSpdxElement": llvm_spdx_id,
        },
        {
            "spdxElementId": root_spdx_id,
            "relationshipType": "DEPENDS_ON",
            "relatedSpdxElement": rust_spdx_id,
        },
        {
            "spdxElementId": root_spdx_id,
            "relationshipType": "CONTAINS",
            "relatedSpdxElement": libclang_spdx_id,
        },
        {
            "spdxElementId": root_spdx_id,
            "relationshipType": "CONTAINS",
            "relatedSpdxElement": bindgen_spdx_id,
        },
        {
            "spdxElementId": root_spdx_id,
            "relationshipType": "CONTAINS",
            "relatedSpdxElement": cbindgen_spdx_id,
        },
    ]

    for crate in load_workspace_crates(root, version=version):
        crate_id = f"SPDXRef-Package-Crate-{_sanitize_spdx_id(crate['name'])}"
        packages.append(
            {
                "SPDXID": crate_id,
                "name": crate["name"],
                "versionInfo": crate["version"],
                "downloadLocation": "NOASSERTION",
                "filesAnalyzed": False,
                "licenseConcluded": crate["license"],
                "licenseDeclared": crate["license"],
                "copyrightText": "NOASSERTION",
                "supplier": "Organization: RustAuto",
            }
        )
        relationships.append(
            {
                "spdxElementId": root_spdx_id,
                "relationshipType": "CONTAINS",
                "relatedSpdxElement": crate_id,
            }
        )

    files: list[dict] = []
    for patch in load_patch_files(root):
        file_id = f"SPDXRef-File-Patch-{_sanitize_spdx_id(patch['name'])}"
        files.append(
            {
                "SPDXID": file_id,
                "fileName": patch["rel_path"],
                "checksums": [
                    {
                        "algorithm": "SHA256",
                        "checksumValue": patch["sha256"],
                    }
                ],
                "licenseConcluded": DEFAULT_LICENSE,
                "licenseInfoInFiles": ["NOASSERTION"],
                "copyrightText": "NOASSERTION",
            }
        )
        lower_name = patch["name"].lower()
        if lower_name.startswith("llvm"):
            target_pkg = llvm_spdx_id
        elif lower_name.startswith("rust"):
            target_pkg = rust_spdx_id
        else:
            target_pkg = root_spdx_id
        relationships.append(
            {
                "spdxElementId": file_id,
                "relationshipType": "PATCH_APPLIED",
                "relatedSpdxElement": target_pkg,
            }
        )

    return {
        "spdxVersion": SPDX_VERSION,
        "dataLicense": SPDX_DATA_LICENSE,
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": pkg_name,
        "documentNamespace": doc_namespace,
        "creationInfo": {
            "created": created_utc,
            "creators": [
                f"Tool: rustauto-package-release-{version}",
                "Organization: RustAuto",
            ],
            "licenseListVersion": SPDX_LICENSE_LIST_VERSION,
        },
        "documentDescribes": [root_spdx_id],
        "packages": packages,
        "files": files,
        "relationships": relationships,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Generate a deterministic SPDX 2.3 JSON SBOM for RustAuto."
    )
    parser.add_argument(
        "--root",
        type=Path,
        default=Path(__file__).resolve().parent.parent,
        help="RustAuto repository root containing Cargo.toml and patches/",
    )
    parser.add_argument(
        "--version",
        default="0.4.0",
        help="RustAuto release version (default: 0.4.0)",
    )
    parser.add_argument(
        "--pkg-name",
        default="",
        help="Release package name (default: rustauto-<version>-linux-x86_64)",
    )
    parser.add_argument(
        "--source-date-epoch",
        type=int,
        required=True,
        help="Deterministic UNIX epoch timestamp (SOURCE_DATE_EPOCH)",
    )
    parser.add_argument(
        "--output",
        type=Path,
        required=True,
        help="Destination path for SBOM.spdx.json",
    )
    args = parser.parse_args(argv)

    pkg_name = args.pkg_name or f"rustauto-{args.version}-linux-x86_64"
    try:
        doc = build_sbom_document(
            root=args.root.resolve(),
            version=args.version,
            pkg_name=pkg_name,
            source_date_epoch=args.source_date_epoch,
        )
    except ValueError as exc:
        cli_util.die(str(exc))

    args.output.parent.mkdir(parents=True, exist_ok=True)
    rendered = json.dumps(doc, indent=2, sort_keys=True) + "\n"
    args.output.write_text(rendered, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
