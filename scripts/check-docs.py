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
- AGENTS.md stays synchronized with local-runnable jobs in .github/workflows/rustauto-ci.yml
  and workspace.members in Cargo.toml.
- docs/IDE_SETUP.md and examples/*/.vscode/settings.json avoid stale ~/.local/rustauto/bin/
  paths, nonexistent cmake/*.cmake filenames, cargo +rustauto commands, and RUSTUP_TOOLCHAIN
  overrides.
- Multilib counts and profile names across README.md, docs/ARCHITECTURE.md, AGENTS.md,
  qualification/QUALIFICATION_REPORT.md, qualification/SAFETY_MANUAL.md, and
  qualification/TCL_PLAN.md match MULTILIBS in scripts/build-c-runtime.py (parsed via AST).
- qualification/SAFETY_MANUAL.md reflects current Rust target counts with no stale four-target
  claims.
- TC4D9XP -O2 Clang and rustc speedup ratios in docs/ROADMAP.md, README.md,
  qualification/SAFETY_MANUAL.md, and qualification/TRACEABILITY_MATRIX.md match cycle counts
  in qualification/BENCHMARKS.md.
- Public build options (Toolchain::with_cpu() in crates/rustauto-cc/src/toolchain.rs and
  RUSTAUTO_ABI in cmake/rustauto-common.cmake) remain documented in docs/CLI_REFERENCE.md and
  README.md.
- CLI flags and env vars in crates/rustauto-qemu-runner/src/main.rs, CLI flags and JSON config
  keys in crates/rustauto-stack-analyzer/src/{lib,main}.rs, CLI flags/templates/boards/debuggers
  and summary counts in crates/cargo-rustauto-new/src/cli.rs, CLI flags in
  crates/rustauto-image/src/main.rs, and argparse CLI flags (via Python AST) in
  scripts/run-qkit.py and scripts/rlink-to-ld.py stay in parity with docs/CLI_REFERENCE.md,
  docs/IDE_SETUP.md, and rustauto-stack-analyzer help_text().
- HELPER_SCRIPTS in scripts/release-common.sh and scripts/install-toolchain.sh match and are
  documented in docs/CLI_REFERENCE.md, docs/IDE_SETUP.md, and README.md.
- README.md indexes all qualification/*.md documents.
"""

from __future__ import annotations

import argparse
import ast
import json
import pathlib
import re
import shlex
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
CARGO_TOML = ROOT / "Cargo.toml"
MAKEFILE = ROOT / "Makefile"
TARGETS_DIR = ROOT / "targets"
CRATES_DIR = ROOT / "crates"
INSTALL_TOOLCHAIN_SH = ROOT / "scripts" / "install-toolchain.sh"
RELEASE_COMMON_SH = ROOT / "scripts" / "release-common.sh"
BUILD_C_RUNTIME_PY = ROOT / "scripts" / "build-c-runtime.py"
CI_WORKFLOW = ROOT / ".github" / "workflows" / "rustauto-ci.yml"
RUSTAUTO_CC_TOOLCHAIN_RS = ROOT / "crates" / "rustauto-cc" / "src" / "toolchain.rs"
CMAKE_COMMON = ROOT / "cmake" / "rustauto-common.cmake"
QUALIFICATION_DIR = ROOT / "qualification"

RH850_ABI_DOC = ROOT / "docs" / "abi" / "RH850_ABI.md"
TRICORE_EABI_DOC = ROOT / "docs" / "abi" / "TRICORE_EABI.md"
ARCHITECTURE_DOC = ROOT / "docs" / "ARCHITECTURE.md"
ROADMAP_DOC = ROOT / "docs" / "ROADMAP.md"
TRACEABILITY_DOC = ROOT / "qualification" / "TRACEABILITY_MATRIX.md"
BENCHMARKS_DOC = ROOT / "qualification" / "BENCHMARKS.md"
README_DOC = ROOT / "README.md"
CLI_REFERENCE_DOC = ROOT / "docs" / "CLI_REFERENCE.md"
IDE_SETUP_DOC = ROOT / "docs" / "IDE_SETUP.md"
AGENTS_DOC = ROOT / "AGENTS.md"
EXAMPLES_DIR = ROOT / "examples"
QUAL_REPORT_DOC = ROOT / "qualification" / "QUALIFICATION_REPORT.md"
SAFETY_MANUAL_DOC = ROOT / "qualification" / "SAFETY_MANUAL.md"
TCL_PLAN_DOC = ROOT / "qualification" / "TCL_PLAN.md"

SAFETY_CHECK_BIN = (
    ROOT / "crates" / "rustauto-targets" / "src" / "bin" / "rustauto-safety-check.rs"
)
QEMU_RUNNER_MAIN_RS = ROOT / "crates" / "rustauto-qemu-runner" / "src" / "main.rs"
STACK_ANALYZER_LIB_RS = ROOT / "crates" / "rustauto-stack-analyzer" / "src" / "lib.rs"
STACK_ANALYZER_MAIN_RS = ROOT / "crates" / "rustauto-stack-analyzer" / "src" / "main.rs"
CARGO_RUSTAUTO_NEW_CLI_RS = ROOT / "crates" / "cargo-rustauto-new" / "src" / "cli.rs"
RUSTAUTO_IMAGE_MAIN_RS = ROOT / "crates" / "rustauto-image" / "src" / "main.rs"
CLANG_TIDY_REPORT_PY = ROOT / "scripts" / "clang-tidy-report.py"
CLIPPY_REPORT_PY = ROOT / "scripts" / "clippy-report.py"
RUN_QKIT_PY = ROOT / "scripts" / "run-qkit.py"
RLINK_TO_LD_PY = ROOT / "scripts" / "rlink-to-ld.py"
RH850_FRAME_LOWERING = ROOT / "llvm-targets" / "RH850" / "RH850FrameLowering.cpp"

CI_ONLY_JOBS = frozenset({"qualification-suite", "release"})
MAKE_FLAGS_WITH_ARG = frozenset(
    {"-C", "-f", "-I", "-o", "-W", "--file", "--makefile", "--directory"}
)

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
FORBIDDEN_FOUR_TARGETS = re.compile(
    r"\ball\s+(?:four|4)\s+targets\b",
    re.IGNORECASE,
)
STALE_RUSTAUTO_BIN_PATH = re.compile(
    r"(?:~|\$\{env:HOME\}|\$HOME)/\.local/rustauto/bin/"
)
FORBIDDEN_CARGO_PLUS_RUSTAUTO = re.compile(r"\bcargo\s+\+rustauto\b")
CMAKE_FILE_REF_PATTERN = re.compile(r"\bcmake/[A-Za-z0-9._-]+\.cmake\b")
MK_INCLUDE_PATTERN = re.compile(r"^include\s+(mk/\S+)\s*$", re.MULTILINE)
BRACE_PATTERN = re.compile(r"\{([^{}]+)\}")
BACKTICK_PATTERN = re.compile(r"`([^`]+)`")
REQ_ID_PATTERN = re.compile(r"\bREQ-[A-Z0-9-]+\b")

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


def extract_tool_section(text: str, tool_name: str) -> str:
    """Return content of a level-2 Markdown section for `tool_name` regardless of numbering."""
    pattern = re.compile(
        rf"^##\s+(?:\d+\.\s+)?`{re.escape(tool_name)}`\s*$(.*?)(?=^##\s+|\Z)",
        re.MULTILINE | re.DOTALL,
    )
    match = pattern.search(text)
    return match.group(1) if match else ""


def extract_markdown_subsection(text: str, heading: str) -> str:
    """Return content of a level-3 Markdown subsection starting at `heading`."""
    pattern = re.compile(
        rf"^###\s+{re.escape(heading)}\s*$(.*?)(?=^###?\s+|\Z)",
        re.MULTILINE | re.DOTALL,
    )
    match = pattern.search(text)
    return match.group(1) if match else ""


def load_cargo_crates(errors: list[str]) -> tuple[list[str], list[str], list[str]]:
    """Parse Cargo.toml for all crates, workspace.members, and workspace.exclude under crates/."""
    if not CARGO_TOML.is_file():
        errors.append("Missing required file: Cargo.toml")
        return [], [], []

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

    return all_crates, members, excluded


def join_shell_continuations(script: str) -> str:
    """Join backslash-escaped line continuations in a shell script."""
    return re.sub(r"\\\r?\n[ \t]*", " ", script)


def extract_make_targets_from_script(script: str) -> list[str]:
    """Extract ordered, unique `make` target names from a shell script."""
    targets: list[str] = []
    seen: set[str] = set()
    joined = join_shell_continuations(script)

    for raw_line in joined.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        for subcmd in re.split(r"\s*(?:&&|\|\||;)\s*", line):
            subcmd = subcmd.strip()
            if not subcmd or not re.match(r"^make(?:\s|$)", subcmd):
                continue
            try:
                tokens = shlex.split(subcmd, comments=True)
            except ValueError:
                tokens = subcmd.split()
            if not tokens or tokens[0] != "make":
                continue

            skip_next = False
            for token in tokens[1:]:
                if skip_next:
                    skip_next = False
                    continue
                if token in MAKE_FLAGS_WITH_ARG:
                    skip_next = True
                    continue
                if token.startswith("-") or "=" in token:
                    continue
                if token not in seen:
                    seen.add(token)
                    targets.append(token)

    return targets


def extract_tarball_smoke_commands(script: str) -> list[str]:
    """Extract `bash scripts/test-release-tarball.sh ...` commands from a shell script."""
    commands: list[str] = []
    joined = join_shell_continuations(script)
    for raw_line in joined.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        for subcmd in re.split(r"\s*(?:&&|\|\||;)\s*", line):
            subcmd = subcmd.strip()
            if re.match(r"^bash\s+scripts/test-release-tarball\.sh(?:\s|$)", subcmd):
                normalized = re.sub(r"\s+", " ", subcmd)
                if normalized not in commands:
                    commands.append(normalized)
    return commands


def load_ci_local_jobs(errors: list[str]) -> dict[str, dict[str, list[str]]]:
    """Parse .github/workflows/rustauto-ci.yml for local-runnable jobs and commands."""
    if not CI_WORKFLOW.is_file():
        errors.append(f"Missing required file: {CI_WORKFLOW.relative_to(ROOT)}")
        return {}

    lines = CI_WORKFLOW.read_text(encoding="utf-8").splitlines()
    jobs: dict[str, dict[str, list[str]]] = {}
    in_jobs = False
    current_job: str | None = None
    idx = 0
    total = len(lines)

    while idx < total:
        line = lines[idx]
        if not in_jobs:
            if re.match(r"^jobs:\s*(?:#.*)?$", line):
                in_jobs = True
            idx += 1
            continue

        if line.strip() and not line.lstrip().startswith("#") and not line.startswith(" "):
            break

        job_match = re.match(r"^  ([a-z0-9][a-z0-9-]*):\s*(?:#.*)?$", line)
        if job_match:
            job_id = job_match.group(1)
            if job_id in CI_ONLY_JOBS:
                current_job = None
            else:
                current_job = job_id
                jobs[current_job] = {"make_targets": [], "tarball_commands": []}
            idx += 1
            continue

        if current_job is None:
            idx += 1
            continue

        run_match = re.match(r"^(\s+)(?:-\s+)?run:\s*(.*)$", line)
        if run_match:
            run_indent = len(run_match.group(1))
            rest = run_match.group(2).strip()
            if re.match(r"^[|>][+-]?\d*(?:\s*#.*)?$", rest):
                block_lines: list[str] = []
                idx += 1
                while idx < total:
                    sub = lines[idx]
                    if not sub.strip():
                        block_lines.append("")
                        idx += 1
                        continue
                    sub_indent = len(sub) - len(sub.lstrip(" "))
                    if sub_indent <= run_indent:
                        break
                    block_lines.append(sub[sub_indent:])
                    idx += 1
                script = "\n".join(block_lines)
            else:
                script = rest
                idx += 1

            job_entry = jobs[current_job]
            for target in extract_make_targets_from_script(script):
                if target not in job_entry["make_targets"]:
                    job_entry["make_targets"].append(target)
            for cmd in extract_tarball_smoke_commands(script):
                if cmd not in job_entry["tarball_commands"]:
                    job_entry["tarball_commands"].append(cmd)
            continue

        idx += 1

    if not jobs:
        errors.append(
            f"{CI_WORKFLOW.relative_to(ROOT)}: failed to parse any local-runnable CI jobs"
        )
    return jobs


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


def load_staged_rust_targets(
    errors: list[str],
) -> tuple[list[str], list[str], list[str]]:
    """Parse scripts/install-toolchain.sh for staged no_std and std Rust targets."""
    if not INSTALL_TOOLCHAIN_SH.is_file():
        errors.append("Missing required file: scripts/install-toolchain.sh")
        return [], [], []
    text = INSTALL_TOOLCHAIN_SH.read_text(encoding="utf-8")
    nostd_targets: list[str] = []
    std_targets: list[str] = []

    nostd_match = re.search(r"TARGETS=\((.*?)\)", text, re.DOTALL)
    if nostd_match:
        nostd_targets = sorted(
            set(
                re.findall(
                    r"[a-z0-9_]+-[a-z0-9_]+-unknown-none-(?:eabi|ccrh)",
                    nostd_match.group(1),
                )
            )
        )

    std_match = re.search(r"STD_TARGETS=\((.*?)\)", text, re.DOTALL)
    if std_match:
        std_targets = sorted(
            set(
                re.findall(
                    r"[a-z0-9_]+-[a-z0-9_]+-unknown-rustauto-eabi",
                    std_match.group(1),
                )
            )
        )

    staged = sorted(set(nostd_targets + std_targets))
    if not staged:
        errors.append("scripts/install-toolchain.sh: failed to parse staged Rust targets")
    return staged, nostd_targets, std_targets


def load_safety_check_contract(errors: list[str]) -> tuple[list[str], list[str]]:
    """Parse rustauto-safety-check.rs for RUSTAUTO_* env vars and compiler launcher modes."""
    if not SAFETY_CHECK_BIN.is_file():
        errors.append(f"Missing required file: {SAFETY_CHECK_BIN.relative_to(ROOT)}")
        return [], []

    text = SAFETY_CHECK_BIN.read_text(encoding="utf-8")
    env_vars: list[str] = []
    for var in re.findall(r"\bRUSTAUTO_[A-Z0-9_]+\b", text):
        if var not in env_vars:
            env_vars.append(var)
    if not env_vars:
        errors.append(
            f"{SAFETY_CHECK_BIN.relative_to(ROOT)}: failed to parse RUSTAUTO_* environment variables"
        )

    launcher_modes: list[str] = []
    usage_match = re.search(r"rustauto-safety-check\s+<([^>]+)>", text)
    if usage_match:
        for mode in usage_match.group(1).split("|"):
            mode = mode.strip()
            if mode and mode not in launcher_modes:
                launcher_modes.append(mode)
    if not launcher_modes:
        errors.append(
            f"{SAFETY_CHECK_BIN.relative_to(ROOT)}: failed to parse compiler launcher modes"
        )

    return env_vars, launcher_modes


def load_rh850_interrupt_kinds(errors: list[str]) -> list[str]:
    """Parse llvm-targets/RH850/RH850FrameLowering.cpp for supported Clang interrupt kinds."""
    if not RH850_FRAME_LOWERING.is_file():
        errors.append(
            f"Missing required file: {RH850_FRAME_LOWERING.relative_to(ROOT)}"
        )
        return []

    text = RH850_FRAME_LOWERING.read_text(encoding="utf-8")
    fn_match = re.search(
        r"getRH850InterruptKind\s*\([^)]*\)\s*\{(.*?)\n\}",
        text,
        re.DOTALL,
    )
    if not fn_match:
        errors.append(
            f"{RH850_FRAME_LOWERING.relative_to(ROOT)}: failed to locate getRH850InterruptKind()"
        )
        return []

    body = fn_match.group(1)
    kinds: list[str] = []
    if "RH850IntKind::EI" in body:
        kinds.append("ei")
    for kind in re.findall(r'Val\s*==\s*"([^"]+)"', body):
        if kind not in kinds:
            kinds.append(kind)
    if not kinds:
        errors.append(
            f"{RH850_FRAME_LOWERING.relative_to(ROOT)}: failed to parse RH850 interrupt kinds"
        )
    return kinds


def load_multilib_profiles(errors: list[str]) -> list[str]:
    """Parse MULTILIBS from scripts/build-c-runtime.py using ast.parse (never executes build code)."""
    if not BUILD_C_RUNTIME_PY.is_file():
        errors.append(f"Missing required file: {BUILD_C_RUNTIME_PY.relative_to(ROOT)}")
        return []

    source = BUILD_C_RUNTIME_PY.read_text(encoding="utf-8")
    try:
        tree = ast.parse(source, filename=str(BUILD_C_RUNTIME_PY))
    except SyntaxError as exc:
        errors.append(
            f"{BUILD_C_RUNTIME_PY.relative_to(ROOT)}: failed to parse AST ({exc})"
        )
        return []

    multilibs_node: ast.AST | None = None
    for stmt in tree.body:
        if isinstance(stmt, ast.Assign):
            for target in stmt.targets:
                if isinstance(target, ast.Name) and target.id == "MULTILIBS":
                    multilibs_node = stmt.value
                    break
        elif (
            isinstance(stmt, ast.AnnAssign)
            and isinstance(stmt.target, ast.Name)
            and stmt.target.id == "MULTILIBS"
        ):
            multilibs_node = stmt.value
        if multilibs_node is not None:
            break

    if not isinstance(multilibs_node, ast.List):
        errors.append(
            f"{BUILD_C_RUNTIME_PY.relative_to(ROOT)}: failed to locate top-level MULTILIBS list"
        )
        return []

    profiles: list[str] = []
    for elem in multilibs_node.elts:
        if not isinstance(elem, ast.Dict):
            continue
        for key, val in zip(elem.keys, elem.values):
            if (
                isinstance(key, ast.Constant)
                and key.value == "dir"
                and isinstance(val, ast.Constant)
                and isinstance(val.value, str)
            ):
                profiles.append(val.value)
                break

    if not profiles:
        errors.append(
            f"{BUILD_C_RUNTIME_PY.relative_to(ROOT)}: failed to extract any multilib 'dir' entries from MULTILIBS"
        )
    return profiles


def load_tc4d9_o2_speedups(errors: list[str]) -> tuple[str, str] | None:
    """Parse TC4D9XP -O2 cycle counts from qualification/BENCHMARKS.md and compute Clang/rustc speedups."""
    if not BENCHMARKS_DOC.is_file():
        errors.append(f"Missing required file: {BENCHMARKS_DOC.relative_to(ROOT)}")
        return None

    text = BENCHMARKS_DOC.read_text(encoding="utf-8")
    rel = BENCHMARKS_DOC.relative_to(ROOT)
    tc_section_match = re.search(
        r"^##\s+1\.\s+TriCore\b.*?(?=^##\s+|\Z)",
        text,
        re.MULTILINE | re.DOTALL,
    )
    tc_section = tc_section_match.group(0) if tc_section_match else ""
    cycles: dict[str, int] = {}

    for line in tc_section.splitlines():
        if not line.startswith("|"):
            continue
        cols = [col.strip() for col in line.strip("|").split("|")]
        if len(cols) < 8:
            continue
        label = cols[0].strip("*` ").strip()
        if label in ("AURIX GCC -O2", "RustAuto Clang -O2", "RustAuto rustc -O2"):
            raw_total = cols[7].replace("*", "").replace("`", "").replace(",", "").strip()
            if raw_total.isdigit():
                cycles[label] = int(raw_total)

    missing = [
        k
        for k in ("AURIX GCC -O2", "RustAuto Clang -O2", "RustAuto rustc -O2")
        if k not in cycles or cycles[k] <= 0
    ]
    if missing:
        errors.append(
            f"{rel}: failed to parse TC4D9XP -O2 Total (cyc) for: {', '.join(missing)}"
        )
        return None

    gcc_cyc = cycles["AURIX GCC -O2"]
    clang_ratio = f"{gcc_cyc / cycles['RustAuto Clang -O2']:.2f}"
    rustc_ratio = f"{gcc_cyc / cycles['RustAuto rustc -O2']:.2f}"
    return clang_ratio, rustc_ratio


def load_toolchain_with_cpu_present(errors: list[str]) -> bool:
    """Return True if crates/rustauto-cc/src/toolchain.rs defines pub fn with_cpu."""
    if not RUSTAUTO_CC_TOOLCHAIN_RS.is_file():
        errors.append(
            f"Missing required file: {RUSTAUTO_CC_TOOLCHAIN_RS.relative_to(ROOT)}"
        )
        return False
    text = RUSTAUTO_CC_TOOLCHAIN_RS.read_text(encoding="utf-8")
    return bool(re.search(r"\bpub\s+fn\s+with_cpu\s*\(", text))


def load_cmake_rustauto_abi_present(errors: list[str]) -> bool:
    """Return True if cmake/rustauto-common.cmake exposes RUSTAUTO_ABI."""
    if not CMAKE_COMMON.is_file():
        errors.append(f"Missing required file: {CMAKE_COMMON.relative_to(ROOT)}")
        return False
    text = CMAKE_COMMON.read_text(encoding="utf-8")
    return bool(re.search(r"\bset\s*\(\s*RUSTAUTO_ABI\b", text))


def _extract_arg_token_flags(fn_body: str) -> list[str]:
    """Extract CLI flag names handled by ArgToken::Flag match arms in a Rust parser function."""
    flags: list[str] = []
    seen: set[str] = set()

    def add(flag: str) -> None:
        if flag not in seen:
            seen.add(flag)
            flags.append(flag)

    if "ArgParser::is_help_flag" in fn_body:
        add("-h")
        add("--help")
    if "ArgParser::is_version_flag" in fn_body:
        add("-V")
        add("--version")
    if "ArgParser::is_toolchain_dir_flag" in fn_body:
        add("--toolchain-dir")
        add("--prefix")

    for match in re.finditer(r"ArgToken::Flag\s*\{([^}]*)\}", fn_body, re.DOTALL):
        pattern_body = match.group(1)
        for flag in re.findall(r'"(-{1,2}[A-Za-z0-9][A-Za-z0-9-]*)"', pattern_body):
            add(flag)
    return flags


def load_qemu_runner_contract(errors: list[str]) -> tuple[list[str], list[str]]:
    """Parse crates/rustauto-qemu-runner/src/main.rs for CLI flags and RUSTAUTO_* env vars."""
    if not QEMU_RUNNER_MAIN_RS.is_file():
        errors.append(f"Missing required file: {QEMU_RUNNER_MAIN_RS.relative_to(ROOT)}")
        return [], []

    rel = QEMU_RUNNER_MAIN_RS.relative_to(ROOT)
    text = QEMU_RUNNER_MAIN_RS.read_text(encoding="utf-8")

    fn_match = re.search(
        r"^fn\s+parse_args_with_env\s*\(.*?\n\}",
        text,
        re.MULTILINE | re.DOTALL,
    )
    if not fn_match:
        errors.append(f"{rel}: failed to locate fn parse_args_with_env()")
        flags: list[str] = []
    else:
        flags = _extract_arg_token_flags(fn_match.group(0))
        if not flags:
            errors.append(f"{rel}: failed to parse CLI flags from parse_args_with_env()")

    env_vars: list[str] = []
    seen_env: set[str] = set()
    for var in re.findall(r'env::var\(\s*"(RUSTAUTO_[A-Z0-9_]+)"\s*\)', text):
        if var not in seen_env:
            seen_env.add(var)
            env_vars.append(var)

    help_match = re.search(
        r"^fn\s+print_help\s*\(\)\s*\{.*?\n\}",
        text,
        re.MULTILINE | re.DOTALL,
    )
    if help_match:
        env_sec = re.search(r"Environment:(.*)", help_match.group(0), re.DOTALL)
        if env_sec:
            for var in re.findall(r"\b(RUSTAUTO_[A-Z0-9_]+)\b", env_sec.group(1)):
                if var not in seen_env:
                    seen_env.add(var)
                    env_vars.append(var)

    if not env_vars:
        errors.append(f"{rel}: failed to parse RUSTAUTO_* environment variables")

    return flags, env_vars


def load_stack_analyzer_contract(
    errors: list[str],
) -> tuple[list[str], list[str], str]:
    """Parse rustauto-stack-analyzer CLI flags, top-level JSON config keys, and help_text()."""
    flags: list[str] = []
    config_keys: list[str] = []
    help_body = ""

    if not STACK_ANALYZER_LIB_RS.is_file():
        errors.append(
            f"Missing required file: {STACK_ANALYZER_LIB_RS.relative_to(ROOT)}"
        )
    else:
        lib_rel = STACK_ANALYZER_LIB_RS.relative_to(ROOT)
        lib_text = STACK_ANALYZER_LIB_RS.read_text(encoding="utf-8")
        fn_match = re.search(
            r"^pub\s+fn\s+parse_config_json\s*\(.*?\n\}",
            lib_text,
            re.MULTILINE | re.DOTALL,
        )
        if not fn_match:
            errors.append(f"{lib_rel}: failed to locate pub fn parse_config_json()")
        else:
            fn_body = fn_match.group(0)
            match_hdr = re.search(
                r"^(?P<indent>[ \t]*)match\s+k\.as_str\(\)\s*\{",
                fn_body,
                re.MULTILINE,
            )
            if not match_hdr:
                errors.append(
                    f"{lib_rel}: failed to locate 'match k.as_str()' in parse_config_json()"
                )
            else:
                arm_indent = match_hdr.group("indent") + "    "
                arm_re = re.compile(rf'^{re.escape(arm_indent)}"([a-z0-9_]+)"\s*=>')
                for line in fn_body[match_hdr.end() :].splitlines():
                    arm_match = arm_re.match(line)
                    if arm_match and arm_match.group(1) not in config_keys:
                        config_keys.append(arm_match.group(1))
                if not config_keys:
                    errors.append(
                        f"{lib_rel}: failed to parse top-level JSON config keys from parse_config_json()"
                    )

    if not STACK_ANALYZER_MAIN_RS.is_file():
        errors.append(
            f"Missing required file: {STACK_ANALYZER_MAIN_RS.relative_to(ROOT)}"
        )
    else:
        main_rel = STACK_ANALYZER_MAIN_RS.relative_to(ROOT)
        main_text = STACK_ANALYZER_MAIN_RS.read_text(encoding="utf-8")
        cli_match = re.search(
            r"^fn\s+parse_cli_args\s*\(.*?\n\}",
            main_text,
            re.MULTILINE | re.DOTALL,
        )
        if not cli_match:
            errors.append(f"{main_rel}: failed to locate fn parse_cli_args()")
        else:
            flags = _extract_arg_token_flags(cli_match.group(0))
            if not flags:
                errors.append(
                    f"{main_rel}: failed to parse CLI flags from parse_cli_args()"
                )

        help_match = re.search(
            r"^fn\s+help_text\s*\(\)\s*->\s*&'static\s+str\s*\{.*?\n\}",
            main_text,
            re.MULTILINE | re.DOTALL,
        )
        if not help_match:
            errors.append(f"{main_rel}: failed to locate fn help_text()")
        else:
            help_body = help_match.group(0)

    return flags, config_keys, help_body


def load_cargo_rustauto_new_contract(
    errors: list[str],
) -> tuple[list[str], list[str], list[str], list[str]]:
    """Parse cargo-rustauto-new CLI flags, templates, board profiles, and debuggers."""
    if not CARGO_RUSTAUTO_NEW_CLI_RS.is_file():
        errors.append(
            f"Missing required file: {CARGO_RUSTAUTO_NEW_CLI_RS.relative_to(ROOT)}"
        )
        return [], [], [], []

    rel = CARGO_RUSTAUTO_NEW_CLI_RS.relative_to(ROOT)
    text = CARGO_RUSTAUTO_NEW_CLI_RS.read_text(encoding="utf-8")

    flags: list[str] = []
    fn_match = re.search(
        r"^pub\s+fn\s+parse_cli_args\s*\(.*?\n\}",
        text,
        re.MULTILINE | re.DOTALL,
    )
    if not fn_match:
        errors.append(f"{rel}: failed to locate pub fn parse_cli_args()")
    else:
        flags = _extract_arg_token_flags(fn_match.group(0))
        if not flags:
            errors.append(f"{rel}: failed to parse CLI flags from parse_cli_args()")

    templates: list[str] = []
    tpl_impl = re.search(
        r"^impl\s+TemplateKind\s*\{.*?\n\}",
        text,
        re.MULTILINE | re.DOTALL,
    )
    if tpl_impl:
        as_str = re.search(
            r"pub\s+fn\s+as_str\s*\(.*?\n    \}",
            tpl_impl.group(0),
            re.DOTALL,
        )
        if as_str:
            for item in re.findall(r'=>\s*"([a-z0-9-]+)"', as_str.group(0)):
                if item not in templates:
                    templates.append(item)
    if not templates:
        errors.append(f"{rel}: failed to parse TemplateKind values")

    boards: list[str] = []
    board_impl = re.search(
        r"^impl\s+BoardMode\s*\{.*?\n\}",
        text,
        re.MULTILINE | re.DOTALL,
    )
    if board_impl:
        as_str = re.search(
            r"pub\s+fn\s+as_str\s*\(.*?\n    \}",
            board_impl.group(0),
            re.DOTALL,
        )
        if as_str:
            for item in re.findall(r'=>\s*"([a-z0-9-]+)"', as_str.group(0)):
                if item not in boards:
                    boards.append(item)
    if not boards:
        errors.append(f"{rel}: failed to parse BoardMode values")

    debuggers: list[str] = []
    dbg_struct = re.search(
        r"^pub\s+struct\s+DebuggerSelection\s*\{(.*?)\n\}",
        text,
        re.MULTILINE | re.DOTALL,
    )
    if dbg_struct:
        for field in re.findall(r"\bpub\s+([a-z0-9_]+)\s*:\s*bool\b", dbg_struct.group(1)):
            if field not in debuggers:
                debuggers.append(field)
    if not debuggers:
        errors.append(f"{rel}: failed to parse DebuggerSelection fields")

    return flags, templates, boards, debuggers


def load_rustauto_image_contract(errors: list[str]) -> list[str]:
    """Parse crates/rustauto-image/src/main.rs for CLI flags."""
    if not RUSTAUTO_IMAGE_MAIN_RS.is_file():
        errors.append(f"Missing required file: {RUSTAUTO_IMAGE_MAIN_RS.relative_to(ROOT)}")
        return []

    rel = RUSTAUTO_IMAGE_MAIN_RS.relative_to(ROOT)
    text = RUSTAUTO_IMAGE_MAIN_RS.read_text(encoding="utf-8")
    fn_match = re.search(
        r"^fn\s+parse_args\s*\(.*?\n\}",
        text,
        re.MULTILINE | re.DOTALL,
    )
    if not fn_match:
        errors.append(f"{rel}: failed to locate fn parse_args()")
        return []

    flags = _extract_arg_token_flags(fn_match.group(0))
    if not flags:
        errors.append(f"{rel}: failed to parse CLI flags from parse_args()")
    return flags


def load_python_script_cli_flags(
    script_path: pathlib.Path,
    errors: list[str],
) -> list[str]:
    """Extract argparse CLI flags from a Python script via ast.parse (never executes script)."""
    rel = script_path.relative_to(ROOT)
    if not script_path.is_file():
        errors.append(f"Missing required file: {rel}")
        return []

    source = script_path.read_text(encoding="utf-8")
    try:
        tree = ast.parse(source, filename=str(script_path))
    except SyntaxError as exc:
        errors.append(f"{rel}: failed to parse AST ({exc})")
        return []

    flags: list[str] = []
    seen: set[str] = set()
    has_default_help = False

    def add(flag: str) -> None:
        if flag not in seen:
            seen.add(flag)
            flags.append(flag)

    for node in ast.walk(tree):
        if not isinstance(node, ast.Call):
            continue
        func = node.func
        if isinstance(func, ast.Attribute) and func.attr == "ArgumentParser":
            add_help_disabled = any(
                kw.arg == "add_help"
                and isinstance(kw.value, ast.Constant)
                and kw.value.value is False
                for kw in node.keywords
            )
            if not add_help_disabled:
                has_default_help = True
        elif isinstance(func, ast.Attribute) and func.attr == "add_argument":
            for arg in node.args:
                if (
                    isinstance(arg, ast.Constant)
                    and isinstance(arg.value, str)
                    and arg.value.startswith("-")
                ):
                    add(arg.value)

    if has_default_help:
        add("-h")
        add("--help")

    if not flags:
        errors.append(f"{rel}: failed to extract any argparse CLI flags via AST")
    return flags


def check_multilib_docs(errors: list[str], multilib_profiles: list[str]) -> None:
    """Verify multilib counts and profile names across all six user and qualification documents."""
    if not multilib_profiles:
        return

    expected_count = len(multilib_profiles)
    count_patterns = (
        (
            r"(?<![A-Za-z0-9+])(\d+)\s+(?:(?:C/C\+\+|C11\s*/\s*C\+\+17)\s+)?multilib(?:s|\s+profiles|\s+runtimes)\b",
            "multilib count",
        ),
        (
            r"(?<![A-Za-z0-9+])(\d+)-(?:ISA|profile|variant)\s+`?multilib\.yaml`?\b",
            "multilib.yaml variant count",
        ),
        (
            r"Multilib\s+Profiles\s*\(\s*(\d+)\b",
            "Multilib Profiles count",
        ),
    )

    multilib_docs = (
        README_DOC,
        ARCHITECTURE_DOC,
        AGENTS_DOC,
        QUAL_REPORT_DOC,
        SAFETY_MANUAL_DOC,
        TCL_PLAN_DOC,
    )

    for doc_path in multilib_docs:
        rel = doc_path.relative_to(ROOT)
        if not doc_path.is_file():
            errors.append(f"Missing required file: {rel}")
            continue
        text = doc_path.read_text(encoding="utf-8")

        found_any_count = False
        for pattern, label in count_patterns:
            for match in re.finditer(pattern, text, re.IGNORECASE):
                found_any_count = True
                found = int(match.group(1))
                if found != expected_count:
                    errors.append(
                        f"{rel}: documents {found} ({label}), but scripts/build-c-runtime.py "
                        f"defines {expected_count} multilib profiles"
                    )

        if not found_any_count:
            errors.append(
                f"{rel}: missing documented multilib count (expected {expected_count} from "
                "scripts/build-c-runtime.py)"
            )

        for profile in multilib_profiles:
            if profile not in text:
                errors.append(
                    f"{rel}: missing multilib profile '{profile}' from scripts/build-c-runtime.py"
                )


