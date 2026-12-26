#!/usr/bin/env python3
"""Offline consistency check for RustAuto RH850 ABI and qualification docs.

Verifies that user-facing and ISO 26262-8 qualification documentation stay
aligned with the shipped dual-ABI RH850 contract:
  - Default ELF-EABI preserved for rh850-*-unknown-none-eabi
  - Opt-in native CC-RH ABI (-mabi=ccrh, rh850-g3m/g4mh-unknown-none-ccrh)
  - Direct lld linking of Renesas CC-RH R_V850_PC9 (100) and R_V850_PC16U (95)
  - 10 total Rust targets (6 #![no_std] + 4 std) across README and qualification docs
"""

from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
RH850_ABI_DOC = ROOT / "docs" / "abi" / "RH850_ABI.md"
README_DOC = ROOT / "README.md"
QUAL_REPORT_DOC = ROOT / "qualification" / "QUALIFICATION_REPORT.md"
TCL_PLAN_DOC = ROOT / "qualification" / "TCL_PLAN.md"

CCRH_TARGETS = (
    "rh850-g3m-unknown-none-ccrh",
    "rh850-g4mh-unknown-none-ccrh",
)
EABI_TARGETS = (
    "rh850-g3m-unknown-none-eabi",
    "rh850-g4mh-unknown-none-eabi",
)

