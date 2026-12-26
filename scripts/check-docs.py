#!/usr/bin/env python3
"""Offline consistency check for RustAuto core documentation, layout parity, and RH850 dual-ABI.

Verifies:
- User-facing and ISO 26262-8 qualification docs stay aligned with the dual-ABI RH850
  contract: default ELF-EABI, opt-in `-mabi=ccrh` / `rh850-g3m/g4mh-unknown-none-ccrh`,
  direct `lld` linking of `R_V850_PC9` (100) and `R_V850_PC16U` (95), and 10 Rust targets
  (6 `#![no_std]` + 4 `std`).
- README.md and docs/ARCHITECTURE.md stay synchronized with Cargo.toml crates,
  targets/*.json specs, Makefile mk/*.mk includes, and install-toolchain.sh targets.
- docs/ROADMAP.md reflects Phase 4 as current (no stale Phase 0 `(Current)`).
- docs/abi/TRICORE_EABI.md distinguishes ASIL D `panic = "abort"` from supported
  TriCore CSA/DWARF unwinding on `*-unknown-rustauto-eabi` and C++17 builds.
- qualification/TRACEABILITY_MATRIX.md cites specific `mk/*.mk` modules instead of
  monolithic `Makefile` and every referenced repository file path exists on disk.
"""

from __future__ import annotations

import argparse
import pathlib
import re
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
CARGO_TOML = ROOT / "Cargo.toml"
MAKEFILE = ROOT / "Makefile"
TARGETS_DIR = ROOT / "targets"
CRATES_DIR = ROOT / "crates"
INSTALL_TOOLCHAIN_SH = ROOT / "scripts" / "install-toolchain.sh"

RH850_ABI_DOC = ROOT / "docs" / "abi" / "RH850_ABI.md"
TRICORE_EABI_DOC = ROOT / "docs" / "abi" / "TRICORE_EABI.md"
ARCHITECTURE_DOC = ROOT / "docs" / "ARCHITECTURE.md"
ROADMAP_DOC = ROOT / "docs" / "ROADMAP.md"
TRACEABILITY_DOC = ROOT / "qualification" / "TRACEABILITY_MATRIX.md"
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
MK_INCLUDE_PATTERN = re.compile(r"^include\s+(mk/\S+)\s*$", re.MULTILINE)
BRACE_PATTERN = re.compile(r"\{([^{}]+)\}")
BACKTICK_PATTERN = re.compile(r"`([^`]+)`")

UPSTREAM_ONLY_PREFIXES = ("upstream/", "clang/", "rustc_target/")
EXTRACTED_PYTHON_DRIVERS = (
    "test-isa.py",
    "test-standalone-c.py",
    "run-qemu-check.py",
    "check-docs.py",
)


def extract_markdown_section(text: str, heading: str) -> str:
    """Return content of a level-2 Markdown section starting at `heading`."""
    pattern = re.compile(
        rf"^##\s+{re.escape(heading)}\s*$(.*?)(?=^##\s+|\Z)",
        re.MULTILINE | re.DOTALL,
    )
    match = pattern.search(text)
    return match.group(1) if match else ""


def load_cargo_crates(errors: list[str]) -> list[str]:
    """Parse Cargo.toml for all workspace members and excluded crates/* directories."""
    if not CARGO_TOML.is_file():
        errors.append("Missing required file: Cargo.toml")
        return []

    data = tomllib.loads(CARGO_TOML.read_text(encoding="utf-8"))
    workspace = data.get("workspace", {})
    members = [
        p.removeprefix("crates/")
        for p in workspace.get("members", [])
        if p.startswith("crates/")
    ]
    excluded = [
        p.removeprefix("crates/")
        for p in workspace.get("exclude", [])
        if p.startswith("crates/")
    ]
    all_crates = sorted(set(members + excluded))

    if CRATES_DIR.is_dir():
        disk_crates = sorted(p.name for p in CRATES_DIR.iterdir() if p.is_dir())
        for crate in disk_crates:
            if crate not in all_crates:
                errors.append(
                    f"crates/{crate}: directory exists on disk but is missing from "
                    "Cargo.toml workspace.members or workspace.exclude"
                )
        for crate in all_crates:
            if not (CRATES_DIR / crate).is_dir():
                errors.append(
                    f"Cargo.toml: references crates/{crate} which does not exist on disk"
                )

    return all_crates