def check_benchmark_speedups(
    errors: list[str],
    speedups: tuple[str, str] | None,
) -> None:
    """Verify TC4D9XP -O2 Clang and rustc speedup ratios match qualification/BENCHMARKS.md."""
    if speedups is None:
        return

    expected_clang, expected_rustc = speedups

    if ROADMAP_DOC.is_file():
        rel = ROADMAP_DOC.relative_to(ROOT)
        text = ROADMAP_DOC.read_text(encoding="utf-8")
        roadmap_match = re.search(
            r"Clang/rustc\s+`-O2`\s+(\d+\.\d+)[×x]/(\d+\.\d+)[×x]",
            text,
        )
        if not roadmap_match:
            errors.append(
                f"{rel}: missing TC4D9XP Clang/rustc -O2 speedup ratios "
                f"(expected {expected_clang}×/{expected_rustc}× from qualification/BENCHMARKS.md)"
            )
        else:
            found_clang, found_rustc = roadmap_match.group(1), roadmap_match.group(2)
            if found_clang != expected_clang or found_rustc != expected_rustc:
                errors.append(
                    f"{rel}: reports TC4D9XP Clang/rustc -O2 speedup {found_clang}×/{found_rustc}×, "
                    f"but qualification/BENCHMARKS.md computes {expected_clang}×/{expected_rustc}×"
                )

    for doc_path in (README_DOC, SAFETY_MANUAL_DOC, TRACEABILITY_DOC):
        if not doc_path.is_file():
            continue
        rel = doc_path.relative_to(ROOT)
        text = doc_path.read_text(encoding="utf-8")

        clang_match = re.search(
            r"Clang\s+`-O2`[^\n|]{0,80}?(\d+\.\d+)[×x]",
            text,
        )
        if not clang_match:
            errors.append(
                f"{rel}: missing TC4D9XP Clang -O2 speedup ratio "
                f"(expected {expected_clang}× from qualification/BENCHMARKS.md)"
            )
        elif clang_match.group(1) != expected_clang:
            errors.append(
                f"{rel}: reports TC4D9XP Clang -O2 speedup {clang_match.group(1)}×, "
                f"but qualification/BENCHMARKS.md computes {expected_clang}×"
            )

        rustc_match = re.search(
            r"`?rustc\s+-O2`?[^\n|]{0,80}?(\d+\.\d+)[×x]",
            text,
        )
        if not rustc_match:
            errors.append(
                f"{rel}: missing TC4D9XP rustc -O2 speedup ratio "
                f"(expected {expected_rustc}× from qualification/BENCHMARKS.md)"
            )
        elif rustc_match.group(1) != expected_rustc:
            errors.append(
                f"{rel}: reports TC4D9XP rustc -O2 speedup {rustc_match.group(1)}×, "
                f"but qualification/BENCHMARKS.md computes {expected_rustc}×"
            )