FORBIDDEN_RELOC100_REJECTION = re.compile(
    r"lld[^\n.]{0,120}\breject(?:s|ed|ing)?\b[^\n.]{0,120}(?:reloc(?:ation)?(?:\s+type)?\s*`?100`?|cc-rh[^\n.]{0,40}\.obj)",
    re.IGNORECASE,
)
FORBIDDEN_NO_ABI_FLAG = re.compile(
    r"(?:does not provide any ABI-selection CLI option|only parses `-mcpu=`|implements a single[^\n.]{0,40}ELF-EABI)",
    re.IGNORECASE,
)
FORBIDDEN_EIGHT_TARGETS = re.compile(
    r"(?:\b8 Rust targets\b|Supported Rust Targets \(8\))",
    re.IGNORECASE,
)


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

    if FORBIDDEN_NO_ABI_FLAG.search(text):
        errors.append(
            f"{rel}: contains outdated claim denying -mabi=ccrh / opt-in CC-RH ABI support"
        )
    if FORBIDDEN_RELOC100_REJECTION.search(text):
        errors.append(
            f"{rel}: contains outdated claim that lld rejects CC-RH .obj files or relocation 100"
        )

    for required_ref in (
        "qualification/ABI_INTEROP.md",
        "qualification/SAFETY_MANUAL.md",
    ):
        if required_ref not in text:
            errors.append(f"{rel}: missing required reference to '{required_ref}'")

    required_topics = [
        ("ELF-EABI", "default RH850 ELF-EABI profile"),
        ("-mabi=ccrh", "opt-in Clang/LLVM -mabi=ccrh ABI flag"),
        ("-mcpu=", "driver -mcpu= selection note"),
        ("rh850-g3m-unknown-none-ccrh", "RH850 G3M CC-RH Rust target"),
        ("rh850-g4mh-unknown-none-ccrh", "RH850 G4MH CC-RH Rust target"),
        ("rh850-g3m-unknown-none-eabi", "RH850 G3M default ELF-EABI target"),
        ("rh850-g4mh-unknown-none-eabi", "RH850 G4MH default ELF-EABI target"),
        ("lib/clang-runtimes/", "ELF-EABI C/C++ multilib scope note"),
        ("R_V850_PC9", "direct lld support for R_V850_PC9 (relocation 100)"),
        ("`100`", "relocation type 100 documentation"),
        ("R_V850_PC16U", "direct lld support for R_V850_PC16U (relocation 95)"),
        ('#[link_name = "_sym"]', "leading underscore symbol FFI note"),
        ("r7:r8", "CC-RH vs ELF-EABI 64-bit argument alignment rule"),
        ("sret", "CC-RH vs ELF-EABI <= 8B struct return rule"),
        ("varargs", "CC-RH vs ELF-EABI variadic function rule"),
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

    if FORBIDDEN_EIGHT_TARGETS.search(text):
        errors.append(
            f"{rel}: contains outdated '8 Rust targets' count (expected 10 Rust targets)"
        )
    if FORBIDDEN_RELOC100_REJECTION.search(text):
        errors.append(
            f"{rel}: contains outdated claim that lld rejects CC-RH .obj files or relocation 100"
        )

    if "-mabi=ccrh" not in text:
        errors.append(f"{rel}: missing '-mabi=ccrh' documentation")

    targets_section = extract_markdown_section(text, "Supported Targets")
    if not targets_section:
        errors.append(f"{rel}: missing '## Supported Targets' section")
    else:
        for tgt in CCRH_TARGETS:
            row = next(
                (line for line in targets_section.splitlines() if f"`{tgt}`" in line),
                "",
            )
            if not row:
                errors.append(
                    f"{rel}: '## Supported Targets' table is missing '{tgt}'"
                )
            elif "CC-RH ABI" not in row:
                errors.append(
                    f"{rel}: target row for '{tgt}' must document CC-RH ABI: {row.strip()}"
                )

        for tgt in EABI_TARGETS:
            row = next(
                (line for line in targets_section.splitlines() if f"`{tgt}`" in line),
                "",
            )
            if not row:
                errors.append(
                    f"{rel}: '## Supported Targets' table is missing '{tgt}'"
                )
            elif "ELF-EABI" not in row:
                errors.append(
                    f"{rel}: target row for '{tgt}' must preserve ELF-EABI label: {row.strip()}"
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


def check_qualification_report(errors: list[str]) -> None:
    if not QUAL_REPORT_DOC.is_file():
        errors.append(f"Missing required file: {QUAL_REPORT_DOC.relative_to(ROOT)}")
        return

    text = QUAL_REPORT_DOC.read_text(encoding="utf-8")
    rel = QUAL_REPORT_DOC.relative_to(ROOT)

    if FORBIDDEN_EIGHT_TARGETS.search(text):
        errors.append(
            f"{rel}: contains outdated 8-target count (expected 10 Rust targets)"
        )
    if FORBIDDEN_RELOC100_REJECTION.search(text):
        errors.append(
            f"{rel}: contains outdated claim that lld rejects CC-RH relocation 100"
        )

    for needle, label in (
        ("Supported Rust Targets (10)", "10 supported Rust targets header"),
        ("`#![no_std]` + `panic=abort` (6)", "6 no_std targets count"),
        ("rh850-g3m-unknown-none-ccrh", "RH850 G3M CC-RH target"),
        ("rh850-g4mh-unknown-none-ccrh", "RH850 G4MH CC-RH target"),
        ("-mabi=ccrh", "opt-in -mabi=ccrh parity"),
        ("R_V850_PC9", "direct lld R_V850_PC9 (100) support"),
        ("ELF-EABI", "default ELF-EABI preservation note"),
    ):
        if needle not in text:
            errors.append(f"{rel}: missing {label} ('{needle}')")


def check_tcl_plan(errors: list[str]) -> None:
    if not TCL_PLAN_DOC.is_file():
        errors.append(f"Missing required file: {TCL_PLAN_DOC.relative_to(ROOT)}")
        return

    text = TCL_PLAN_DOC.read_text(encoding="utf-8")
    rel = TCL_PLAN_DOC.relative_to(ROOT)

    if FORBIDDEN_EIGHT_TARGETS.search(text):
        errors.append(
            f"{rel}: contains outdated 8-target count (expected 10 Rust targets)"
        )
    if FORBIDDEN_RELOC100_REJECTION.search(text):
        errors.append(
            f"{rel}: contains outdated claim that lld rejects CC-RH relocation 100"
        )
    if "4/4 divergence assertions" in text:
        errors.append(
            f"{rel}: contains outdated '4/4 divergence assertions' framing (expected -mabi=ccrh parity)"
        )

    for needle, label in (
        ("10 Rust targets", "10 Rust targets count"),
        ("6 `#![no_std]`", "6 no_std targets count"),
        ("rh850-*-unknown-none-ccrh", "CC-RH target family"),
        ("-mabi=ccrh", "opt-in -mabi=ccrh parity"),
        ("R_V850_PC9", "direct lld R_V850_PC9 (100) linking"),
    ):
        if needle not in text:
            errors.append(f"{rel}: missing {label} ('{needle}')")


def main() -> int:
    errors: list[str] = []
    check_rh850_abi_doc(errors)
    check_readme_doc(errors)
    check_qualification_report(errors)
    check_tcl_plan(errors)

    if errors:
        print("RH850 ABI documentation consistency check FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print("RH850 ABI documentation consistency check passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