def load_target_jsons(errors: list[str]) -> list[str]:
    """Return sorted target spec JSON filenames under targets/."""
    if not TARGETS_DIR.is_dir():
        errors.append("Missing required directory: targets/")
        return []
    jsons = sorted(p.name for p in TARGETS_DIR.glob("*.json"))
    if not jsons:
        errors.append("targets/: no target specification JSON files found")
    return jsons


def load_makefile_includes(errors: list[str]) -> list[str]:
    """Parse Makefile for `include mk/*.mk` statements."""
    if not MAKEFILE.is_file():
        errors.append("Missing required file: Makefile")
        return []
    text = MAKEFILE.read_text(encoding="utf-8")
    includes = sorted(set(MK_INCLUDE_PATTERN.findall(text)))
    if not includes:
        errors.append("Makefile: no 'include mk/*.mk' fragments found")
    for rel_path in includes:
        if not (ROOT / rel_path).is_file():
            errors.append(f"Makefile: includes missing file '{rel_path}'")
    return includes


def load_staged_rust_targets(errors: list[str]) -> list[str]:
    """Parse scripts/install-toolchain.sh for staged no_std and std Rust targets."""
    if not INSTALL_TOOLCHAIN_SH.is_file():
        errors.append("Missing required file: scripts/install-toolchain.sh")
        return []
    text = INSTALL_TOOLCHAIN_SH.read_text(encoding="utf-8")
    targets: list[str] = []

    nostd_match = re.search(r"TARGETS=\((.*?)\)", text, re.DOTALL)
    if nostd_match:
        targets.extend(
            re.findall(r"[a-z0-9_]+-[a-z0-9_]+-unknown-none-(?:eabi|ccrh)", nostd_match.group(1))
        )

    std_match = re.search(r"STD_TARGETS=\((.*?)\)", text, re.DOTALL)
    if std_match:
        targets.extend(
            re.findall(r"[a-z0-9_]+-[a-z0-9_]+-unknown-rustauto-eabi", std_match.group(1))
        )

    staged = sorted(set(targets))
    if not staged:
        errors.append("scripts/install-toolchain.sh: failed to parse staged Rust targets")
    return staged


def expand_braces(pattern: str) -> list[str]:
    """Expand shell-style `{a,b}` brace groups in a path pattern."""
    match = BRACE_PATTERN.search(pattern)
    if not match:
        return [pattern]
    prefix = pattern[: match.start()]
    suffix = pattern[match.end() :]
    results: list[str] = []
    for option in match.group(1).split(","):
        results.extend(expand_braces(f"{prefix}{option}{suffix}"))
    return results


def has_mk_reference(text: str, layout_section: str, mk_rel: str) -> bool:
    """Return True if `mk/*.mk` is cited either inline or in the layout tree."""
    if mk_rel in text:
        return True
    mk_name = pathlib.Path(mk_rel).name
    return bool(re.search(rf"[├└]──\s+{re.escape(mk_name)}\b", layout_section))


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