def check_target_count_mentions(
    errors: list[str],
    rel: pathlib.Path,
    text: str,
    expected_total: int,
) -> None:
    """Verify every documented total Rust target count matches scripts/install-toolchain.sh."""
    patterns = (
        (r"\b(\d+)\s+Rust targets\b", "Rust targets"),
        (r"Supported Rust Targets\s*\((\d+)\)", "Supported Rust Targets"),
        (r"\b(\d+)\s+staged targets\b", "staged targets"),
        (r"\b(\d+)\s+Rust target sysroots\b", "Rust target sysroots"),
    )
    for pattern, label in patterns:
        for match in re.finditer(pattern, text, re.IGNORECASE):
            found = int(match.group(1))
            if found != expected_total:
                errors.append(
                    f"{rel}: documents {found} {label}, but scripts/install-toolchain.sh "
                    f"stages {expected_total} Rust targets"
                )


def load_shipped_clis(errors: list[str]) -> list[str]:
    """Parse scripts/install-toolchain.sh for shipped RustAuto host CLI binaries."""
    if not INSTALL_TOOLCHAIN_SH.is_file():
        errors.append("Missing required file: scripts/install-toolchain.sh")
        return []
    text = INSTALL_TOOLCHAIN_SH.read_text(encoding="utf-8")
    clis: set[str] = set()
    for array_name in ("RUSTAUTO_CLI_BINS", "REQUIRED_TOOLCHAIN_BINS"):
        array_match = re.search(rf"\b{array_name}=\((.*?)\)", text, re.DOTALL)
        if not array_match:
            continue
        body = re.sub(r"#.*", "", array_match.group(1))
        for token in body.split():
            token = token.strip("\"'")
            if re.fullmatch(r"(?:cargo-)?rustauto-[a-z0-9-]+", token):
                clis.add(token)
    shipped = sorted(clis)
    if not shipped:
        errors.append("scripts/install-toolchain.sh: failed to parse shipped RustAuto CLIs")
    return shipped


