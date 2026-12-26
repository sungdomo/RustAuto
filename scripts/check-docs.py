#!/usr/bin/env python3
"""Offline consistency check for RustAuto RH850 ABI documentation.

Verifies that user-facing RH850 ABI documentation stays aligned with verified
ELF-EABI compiler behavior, does not advertise unsupported `-mabi=` flags,
and preserves cross-references to qualification artifacts.
"""

from __future__ import annotations

import argparse
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
RH850_ABI_DOC = ROOT / "docs" / "abi" / "RH850_ABI.md"
README_DOC = ROOT / "README.md"

MABI_PATTERN = re.compile(r"-mabi=[A-Za-z0-9_-]*")


def extract_markdown_section(text: str, heading: str) -> str:
    """Return content of a level-2 Markdown section starting at `heading`."""
    pattern = re.compile(
        rf"^##\s+{re.escape(heading)}\s*$(.*?)(?=^##\s+|\Z)",
        re.MULTILINE | re.DOTALL,
    )
    match = pattern.search(text)
    return match.group(1) if match else ""


def check_rh850_abi_doc(errors: list[str]) -> None:
    if not RH850_ABI_DOC.is_file():
        errors.append(f"Missing required file: {RH850_ABI_DOC.relative_to(ROOT)}")
        return

    text = RH850_ABI_DOC.read_text(encoding="utf-8")
    rel = RH850_ABI_DOC.relative_to(ROOT)

    for match in MABI_PATTERN.finditer(text):
        errors.append(
            f"{rel}: contains unsupported RH850 flag '{match.group(0)}' "
            "(Clang RH850 driver only parses -mcpu=)"
        )

    if "ELF-EABI" not in text:
        errors.append(f"{rel}: must declare ELF-EABI as the implemented RH850 ABI")

    for required_ref in (
        "qualification/ABI_INTEROP.md",
        "qualification/SAFETY_MANUAL.md",
    ):
        if required_ref not in text:
            errors.append(f"{rel}: missing required reference to '{required_ref}'")

    required_topics = [
        ('-mcpu=', "driver -mcpu= selection note"),
        ('relocation type `100`', "lld rejection of CC-RH relocation 100"),
        ('#[link_name = "_sym"]', "leading underscore symbol FFI workaround"),
        ("r7:r8", "CC-RH vs ELF-EABI 64-bit argument alignment divergence"),
        ("sret", "CC-RH vs ELF-EABI <= 8B struct return divergence"),
        ("varargs", "CC-RH vs ELF-EABI variadic function divergence"),
    ]
    for needle, label in required_topics:
        if needle not in text:
            errors.append(f"{rel}: missing documented rule for {label} ('{needle}')")


def check_readme_doc(errors: list[str]) -> None:
    if not README_DOC.is_file():
        errors.append(f"Missing required file: {README_DOC.relative_to(ROOT)}")
        return

    text = README_DOC.read_text(encoding="utf-8")
    rel = README_DOC.relative_to(ROOT)

    for match in MABI_PATTERN.finditer(text):
        errors.append(f"{rel}: contains unsupported flag '{match.group(0)}'")

    for line in text.splitlines():
        if "rh850-" in line and "CC-RH ABI" in line:
            errors.append(
                f"{rel}: RH850 target row must not be labeled 'CC-RH ABI': {line.strip()}"
            )

    docs_section = extract_markdown_section(text, "Documentation & Qualification")
    if not docs_section:
        errors.append(f"{rel}: missing '## Documentation & Qualification' section")
        return

    for required_ref in (
        "docs/abi/RH850_ABI.md",
        "qualification/ABI_INTEROP.md",
        "qualification/SAFETY_MANUAL.md",
    ):
        if required_ref not in docs_section:
            errors.append(
                f"{rel}: '## Documentation & Qualification' table is missing '{required_ref}'"
            )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args(argv)

    errors: list[str] = []
    check_rh850_abi_doc(errors)
    check_readme_doc(errors)

    if errors:
        print("RH850 ABI documentation consistency check FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print("RH850 ABI documentation consistency check passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