def check_readme_doc(
    errors: list[str],
    all_crates: list[str],
    target_jsons: list[str],
    mk_includes: list[str],
    staged_targets: list[str],
) -> None:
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
    else:
        for required_ref in (
            "docs/abi/RH850_ABI.md",
            "qualification/ABI_INTEROP.md",
            "qualification/SAFETY_MANUAL.md",
        ):
            if required_ref not in docs_section:
                errors.append(
                    f"{rel}: '## Documentation & Qualification' table is missing '{required_ref}'"
                )

    layout_section = extract_markdown_section(text, "Repository Layout")
    if not layout_section:
        errors.append(f"{rel}: missing '## Repository Layout' section")

    for crate in all_crates:
        if crate not in layout_section:
            errors.append(
                f"{rel}: '## Repository Layout' is missing crate '{crate}' from Cargo.toml"
            )

    for mk_rel in mk_includes:
        if not has_mk_reference(text, layout_section, mk_rel):
            errors.append(
                f"{rel}: missing Makefile include '{mk_rel}' in documentation/layout"
            )

    for target_json in target_jsons:
        if target_json not in text:
            errors.append(
                f"{rel}: missing target specification JSON 'targets/{target_json}'"
            )

    for target in staged_targets:
        if target not in text:
            errors.append(
                f"{rel}: missing staged Rust target '{target}' from scripts/install-toolchain.sh"
            )

    for driver in EXTRACTED_PYTHON_DRIVERS:
        if driver not in layout_section:
            errors.append(
                f"{rel}: '## Repository Layout' is missing extracted Python driver 'scripts/{driver}'"
            )

    stale_phrases = (
        ("31/31", "stale workspace unit test count"),
        ("4 Rust sysroots", "stale 4-sysroot count (8 Rust targets are staged)"),
        ("4-target sysroots", "stale 4-target sysroot wording (8 Rust targets are staged)"),
    )
    for phrase, reason in stale_phrases:
        if phrase in text:
            errors.append(f"{rel}: contains '{phrase}' ({reason})")


def check_architecture_doc(
    errors: list[str],
    all_crates: list[str],
    target_jsons: list[str],
    mk_includes: list[str],
    staged_targets: list[str],
) -> None:
    if not ARCHITECTURE_DOC.is_file():
        errors.append(f"Missing required file: {ARCHITECTURE_DOC.relative_to(ROOT)}")
        return

    text = ARCHITECTURE_DOC.read_text(encoding="utf-8")
    rel = ARCHITECTURE_DOC.relative_to(ROOT)

    if "4 target JSONs" in text:
        errors.append(
            f"{rel}: contains stale '4 target JSONs' wording (targets/ has {len(target_jsons)} JSON specs)"
        )

    for crate in all_crates:
        if crate not in text:
            errors.append(f"{rel}: missing crate '{crate}' from Cargo.toml")

    for target_json in target_jsons:
        if target_json not in text:
            errors.append(
                f"{rel}: missing target specification JSON 'targets/{target_json}'"
            )

    for target in staged_targets:
        if target not in text:
            errors.append(
                f"{rel}: missing staged Rust target '{target}' from scripts/install-toolchain.sh"
            )

    for mk_rel in mk_includes:
        if mk_rel not in text:
            errors.append(f"{rel}: missing Makefile include '{mk_rel}'")


def check_roadmap_doc(errors: list[str]) -> None:
    if not ROADMAP_DOC.is_file():
        errors.append(f"Missing required file: {ROADMAP_DOC.relative_to(ROOT)}")
        return

    text = ROADMAP_DOC.read_text(encoding="utf-8")
    rel = ROADMAP_DOC.relative_to(ROOT)

    if re.search(r"^##\s+Phase\s+0\b.*\(Current\)", text, re.MULTILINE):
        errors.append(
            f"{rel}: Phase 0 must not be marked '(Current)' (Phase 4 is current)"
        )

    if not re.search(r"^##\s+Phase\s+4\b.*\(Current\)", text, re.MULTILINE):
        errors.append(f"{rel}: Phase 4 heading must be marked '(Current)'")


def check_tricore_eabi_doc(errors: list[str]) -> None:
    if not TRICORE_EABI_DOC.is_file():
        errors.append(f"Missing required file: {TRICORE_EABI_DOC.relative_to(ROOT)}")
        return

    text = TRICORE_EABI_DOC.read_text(encoding="utf-8")
    rel = TRICORE_EABI_DOC.relative_to(ROOT)

    forbidden_phrases = (
        'Only `panic = "abort"` is permitted',
        "Stack unwinding across hardware CSA chains is unsupported",
    )
    for phrase in forbidden_phrases:
        if phrase in text:
            errors.append(
                f"{rel}: contains outdated unqualified unwinding statement: '{phrase}'"
            )

    required_tokens = (
        ("*-unknown-none-eabi", "ASIL D no_std panic=abort target scope"),
        ("*-unknown-rustauto-eabi", "target std panic=unwind scope"),
        ("KB-005", "Rust std/panic=unwind qualification reference"),
        ("KB-007", "C++17 exception unwinding qualification reference"),
    )
    for token, label in required_tokens:
        if token not in text:
            errors.append(f"{rel}: missing {label} ('{token}')")