def load_companion_crates(errors: list[str]) -> list[str]:
    """Parse scripts/install-toolchain.sh for bundled companion crates."""
    if not INSTALL_TOOLCHAIN_SH.is_file():
        errors.append("Missing required file: scripts/install-toolchain.sh")
        return []
    text = INSTALL_TOOLCHAIN_SH.read_text(encoding="utf-8")
    crates: set[str] = set()
    crates_match = re.search(r"\bCOMPANION_CRATES=\((.*?)\)", text, re.DOTALL)
    if crates_match:
        body = re.sub(r"#.*", "", crates_match.group(1))
        for token in body.split():
            token = token.strip("\"'")
            if re.fullmatch(r"[a-z0-9-]+", token):
                crates.add(token)
    companion = sorted(crates)
    if not companion:
        errors.append("scripts/install-toolchain.sh: failed to parse bundled companion crates")
    return companion


def _parse_bash_array(path: pathlib.Path, array_name: str, errors: list[str]) -> list[str]:
    """Parse a bash array assignment `NAME=( ... )` from a shell script."""
    rel = path.relative_to(ROOT)
    if not path.is_file():
        errors.append(f"Missing required file: {rel}")
        return []
    text = path.read_text(encoding="utf-8")
    match = re.search(rf"\b{re.escape(array_name)}=\((.*?)\)", text, re.DOTALL)
    if not match:
        errors.append(f"{rel}: failed to locate {array_name}=(...)")
        return []
    body = re.sub(r"#.*", "", match.group(1))
    items: list[str] = []
    for token in body.split():
        cleaned = token.strip("\"'")
        if cleaned and cleaned not in items:
            items.append(cleaned)
    if not items:
        errors.append(f"{rel}: {array_name} array is empty")
    return items


def load_helper_scripts(errors: list[str]) -> list[str]:
    """Parse HELPER_SCRIPTS from release-common.sh and install-toolchain.sh and verify parity."""
    release_scripts = _parse_bash_array(RELEASE_COMMON_SH, "HELPER_SCRIPTS", errors)
    install_scripts = _parse_bash_array(INSTALL_TOOLCHAIN_SH, "HELPER_SCRIPTS", errors)

    if release_scripts and install_scripts and set(release_scripts) != set(install_scripts):
        only_release = sorted(set(release_scripts) - set(install_scripts))
        only_install = sorted(set(install_scripts) - set(release_scripts))
        if only_release:
            errors.append(
                "scripts/release-common.sh vs scripts/install-toolchain.sh: "
                "HELPER_SCRIPTS only in release-common.sh: " + ", ".join(only_release)
            )
        if only_install:
            errors.append(
                "scripts/release-common.sh vs scripts/install-toolchain.sh: "
                "HELPER_SCRIPTS only in install-toolchain.sh: " + ", ".join(only_install)
            )

    return sorted(set(release_scripts) | set(install_scripts))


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


def check_rh850_abi_doc(
    errors: list[str],
    rh850_interrupt_kinds: list[str],
) -> None:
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

    attr_match = re.search(r"__attribute__\(\(interrupt\(([^)]+)\)\)\)", text)
    if not attr_match:
        errors.append(
            f"{rel}: missing Clang __attribute__((interrupt(...))) specification"
        )
    else:
        documented_kinds = set(re.findall(r'"([^"]+)"', attr_match.group(1)))
        for kind in rh850_interrupt_kinds:
            if kind not in documented_kinds:
                errors.append(
                    f"{rel}: Clang __attribute__((interrupt(...))) is missing RH850 interrupt "
                    f'kind "{kind}" implemented in {RH850_FRAME_LOWERING.relative_to(ROOT)}'
                )


def check_safety_manual_doc(
    errors: list[str],
    safety_env_vars: list[str],
    launcher_modes: list[str],
    staged_targets: list[str],
    staged_nostd: list[str],
) -> None:
    if not SAFETY_MANUAL_DOC.is_file():
        errors.append(f"Missing required file: {SAFETY_MANUAL_DOC.relative_to(ROOT)}")
        return

    text = SAFETY_MANUAL_DOC.read_text(encoding="utf-8")
    rel = SAFETY_MANUAL_DOC.relative_to(ROOT)

    check_target_count_mentions(errors, rel, text, len(staged_targets))

    four_match = FORBIDDEN_FOUR_TARGETS.search(text)
    if four_match:
        errors.append(
            f"{rel}: contains stale target scope phrase '{four_match.group(0)}' "
            f"(expected {len(staged_nostd)} #![no_std] targets / {len(staged_targets)} total Rust targets)"
        )

    nostd_count_patterns = (
        (r"zero-overhead safety baseline,\s*(\d+)\s+targets", "no_std baseline target count"),
        (r"\b(\d+)\s+`#!\[no_std\]`\s+targets\b", "no_std targets count"),
    )
    for pattern, label in nostd_count_patterns:
        for match in re.finditer(pattern, text):
            found = int(match.group(1))
            if found != len(staged_nostd):
                errors.append(
                    f"{rel}: documents {found} ({label}), but scripts/install-toolchain.sh "
                    f"stages {len(staged_nostd)} no_std targets"
                )

    for target in staged_targets:
        if target not in text:
            errors.append(
                f"{rel}: missing staged Rust target '{target}' from scripts/install-toolchain.sh"
            )

    enforcement_section = extract_markdown_subsection(
        text, "Automated Build-Time Enforcement (`rustauto-safety-check`)"
    )
    if not enforcement_section:
        errors.append(
            f"{rel}: missing '### Automated Build-Time Enforcement (`rustauto-safety-check`)' subsection"
        )
        return

    for env_var in safety_env_vars:
        if env_var not in enforcement_section:
            errors.append(
                f"{rel}: 'Automated Build-Time Enforcement' is missing environment variable "
                f"'{env_var}' defined in {SAFETY_CHECK_BIN.relative_to(ROOT)}"
            )

    for mode in launcher_modes:
        if not re.search(
            rf"(?<![A-Za-z0-9_+-]){re.escape(mode)}(?![A-Za-z0-9_+-])",
            enforcement_section,
        ):
            errors.append(
                f"{rel}: 'Automated Build-Time Enforcement' is missing launcher mode "
                f"'{mode}' defined in {SAFETY_CHECK_BIN.relative_to(ROOT)}"
            )

    if "*-unknown-none-ccrh" not in enforcement_section:
        errors.append(
            f"{rel}: 'Automated Build-Time Enforcement' must document '*-unknown-none-ccrh' "
            "safety target validation"
        )

    check_safety_release_examples(
        errors,
        rel,
        enforcement_section,
        "Automated Build-Time Enforcement",
        require_host_only_ack=True,
    )


def check_safety_release_examples(
    errors: list[str],
    rel: pathlib.Path,
    section: str,
    section_label: str,
    *,
    require_host_only_ack: bool = False,
) -> None:
    """Verify documented rustauto-safety-check Cargo release examples include mandatory flags."""
    for token, desc in (
        ("overflow-checks = true", "release overflow-checks requirement"),
        ("--remap-path-prefix", "path remapping requirement"),
        ("-Z emit-stack-sizes", "stack-size emission requirement"),
        ("cargo rustauto-new", "cargo rustauto-new preconfiguration note"),
    ):
        if token not in section:
            errors.append(
                f"{rel}: '{section_label}' is missing {desc} ('{token}')"
            )

    explicit_rustflags_cmds: list[str] = []
    rh850_release_cmds: list[str] = []
    for block in extract_fenced_code_blocks(section):
        joined = join_shell_continuations(block)
        for raw_line in joined.splitlines():
            line = raw_line.strip()
            if not line or line.startswith("#"):
                continue
            if (
                "RUSTC_WRAPPER=rustauto-safety-check" in line
                and "cargo build" in line
                and "--release" in line
            ):
                if "RUSTFLAGS=" in line:
                    explicit_rustflags_cmds.append(line)
                if "rh850-" in line:
                    rh850_release_cmds.append(line)

    if not explicit_rustflags_cmds:
        errors.append(
            f"{rel}: '{section_label}' must include an explicit RUSTFLAGS Cargo release example "
            "for unconfigured projects"
        )
    else:
        for cmd in explicit_rustflags_cmds:
            for flag in (
                "-C overflow-checks=yes",
                "--remap-path-prefix=",
                "-Z emit-stack-sizes",
            ):
                if flag not in cmd:
                    errors.append(
                        f"{rel}: '{section_label}' explicit RUSTFLAGS release example is missing "
                        f"'{flag}': {cmd}"
                    )

    if require_host_only_ack:
        if not rh850_release_cmds:
            errors.append(
                f"{rel}: '{section_label}' must include an RH850 release Cargo example"
            )
        for cmd in rh850_release_cmds:
            if "RUSTAUTO_ACK_HOST_ONLY_TARGET=1" not in cmd:
                errors.append(
                    f"{rel}: '{section_label}' RH850 release example must include "
                    f"'RUSTAUTO_ACK_HOST_ONLY_TARGET=1': {cmd}"
                )


def check_safety_check_cli_examples(errors: list[str]) -> None:
    """Verify docs/CLI_REFERENCE.md rustauto-safety-check release Cargo and Clang examples."""
    if not CLI_REFERENCE_DOC.is_file():
        return

    text = CLI_REFERENCE_DOC.read_text(encoding="utf-8")
    rel = CLI_REFERENCE_DOC.relative_to(ROOT)

    safety_section = extract_tool_section(text, "rustauto-safety-check")
    if not safety_section:
        errors.append(
            f"{rel}: missing '## `rustauto-safety-check`' section"
        )
        return

    offline_section = extract_markdown_subsection(safety_section, "Offline Examples")
    if not offline_section:
        errors.append(
            f"{rel}: '## `rustauto-safety-check`' is missing '### Offline Examples' subsection"
        )
        return

    check_safety_release_examples(
        errors,
        rel,
        offline_section,
        "rustauto-safety-check Offline Examples",
    )

    clang_cmds: list[list[str]] = []
    for block in extract_fenced_code_blocks(offline_section):
        joined = join_shell_continuations(block)
        for raw_line in joined.splitlines():
            line = raw_line.strip()
            if not line or line.startswith("#"):
                continue
            try:
                tokens = shlex.split(line, comments=True)
            except ValueError:
                tokens = line.split()
            cmd_tokens = tokens
            while cmd_tokens and re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", cmd_tokens[0]):
                cmd_tokens = cmd_tokens[1:]
            if (
                len(cmd_tokens) >= 2
                and cmd_tokens[0] == "rustauto-safety-check"
                and cmd_tokens[1] in ("clang", "clang++")
            ):
                clang_cmds.append(cmd_tokens)

    if not clang_cmds:
        errors.append(
            f"{rel}: 'rustauto-safety-check Offline Examples' must include a standalone Clang example"
        )
        return

    for tokens in clang_cmds:
        compiler = tokens[1]
        args = tokens[2:]
        is_release = any(arg in ("-O2", "-Oz") for arg in args)
        if is_release:
            if "-fstack-size-section" not in args:
                errors.append(
                    f"{rel}: standalone {compiler} release example is missing '-fstack-size-section': "
                    + " ".join(tokens)
                )
            if not any(
                arg.startswith("-ffile-prefix-map=") and len(arg) > len("-ffile-prefix-map=")
                for arg in args
            ):
                errors.append(
                    f"{rel}: standalone {compiler} release example is missing '-ffile-prefix-map=<src>=/src': "
                    + " ".join(tokens)
                )
        if compiler == "clang++":
            for flag in ("-fno-exceptions", "-fno-rtti"):
                if flag not in args:
                    errors.append(
                        f"{rel}: standalone clang++ example is missing '{flag}': "
                        + " ".join(tokens)
                    )


def load_bundled_nostd_cargo_demos(errors: list[str]) -> list[str]:
    """Parse BUNDLED_NOSTD_CARGO_DEMOS from scripts/release-common.sh."""
    return _parse_bash_array(RELEASE_COMMON_SH, "BUNDLED_NOSTD_CARGO_DEMOS", errors)


def check_nostd_demo_safety_flags(
    errors: list[str],
    staged_nostd: list[str],
) -> None:
    """Verify bundled #![no_std] Cargo demos preconfigure mandatory release safety flags."""
    for demo in load_bundled_nostd_cargo_demos(errors):
        cargo_toml = EXAMPLES_DIR / demo / "Cargo.toml"
        config_toml = EXAMPLES_DIR / demo / ".cargo" / "config.toml"
        if not cargo_toml.is_file():
            errors.append(f"Missing required file: {cargo_toml.relative_to(ROOT)}")
            continue
        if not config_toml.is_file():
            errors.append(f"Missing required file: {config_toml.relative_to(ROOT)}")
            continue

        manifest = tomllib.loads(cargo_toml.read_text(encoding="utf-8"))
        release_profile = manifest.get("profile", {}).get("release", {})
        if release_profile.get("overflow-checks") is not True:
            errors.append(
                f"{cargo_toml.relative_to(ROOT)}: [profile.release] must set 'overflow-checks = true'"
            )

        cfg = tomllib.loads(config_toml.read_text(encoding="utf-8"))
        target_tables = cfg.get("target", {})
        for tgt in staged_nostd:
            rustflags = target_tables.get(tgt, {}).get("rustflags", [])
            has_stack_sizes = any(
                f in ("-Zemit-stack-sizes", "-Zemit_stack_sizes") for f in rustflags
            ) or any(
                rustflags[i] == "-Z"
                and i + 1 < len(rustflags)
                and rustflags[i + 1] in ("emit-stack-sizes", "emit_stack_sizes")
                for i in range(len(rustflags))
            )
            has_remap = any(
                f.startswith("--remap-path-prefix=") and len(f) > len("--remap-path-prefix=")
                for f in rustflags
            ) or any(
                rustflags[i] == "--remap-path-prefix" and i + 1 < len(rustflags)
                for i in range(len(rustflags))
            )
            if not has_stack_sizes:
                errors.append(
                    f"{config_toml.relative_to(ROOT)}: [target.{tgt}] rustflags must include '-Z emit-stack-sizes'"
                )
            if not has_remap:
                errors.append(
                    f"{config_toml.relative_to(ROOT)}: [target.{tgt}] rustflags must include '--remap-path-prefix'"
                )


def check_readme_doc(
    errors: list[str],
    all_crates: list[str],
    workspace_members: list[str],
    excluded_crates: list[str],
    target_jsons: list[str],
    mk_includes: list[str],
    staged_targets: list[str],
    rustauto_abi_in_source: bool,
) -> None:
    if not README_DOC.is_file():
        errors.append(f"Missing required file: {README_DOC.relative_to(ROOT)}")
        return

    text = README_DOC.read_text(encoding="utf-8")
    rel = README_DOC.relative_to(ROOT)

    check_target_count_mentions(errors, rel, text, len(staged_targets))
    if FORBIDDEN_RELOC100_REJECTION.search(text):
        errors.append(
            f"{rel}: contains outdated claim that lld rejects CC-RH .obj files or relocation 100"
        )

    if "-mabi=ccrh" not in text:
        errors.append(f"{rel}: missing '-mabi=ccrh' documentation")

    if rustauto_abi_in_source and "-DRUSTAUTO_ABI=ccrh" not in text:
        errors.append(
            f"{rel}: missing '-DRUSTAUTO_ABI=ccrh' documentation for RUSTAUTO_ABI "
            f"defined in {CMAKE_COMMON.relative_to(ROOT)}"
        )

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
            "docs/CLI_REFERENCE.md",
            "docs/IDE_SETUP.md",
            "docs/abi/RH850_ABI.md",
            "qualification/ABI_INTEROP.md",
            "qualification/SAFETY_MANUAL.md",
        ):
            if required_ref not in docs_section:
                errors.append(
                    f"{rel}: '## Documentation & Qualification' table is missing '{required_ref}'"
                )

        if QUALIFICATION_DIR.is_dir():
            qual_docs = sorted(p.name for p in QUALIFICATION_DIR.glob("*.md"))
            if not qual_docs:
                errors.append("qualification/: no qualification Markdown files found")
            for qual_md in qual_docs:
                qual_ref = f"qualification/{qual_md}"
                if qual_ref not in docs_section:
                    errors.append(
                        f"{rel}: '## Documentation & Qualification' table is missing "
                        f"qualification document '{qual_ref}'"
                    )
        else:
            errors.append(f"Missing required directory: {QUALIFICATION_DIR.relative_to(ROOT)}")

    layout_section = extract_markdown_section(text, "Repository Layout")
    if not layout_section:
        errors.append(f"{rel}: missing '## Repository Layout' section")
    else:
        crate_count_match = re.search(
            r"\((\d+)\s+host crates\s*\+\s*(\d+)\s+excluded target crates\)",
            layout_section,
        )
        if not crate_count_match:
            errors.append(
                f"{rel}: '## Repository Layout' Cargo.toml entry must state "
                "'(<N> host crates + <M> excluded target crates)'"
            )
        else:
            doc_host = int(crate_count_match.group(1))
            doc_excluded = int(crate_count_match.group(2))
            if doc_host != len(workspace_members):
                errors.append(
                    f"{rel}: '## Repository Layout' states {doc_host} host crates, "
                    f"but Cargo.toml defines {len(workspace_members)} workspace members"
                )
            if doc_excluded != len(excluded_crates):
                errors.append(
                    f"{rel}: '## Repository Layout' states {doc_excluded} excluded target crates, "
                    f"but Cargo.toml defines {len(excluded_crates)} excluded crates"
                )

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
        (
            "4 Rust sysroots",
            f"stale 4-sysroot count ({len(staged_targets)} Rust targets are staged)",
        ),
        (
            "4-target sysroots",
            f"stale 4-target sysroot wording ({len(staged_targets)} Rust targets are staged)",
        ),
    )
    for phrase, reason in stale_phrases:
        if phrase in text:
            errors.append(f"{rel}: contains '{phrase}' ({reason})")