def resolve_traceability_path(raw_path: str, active_dir: pathlib.Path | None) -> bool:
    """Return True if every brace-expanded path/glob exists on disk."""
    for expanded in expand_braces(raw_path):
        candidates: list[str] = []
        if (
            "/" in expanded
            and not expanded.startswith("AsmParser/")
        ) or (ROOT / expanded).exists():
            candidates.append(expanded)
        else:
            if active_dir is not None:
                candidates.append(str(active_dir / expanded))
            if expanded.startswith(("TriCore", "AsmParser/TriCore")):
                candidates.append(f"llvm-targets/TriCore/{expanded}")
                if "/" not in expanded:
                    candidates.append(f"llvm-targets/TriCore/AsmParser/{expanded}")
            elif expanded.startswith(("RH850", "AsmParser/RH850")):
                candidates.append(f"llvm-targets/RH850/{expanded}")
                if "/" not in expanded:
                    candidates.append(f"llvm-targets/RH850/AsmParser/{expanded}")
            else:
                candidates.append(expanded)

        matched = False
        for cand in candidates:
            if "*" in cand or "?" in cand:
                if any(ROOT.glob(cand)):
                    matched = True
                    break
            elif (ROOT / cand).exists():
                matched = True
                break
        if not matched:
            return False
    return True


def check_traceability_matrix_doc(errors: list[str]) -> None:
    if not TRACEABILITY_DOC.is_file():
        errors.append(f"Missing required file: {TRACEABILITY_DOC.relative_to(ROOT)}")
        return

    text = TRACEABILITY_DOC.read_text(encoding="utf-8")
    rel = TRACEABILITY_DOC.relative_to(ROOT)

    for lineno, line in enumerate(text.splitlines(), 1):
        if not line.startswith("| REQ-"):
            continue
        cols = [col.strip() for col in line.strip("|").split("|")]
        if len(cols) < 5:
            continue
        req_id = cols[0]
        impl_col = cols[2]
        active_dir: pathlib.Path | None = None

        for token in BACKTICK_PATTERN.findall(impl_col):
            if token == "Makefile":
                errors.append(
                    f"{rel}:{lineno} ({req_id}): cites monolithic 'Makefile'; "
                    "reference specific mk/*.mk module(s) instead"
                )
                continue

            if token.startswith(UPSTREAM_ONLY_PREFIXES):
                continue

            if "/" in token and not token.startswith("AsmParser/"):
                first_expanded = expand_braces(token)[0]
                parent = pathlib.Path(first_expanded).parent
                if str(parent) not in ("", ".") and (ROOT / parent).is_dir():
                    active_dir = parent

            if not resolve_traceability_path(token, active_dir):
                errors.append(
                    f"{rel}:{lineno} ({req_id}): referenced implementation path "
                    f"'{token}' does not exist on disk"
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


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args(argv)

    errors: list[str] = []
    all_crates = load_cargo_crates(errors)
    target_jsons = load_target_jsons(errors)
    mk_includes = load_makefile_includes(errors)
    staged_targets = load_staged_rust_targets(errors)

    check_rh850_abi_doc(errors)
    check_readme_doc(errors, all_crates, target_jsons, mk_includes, staged_targets)
    check_architecture_doc(errors, all_crates, target_jsons, mk_includes, staged_targets)
    check_roadmap_doc(errors)
    check_tricore_eabi_doc(errors)
    check_traceability_matrix_doc(errors)
    check_qualification_report(errors)
    check_tcl_plan(errors)

    if errors:
        print("Documentation consistency check FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print("Documentation consistency check passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