def check_architecture_doc(
    errors: list[str],
    all_crates: list[str],
    workspace_members: list[str],
    excluded_crates: list[str],
    target_jsons: list[str],
    mk_includes: list[str],
    staged_targets: list[str],
    staged_nostd: list[str],
    staged_std: list[str],
) -> None:
    if not ARCHITECTURE_DOC.is_file():
        errors.append(f"Missing required file: {ARCHITECTURE_DOC.relative_to(ROOT)}")
        return

    text = ARCHITECTURE_DOC.read_text(encoding="utf-8")
    rel = ARCHITECTURE_DOC.relative_to(ROOT)

    check_target_count_mentions(errors, rel, text, len(staged_targets))

    count_checks: tuple[tuple[str, int, str, str], ...] = (
        (
            r"\b(\d+)\s+target JSONs\b",
            len(target_jsons),
            "target JSONs",
            "targets/",
        ),
        (
            r"`targets/`,\s*(\d+)\s+files",
            len(target_jsons),
            "target JSON files",
            "targets/",
        ),
        (
            r"`scripts/install-toolchain\.sh`,\s*(\d+)\s+targets",
            len(staged_targets),
            "staged Rust targets",
            "scripts/install-toolchain.sh",
        ),
        (
            r"\b(\d+)\s+no_std\b",
            len(staged_nostd),
            "no_std targets",
            "scripts/install-toolchain.sh",
        ),
        (
            r"`#!\[no_std\]`\s*\+\s*`panic=abort`\s*\((\d+)\)",
            len(staged_nostd),
            "no_std + panic=abort targets",
            "scripts/install-toolchain.sh",
        ),
        (
            r"`std`\s*\+\s*`panic=unwind`\s*\((\d+)\)",
            len(staged_std),
            "std + panic=unwind targets",
            "scripts/install-toolchain.sh",
        ),
        (
            r"(\d+)\s+directories under `crates/`",
            len(all_crates),
            "directories under crates/",
            "Cargo.toml",
        ),
        (
            r"\b(\d+)\s+offline host workspace crates\b",
            len(workspace_members),
            "offline host workspace crates",
            "Cargo.toml",
        ),
        (
            r"Host Workspace Members\s*\((\d+)\)",
            len(workspace_members),
            "Host Workspace Members",
            "Cargo.toml",
        ),
        (
            r"\b(\d+)\s+excluded target-only\b",
            len(excluded_crates),
            "excluded target-only crates",
            "Cargo.toml",
        ),
        (
            r"Excluded Target Crates\s*\((\d+)\)",
            len(excluded_crates),
            "Excluded Target Crates",
            "Cargo.toml",
        ),
    )
    for pattern, expected, label, source in count_checks:
        matches = list(re.finditer(pattern, text))
        if not matches:
            errors.append(f"{rel}: missing documented count for {label}")
            continue
        for match in matches:
            found = int(match.group(1))
            if found != expected:
                errors.append(
                    f"{rel}: documents {found} {label}, but {source} defines {expected}"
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


def check_traceability_matrix_doc(
    errors: list[str],
    staged_targets: list[str],
    staged_nostd: list[str],
) -> list[str]:
    if not TRACEABILITY_DOC.is_file():
        errors.append(f"Missing required file: {TRACEABILITY_DOC.relative_to(ROOT)}")
        return []

    text = TRACEABILITY_DOC.read_text(encoding="utf-8")
    rel = TRACEABILITY_DOC.relative_to(ROOT)

    check_target_count_mentions(errors, rel, text, len(staged_targets))

    matrix_reqs: list[str] = []
    seen_reqs: set[str] = set()

    for lineno, line in enumerate(text.splitlines(), 1):
        if not line.startswith("| REQ-"):
            continue
        cols = [col.strip() for col in line.strip("|").split("|")]
        if len(cols) < 5:
            continue
        req_id = cols[0]
        summary_col = cols[1]
        impl_col = cols[2]
        active_dir: pathlib.Path | None = None

        if req_id in seen_reqs:
            errors.append(f"{rel}:{lineno}: duplicate requirement ID '{req_id}'")
        else:
            seen_reqs.add(req_id)
            matrix_reqs.append(req_id)

        if req_id == "REQ-ABI-02":
            if re.search(
                r"RH850\s+CC-RH\s+ABI[^\n|]*even-pair", summary_col, re.IGNORECASE
            ):
                errors.append(
                    f"{rel}:{lineno} ({req_id}): mislabels ELF-EABI even-pair alignment as CC-RH ABI"
                )
            if "ELF-EABI" not in summary_col:
                errors.append(
                    f"{rel}:{lineno} ({req_id}): must explicitly label even-pair alignment as ELF-EABI"
                )
            if "r7:r8" not in summary_col:
                errors.append(
                    f"{rel}:{lineno} ({req_id}): must document CC-RH unaligned 'r7:r8' pairing"
                )

        if req_id == "REQ-SYS-01":
            sys_match = re.search(
                r"\b(\d+)\s+(?:`#!\[no_std\]`\s+)?target triples\b", summary_col
            )
            if not sys_match:
                errors.append(
                    f"{rel}:{lineno} ({req_id}): missing no_std target triple count"
                )
            elif int(sys_match.group(1)) != len(staged_nostd):
                errors.append(
                    f"{rel}:{lineno} ({req_id}): lists {sys_match.group(1)} target triples, "
                    f"but scripts/install-toolchain.sh defines {len(staged_nostd)} no_std targets"
                )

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

    if not matrix_reqs:
        errors.append(f"{rel}: failed to extract any REQ-* rows")

    return matrix_reqs


def check_qualification_report(
    errors: list[str],
    matrix_reqs: list[str],
    staged_targets: list[str],
    staged_nostd: list[str],
) -> None:
    if not QUAL_REPORT_DOC.is_file():
        errors.append(f"Missing required file: {QUAL_REPORT_DOC.relative_to(ROOT)}")
        return

    text = QUAL_REPORT_DOC.read_text(encoding="utf-8")
    rel = QUAL_REPORT_DOC.relative_to(ROOT)

    check_target_count_mentions(errors, rel, text, len(staged_targets))
    if FORBIDDEN_RELOC100_REJECTION.search(text):
        errors.append(
            f"{rel}: contains outdated claim that lld rejects CC-RH relocation 100"
        )

    for needle, label in (
        (
            f"Supported Rust Targets ({len(staged_targets)})",
            f"{len(staged_targets)} supported Rust targets header",
        ),
        (
            f"`#![no_std]` + `panic=abort` ({len(staged_nostd)})",
            f"{len(staged_nostd)} no_std targets count",
        ),
        ("rh850-g3m-unknown-none-ccrh", "RH850 G3M CC-RH target"),
        ("rh850-g4mh-unknown-none-ccrh", "RH850 G4MH CC-RH target"),
        ("-mabi=ccrh", "opt-in -mabi=ccrh parity"),
        ("R_V850_PC9", "direct lld R_V850_PC9 (100) support"),
        ("ELF-EABI", "default ELF-EABI preservation note"),
    ):
        if needle not in text:
            errors.append(f"{rel}: missing {label} ('{needle}')")

    expected_count = len(matrix_reqs)
    summary_section = extract_markdown_section(
        text, "2. Requirements Traceability Summary"
    )
    if not summary_section:
        errors.append(f"{rel}: missing '## 2. Requirements Traceability Summary' section")
    else:
        total_match = re.search(r"\*\*(\d+)/(\d+)\*\*\s+requirements", summary_section)
        if not total_match:
            errors.append(
                f"{rel}: '## 2. Requirements Traceability Summary' missing '**<N>/<N>** requirements' total"
            )
        else:
            passed_cnt = int(total_match.group(1))
            total_cnt = int(total_match.group(2))
            if passed_cnt != expected_count or total_cnt != expected_count:
                errors.append(
                    f"{rel}: reports {passed_cnt}/{total_cnt} requirements, "
                    f"but {TRACEABILITY_DOC.relative_to(ROOT)} lists {expected_count}"
                )

        report_reqs = REQ_ID_PATTERN.findall(summary_section)
        report_set = set(report_reqs)
        matrix_set = set(matrix_reqs)
        if len(report_reqs) != len(report_set):
            errors.append(
                f"{rel}: '## 2. Requirements Traceability Summary' lists duplicate REQ-* IDs"
            )
        missing_reqs = sorted(matrix_set - report_set)
        extra_reqs = sorted(report_set - matrix_set)
        if missing_reqs:
            errors.append(
                f"{rel}: '## 2. Requirements Traceability Summary' is missing REQ-* ID(s) "
                f"from {TRACEABILITY_DOC.relative_to(ROOT)}: {', '.join(missing_reqs)}"
            )
        if extra_reqs:
            errors.append(
                f"{rel}: '## 2. Requirements Traceability Summary' lists unknown REQ-* ID(s) "
                f"not in {TRACEABILITY_DOC.relative_to(ROOT)}: {', '.join(extra_reqs)}"
            )

        bullet_sum = 0
        for line in summary_section.splitlines():
            bullet_match = re.match(r"^- \*\*.*\((?P<cnt>\d+)\)\*\*:(?P<rest>.*)$", line)
            if not bullet_match:
                continue
            declared = int(bullet_match.group("cnt"))
            actual = len(REQ_ID_PATTERN.findall(bullet_match.group("rest")))
            bullet_sum += declared
            if declared != actual:
                errors.append(
                    f"{rel}: category bullet declares ({declared}) requirements but lists {actual} REQ-* IDs"
                )
        if bullet_sum != expected_count:
            errors.append(
                f"{rel}: category bullet counts sum to {bullet_sum}, expected {expected_count}"
            )

    for match in re.finditer(r"\b(\d+)-requirement traceability mapping\b", text):
        found = int(match.group(1))
        if found != expected_count:
            errors.append(
                f"{rel}: Companion Qualification Artifacts states {found}-requirement "
                f"traceability mapping, expected {expected_count}"
            )


def check_tcl_plan(
    errors: list[str],
    staged_targets: list[str],
    staged_nostd: list[str],
) -> None:
    if not TCL_PLAN_DOC.is_file():
        errors.append(f"Missing required file: {TCL_PLAN_DOC.relative_to(ROOT)}")
        return

    text = TCL_PLAN_DOC.read_text(encoding="utf-8")
    rel = TCL_PLAN_DOC.relative_to(ROOT)

    check_target_count_mentions(errors, rel, text, len(staged_targets))
    if FORBIDDEN_RELOC100_REJECTION.search(text):
        errors.append(
            f"{rel}: contains outdated claim that lld rejects CC-RH relocation 100"
        )
    if "4/4 divergence assertions" in text:
        errors.append(
            f"{rel}: contains outdated '4/4 divergence assertions' framing (expected -mabi=ccrh parity)"
        )

    for needle, label in (
        (f"{len(staged_targets)} Rust targets", f"{len(staged_targets)} Rust targets count"),
        (f"{len(staged_nostd)} `#![no_std]`", f"{len(staged_nostd)} no_std targets count"),
        ("rh850-*-unknown-none-ccrh", "CC-RH target family"),
        ("-mabi=ccrh", "opt-in -mabi=ccrh parity"),
        ("R_V850_PC9", "direct lld R_V850_PC9 (100) linking"),
    ):
        if needle not in text:
            errors.append(f"{rel}: missing {label} ('{needle}')")


def extract_agents_job_sections(text: str) -> dict[str, str]:
    """Extract level-3 job sections ('### ... (`<job_id>`)') from AGENTS.md."""
    ci_section = extract_markdown_section(text, "Local Commands Matching CI Jobs")
    if not ci_section:
        return {}

    heading_pattern = re.compile(r"^###\s+.*?\(`([a-z0-9-]+)`\)\s*$", re.MULTILINE)
    matches = list(heading_pattern.finditer(ci_section))
    sections: dict[str, str] = {}
    for idx, match in enumerate(matches):
        start = match.end()
        end = matches[idx + 1].start() if idx + 1 < len(matches) else len(ci_section)
        sections[match.group(1)] = ci_section[start:end]
    return sections


def extract_fenced_code_blocks(section: str) -> list[str]:
    """Return contents of fenced Markdown code blocks in `section`."""
    return [
        m.group(1)
        for m in re.finditer(r"```[^\n]*\n(.*?)```", section, re.DOTALL)
    ]


def ci_command_to_pattern(ci_cmd: str) -> re.Pattern[str]:
    """Convert a CI command containing `${{ ... }}` placeholders into a regex."""
    parts = re.split(r"\$\{\{[^}]+\}\}", ci_cmd)
    regex = r"[^\s]+".join(re.escape(part) for part in parts)
    return re.compile(rf"^{regex}$")


def check_agents_doc(
    errors: list[str],
    workspace_members: list[str],
    ci_local_jobs: dict[str, dict[str, list[str]]],
) -> None:
    if not AGENTS_DOC.is_file():
        errors.append(f"Missing required file: {AGENTS_DOC.relative_to(ROOT)}")
        return

    text = AGENTS_DOC.read_text(encoding="utf-8")
    rel = AGENTS_DOC.relative_to(ROOT)

    job_sections = extract_agents_job_sections(text)
    if not job_sections:
        errors.append(
            f"{rel}: missing '## Local Commands Matching CI Jobs' section or job headings"
        )
    else:
        for job_id, ci_info in ci_local_jobs.items():
            if job_id not in job_sections:
                errors.append(
                    f"{rel}: missing heading for local-runnable CI job '{job_id}' "
                    f"from {CI_WORKFLOW.relative_to(ROOT)}"
                )
                continue

            section = job_sections[job_id]
            code_blocks = extract_fenced_code_blocks(section)
            doc_targets: list[str] = []
            doc_tarball_cmds: list[str] = []
            for block in code_blocks:
                for target in extract_make_targets_from_script(block):
                    if target not in doc_targets:
                        doc_targets.append(target)
                for cmd in extract_tarball_smoke_commands(block):
                    if cmd not in doc_tarball_cmds:
                        doc_tarball_cmds.append(cmd)

            ci_targets = ci_info["make_targets"]
            for target in ci_targets:
                if target not in doc_targets:
                    errors.append(
                        f"{rel}: '{job_id}' section is missing make target '{target}' "
                        f"from {CI_WORKFLOW.relative_to(ROOT)}"
                    )

            if (
                "build-safety-tools" in ci_targets
                and "install-toolchain" in ci_targets
                and ci_targets.index("build-safety-tools")
                < ci_targets.index("install-toolchain")
                and "build-safety-tools" in doc_targets
                and "install-toolchain" in doc_targets
                and doc_targets.index("build-safety-tools")
                > doc_targets.index("install-toolchain")
            ):
                errors.append(
                    f"{rel}: '{job_id}' section must run 'build-safety-tools' "
                    "before 'install-toolchain'"
                )

            for ci_cmd in ci_info["tarball_commands"]:
                cmd_pattern = ci_command_to_pattern(ci_cmd)
                if not any(cmd_pattern.match(doc_cmd) for doc_cmd in doc_tarball_cmds):
                    errors.append(
                        f"{rel}: '{job_id}' section is missing tarball smoke command "
                        f"matching '{ci_cmd}'"
                    )

    scope_match = re.search(r"^- \*\*Workspace scope\*\*:(.*)$", text, re.MULTILINE)
    if not scope_match:
        errors.append(f"{rel}: missing '- **Workspace scope**:' guardrail bullet")
        return

    scope_line = scope_match.group(1)
    count_match = re.search(r"\b(\d+)\s+host workspace crates\b", scope_line)
    if not count_match:
        errors.append(
            f"{rel}: '- **Workspace scope**:' bullet must state '<N> host workspace crates'"
        )
    else:
        documented_count = int(count_match.group(1))
        if documented_count != len(workspace_members):
            errors.append(
                f"{rel}: '- **Workspace scope**:' lists {documented_count} host workspace "
                f"crates, but Cargo.toml defines {len(workspace_members)}"
            )

    crates_match = re.search(r"host workspace crates\s*\(([^)]+)\)", scope_line)
    if not crates_match:
        errors.append(
            f"{rel}: '- **Workspace scope**:' bullet must list workspace member crates in parentheses"
        )
    else:
        documented_crates = BACKTICK_PATTERN.findall(crates_match.group(1))
        expected_set = set(workspace_members)
        documented_set = set(documented_crates)
        missing = sorted(expected_set - documented_set)
        extra = sorted(documented_set - expected_set)
        if missing:
            errors.append(
                f"{rel}: '- **Workspace scope**:' is missing Cargo.toml workspace member(s): "
                + ", ".join(missing)
            )
        if extra:
            errors.append(
                f"{rel}: '- **Workspace scope**:' lists unknown non-workspace crate(s): "
                + ", ".join(extra)
            )
        if len(documented_crates) != len(documented_set):
            errors.append(
                f"{rel}: '- **Workspace scope**:' contains duplicate crate names"
            )


def check_cli_and_ide_docs(
    errors: list[str],
    shipped_clis: list[str],
    companion_crates: list[str],
    helper_scripts: list[str],
    with_cpu_in_source: bool,
) -> None:
    """Verify every shipped CLI, companion crate, and helper script is documented in primary docs."""
    for doc_path in (CLI_REFERENCE_DOC, IDE_SETUP_DOC):
        rel = doc_path.relative_to(ROOT)
        if not doc_path.is_file():
            errors.append(f"Missing required file: {rel}")
            continue
        text = doc_path.read_text(encoding="utf-8")
        for cli in shipped_clis:
            if not re.search(rf"(?<![A-Za-z0-9_-]){re.escape(cli)}(?![A-Za-z0-9_-])", text):
                errors.append(
                    f"{rel}: missing documentation for shipped CLI '{cli}' "
                    "from scripts/install-toolchain.sh"
                )
        for crate in companion_crates:
            if not re.search(rf"(?<![A-Za-z0-9_-]){re.escape(crate)}(?![A-Za-z0-9_-])", text):
                errors.append(
                    f"{rel}: missing documentation for bundled companion crate '{crate}' "
                    "from scripts/install-toolchain.sh"
                )
        for script in helper_scripts:
            if not re.search(
                rf"(?<![A-Za-z0-9_.-]){re.escape(script)}(?![A-Za-z0-9_.-])",
                text,
            ):
                errors.append(
                    f"{rel}: missing documentation for shipped helper script '{script}' "
                    "from scripts/release-common.sh / scripts/install-toolchain.sh"
                )
        if doc_path == CLI_REFERENCE_DOC and with_cpu_in_source:
            if not re.search(r"\bwith_cpu\s*\(", text):
                errors.append(
                    f"{rel}: missing documentation for 'Toolchain::with_cpu()' "
                    f"defined in {RUSTAUTO_CC_TOOLCHAIN_RS.relative_to(ROOT)}"
                )

    if README_DOC.is_file():
        readme_rel = README_DOC.relative_to(ROOT)
        readme_text = README_DOC.read_text(encoding="utf-8")
        for script in helper_scripts:
            if not re.search(
                rf"(?<![A-Za-z0-9_.-]){re.escape(script)}(?![A-Za-z0-9_.-])",
                readme_text,
            ):
                errors.append(
                    f"{readme_rel}: missing documentation for shipped helper script '{script}' "
                    "from scripts/release-common.sh / scripts/install-toolchain.sh"
                )
        docs_section = extract_markdown_section(readme_text, "Documentation & Qualification")
        if docs_section:
            for cli in shipped_clis:
                if not re.search(
                    rf"(?<![A-Za-z0-9_-]){re.escape(cli)}(?![A-Za-z0-9_-])",
                    docs_section,
                ):
                    errors.append(
                        f"{readme_rel}: '## Documentation & Qualification' table is missing "
                        f"shipped CLI '{cli}' from scripts/install-toolchain.sh"
                    )


def check_cli_parity(
    errors: list[str],
    qemu_runner_flags: list[str],
    qemu_runner_env_vars: list[str],
    stack_analyzer_flags: list[str],
    stack_analyzer_config_keys: list[str],
    stack_analyzer_help_text: str,
    new_flags: list[str],
    new_templates: list[str],
    new_boards: list[str],
    new_debuggers: list[str],
    image_flags: list[str],
    run_qkit_flags: list[str],
    rlink_to_ld_flags: list[str],
) -> None:
    """Verify source CLI flags, env vars, counts, and config schemas match docs/CLI_REFERENCE.md and help_text()."""
    if stack_analyzer_help_text:
        main_rel = STACK_ANALYZER_MAIN_RS.relative_to(ROOT)
        lib_rel = STACK_ANALYZER_LIB_RS.relative_to(ROOT)
        for key in stack_analyzer_config_keys:
            if not re.search(
                rf"(?<![A-Za-z0-9_]){re.escape(key)}(?![A-Za-z0-9_])",
                stack_analyzer_help_text,
            ):
                errors.append(
                    f"{main_rel}: help_text() is missing config key '{key}' "
                    f"accepted by parse_config_json() in {lib_rel}"
                )

    if not CLI_REFERENCE_DOC.is_file():
        return

    text = CLI_REFERENCE_DOC.read_text(encoding="utf-8")
    rel = CLI_REFERENCE_DOC.relative_to(ROOT)
    new_src = CARGO_RUSTAUTO_NEW_CLI_RS.relative_to(ROOT)

    top_clis_section = extract_markdown_section(text, "Shipped Host CLIs (`<prefix>/bin/`)")
    if top_clis_section:
        new_row = next(
            (
                line
                for line in top_clis_section.splitlines()
                if "`cargo-rustauto-new`" in line
            ),
            "",
        )
        if not new_row:
            errors.append(f"{rel}: 'Shipped Host CLIs' table is missing 'cargo-rustauto-new'")
        else:
            board_counts = [
                int(m.group(1))
                for m in re.finditer(r"\b(\d+)\s+board\s+profiles?\b", new_row, re.IGNORECASE)
            ]
            if not board_counts:
                errors.append(
                    f"{rel}: 'Shipped Host CLIs' row for cargo-rustauto-new must state "
                    f"'{len(new_boards)} board profiles' (from {new_src})"
                )
            for found in board_counts:
                if found != len(new_boards):
                    errors.append(
                        f"{rel}: 'Shipped Host CLIs' row for cargo-rustauto-new states "
                        f"{found} board profiles, but {new_src} defines {len(new_boards)}"
                    )
            dbg_counts = [
                int(m.group(1))
                for m in re.finditer(
                    r"\b(\d+)\s+(?:starter\s+)?debugger(?:s|\s+configs?|\s+profiles?)?\b",
                    new_row,
                    re.IGNORECASE,
                )
            ]
            if not dbg_counts:
                errors.append(
                    f"{rel}: 'Shipped Host CLIs' row for cargo-rustauto-new must state "
                    f"'{len(new_debuggers)} debugger configs' (from {new_src})"
                )
            for found in dbg_counts:
                if found != len(new_debuggers):
                    errors.append(
                        f"{rel}: 'Shipped Host CLIs' row for cargo-rustauto-new states "
                        f"{found} debuggers, but {new_src} defines {len(new_debuggers)}"
                    )

    new_section = extract_tool_section(text, "cargo-rustauto-new")
    if not new_section:
        errors.append(f"{rel}: missing '## `cargo-rustauto-new`' section")
    else:
        for flag in new_flags:
            if not re.search(
                rf"(?<![A-Za-z0-9_-]){re.escape(flag)}(?![A-Za-z0-9_-])",
                new_section,
            ):
                errors.append(
                    f"{rel}: '## `cargo-rustauto-new`' is missing CLI flag '{flag}' "
                    f"defined in {new_src}"
                )
        for tpl in new_templates:
            if not re.search(
                rf"(?<![A-Za-z0-9_-]){re.escape(tpl)}(?![A-Za-z0-9_-])",
                new_section,
            ):
                errors.append(
                    f"{rel}: '## `cargo-rustauto-new`' is missing template '{tpl}' "
                    f"defined in {new_src}"
                )
        for board in new_boards:
            if not re.search(
                rf"(?<![A-Za-z0-9_-]){re.escape(board)}(?![A-Za-z0-9_-])",
                new_section,
            ):
                errors.append(
                    f"{rel}: '## `cargo-rustauto-new`' is missing board profile '{board}' "
                    f"defined in {new_src}"
                )
        for dbg in new_debuggers:
            if not re.search(
                rf"(?<![A-Za-z0-9_-]){re.escape(dbg)}(?![A-Za-z0-9_-])",
                new_section,
            ):
                errors.append(
                    f"{rel}: '## `cargo-rustauto-new`' is missing debugger '{dbg}' "
                    f"defined in {new_src}"
                )
        board_counts = [
            int(m.group(1))
            for m in re.finditer(r"\b(\d+)\s+board\s+profiles?\b", new_section, re.IGNORECASE)
        ]
        if not board_counts:
            errors.append(
                f"{rel}: '## `cargo-rustauto-new`' must state '{len(new_boards)} board profiles' "
                f"(from {new_src})"
            )
        for found in board_counts:
            if found != len(new_boards):
                errors.append(
                    f"{rel}: '## `cargo-rustauto-new`' states {found} board profiles, "
                    f"but {new_src} defines {len(new_boards)}"
                )
        dbg_counts = [
            int(m.group(1))
            for m in re.finditer(
                r"\b(\d+)\s+(?:starter\s+)?debugger(?:s|\s+configs?|\s+profiles?)?\b",
                new_section,
                re.IGNORECASE,
            )
        ]
        if not dbg_counts:
            errors.append(
                f"{rel}: '## `cargo-rustauto-new`' must state '{len(new_debuggers)} debugger configs' "
                f"(from {new_src})"
            )
        for found in dbg_counts:
            if found != len(new_debuggers):
                errors.append(
                    f"{rel}: '## `cargo-rustauto-new`' states {found} debuggers, "
                    f"but {new_src} defines {len(new_debuggers)}"
                )

    runner_section = extract_tool_section(text, "rustauto-runner")
    if not runner_section:
        errors.append(f"{rel}: missing '## `rustauto-runner`' section")
    else:
        runner_src = QEMU_RUNNER_MAIN_RS.relative_to(ROOT)
        for flag in qemu_runner_flags:
            if not re.search(
                rf"(?<![A-Za-z0-9_-]){re.escape(flag)}(?![A-Za-z0-9_-])",
                runner_section,
            ):
                errors.append(
                    f"{rel}: '## `rustauto-runner`' is missing CLI flag '{flag}' "
                    f"defined in {runner_src}"
                )
        for env_var in qemu_runner_env_vars:
            if not re.search(
                rf"(?<![A-Za-z0-9_]){re.escape(env_var)}(?![A-Za-z0-9_])",
                runner_section,
            ):
                errors.append(
                    f"{rel}: '## `rustauto-runner`' is missing environment variable '{env_var}' "
                    f"defined in {runner_src}"
                )

    stack_section = extract_tool_section(text, "rustauto-stack-analyzer")
    if not stack_section:
        errors.append(f"{rel}: missing '## `rustauto-stack-analyzer`' section")
    else:
        stack_main_src = STACK_ANALYZER_MAIN_RS.relative_to(ROOT)
        stack_lib_src = STACK_ANALYZER_LIB_RS.relative_to(ROOT)
        for flag in stack_analyzer_flags:
            if not re.search(
                rf"(?<![A-Za-z0-9_-]){re.escape(flag)}(?![A-Za-z0-9_-])",
                stack_section,
            ):
                errors.append(
                    f"{rel}: '## `rustauto-stack-analyzer`' is missing CLI flag '{flag}' "
                    f"defined in {stack_main_src}"
                )
        for key in stack_analyzer_config_keys:
            if not re.search(
                rf"(?<![A-Za-z0-9_]){re.escape(key)}(?![A-Za-z0-9_])",
                stack_section,
            ):
                errors.append(
                    f"{rel}: '## `rustauto-stack-analyzer`' is missing JSON config key '{key}' "
                    f"accepted by parse_config_json() in {stack_lib_src}"
                )

    if CLANG_TIDY_REPORT_PY.is_file() and "scripts/clang-tidy-report.py" not in text:
        errors.append(
            f"{rel}: missing documentation for 'scripts/clang-tidy-report.py'"
        )

    if CLIPPY_REPORT_PY.is_file() and "scripts/clippy-report.py" not in text:
        errors.append(
            f"{rel}: missing documentation for 'scripts/clippy-report.py'"
        )

    image_section = extract_tool_section(text, "rustauto-image")
    if not image_section:
        errors.append(f"{rel}: missing '## `rustauto-image`' section")
    else:
        image_src = RUSTAUTO_IMAGE_MAIN_RS.relative_to(ROOT)
        for flag in image_flags:
            if not re.search(
                rf"(?<![A-Za-z0-9_-]){re.escape(flag)}(?![A-Za-z0-9_-])",
                image_section,
            ):
                errors.append(
                    f"{rel}: '## `rustauto-image`' is missing CLI flag '{flag}' "
                    f"defined in {image_src}"
                )

    qkit_section = extract_tool_section(text, "scripts/run-qkit.py")
    if not qkit_section:
        errors.append(f"{rel}: missing '## `scripts/run-qkit.py`' section")
    else:
        qkit_src = RUN_QKIT_PY.relative_to(ROOT)
        for flag in run_qkit_flags:
            if not re.search(
                rf"(?<![A-Za-z0-9_-]){re.escape(flag)}(?![A-Za-z0-9_-])",
                qkit_section,
            ):
                errors.append(
                    f"{rel}: '## `scripts/run-qkit.py`' is missing CLI flag '{flag}' "
                    f"defined in {qkit_src}"
                )

    rlink_section = extract_tool_section(text, "scripts/rlink-to-ld.py")
    if not rlink_section:
        errors.append(f"{rel}: missing '## `scripts/rlink-to-ld.py`' section")
    else:
        rlink_src = RLINK_TO_LD_PY.relative_to(ROOT)
        for flag in rlink_to_ld_flags:
            if not re.search(
                rf"(?<![A-Za-z0-9_-]){re.escape(flag)}(?![A-Za-z0-9_-])",
                rlink_section,
            ):
                errors.append(
                    f"{rel}: '## `scripts/rlink-to-ld.py`' is missing CLI flag '{flag}' "
                    f"defined in {rlink_src}"
                )


def check_ide_setup_and_vscode_templates(
    errors: list[str],
    new_templates: list[str],
    new_debuggers: list[str],
) -> None:
    if not IDE_SETUP_DOC.is_file():
        errors.append(f"Missing required file: {IDE_SETUP_DOC.relative_to(ROOT)}")
    else:
        text = IDE_SETUP_DOC.read_text(encoding="utf-8")
        rel = IDE_SETUP_DOC.relative_to(ROOT)
        new_src = CARGO_RUSTAUTO_NEW_CLI_RS.relative_to(ROOT)

        stale_match = STALE_RUSTAUTO_BIN_PATH.search(text)
        if stale_match:
            errors.append(
                f"{rel}: contains stale unversioned bin path '{stale_match.group(0)}' "
                "(expected '.local/rustauto/current/bin/')"
            )

        if "RUSTUP_TOOLCHAIN" in text:
            errors.append(
                f"{rel}: contains 'RUSTUP_TOOLCHAIN' override that conflicts with rust-toolchain.toml pinning"
            )

        plus_match = FORBIDDEN_CARGO_PLUS_RUSTAUTO.search(text)
        if plus_match:
            errors.append(
                f"{rel}: contains '{plus_match.group(0)}' override that conflicts with rust-toolchain.toml pinning"
            )

        for cmake_ref in sorted(set(CMAKE_FILE_REF_PATTERN.findall(text))):
            if not (ROOT / cmake_ref).is_file():
                errors.append(
                    f"{rel}: references missing CMake file '{cmake_ref}'"
                )

        for tpl in new_templates:
            if not re.search(
                rf"(?<![A-Za-z0-9_-]){re.escape(tpl)}(?![A-Za-z0-9_-])",
                text,
            ):
                errors.append(
                    f"{rel}: missing documentation for cargo-rustauto-new template '{tpl}' "
                    f"defined in {new_src}"
                )

        for dbg in new_debuggers:
            if not re.search(
                rf"(?<![A-Za-z0-9_-]){re.escape(dbg)}(?![A-Za-z0-9_-])",
                text,
                re.IGNORECASE,
            ):
                errors.append(
                    f"{rel}: missing setup documentation for cargo-rustauto-new debugger '{dbg}' "
                    f"defined in {new_src}"
                )

    if not EXAMPLES_DIR.is_dir():
        errors.append(f"Missing required directory: {EXAMPLES_DIR.relative_to(ROOT)}")
        return

    settings_files = sorted(EXAMPLES_DIR.glob("*/.vscode/settings.json"))
    if not settings_files:
        errors.append("examples/*/.vscode/settings.json: no VS Code template files found")
        return

    for settings_path in settings_files:
        rel = settings_path.relative_to(ROOT)
        text = settings_path.read_text(encoding="utf-8")
        try:
            json.loads(text)
        except json.JSONDecodeError as exc:
            errors.append(f"{rel}: invalid JSON ({exc})")

        stale_match = STALE_RUSTAUTO_BIN_PATH.search(text)
        if stale_match:
            errors.append(
                f"{rel}: contains stale unversioned bin path '{stale_match.group(0)}' "
                "(expected '.local/rustauto/current/bin/')"
            )

        if "RUSTUP_TOOLCHAIN" in text:
            errors.append(
                f"{rel}: contains 'RUSTUP_TOOLCHAIN' override that conflicts with rust-toolchain.toml pinning"
            )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args(argv)

    errors: list[str] = []
    all_crates, workspace_members, excluded_crates = load_cargo_crates(errors)
    target_jsons = load_target_jsons(errors)
    mk_includes = load_makefile_includes(errors)
    staged_targets, staged_nostd, staged_std = load_staged_rust_targets(errors)
    shipped_clis = load_shipped_clis(errors)
    companion_crates = load_companion_crates(errors)
    helper_scripts = load_helper_scripts(errors)
    ci_local_jobs = load_ci_local_jobs(errors)
    safety_env_vars, launcher_modes = load_safety_check_contract(errors)
    rh850_interrupt_kinds = load_rh850_interrupt_kinds(errors)
    multilib_profiles = load_multilib_profiles(errors)
    tc4d9_o2_speedups = load_tc4d9_o2_speedups(errors)
    with_cpu_in_source = load_toolchain_with_cpu_present(errors)
    rustauto_abi_in_source = load_cmake_rustauto_abi_present(errors)
    qemu_runner_flags, qemu_runner_env_vars = load_qemu_runner_contract(errors)
    (
        stack_analyzer_flags,
        stack_analyzer_config_keys,
        stack_analyzer_help_text,
    ) = load_stack_analyzer_contract(errors)
    (
        new_flags,
        new_templates,
        new_boards,
        new_debuggers,
    ) = load_cargo_rustauto_new_contract(errors)
    image_flags = load_rustauto_image_contract(errors)
    run_qkit_flags = load_python_script_cli_flags(RUN_QKIT_PY, errors)
    rlink_to_ld_flags = load_python_script_cli_flags(RLINK_TO_LD_PY, errors)

    check_rh850_abi_doc(errors, rh850_interrupt_kinds)
    check_safety_manual_doc(
        errors,
        safety_env_vars,
        launcher_modes,
        staged_targets,
        staged_nostd,
    )
    check_readme_doc(
        errors,
        all_crates,
        workspace_members,
        excluded_crates,
        target_jsons,
        mk_includes,
        staged_targets,
        rustauto_abi_in_source,
    )
    check_architecture_doc(
        errors,
        all_crates,
        workspace_members,
        excluded_crates,
        target_jsons,
        mk_includes,
        staged_targets,
        staged_nostd,
        staged_std,
    )
    check_cli_and_ide_docs(
        errors,
        shipped_clis,
        companion_crates,
        helper_scripts,
        with_cpu_in_source,
    )
    check_cli_parity(
        errors,
        qemu_runner_flags,
        qemu_runner_env_vars,
        stack_analyzer_flags,
        stack_analyzer_config_keys,
        stack_analyzer_help_text,
        new_flags,
        new_templates,
        new_boards,
        new_debuggers,
        image_flags,
        run_qkit_flags,
        rlink_to_ld_flags,
    )
    check_safety_check_cli_examples(errors)
    check_nostd_demo_safety_flags(errors, staged_nostd)
    check_roadmap_doc(errors)
    check_tricore_eabi_doc(errors)
    matrix_reqs = check_traceability_matrix_doc(errors, staged_targets, staged_nostd)
    check_qualification_report(errors, matrix_reqs, staged_targets, staged_nostd)
    check_tcl_plan(errors, staged_targets, staged_nostd)
    check_agents_doc(errors, workspace_members, ci_local_jobs)
    check_multilib_docs(errors, multilib_profiles)
    check_benchmark_speedups(errors, tc4d9_o2_speedups)
    check_ide_setup_and_vscode_templates(errors, new_templates, new_debuggers)

    if errors:
        print("Documentation consistency check FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print("Documentation consistency check passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
