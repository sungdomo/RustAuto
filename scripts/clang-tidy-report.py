#!/usr/bin/env python3
"""Run clang-tidy and export text, SARIF 2.1.0, compliance matrix, and deviation reports.

Zero external Python dependencies; designed for invocation from
`cmake/rustauto-clang-tidy.cmake` as well as standalone CI pipelines.
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import contextlib
import csv
import fnmatch
import io
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import stat
import subprocess
import sys
import tempfile

DIAG_RE = re.compile(
    r"^(?P<file>.+?):(?P<line>\d+):(?P<col>\d+):\s+"
    r"(?P<level>warning|error|note):\s+(?P<message>.+?)"
    r"(?:\s+\[(?P<check>[^\]]+)\])?$"
)

NOLINT_RE = re.compile(
    r"\b(?P<directive>NOLINTNEXTLINE|NOLINTBEGIN|NOLINTEND|NOLINT)\b"
    r"(?:\s*\((?P<checks>[^)]*)\))?"
    r"(?P<rest>.*)"
)

SERIAL_FALLBACK_FLAGS = frozenset({"fix", "fix-errors", "fix-notes", "export-fixes"})

LIST_CHECKS_FORWARD_FLAGS = frozenset({"checks", "config", "config-file", "load"})

INCLUDE_RE = re.compile(r'^\s*#\s*include\s*(?P<delim>["<])(?P<path>[^">]+)[">]')

CPP_SOURCE_EXTENSIONS = frozenset({".cc", ".cpp", ".cxx", ".c++", ".hh", ".hpp", ".hxx", ".h++", ".mm"})

PREPROCESSOR_STANDALONE_FLAGS = frozenset({"-nostdinc", "-nostdinc++", "-nobuiltininc"})

PREPROCESSOR_VALUE_FLAGS = frozenset(
    {"-I", "-iquote", "-isystem", "-idirafter", "-D", "-U", "-target", "-x", "--sysroot", "-isysroot"}
)

PREPROCESSOR_ALLOWED_LANGS = frozenset({"c", "c++", "c-header", "c++-header"})

PREPROCESSOR_ATTACHED_VALUE_PREFIXES = (
    "-idirafter",
    "-isystem",
    "-iquote",
    "-I",
    "-D",
    "-U",
    "-x",
)

PREPROCESSOR_ATTACHED_EQ_PREFIXES = (
    "-std=",
    "--target=",
    "--sysroot=",
)

SYSTEM_HEADER_PREFIXES = (
    "/usr/include",
    "/usr/local/include",
    "/usr/lib",
    "/lib",
    "/Library/Developer",
    "/System/Library",
)

MISRA_BOUNDARY_NOTICE = (
    "Upstream LLVM clang-tidy provides partial overlap with MISRA C:2012 only. "
    "Rules marked 'external_analyzer_required' (including Essential Type Model Rules 10.1-10.8, "
    "cross-translation-unit Rules 2.x/5.x/8.x, Preprocessor Rules 20.1-20.14, and MISRA Directives "
    "1.1/4.1/4.3/4.6/4.10) MUST be verified with an external qualified MISRA C:2012 analyzer."
)


def parse_diagnostics(output: str) -> list[dict[str, object]]:
    """Parse clang-tidy warning/error diagnostics into deduplicated records."""
    records: list[dict[str, object]] = []
    seen: set[tuple[str, int, int, str, str, str]] = set()
    for raw_line in output.splitlines():
        match = DIAG_RE.match(raw_line.strip())
        if not match:
            continue
        level = match.group("level")
        if level == "note":
            continue
        raw_check = match.group("check") or "clang-diagnostic"
        # Strip trailing ',-warnings-as-errors' suffix when WarningsAsErrors is active.
        rule_id = raw_check.split(",", 1)[0].strip() or "clang-diagnostic"
        file_path = match.group("file")
        line_no = int(match.group("line"))
        col_no = int(match.group("col"))
        norm_level = "error" if level == "error" else "warning"
        message = match.group("message")
        key = (file_path, line_no, col_no, norm_level, rule_id, message)
        if key in seen:
            continue
        seen.add(key)
        records.append(
            {
                "file": file_path,
                "line": line_no,
                "col": col_no,
                "level": norm_level,
                "message": message,
                "rule_id": rule_id,
            }
        )
    return records


def requires_serial_execution(extra_args: list[str]) -> bool:
    """Return True if any extra clang-tidy flag mutates files or exports fixes."""
    for arg in extra_args:
        if arg.startswith("--"):
            flag = arg[2:]
        elif arg.startswith("-"):
            flag = arg[1:]
        else:
            continue
        flag_name = flag.split("=", 1)[0]
        if flag_name in SERIAL_FALLBACK_FLAGS:
            return True
    return False


def resolve_worker_count(jobs: int) -> int:
    """Resolve CLI --jobs value (0 -> CPU count, 1 -> serial, >1 -> explicit)."""
    if jobs < 0:
        raise ValueError(f"invalid jobs value {jobs}: expected a non-negative integer")
    if jobs == 0:
        return os.cpu_count() or 1
    return jobs


def _parse_jobs(value: str) -> int:
    try:
        parsed = int(value)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(
            f"invalid --jobs value {value!r}: expected a non-negative integer (0 for auto, 1 for serial)"
        ) from exc
    if parsed < 0:
        raise argparse.ArgumentTypeError(
            f"invalid --jobs value {value!r}: expected a non-negative integer (0 for auto, 1 for serial)"
        )
    return parsed


def _join_chunks(chunks: list[str]) -> str:
    parts: list[str] = []
    for chunk in chunks:
        if not chunk:
            continue
        if parts and not parts[-1].endswith("\n"):
            parts.append("\n")
        parts.append(chunk)
    return "".join(parts)


def _build_command(args: argparse.Namespace, sources: list[str]) -> list[str]:
    cmd = [args.clang_tidy]
    if args.build_dir:
        cmd.extend(["-p", args.build_dir])
    if args.config_file:
        cmd.append(f"--config-file={args.config_file}")
    if getattr(args, "checks", None):
        cmd.append(f"--checks={args.checks}")
    if args.header_filter is not None:
        cmd.append(f"--header-filter={args.header_filter}")
    if args.warnings_as_errors is not None:
        cmd.append(f"--warnings-as-errors={args.warnings_as_errors}")
    cmd.extend(args.extra_arg)
    cmd.extend(sources)
    if args.compiler_arg:
        cmd.append("--")
        cmd.extend(args.compiler_arg)
    return cmd


def _extract_list_checks_extra_args(extra_args: list[str]) -> list[str]:
    """Extract configuration-affecting flags from extra_arg for --list-checks."""
    forwarded: list[str] = []
    i = 0
    while i < len(extra_args):
        arg = extra_args[i]
        if arg.startswith("--"):
            body = arg[2:]
        elif arg.startswith("-"):
            body = arg[1:]
        else:
            i += 1
            continue
        if "=" in body:
            flag_name = body.split("=", 1)[0]
            if flag_name in LIST_CHECKS_FORWARD_FLAGS:
                forwarded.append(arg)
            i += 1
        else:
            if body in LIST_CHECKS_FORWARD_FLAGS:
                forwarded.append(arg)
                if i + 1 < len(extra_args):
                    forwarded.append(extra_args[i + 1])
                    i += 2
                    continue
            i += 1
    return forwarded


def _has_explicit_config_override(args: argparse.Namespace) -> bool:
    if args.config_file:
        return True
    for arg in args.extra_arg:
        body = arg[2:] if arg.startswith("--") else (arg[1:] if arg.startswith("-") else "")
        flag_name = body.split("=", 1)[0]
        if flag_name in {"config", "config-file"}:
            return True
    return False


def _build_list_checks_command(
    args: argparse.Namespace,
    sample_source: str | None = None,
) -> list[str]:
    cmd = [args.clang_tidy]
    if args.build_dir:
        cmd.extend(["-p", args.build_dir])
    if args.config_file:
        cmd.append(f"--config-file={args.config_file}")
    if getattr(args, "checks", None):
        cmd.append(f"--checks={args.checks}")
    cmd.extend(_extract_list_checks_extra_args(args.extra_arg))
    cmd.append("--list-checks")
    if sample_source is not None:
        cmd.append(sample_source)
        if not args.build_dir:
            cmd.append("--")
            cmd.extend(args.compiler_arg)
    return cmd


def parse_list_checks_output(output: str) -> set[str]:
    """Parse `clang-tidy --list-checks` stdout into a set of enabled check names."""
    enabled: set[str] = set()
    in_section = False
    for raw_line in output.splitlines():
        stripped = raw_line.strip()
        if not stripped:
            continue
        if stripped.lower().startswith("enabled checks:"):
            in_section = True
            continue
        if in_section:
            enabled.add(stripped)
    return enabled


def query_enabled_checks(
    args: argparse.Namespace,
    sources: list[str],
) -> set[str]:
    """Query `clang-tidy --list-checks` once per unique active configuration.

    When multiple distinct configurations exist (e.g. sources in different directories
    without an explicit --config-file), returns the intersection of enabled checks so
    compliance reporting fails closed for any check not enabled across all sources.
    """
    extra_cfg = tuple(_extract_list_checks_extra_args(args.extra_arg))
    explicit_cfg = _has_explicit_config_override(args)
    checks_opt = getattr(args, "checks", None)

    unique_queries: list[tuple[tuple[object, ...], str | None]] = []
    seen_keys: set[tuple[object, ...]] = set()
    if explicit_cfg or not sources:
        key = (args.clang_tidy, args.build_dir, args.config_file, checks_opt, extra_cfg, None)
        seen_keys.add(key)
        unique_queries.append((key, None))
    else:
        for src in sources:
            src_dir = str(Path(src).resolve().parent)
            key = (args.clang_tidy, args.build_dir, args.config_file, checks_opt, extra_cfg, src_dir)
            if key not in seen_keys:
                seen_keys.add(key)
                unique_queries.append((key, src))

    enabled_intersection: set[str] | None = None
    for _key, sample_source in unique_queries:
        cmd = _build_list_checks_command(args, sample_source=sample_source)
        proc = _run_subprocess(cmd)
        combined = f"{proc.stdout}\n{proc.stderr}"
        if proc.returncode != 0:
            if "no checks enabled" in combined.lower():
                current_enabled: set[str] = set()
            else:
                detail = (proc.stderr or proc.stdout).strip()
                raise RuntimeError(
                    f"clang-tidy --list-checks failed (exit {proc.returncode}): {detail}"
                )
        else:
            if "enabled checks:" not in proc.stdout.lower():
                detail = (proc.stderr or proc.stdout).strip()
                raise RuntimeError(
                    f"unexpected output from clang-tidy --list-checks (missing 'Enabled checks:' header): {detail}"
                )
            current_enabled = parse_list_checks_output(proc.stdout)

        if enabled_intersection is None:
            enabled_intersection = current_enabled
        else:
            enabled_intersection &= current_enabled

    return enabled_intersection if enabled_intersection is not None else set()


def _run_subprocess(cmd: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, text=True, capture_output=True, check=False)


def discover_taxonomy_path(config_file: str | None = None) -> Path | None:
    """Locate rule-taxonomies.json alongside config_file, repo cmake/, or installed share/."""
    candidates: list[Path] = []
    if config_file:
        candidates.append(Path(config_file).resolve().parent / "rule-taxonomies.json")
    script_root = Path(__file__).resolve().parent.parent
    candidates.extend(
        [
            script_root / "cmake" / "clang-tidy" / "rule-taxonomies.json",
            script_root / "share" / "rustauto" / "clang-tidy" / "rule-taxonomies.json",
        ]
    )
    for cand in candidates:
        if cand.is_file():
            return cand
    return None


def discover_suppressions_path(config_file: str | None = None) -> Path | None:
    """Locate sibling <preset>.suppressions.json manifest for a .clang-tidy config file."""
    if not config_file:
        return None
    cfg_path = Path(config_file).resolve()
    cand = cfg_path.with_suffix(".suppressions.json")
    if cand.is_file():
        return cand
    return None


def _load_json_dict(path: Path, label: str) -> dict[str, object]:
    """Read and validate a JSON object file, raising descriptive errors on failure."""
    if not path.is_file():
        raise FileNotFoundError(f"{label} not found: {path}")
    try:
        raw_text = path.read_text(encoding="utf-8")
    except OSError as exc:
        raise ValueError(f"Failed to read {label} '{path}': {exc}") from exc
    try:
        data = json.loads(raw_text)
    except json.JSONDecodeError as exc:
        raise ValueError(f"Failed to parse {label} '{path}': {exc}") from exc
    if not isinstance(data, dict):
        raise ValueError(f"Invalid {label} '{path}': expected a JSON object")
    return data


def load_taxonomy_catalog(
    path: str | Path | None = None,
    config_file: str | None = None,
) -> dict[str, object]:
    """Load the versioned rule-taxonomy JSON catalog.

    Raises FileNotFoundError or ValueError when an explicit path is missing or invalid.
    Falls back to an empty schema only when path is omitted and auto-discovery finds nothing.
    """
    if path is not None:
        return _load_json_dict(Path(path), "taxonomy catalog")
    resolved = discover_taxonomy_path(config_file)
    if resolved is not None and resolved.is_file():
        return _load_json_dict(resolved, "taxonomy catalog")
    return {
        "schema_version": "1.0.0",
        "taxonomies": [],
        "checks": {},
        "family_fallbacks": {},
    }


def load_suppression_manifest(
    path: str | Path | None = None,
    config_file: str | None = None,
) -> dict[str, object]:
    """Load a preset suppression manifest JSON if present.

    Raises FileNotFoundError or ValueError when an explicit path is missing or invalid.
    Falls back to an empty schema only when path is omitted and auto-discovery finds nothing.
    """
    if path is not None:
        return _load_json_dict(Path(path), "suppression manifest")
    resolved = discover_suppressions_path(config_file)
    if resolved is not None and resolved.is_file():
        return _load_json_dict(resolved, "suppression manifest")
    return {
        "schema_version": "1.0.0",
        "preset": None,
        "preset_file": None,
        "suppressions": [],
    }


def resolve_check_mappings(
    check_id: str,
    catalog: dict[str, object],
) -> list[dict[str, object]]:
    """Map a clang-tidy check ID to standard taxonomy rules (exact or family fallback)."""
    checks_map = catalog.get("checks", {})
    if isinstance(checks_map, dict) and check_id in checks_map:
        raw = checks_map[check_id]
        if isinstance(raw, list):
            return [dict(item) for item in raw if isinstance(item, dict)]

    fallbacks = catalog.get("family_fallbacks", {})
    if isinstance(fallbacks, dict):
        for prefix, raw in fallbacks.items():
            if check_id.startswith(str(prefix)) and isinstance(raw, list):
                return [dict(item) for item in raw if isinstance(item, dict)]
    return []


def _extract_comments_with_lines(source_text: str) -> list[tuple[int, str]]:
    """Extract C/C++ line and block comments as (1-based start line, comment text) pairs.

    Ignores comment-like tokens inside string and character literals.
    """
    comments: list[tuple[int, str]] = []
    n = len(source_text)
    i = 0
    line = 1
    in_string = False
    in_char = False

    while i < n:
        ch = source_text[i]
        if in_string:
            if ch == "\\" and i + 1 < n:
                if source_text[i + 1] == "\n":
                    line += 1
                i += 2
                continue
            if ch == '"':
                in_string = False
            elif ch == "\n":
                line += 1
                in_string = False
            i += 1
            continue

        if in_char:
            if ch == "\\" and i + 1 < n:
                if source_text[i + 1] == "\n":
                    line += 1
                i += 2
                continue
            if ch == "'":
                in_char = False
            elif ch == "\n":
                line += 1
                in_char = False
            i += 1
            continue

        if ch == '"':
            in_string = True
            i += 1
            continue
        if ch == "'":
            in_char = True
            i += 1
            continue

        if ch == "/" and i + 1 < n and source_text[i + 1] == "/":
            start_line = line
            i += 2
            start_pos = i
            while i < n and source_text[i] != "\n":
                i += 1
            comments.append((start_line, source_text[start_pos:i]))
            continue

        if ch == "/" and i + 1 < n and source_text[i + 1] == "*":
            start_line = line
            i += 2
            start_pos = i
            while i < n:
                if source_text[i] == "*" and i + 1 < n and source_text[i + 1] == "/":
                    comments.append((start_line, source_text[start_pos:i]))
                    i += 2
                    break
                if source_text[i] == "\n":
                    line += 1
                i += 1
            else:
                comments.append((start_line, source_text[start_pos:n]))
            continue

        if ch == "\n":
            line += 1
        i += 1

    return comments


def _clean_rationale(raw_rest: str) -> str:
    """Normalize trailing rationale text after a NOLINT directive."""
    text = " ".join(raw_rest.strip().split())
    text = re.sub(r"^(?:--|-|:|;|//)+", "", text).strip()
    return text


def _parse_nolint_checks(raw_checks: str | None) -> list[str]:
    if not raw_checks or not raw_checks.strip():
        return ["*"]
    parsed = [part.strip() for part in raw_checks.split(",") if part.strip()]
    return parsed or ["*"]


def scan_nolint_text(source_text: str, file_label: str) -> list[dict[str, object]]:
    """Scan C/C++ source text for NOLINT, NOLINTNEXTLINE, and NOLINTBEGIN/NOLINTEND directives."""
    entries: list[dict[str, object]] = []
    open_begins: list[dict[str, object]] = []

    for start_line, comment_body in _extract_comments_with_lines(source_text):
        for offset, comment_line in enumerate(comment_body.splitlines() or [""]):
            line_no = start_line + offset
            match = NOLINT_RE.search(comment_line)
            if not match:
                continue
            directive = match.group("directive")
            checks = _parse_nolint_checks(match.group("checks"))
            if directive == "NOLINTEND":
                if open_begins:
                    matched_idx = len(open_begins) - 1
                    for idx in range(len(open_begins) - 1, -1, -1):
                        if open_begins[idx]["checks"] == checks or checks == ["*"]:
                            matched_idx = idx
                            break
                    open_entry = open_begins.pop(matched_idx)
                    open_entry["end_line"] = line_no
                continue

            rationale = _clean_rationale(match.group("rest") or "")
            has_rationale = bool(re.search(r"[A-Za-z0-9]", rationale))
            entry: dict[str, object] = {
                "file": file_label,
                "line": line_no,
                "end_line": None,
                "directive": directive,
                "checks": checks,
                "rationale": rationale,
                "has_rationale": has_rationale,
            }
            entries.append(entry)
            if directive == "NOLINTBEGIN":
                open_begins.append(entry)

    return entries


def _extract_include_dirs(
    flags: list[str],
    base_dir: Path | None = None,
) -> tuple[list[Path], list[Path]]:
    """Extract (project_include_dirs, system_include_dirs) from compiler flags."""
    project_dirs: list[Path] = []
    system_dirs: list[Path] = []

    def _resolve_dir(raw: str) -> Path:
        p = Path(raw)
        if not p.is_absolute() and base_dir is not None:
            p = base_dir / p
        return p.resolve()

    i = 0
    while i < len(flags):
        flag = flags[i]
        if flag in ("-I", "-iquote") and i + 1 < len(flags):
            project_dirs.append(_resolve_dir(flags[i + 1]))
            i += 2
            continue
        if flag.startswith("-I") and len(flag) > 2:
            project_dirs.append(_resolve_dir(flag[2:]))
            i += 1
            continue
        if flag.startswith("-iquote") and len(flag) > 7:
            project_dirs.append(_resolve_dir(flag[7:]))
            i += 1
            continue
        if flag in ("-isystem", "-idirafter") and i + 1 < len(flags):
            system_dirs.append(_resolve_dir(flags[i + 1]))
            i += 2
            continue
        if flag.startswith("-isystem") and len(flag) > 8:
            system_dirs.append(_resolve_dir(flag[8:]))
            i += 1
            continue
        i += 1
    return project_dirs, system_dirs


def _is_system_header(header_path: Path, system_dirs: list[Path]) -> bool:
    resolved = header_path.resolve()
    resolved_str = str(resolved)
    for prefix in SYSTEM_HEADER_PREFIXES:
        if resolved_str == prefix or resolved_str.startswith(prefix + "/"):
            return True
    for sys_dir in system_dirs:
        try:
            resolved.relative_to(sys_dir)
            return True
        except ValueError:
            continue
    return False


def _config_requests_system_headers(
    config_file: str | None = None,
    extra_args: list[str] | None = None,
) -> bool:
    """Return True if --system-headers is passed or SystemHeaders: true is set in config."""
    for arg in extra_args or []:
        if arg in ("--system-headers", "-system-headers", "--system-headers=true", "-system-headers=true"):
            return True
    if config_file:
        cfg_path = Path(config_file)
        if cfg_path.is_file():
            try:
                for line in cfg_path.read_text(encoding="utf-8", errors="replace").splitlines():
                    if re.match(r"^\s*SystemHeaders\s*:\s*true\b", line, re.IGNORECASE):
                        return True
            except OSError:
                pass
    return False


def _load_compile_commands_index(build_dir: str | None) -> dict[Path, tuple[Path, list[str]]]:
    """Load compile_commands.json mapped by resolved source path -> (directory, argv)."""
    if not build_dir:
        return {}
    db_path = Path(build_dir) / "compile_commands.json"
    if not db_path.is_file():
        return {}
    try:
        entries = json.loads(db_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return {}
    if not isinstance(entries, list):
        return {}

    index: dict[Path, tuple[Path, list[str]]] = {}
    for item in entries:
        if not isinstance(item, dict):
            continue
        raw_dir = item.get("directory")
        raw_file = item.get("file")
        if not isinstance(raw_dir, str) or not isinstance(raw_file, str):
            continue
        base_dir = Path(raw_dir)
        file_path = Path(raw_file)
        if not file_path.is_absolute():
            file_path = base_dir / file_path
        argv: list[str] = []
        if isinstance(item.get("arguments"), list):
            argv = [str(a) for a in item["arguments"]]
        elif isinstance(item.get("command"), str):
            try:
                argv = shlex.split(item["command"])
            except ValueError:
                argv = []
        if argv:
            index[file_path.resolve()] = (base_dir, argv)
    return index


def _parse_make_deps(dep_output: str, base_dir: Path) -> list[Path]:
    """Parse compiler -MM/-M Makefile dependency output into resolved file paths."""
    unwrapped = dep_output.replace("\\\r\n", " ").replace("\\\n", " ")
    colon_idx = unwrapped.find(":")
    if colon_idx == -1:
        return []
    rhs = unwrapped[colon_idx + 1 :]
    tokens: list[str] = []
    cur: list[str] = []
    i = 0
    while i < len(rhs):
        ch = rhs[i]
        if ch == "\\" and i + 1 < len(rhs) and rhs[i + 1] in (" ", "\t", "#", "$"):
            cur.append(rhs[i + 1])
            i += 2
            continue
        if ch.isspace():
            if cur:
                tokens.append("".join(cur))
                cur = []
            i += 1
            continue
        cur.append(ch)
        i += 1
    if cur:
        tokens.append("".join(cur))

    paths: list[Path] = []
    for tok in tokens:
        p = Path(tok)
        if not p.is_absolute():
            p = base_dir / p
        if p.is_file():
            paths.append(p.resolve())
    return paths


def _resolve_trusted_compiler(
    source_path: Path,
    *,
    compiler: str | None = None,
    clang_tidy: str | None = None,
) -> str | None:
    """Resolve a trusted clang/clang++ binary independently of compile_commands.json."""
    if compiler:
        return shutil.which(compiler)

    preferred = (
        ("clang++", "clang")
        if source_path.suffix.lower() in CPP_SOURCE_EXTENSIONS
        else ("clang",)
    )

    if clang_tidy:
        resolved_tidy = shutil.which(clang_tidy)
        if resolved_tidy:
            tidy_path = Path(resolved_tidy)
            version_suffix = (
                tidy_path.name[len("clang-tidy") :]
                if tidy_path.name.startswith("clang-tidy-")
                else ""
            )
            sibling_names: list[str] = []
            for base in preferred:
                if version_suffix:
                    sibling_names.append(f"{base}{version_suffix}")
                sibling_names.append(base)
            for name in sibling_names:
                cand = tidy_path.parent / name
                if cand.is_file() and os.access(cand, os.X_OK):
                    return str(cand)

    for name in preferred:
        found = shutil.which(name)
        if found:
            return found
    return None


def _is_safe_preprocessor_value(flag: str, val: str) -> bool:
    """Return True if a preprocessor flag value cannot be parsed as a flag or response file."""
    if not val or val.startswith("@") or val.startswith("-"):
        return False
    if flag == "-x" and val not in PREPROCESSOR_ALLOWED_LANGS:
        return False
    return True


def _filter_preprocessor_flags(flags: list[str]) -> list[str]:
    """Keep only allowlisted preprocessor flags; drop response files, plugins, wrappers, and non-flags."""
    safe_flags: list[str] = []
    i = 0
    while i < len(flags):
        tok = flags[i]
        if tok == "--":
            break
        if tok == "-isystem-after":
            i += 2
            continue
        if tok == "-I-":
            i += 1
            continue
        if not tok.startswith("-") or tok.startswith("@"):
            i += 1
            continue
        if tok in PREPROCESSOR_STANDALONE_FLAGS:
            safe_flags.append(tok)
            i += 1
            continue
        if tok in PREPROCESSOR_VALUE_FLAGS:
            if i + 1 < len(flags):
                val = flags[i + 1]
                if _is_safe_preprocessor_value(tok, val):
                    safe_flags.extend((tok, val))
                i += 2
            else:
                i += 1
            continue
        matched_attached = False
        for prefix in PREPROCESSOR_ATTACHED_VALUE_PREFIXES:
            if tok.startswith(prefix) and len(tok) > len(prefix):
                val = tok[len(prefix) :]
                if _is_safe_preprocessor_value(prefix, val):
                    safe_flags.extend((prefix, val))
                matched_attached = True
                break
        if matched_attached:
            i += 1
            continue
        for prefix in PREPROCESSOR_ATTACHED_EQ_PREFIXES:
            if tok.startswith(prefix) and len(tok) > len(prefix):
                val = tok[len(prefix) :]
                if _is_safe_preprocessor_value(prefix, val):
                    safe_flags.append(tok)
                break
        i += 1
    return safe_flags


def _discover_headers_via_compiler(
    source_path: Path,
    base_dir: Path,
    compile_argv: list[str],
    include_system_headers: bool,
    *,
    compiler: str | None = None,
    clang_tidy: str | None = None,
) -> list[Path]:
    """Run a trusted compiler with -E -MM/-M and allowlisted flags to discover included headers."""
    if not compile_argv or not base_dir.is_dir():
        return []
    trusted_compiler = _resolve_trusted_compiler(
        source_path,
        compiler=compiler,
        clang_tidy=clang_tidy,
    )
    if not trusted_compiler:
        return []
    safe_flags = _filter_preprocessor_flags(compile_argv[1:])
    resolved_src = source_path.resolve()
    cmd = [
        trusted_compiler,
        "-E",
        "-M" if include_system_headers else "-MM",
        *safe_flags,
        "--",
        str(resolved_src),
    ]
    try:
        proc = subprocess.run(
            cmd,
            cwd=str(base_dir),
            text=True,
            capture_output=True,
            check=False,
            timeout=15,
        )
    except (OSError, subprocess.SubprocessError):
        return []
    if proc.returncode != 0 or not proc.stdout:
        return []
    return [p for p in _parse_make_deps(proc.stdout, base_dir) if p != resolved_src]


def _discover_headers_via_includes(
    start_file: Path,
    project_dirs: list[Path],
    system_dirs: list[Path],
    include_system_headers: bool,
) -> list[Path]:
    """Recursively discover included headers by scanning #include directives."""
    discovered: list[Path] = []
    visited: set[Path] = {start_file.resolve()}
    queue: list[Path] = [start_file.resolve()]

    while queue:
        current = queue.pop(0)
        try:
            text = current.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        for line in text.splitlines():
            match = INCLUDE_RE.match(line)
            if not match:
                continue
            delim = match.group("delim")
            inc_rel = match.group("path").strip()
            if not inc_rel:
                continue

            search_dirs: list[Path] = []
            if delim == '"':
                search_dirs.append(current.parent)
            search_dirs.extend(project_dirs)
            if include_system_headers:
                search_dirs.extend(system_dirs)

            found: Path | None = None
            inc_path = Path(inc_rel)
            if inc_path.is_absolute():
                if inc_path.is_file():
                    found = inc_path.resolve()
            else:
                for sdir in search_dirs:
                    cand = sdir / inc_rel
                    if cand.is_file():
                        found = cand.resolve()
                        break

            if found is None or found in visited:
                continue
            if not include_system_headers and _is_system_header(found, system_dirs):
                continue
            visited.add(found)
            discovered.append(found)
            queue.append(found)

    return discovered


def discover_project_headers(
    sources: list[str | Path],
    *,
    build_dir: str | None = None,
    compiler_args: list[str] | None = None,
    header_filter: str | None = None,
    include_system_headers: bool = False,
    compiler: str | None = None,
    clang_tidy: str | None = None,
) -> list[str]:
    """Discover project headers referenced by sources via compiler deps or #include scanning."""
    compile_index = _load_compile_commands_index(build_dir)
    cli_project_dirs, cli_system_dirs = _extract_include_dirs(list(compiler_args or []))

    header_regex: re.Pattern[str] | None = None
    if header_filter:
        try:
            header_regex = re.compile(header_filter)
        except re.error as exc:
            raise ValueError(f"Invalid --header-filter regex {header_filter!r}: {exc}") from exc

    source_resolved: set[Path] = set()
    for raw_src in sources:
        p = Path(raw_src)
        if p.is_file():
            source_resolved.add(p.resolve())

    discovered_ordered: list[str] = []
    seen_headers: set[Path] = set()

    for raw_src in sources:
        src_path = Path(raw_src)
        if not src_path.is_file():
            continue
        resolved_src = src_path.resolve()
        proj_dirs = list(cli_project_dirs)
        sys_dirs = list(cli_system_dirs)
        candidates: list[Path] = []

        if resolved_src in compile_index:
            base_dir, argv = compile_index[resolved_src]
            db_proj_dirs, db_sys_dirs = _extract_include_dirs(argv[1:], base_dir=base_dir)
            proj_dirs.extend(db_proj_dirs)
            sys_dirs.extend(db_sys_dirs)
            candidates.extend(
                _discover_headers_via_compiler(
                    resolved_src,
                    base_dir,
                    argv,
                    include_system_headers=include_system_headers,
                    compiler=compiler,
                    clang_tidy=clang_tidy,
                )
            )

        candidates.extend(
            _discover_headers_via_includes(
                resolved_src,
                proj_dirs,
                sys_dirs,
                include_system_headers=include_system_headers,
            )
        )

        for hdr in candidates:
            if hdr in seen_headers or hdr in source_resolved:
                continue
            if not include_system_headers and _is_system_header(hdr, sys_dirs):
                continue
            hdr_str = str(hdr)
            if header_regex is not None and not header_regex.search(hdr_str):
                continue
            seen_headers.add(hdr)
            discovered_ordered.append(hdr_str)

    return discovered_ordered


def scan_nolint_sources(
    files: list[str | Path],
    *,
    build_dir: str | None = None,
    compiler_args: list[str] | None = None,
    header_filter: str | None = None,
    include_system_headers: bool = False,
    discover_headers: bool = True,
    compiler: str | None = None,
    clang_tidy: str | None = None,
) -> list[dict[str, object]]:
    """Scan existing source files and referenced project headers for inline NOLINT directives."""
    scan_list: list[str | Path] = list(files)
    if discover_headers:
        discovered_headers = discover_project_headers(
            scan_list,
            build_dir=build_dir,
            compiler_args=compiler_args,
            header_filter=header_filter,
            include_system_headers=include_system_headers,
            compiler=compiler,
            clang_tidy=clang_tidy,
        )
        scan_list.extend(discovered_headers)

    all_entries: list[dict[str, object]] = []
    seen_files: set[str] = set()
    for raw_file in scan_list:
        path = Path(str(raw_file))
        if not path.is_file():
            continue
        dedup_key = str(path.resolve())
        if dedup_key in seen_files:
            continue
        seen_files.add(dedup_key)
        file_str = str(raw_file)
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        all_entries.extend(scan_nolint_text(text, file_str))
    return all_entries


def _build_sarif_taxonomies(
    catalog: dict[str, object],
) -> tuple[list[dict[str, object]], list[dict[str, object]], dict[tuple[str, str], tuple[int, int, str]]]:
    """Build SARIF 2.1.0 taxonomies, supportedTaxonomies, and (taxonomy, rule_id) index map."""
    sarif_taxonomies: list[dict[str, object]] = []
    supported_taxonomies: list[dict[str, object]] = []
    taxon_index_map: dict[tuple[str, str], tuple[int, int, str]] = {}

    raw_taxonomies = catalog.get("taxonomies", [])
    if not isinstance(raw_taxonomies, list):
        return sarif_taxonomies, supported_taxonomies, taxon_index_map

    for tax_idx, tax in enumerate(raw_taxonomies):
        if not isinstance(tax, dict):
            continue
        tax_name = str(tax.get("name", f"taxonomy-{tax_idx}"))
        sarif_taxa: list[dict[str, object]] = []
        raw_taxa = tax.get("taxa", [])
        if isinstance(raw_taxa, list):
            for t_idx, taxon in enumerate(raw_taxa):
                if not isinstance(taxon, dict):
                    continue
                t_id = str(taxon.get("id", ""))
                t_name = str(taxon.get("name", t_id))
                category = str(taxon.get("category", "Required"))
                coverage = str(taxon.get("coverage", "enforced"))
                taxon_obj: dict[str, object] = {
                    "id": t_id,
                    "name": t_id,
                    "shortDescription": {"text": t_name},
                    "properties": {
                        "category": category,
                        "coverage": coverage,
                    },
                }
                if taxon.get("notes"):
                    taxon_obj["fullDescription"] = {"text": str(taxon["notes"])}
                sarif_taxa.append(taxon_obj)
                taxon_index_map[(tax_name, t_id)] = (tax_idx, t_idx, category)

        tax_component: dict[str, object] = {
            "name": tax_name,
            "fullName": str(tax.get("fullName", tax_name)),
            "version": str(tax.get("version", "1.0")),
            "organization": str(tax.get("organization", "RustAuto")),
            "informationUri": str(tax.get("informationUri", "https://clang.llvm.org/extra/clang-tidy/")),
            "taxa": sarif_taxa,
        }
        sarif_taxonomies.append(tax_component)
        supported_taxonomies.append({"name": tax_name, "index": tax_idx})

    return sarif_taxonomies, supported_taxonomies, taxon_index_map


def build_sarif(
    records: list[dict[str, object]],
    tool_version: str = "22.1.8",
    taxonomy_catalog: dict[str, object] | None = None,
    nolint_entries: list[dict[str, object]] | None = None,
) -> dict[str, object]:
    """Build a SARIF 2.1.0 document enriched with taxonomies, relationships, and suppressions."""
    catalog = taxonomy_catalog if taxonomy_catalog is not None else load_taxonomy_catalog()
    sarif_taxonomies, supported_taxonomies, taxon_index_map = _build_sarif_taxonomies(catalog)

    nolint_list = list(nolint_entries) if nolint_entries else []

    rule_id_set: set[str] = {str(r["rule_id"]) for r in records}
    for entry in nolint_list:
        checks = entry.get("checks", ["*"])
        if isinstance(checks, list) and checks:
            primary_check = str(checks[0])
            rule_id_set.add("nolint-all" if primary_check == "*" else primary_check)
    rule_ids = sorted(rule_id_set)

    rules: list[dict[str, object]] = []
    for rid in rule_ids:
        rule_obj: dict[str, object] = {
            "id": rid,
            "name": rid,
            "shortDescription": {"text": f"clang-tidy check {rid}"},
        }
        relationships: list[dict[str, object]] = []
        for mapping in resolve_check_mappings(rid, catalog):
            tax_name = str(mapping.get("taxonomy", ""))
            std_rule_id = str(mapping.get("rule_id", ""))
            key = (tax_name, std_rule_id)
            if key not in taxon_index_map:
                continue
            tax_idx, t_idx, _category = taxon_index_map[key]
            kinds = mapping.get("kinds", ["relevant"])
            relationships.append(
                {
                    "target": {
                        "id": std_rule_id,
                        "index": t_idx,
                        "toolComponent": {
                            "name": tax_name,
                            "index": tax_idx,
                        },
                    },
                    "kinds": [str(k) for k in kinds] if isinstance(kinds, list) else ["relevant"],
                }
            )
        if relationships:
            rule_obj["relationships"] = relationships
        rules.append(rule_obj)

    results: list[dict[str, object]] = []
    for r in records:
        results.append(
            {
                "ruleId": str(r["rule_id"]),
                "level": str(r["level"]),
                "message": {"text": str(r["message"])},
                "locations": [
                    {
                        "physicalLocation": {
                            "artifactLocation": {"uri": str(r["file"])},
                            "region": {
                                "startLine": int(r["line"]),
                                "startColumn": int(r["col"]),
                            },
                        }
                    }
                ],
            }
        )

    for entry in nolint_list:
        checks = entry.get("checks", ["*"])
        check_list = [str(c) for c in checks] if isinstance(checks, list) and checks else ["*"]
        primary_rule = "nolint-all" if check_list[0] == "*" else check_list[0]
        directive = str(entry.get("directive", "NOLINT"))
        rationale = str(entry.get("rationale", ""))
        has_rationale = bool(entry.get("has_rationale", False))
        region: dict[str, object] = {"startLine": int(entry["line"])}
        if entry.get("end_line") is not None:
            region["endLine"] = int(entry["end_line"])
        results.append(
            {
                "ruleId": primary_rule,
                "level": "note",
                "kind": "informational",
                "message": {
                    "text": f"Inline {directive} suppression for {', '.join(check_list)}",
                },
                "locations": [
                    {
                        "physicalLocation": {
                            "artifactLocation": {"uri": str(entry["file"])},
                            "region": region,
                        }
                    }
                ],
                "suppressions": [
                    {
                        "kind": "inSource",
                        "status": "accepted" if has_rationale else "underReview",
                        "justification": rationale if has_rationale else "Missing rationale comment",
                    }
                ],
            }
        )

    driver: dict[str, object] = {
        "name": "clang-tidy",
        "version": tool_version,
        "informationUri": "https://clang.llvm.org/extra/clang-tidy/",
        "rules": rules,
    }
    if supported_taxonomies:
        driver["supportedTaxonomies"] = supported_taxonomies

    run_obj: dict[str, object] = {
        "tool": {"driver": driver},
        "results": results,
    }
    if sarif_taxonomies:
        run_obj["taxonomies"] = sarif_taxonomies

    return {
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [run_obj],
    }


def _check_matches_pattern(check_id: str, pattern: str) -> bool:
    if pattern == check_id:
        return True
    return fnmatch.fnmatchcase(check_id, pattern)


def _has_parse_or_tool_error(records: list[dict[str, object]]) -> bool:
    """Return True if parsed diagnostics include a clang compiler/parse error."""
    for rec in records:
        if str(rec.get("level", "")) == "error" and str(rec.get("rule_id", "")).startswith("clang-diagnostic"):
            return True
    return False


def build_compliance_matrix(
    records: list[dict[str, object]],
    taxonomy_catalog: dict[str, object],
    suppression_manifest: dict[str, object] | None = None,
    nolint_entries: list[dict[str, object]] | None = None,
    config_file: str | None = None,
    sources: list[str] | None = None,
    enabled_checks: set[str] | frozenset[str] | None = None,
    analysis_error: bool = False,
) -> dict[str, object]:
    """Build a per-rule ISO 26262-6 compliance matrix across all cataloged standards."""
    manifest = suppression_manifest or {}
    preset_suppressions = manifest.get("suppressions", [])
    if not isinstance(preset_suppressions, list):
        preset_suppressions = []
    nolint_list = list(nolint_entries) if nolint_entries else []
    active_checks = set(enabled_checks) if enabled_checks is not None else set()
    effective_analysis_error = bool(analysis_error or _has_parse_or_tool_error(records))

    diag_counts_by_check: dict[str, int] = {}
    for rec in records:
        rid = str(rec["rule_id"])
        diag_counts_by_check[rid] = diag_counts_by_check.get(rid, 0) + 1

    preset_patterns = [
        str(item["check_id"])
        for item in preset_suppressions
        if isinstance(item, dict) and item.get("check_id")
    ]

    rule_rows: list[dict[str, object]] = []
    standards_summary: dict[str, dict[str, int]] = {}
    overall_summary = {
        "total_rules": 0,
        "pass": 0,
        "partially_checked": 0,
        "fail": 0,
        "suppressed": 0,
        "not_checked": 0,
        "analysis_error": 0,
        "external_analyzer_required": 0,
    }

    raw_taxonomies = taxonomy_catalog.get("taxonomies", [])
    if isinstance(raw_taxonomies, list):
        for tax in raw_taxonomies:
            if not isinstance(tax, dict):
                continue
            std_name = str(tax.get("name", ""))
            std_counts = {
                "total_rules": 0,
                "pass": 0,
                "partially_checked": 0,
                "fail": 0,
                "suppressed": 0,
                "not_checked": 0,
                "analysis_error": 0,
                "external_analyzer_required": 0,
            }
            raw_taxa = tax.get("taxa", [])
            if isinstance(raw_taxa, list):
                for taxon in raw_taxa:
                    if not isinstance(taxon, dict):
                        continue
                    rule_id = str(taxon.get("id", ""))
                    title = str(taxon.get("name", rule_id))
                    category = str(taxon.get("category", "Required"))
                    coverage = str(taxon.get("coverage", "enforced"))
                    mapped_checks = [
                        str(c) for c in taxon.get("clang_tidy_checks", []) if isinstance(c, str)
                    ]
                    notes = str(taxon.get("notes", ""))

                    if coverage == "external_analyzer_required" or not mapped_checks:
                        status = "external_analyzer_required"
                        enabled_mapped: list[str] = []
                        diag_count = 0
                        supp_count = 0
                    else:
                        enabled_mapped = [c for c in mapped_checks if c in active_checks]
                        diag_count = sum(diag_counts_by_check.get(c, 0) for c in mapped_checks)
                        preset_hits = sum(
                            1
                            for pat in preset_patterns
                            if any(_check_matches_pattern(c, pat) for c in mapped_checks)
                        )
                        inline_hits = 0
                        for entry in nolint_list:
                            entry_checks = entry.get("checks", [])
                            if isinstance(entry_checks, list) and any(
                                any(_check_matches_pattern(c, str(ec)) for c in mapped_checks)
                                for ec in entry_checks
                            ):
                                inline_hits += 1
                        supp_count = preset_hits + (inline_hits if enabled_mapped else 0)
                        if diag_count > 0:
                            status = "fail"
                        elif effective_analysis_error:
                            status = "analysis_error"
                        elif preset_hits > 0:
                            status = "suppressed"
                        elif not enabled_mapped:
                            status = "not_checked"
                        elif inline_hits > 0:
                            status = "suppressed"
                        elif len(enabled_mapped) < len(mapped_checks):
                            status = "partially_checked"
                        else:
                            status = "pass"

                    row: dict[str, object] = {
                        "standard": std_name,
                        "rule_id": rule_id,
                        "title": title,
                        "category": category,
                        "coverage": coverage,
                        "status": status,
                        "mapped_checks": mapped_checks,
                        "enabled_checks": enabled_mapped,
                        "diagnostic_count": diag_count,
                        "suppression_count": supp_count,
                        "notes": notes,
                    }
                    rule_rows.append(row)
                    std_counts["total_rules"] += 1
                    std_counts[status] += 1
                    overall_summary["total_rules"] += 1
                    overall_summary[status] += 1

            standards_summary[std_name] = std_counts

    return {
        "schema_version": "1.0.0",
        "tool": "clang-tidy",
        "config_file": config_file,
        "preset": manifest.get("preset"),
        "sources": list(sources) if sources else [],
        "analysis_error": effective_analysis_error,
        "enabled_checks_count": len(active_checks),
        "misra_c_2012_boundary_notice": MISRA_BOUNDARY_NOTICE,
        "summary": overall_summary,
        "standards": standards_summary,
        "rules": rule_rows,
    }


def format_compliance_matrix_markdown(matrix: dict[str, object]) -> str:
    """Render a compliance matrix dictionary as a human-readable Markdown report."""
    lines: list[str] = [
        "# RustAuto ISO 26262-6 Static Analysis Compliance Matrix",
        "",
        f"- **Preset**: `{matrix.get('preset') or 'custom'}`",
        f"- **Config File**: `{matrix.get('config_file') or 'default'}`",
        f"- **Boundary Notice**: {matrix.get('misra_c_2012_boundary_notice', MISRA_BOUNDARY_NOTICE)}",
        "",
        "## Standard Summary",
        "",
        "| Standard | Total Rules | Pass | Partially Checked | Fail | Suppressed | Not Checked | Analysis Error | External Analyzer Required |",
        "| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    standards = matrix.get("standards", {})
    if isinstance(standards, dict):
        for std_name, counts in standards.items():
            if not isinstance(counts, dict):
                continue
            lines.append(
                f"| `{std_name}` | {counts.get('total_rules', 0)} | {counts.get('pass', 0)} | "
                f"{counts.get('partially_checked', 0)} | {counts.get('fail', 0)} | "
                f"{counts.get('suppressed', 0)} | {counts.get('not_checked', 0)} | "
                f"{counts.get('analysis_error', 0)} | {counts.get('external_analyzer_required', 0)} |"
            )

    summary = matrix.get("summary", {})
    if isinstance(summary, dict):
        lines.append(
            f"| **Total** | **{summary.get('total_rules', 0)}** | **{summary.get('pass', 0)}** | "
            f"**{summary.get('partially_checked', 0)}** | **{summary.get('fail', 0)}** | "
            f"**{summary.get('suppressed', 0)}** | **{summary.get('not_checked', 0)}** | "
            f"**{summary.get('analysis_error', 0)}** | **{summary.get('external_analyzer_required', 0)}** |"
        )

    lines.extend(
        [
            "",
            "## Per-Rule Compliance Matrix",
            "",
            "| Standard | Rule ID | Category | Coverage | Status | Diagnostics | Suppressions | Mapped `clang-tidy` Checks |",
            "| :--- | :--- | :--- | :--- | :--- | ---: | ---: | :--- |",
        ]
    )
    rules = matrix.get("rules", [])
    if isinstance(rules, list):
        for row in rules:
            if not isinstance(row, dict):
                continue
            checks = ", ".join(f"`{c}`" for c in row.get("mapped_checks", [])) or "*(external analyzer required)*"
            lines.append(
                f"| `{row['standard']}` | `{row['rule_id']}` | {row['category']} | {row['coverage']} | "
                f"`{row['status']}` | {row['diagnostic_count']} | {row['suppression_count']} | {checks} |"
            )
    lines.append("")
    return "\n".join(lines)


_CSV_FORMULA_TRIGGERS = ("=", "+", "-", "@", "\t", "\r")


def _csv_neutralize(value: object) -> object:
    """Prefix spreadsheet formula trigger cells with a single quote (CWE-1236)."""
    if not isinstance(value, str) or not value:
        return value
    stripped = value.lstrip()
    if value[0] in _CSV_FORMULA_TRIGGERS or (stripped and stripped[0] in _CSV_FORMULA_TRIGGERS):
        return "'" + value
    return value


def format_compliance_matrix_csv(matrix: dict[str, object]) -> str:
    """Render a compliance matrix dictionary as CSV."""
    buf = io.StringIO()
    writer = csv.writer(buf, lineterminator="\n")
    writer.writerow(
        [
            "standard",
            "rule_id",
            "title",
            "category",
            "coverage",
            "status",
            "diagnostic_count",
            "suppression_count",
            "mapped_checks",
            "enabled_checks",
            "notes",
        ]
    )
    rules = matrix.get("rules", [])
    if isinstance(rules, list):
        for row in rules:
            if not isinstance(row, dict):
                continue
            writer.writerow(
                [
                    _csv_neutralize(row["standard"]),
                    _csv_neutralize(row["rule_id"]),
                    _csv_neutralize(row["title"]),
                    _csv_neutralize(row["category"]),
                    _csv_neutralize(row["coverage"]),
                    _csv_neutralize(row["status"]),
                    row["diagnostic_count"],
                    row["suppression_count"],
                    _csv_neutralize(";".join(str(c) for c in row.get("mapped_checks", []))),
                    _csv_neutralize(";".join(str(c) for c in row.get("enabled_checks", []))),
                    _csv_neutralize(row["notes"]),
                ]
            )
    return buf.getvalue()


def build_deviation_register(
    suppression_manifest: dict[str, object],
    nolint_entries: list[dict[str, object]],
    taxonomy_catalog: dict[str, object],
    config_file: str | None = None,
    strict_mode: bool = False,
) -> dict[str, object]:
    """Build a combined ISO 26262-6 deviation register covering preset and inline suppressions."""
    preset_entries: list[dict[str, object]] = []
    raw_preset = suppression_manifest.get("suppressions", [])
    if isinstance(raw_preset, list):
        for item in raw_preset:
            if not isinstance(item, dict):
                continue
            preset_entries.append(
                {
                    "source": "preset",
                    "check_id": str(item.get("check_id", "")),
                    "scope": str(item.get("scope", "global_preset")),
                    "targets": list(item.get("targets", [])),
                    "iso26262_reference": str(item.get("iso26262_reference", "")),
                    "rationale": str(item.get("rationale", "")),
                    "mapped_rules": list(item.get("mapped_rules", [])),
                }
            )

    inline_entries: list[dict[str, object]] = []
    missing_rationale: list[dict[str, object]] = []
    for entry in nolint_entries:
        checks = entry.get("checks", ["*"])
        check_list = [str(c) for c in checks] if isinstance(checks, list) else ["*"]
        mapped_rules: list[dict[str, str]] = []
        seen_mapped: set[tuple[str, str]] = set()
        for chk in check_list:
            if chk == "*":
                continue
            for m in resolve_check_mappings(chk, taxonomy_catalog):
                key = (str(m.get("taxonomy", "")), str(m.get("rule_id", "")))
                if key not in seen_mapped:
                    seen_mapped.add(key)
                    mapped_rules.append({"standard": key[0], "rule_id": key[1]})

        record: dict[str, object] = {
            "source": "inline",
            "file": str(entry["file"]),
            "line": int(entry["line"]),
            "end_line": entry.get("end_line"),
            "directive": str(entry["directive"]),
            "checks": check_list,
            "rationale": str(entry.get("rationale", "")),
            "has_rationale": bool(entry.get("has_rationale", False)),
            "mapped_rules": mapped_rules,
        }
        inline_entries.append(record)
        if not record["has_rationale"]:
            missing_rationale.append(record)

    return {
        "schema_version": "1.0.0",
        "config_file": config_file,
        "preset": suppression_manifest.get("preset"),
        "strict_mode": strict_mode,
        "summary": {
            "total_deviations": len(preset_entries) + len(inline_entries),
            "preset_suppressions": len(preset_entries),
            "inline_nolint": len(inline_entries),
            "missing_rationale_count": len(missing_rationale),
        },
        "preset_suppressions": preset_entries,
        "inline_suppressions": inline_entries,
        "missing_rationale": missing_rationale,
    }


def _write_fake_clang_tidy(path: Path) -> None:
    script = """#!/usr/bin/env python3
import os
import sys
import time

args = sys.argv[1:]
log_path = os.environ.get("FAKE_TIDY_LOG")
if log_path:
    with open(log_path, "a", encoding="utf-8") as fh:
        fh.write(" ".join(args) + "\\n")

if "--list-checks" in args:
    checks_env = os.environ.get(
        "FAKE_TIDY_CHECKS",
        "bugprone-narrowing-conversions,cert-err33-c,cert-err58-cpp",
    )
    checks = [c.strip() for c in checks_env.split(",") if c.strip()]
    if not checks:
        print("No checks enabled.", file=sys.stderr)
        sys.exit(1)
    print("Enabled checks:")
    for chk in checks:
        print(f"    {chk}")
    sys.exit(0)

sources = [a for a in args if a.endswith((".c", ".cpp"))]
delays = {"first.cpp": 0.12, "second.cpp": 0.05, "third.cpp": 0.0}
fail_mode = os.environ.get("FAKE_TIDY_FAIL") == "1"
exit_codes = {"first.cpp": 0, "second.cpp": 2, "third.cpp": 3}

rc = 0
for src in sources:
    name = os.path.basename(src)
    time.sleep(delays.get(name, 0.0))
    print(f"/src/shared.h:7:3: warning: shared header warning [bugprone-narrowing-conversions]")
    print(f"/src/{name}:10:1: warning: warning in {name} [cert-err58-cpp]")
    print(f"stderr from {name}", file=sys.stderr)
    if fail_mode and exit_codes.get(name, 0) != 0 and rc == 0:
        rc = exit_codes[name]

sys.exit(rc)
"""
    path.write_text(script, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def run_self_test() -> int:
    """Verify diagnostic parsing, SARIF 2.1.0 deduplication, and parallel worker pool offline."""
    sample = "\n".join(
        [
            "/src/dsp_c.c:12:5: error: use of uninitialized value [clang-analyzer-core.uninitialized.Assign,-warnings-as-errors]",
            "/src/dsp_c.c:12:5: note: value is uninitialized",
            "/src/shared.h:7:3: warning: shared header warning [bugprone-narrowing-conversions]",
            "/src/main.cpp:25:10: warning: narrowing conversion from 'int' to 'float' [bugprone-narrowing-conversions]",
            "/src/shared.h:7:3: warning: shared header warning [bugprone-narrowing-conversions]",
        ]
    )
    records = parse_diagnostics(sample)
    if len(records) != 3:
        print(f"ERROR: expected 3 deduplicated diagnostics, got {len(records)}", file=sys.stderr)
        return 1
    if records[0]["rule_id"] != "clang-analyzer-core.uninitialized.Assign":
        print(f"ERROR: unexpected rule_id {records[0]['rule_id']!r}", file=sys.stderr)
        return 1
    if records[0]["level"] != "error" or records[1]["level"] != "warning":
        print("ERROR: unexpected severity mapping", file=sys.stderr)
        return 1
    if [r["file"] for r in records] != ["/src/dsp_c.c", "/src/shared.h", "/src/main.cpp"]:
        print("ERROR: deduplication did not preserve first-seen order", file=sys.stderr)
        return 1

    sarif = build_sarif(records)
    if sarif["version"] != "2.1.0":
        print("ERROR: unexpected SARIF version", file=sys.stderr)
        return 1
    run = sarif["runs"][0]  # type: ignore[index]
    if len(run["results"]) != 3 or len(run["tool"]["driver"]["rules"]) != 2:
        print("ERROR: unexpected SARIF results/rules count", file=sys.stderr)
        return 1

    # Verify SARIF 2.1.0 taxonomies and per-rule relationships.
    taxonomies = run.get("taxonomies", [])
    tax_names = {t["name"] for t in taxonomies}
    expected_taxes = {"SEI-CERT-C", "SEI-CERT-CPP", "AUTOSAR-CPP14", "MISRA-C-2012"}
    if not expected_taxes.issubset(tax_names):
        print(f"ERROR: missing SARIF taxonomies: expected {expected_taxes}, got {tax_names}", file=sys.stderr)
        return 1
    rules_by_id = {r["id"]: r for r in run["tool"]["driver"]["rules"]}
    narrowing_rels = {
        (rel["target"]["toolComponent"]["name"], rel["target"]["id"])
        for rel in rules_by_id["bugprone-narrowing-conversions"].get("relationships", [])
    }
    if ("SEI-CERT-C", "INT31-C") not in narrowing_rels or ("AUTOSAR-CPP14", "A4-7-1") not in narrowing_rels:
        print(f"ERROR: unexpected relationships for bugprone-narrowing-conversions: {narrowing_rels}", file=sys.stderr)
        return 1
    uninit_rels = {
        (rel["target"]["toolComponent"]["name"], rel["target"]["id"])
        for rel in rules_by_id["clang-analyzer-core.uninitialized.Assign"].get("relationships", [])
    }
    if ("SEI-CERT-C", "EXP33-C") not in uninit_rels or ("MISRA-C-2012", "Rule 9.1") not in uninit_rels:
        print(f"ERROR: unexpected relationships for uninitialized.Assign: {uninit_rels}", file=sys.stderr)
        return 1

    # Verify inline NOLINT / NOLINTNEXTLINE / NOLINTBEGIN / NOLINTEND parsing.
    nolint_sample = "\n".join(
        [
            'const char *ignored = "NOLINT(bugprone-narrowing-conversions)";',
            "int a = 0; // NOLINT(bugprone-narrowing-conversions) -- hardware register truncation",
            "// NOLINTNEXTLINE(cert-err58-cpp): bare-metal startup init",
            "int b = 0;",
            "/* NOLINT(hicpp-no-assembler) */",
            "// NOLINTBEGIN(cppcoreguidelines-pro-bounds-pointer-arithmetic) -- DMA ring buffer",
            "int *p = &a;",
            "// NOLINTEND(cppcoreguidelines-pro-bounds-pointer-arithmetic)",
        ]
    )
    nolint_entries = scan_nolint_text(nolint_sample, "/src/sample.cpp")
    if len(nolint_entries) != 4:
        print(f"ERROR: expected 4 NOLINT entries (ignoring string literal and NOLINTEND), got {len(nolint_entries)}", file=sys.stderr)
        return 1
    if not nolint_entries[0]["has_rationale"] or nolint_entries[0]["rationale"] != "hardware register truncation":
        print(f"ERROR: unexpected rationale for NOLINT entry 0: {nolint_entries[0]}", file=sys.stderr)
        return 1
    if nolint_entries[1]["directive"] != "NOLINTNEXTLINE" or not nolint_entries[1]["has_rationale"]:
        print(f"ERROR: unexpected NOLINTNEXTLINE entry: {nolint_entries[1]}", file=sys.stderr)
        return 1
    if nolint_entries[2]["has_rationale"]:
        print(f"ERROR: expected missing rationale on block-comment NOLINT: {nolint_entries[2]}", file=sys.stderr)
        return 1
    if nolint_entries[3]["directive"] != "NOLINTBEGIN" or nolint_entries[3]["end_line"] != 8:
        print(f"ERROR: expected NOLINTBEGIN paired with NOLINTEND on line 8: {nolint_entries[3]}", file=sys.stderr)
        return 1

    sarif_with_supp = build_sarif(records, nolint_entries=nolint_entries)
    supp_results = [r for r in sarif_with_supp["runs"][0]["results"] if "suppressions" in r]
    if len(supp_results) != 4:
        print(f"ERROR: expected 4 SARIF results with suppressions, got {len(supp_results)}", file=sys.stderr)
        return 1
    statuses = [r["suppressions"][0]["status"] for r in supp_results]
    if statuses != ["accepted", "accepted", "underReview", "accepted"]:
        print(f"ERROR: unexpected SARIF suppression statuses: {statuses}", file=sys.stderr)
        return 1

    # Verify preset suppression manifest parity when curated presets are present.
    catalog = load_taxonomy_catalog()
    tax_path = discover_taxonomy_path()
    if tax_path is not None:
        preset_dir = tax_path.parent
        for preset_stem, expected_count in (("c11-automotive", 10), ("cpp17-automotive", 25)):
            cfg_file = preset_dir / f"{preset_stem}.clang-tidy"
            supp_file = preset_dir / f"{preset_stem}.suppressions.json"
            if cfg_file.is_file():
                if not supp_file.is_file():
                    print(f"ERROR: missing preset suppression manifest {supp_file}", file=sys.stderr)
                    return 1
                manifest = load_suppression_manifest(supp_file)
                supps = manifest.get("suppressions", [])
                if len(supps) != expected_count:
                    print(
                        f"ERROR: expected {expected_count} suppressions in {supp_file.name}, got {len(supps)}",
                        file=sys.stderr,
                    )
                    return 1
                cfg_disabled = {
                    line.strip().rstrip(",").lstrip("-")
                    for line in cfg_file.read_text(encoding="utf-8").splitlines()
                    if line.strip().startswith("-") and not line.strip().startswith("-*") and not line.strip().startswith("---")
                }
                manifest_checks = {s["check_id"] for s in supps}
                if cfg_disabled != manifest_checks:
                    print(
                        f"ERROR: preset suppression mismatch for {preset_stem}: "
                        f"only_in_cfg={cfg_disabled - manifest_checks}, only_in_manifest={manifest_checks - cfg_disabled}",
                        file=sys.stderr,
                    )
                    return 1

                # Verify compliance matrix & deviation register merging.
                matrix = build_compliance_matrix(records, catalog, manifest, nolint_entries, str(cfg_file), ["/src/sample.cpp"])
                misra_10_1 = [
                    r for r in matrix["rules"] if r["standard"] == "MISRA-C-2012" and r["rule_id"] == "Rule 10.1"
                ]
                if not misra_10_1 or misra_10_1[0]["status"] != "external_analyzer_required":
                    print(f"ERROR: MISRA Rule 10.1 must be external_analyzer_required: {misra_10_1}", file=sys.stderr)
                    return 1
                md_out = format_compliance_matrix_markdown(matrix)
                csv_out = format_compliance_matrix_csv(matrix)
                if "external_analyzer_required" not in md_out or "Rule 10.1" not in csv_out:
                    print("ERROR: compliance matrix markdown/csv missing expected MISRA boundary entries", file=sys.stderr)
                    return 1
                dev_reg = build_deviation_register(manifest, nolint_entries, catalog, str(cfg_file), strict_mode=True)
                if dev_reg["summary"]["preset_suppressions"] != expected_count or dev_reg["summary"]["missing_rationale_count"] != 1:
                    print(f"ERROR: unexpected deviation register summary: {dev_reg['summary']}", file=sys.stderr)
                    return 1

    # Verify CSV formula prefix neutralization (CWE-1236).
    csv_cases = [
        ("", ""),
        ("MISRA-C-2012", "MISRA-C-2012"),
        ("  normal", "  normal"),
        ("=1+1", "'=1+1"),
        ("+1+1", "'+1+1"),
        ("-1+1", "'-1+1"),
        ("@SUM(1,1)", "'@SUM(1,1)"),
        ("\t=1+1", "'\t=1+1"),
        ("\tfoo", "'\tfoo"),
        ("\r=1+1", "'\r=1+1"),
        ("\rfoo", "'\rfoo"),
        ("  =1+1", "'  =1+1"),
        (" +cmd", "' +cmd"),
        ("\n=1+1", "'\n=1+1"),
        ('=a,"b"', '\'=a,"b"'),
        (42, 42),
    ]
    for raw_val, expected_val in csv_cases:
        actual_val = _csv_neutralize(raw_val)
        if actual_val != expected_val:
            print(
                f"ERROR: _csv_neutralize({raw_val!r}) returned {actual_val!r}, expected {expected_val!r}",
                file=sys.stderr,
            )
            return 1

    formula_matrix: dict[str, object] = {
        "rules": [
            {
                "standard": "=STD",
                "rule_id": "-R1",
                "title": "=1+1",
                "category": "@Required",
                "coverage": "\tfull",
                "status": "\rpass",
                "diagnostic_count": 3,
                "suppression_count": 1,
                "mapped_checks": ["  =chk1"],
                "enabled_checks": ['=a,"b"'],
                "notes": "+1+1",
            }
        ]
    }
    formula_csv = format_compliance_matrix_csv(formula_matrix)
    if "\"'=a,\"\"b\"\"\"" not in formula_csv:
        print(f"ERROR: expected RFC 4180 quoted neutralized cell in CSV:\n{formula_csv}", file=sys.stderr)
        return 1
    parsed_formula_rows = list(csv.DictReader(io.StringIO(formula_csv)))
    if len(parsed_formula_rows) != 1:
        print(f"ERROR: expected 1 CSV row for formula matrix, got {len(parsed_formula_rows)}", file=sys.stderr)
        return 1
    frow = parsed_formula_rows[0]
    expected_row = {
        "standard": "'=STD",
        "rule_id": "'-R1",
        "title": "'=1+1",
        "category": "'@Required",
        "coverage": "'\tfull",
        "status": "'\rpass",
        "diagnostic_count": "3",
        "suppression_count": "1",
        "mapped_checks": "'  =chk1",
        "enabled_checks": '\'=a,"b"',
        "notes": "'+1+1",
    }
    if frow != expected_row:
        print(f"ERROR: formula CSV row mismatch: got {frow!r}, expected {expected_row!r}", file=sys.stderr)
        return 1

    # Verify serial fallback detection for fix/export flags.
    for flag in ("--fix", "-fix", "--fix-errors", "--fix-notes", "--export-fixes", "--export-fixes=/tmp/a.yaml"):
        if not requires_serial_execution([flag]):
            print(f"ERROR: expected requires_serial_execution([{flag!r}]) to be True", file=sys.stderr)
            return 1
    if requires_serial_execution(["--quiet", "--use-color"]):
        print("ERROR: unexpected serial fallback for non-mutating flags", file=sys.stderr)
        return 1

    # Verify invalid --jobs rejection.
    for bad_jobs in ("-1", "abc"):
        try:
            with contextlib.redirect_stderr(io.StringIO()):
                parse_args(["--jobs", bad_jobs, "a.cpp"])
        except SystemExit as exc:
            if exc.code == 0:
                print(f"ERROR: expected non-zero exit for --jobs {bad_jobs}", file=sys.stderr)
                return 1
        else:
            print(f"ERROR: expected --jobs {bad_jobs} to fail", file=sys.stderr)
            return 1

    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        out_sarif = tmp_path / "out.sarif"
        out_sarif.write_text(json.dumps(sarif, indent=2) + "\n", encoding="utf-8")
        reloaded = json.loads(out_sarif.read_text(encoding="utf-8"))
        if reloaded["runs"][0]["results"][2]["locations"][0]["physicalLocation"]["region"]["startLine"] != 25:
            print("ERROR: SARIF round-trip mismatch", file=sys.stderr)
            return 1

        fake_tidy = tmp_path / "fake-clang-tidy"
        _write_fake_clang_tidy(fake_tidy)
        sources = ["first.cpp", "second.cpp", "third.cpp"]

        # 1. Parallel execution: deterministic ordering + shared-header SARIF deduplication.
        log_par = tmp_path / "par.log"
        txt_par = tmp_path / "par.txt"
        sarif_par = tmp_path / "par.sarif"
        old_log = os.environ.get("FAKE_TIDY_LOG")
        old_fail = os.environ.get("FAKE_TIDY_FAIL")
        try:
            os.environ["FAKE_TIDY_LOG"] = str(log_par)
            os.environ.pop("FAKE_TIDY_FAIL", None)
            stdout_buf = io.StringIO()
            stderr_buf = io.StringIO()
            with contextlib.redirect_stdout(stdout_buf), contextlib.redirect_stderr(stderr_buf):
                rc = main(
                    [
                        "--clang-tidy",
                        str(fake_tidy),
                        "-j",
                        "3",
                        "--text",
                        str(txt_par),
                        "--sarif",
                        str(sarif_par),
                        *sources,
                    ]
                )
            if rc != 0:
                print(f"ERROR: expected rc=0 in parallel run, got {rc}", file=sys.stderr)
                return 1
            invocations = log_par.read_text(encoding="utf-8").splitlines()
            if len(invocations) != 3:
                print(f"ERROR: expected 3 parallel invocations, got {len(invocations)}", file=sys.stderr)
                return 1

            out_text = txt_par.read_text(encoding="utf-8")
            p1 = out_text.find("warning in first.cpp")
            p2 = out_text.find("warning in second.cpp")
            p3 = out_text.find("warning in third.cpp")
            if not (0 <= p1 < p2 < p3):
                print("ERROR: parallel text output not in deterministic input order", file=sys.stderr)
                return 1

            err_text = stderr_buf.getvalue()
            e1 = err_text.find("stderr from first.cpp")
            e2 = err_text.find("stderr from second.cpp")
            e3 = err_text.find("stderr from third.cpp")
            if not (0 <= e1 < e2 < e3):
                print("ERROR: parallel stderr output not in deterministic input order", file=sys.stderr)
                return 1

            par_sarif_doc = json.loads(sarif_par.read_text(encoding="utf-8"))
            par_results = par_sarif_doc["runs"][0]["results"]
            par_uris = [r["locations"][0]["physicalLocation"]["artifactLocation"]["uri"] for r in par_results]
            if par_uris != ["/src/shared.h", "/src/first.cpp", "/src/second.cpp", "/src/third.cpp"]:
                print(f"ERROR: unexpected deduplicated SARIF URIs: {par_uris}", file=sys.stderr)
                return 1

            # 2. Non-zero exit code propagation in input order (second.cpp=2 slower than third.cpp=3).
            os.environ["FAKE_TIDY_FAIL"] = "1"
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                rc_fail = main(["--clang-tidy", str(fake_tidy), "-j", "3", *sources])
            if rc_fail != 2:
                print(f"ERROR: expected first non-zero exit code 2 in input order, got {rc_fail}", file=sys.stderr)
                return 1

            # 3. Serial execution with -j 1 runs a single subprocess.
            os.environ.pop("FAKE_TIDY_FAIL", None)
            log_serial = tmp_path / "serial.log"
            os.environ["FAKE_TIDY_LOG"] = str(log_serial)
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                rc_ser = main(["--clang-tidy", str(fake_tidy), "-j", "1", *sources])
            if rc_ser != 0:
                print(f"ERROR: expected rc=0 in serial run, got {rc_ser}", file=sys.stderr)
                return 1
            serial_invocations = log_serial.read_text(encoding="utf-8").splitlines()
            if len(serial_invocations) != 1:
                print(f"ERROR: expected 1 invocation for -j 1, got {len(serial_invocations)}", file=sys.stderr)
                return 1

            # 4. Serial fallback when --fix or --export-fixes is passed via --extra-arg.
            for fix_flag in ("--fix", "--export-fixes=/tmp/fixes.yaml"):
                log_fix = tmp_path / f"fix-{abs(hash(fix_flag))}.log"
                os.environ["FAKE_TIDY_LOG"] = str(log_fix)
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                    rc_fix = main(
                        [
                            "--clang-tidy",
                            str(fake_tidy),
                            "-j",
                            "4",
                            f"--extra-arg={fix_flag}",
                            *sources,
                        ]
                    )
                if rc_fix != 0:
                    print(f"ERROR: expected rc=0 for {fix_flag} fallback, got {rc_fix}", file=sys.stderr)
                    return 1
                fix_invocations = log_fix.read_text(encoding="utf-8").splitlines()
                if len(fix_invocations) != 1:
                    print(
                        f"ERROR: expected 1 serial invocation for {fix_flag}, got {len(fix_invocations)}",
                        file=sys.stderr,
                    )
                    return 1

            # 5. Strict deviation enforcement: fail on missing rationale, pass when rationale present.
            bad_src = tmp_path / "missing_rationale.cpp"
            bad_src.write_text("int x = 0; // NOLINT(bugprone-narrowing-conversions)\n", encoding="utf-8")
            good_src = tmp_path / "with_rationale.cpp"
            good_src.write_text(
                "int x = 0; // NOLINT(bugprone-narrowing-conversions) -- verified safe cast\n",
                encoding="utf-8",
            )
            dev_json = tmp_path / "deviations.json"
            mat_json = tmp_path / "matrix.json"
            mat_md = tmp_path / "matrix.md"
            mat_csv = tmp_path / "matrix.csv"
            os.environ.pop("FAKE_TIDY_LOG", None)
            os.environ.pop("FAKE_TIDY_FAIL", None)

            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                rc_strict_fail = main(
                    [
                        "--clang-tidy",
                        str(fake_tidy),
                        "-j",
                        "1",
                        "--strict-deviations",
                        "--deviation-register",
                        str(dev_json),
                        "--compliance-matrix",
                        str(mat_json),
                        "--compliance-matrix-md",
                        str(mat_md),
                        "--compliance-matrix-csv",
                        str(mat_csv),
                        str(bad_src),
                    ]
                )
            if rc_strict_fail == 0:
                print("ERROR: expected non-zero exit code for --strict-deviations with missing rationale", file=sys.stderr)
                return 1
            if not (dev_json.is_file() and mat_json.is_file() and mat_md.is_file() and mat_csv.is_file()):
                print("ERROR: expected compliance/deviation artifacts to be written even on strict failure", file=sys.stderr)
                return 1

            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                rc_strict_ok = main(
                    [
                        "--clang-tidy",
                        str(fake_tidy),
                        "-j",
                        "1",
                        "--strict-deviations",
                        str(good_src),
                    ]
                )
            if rc_strict_ok != 0:
                print(f"ERROR: expected rc=0 for --strict-deviations when rationale is present, got {rc_strict_ok}", file=sys.stderr)
                return 1
        finally:
            if old_log is None:
                os.environ.pop("FAKE_TIDY_LOG", None)
            else:
                os.environ["FAKE_TIDY_LOG"] = old_log
            if old_fail is None:
                os.environ.pop("FAKE_TIDY_FAIL", None)
            else:
                os.environ["FAKE_TIDY_FAIL"] = old_fail

    print("clang-tidy-report.py self-test PASSED.")
    return 0


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run clang-tidy and export plain-text and/or SARIF 2.1.0 reports.",
    )
    parser.add_argument("--self-test", action="store_true", help="Run built-in unit self-test and exit.")
    parser.add_argument("--clang-tidy", default="clang-tidy", help="Path to clang-tidy executable.")
    parser.add_argument(
        "--compiler",
        help="Path to trusted clang/clang++ executable used for header dependency discovery.",
    )
    parser.add_argument("-p", "--build-dir", dest="build_dir", help="Path to build directory with compile_commands.json.")
    parser.add_argument("--config-file", help="Path to .clang-tidy configuration file.")
    parser.add_argument("--checks", help="Check filter expression forwarded to clang-tidy --checks=...")
    parser.add_argument("--header-filter", help="Regex matching headers to report diagnostics from.")
    parser.add_argument("--warnings-as-errors", help="Value passed to clang-tidy --warnings-as-errors=...")
    parser.add_argument(
        "-j",
        "--jobs",
        type=_parse_jobs,
        default=0,
        help="Number of parallel clang-tidy workers (0 = auto CPU count, 1 = serial).",
    )
    parser.add_argument("--text", help="Write plain-text diagnostic report to this file.")
    parser.add_argument("--sarif", help="Write SARIF 2.1.0 JSON report to this file.")
    parser.add_argument(
        "--taxonomy",
        help="Path to rule-taxonomies.json catalog (auto-discovered by default).",
    )
    parser.add_argument(
        "--suppressions",
        help="Path to preset suppressions JSON manifest (auto-discovered from --config-file by default).",
    )
    parser.add_argument(
        "--compliance-matrix",
        help="Write ISO 26262-6 compliance matrix JSON report to this file.",
    )
    parser.add_argument(
        "--compliance-matrix-md",
        help="Write ISO 26262-6 compliance matrix Markdown report to this file.",
    )
    parser.add_argument(
        "--compliance-matrix-csv",
        help="Write ISO 26262-6 compliance matrix CSV report to this file.",
    )
    parser.add_argument(
        "--deviation-register",
        help="Write combined preset + inline NOLINT deviation register JSON to this file.",
    )
    parser.add_argument(
        "--strict-deviations",
        action="store_true",
        help="Fail with non-zero exit code if any inline NOLINT directive lacks a rationale comment.",
    )
    parser.add_argument(
        "--extra-arg",
        action="append",
        default=[],
        help="Additional argument forwarded directly to clang-tidy (may be repeated).",
    )
    parser.add_argument(
        "--compiler-arg",
        action="append",
        default=[],
        help="Additional compiler flag forwarded to clang-tidy after '--' (may be repeated).",
    )
    parser.add_argument("sources", nargs="*", help="C/C++ source files to analyze.")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.self_test:
        return run_self_test()

    if not args.sources:
        print("ERROR: no source files provided to clang-tidy-report.py.", file=sys.stderr)
        return 2

    needs_compliance = any(
        (
            args.sarif,
            args.compliance_matrix,
            args.compliance_matrix_md,
            args.compliance_matrix_csv,
            args.deviation_register,
            args.strict_deviations,
        )
    )
    needs_matrix = bool(args.compliance_matrix or args.compliance_matrix_md or args.compliance_matrix_csv)

    catalog: dict[str, object] | None = None
    suppression_manifest: dict[str, object] | None = None
    try:
        if args.taxonomy is not None or needs_compliance:
            catalog = load_taxonomy_catalog(args.taxonomy, args.config_file)
        if args.suppressions is not None or needs_compliance:
            suppression_manifest = load_suppression_manifest(args.suppressions, args.config_file)
    except (FileNotFoundError, ValueError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2

    effective_jobs = resolve_worker_count(args.jobs)
    use_parallel = (
        effective_jobs > 1
        and len(args.sources) > 1
        and not requires_serial_execution(args.extra_arg)
    )

    try:
        if use_parallel:
            cmds = [_build_command(args, [src]) for src in args.sources]
            max_workers = min(effective_jobs, len(cmds))
            with ThreadPoolExecutor(max_workers=max_workers) as executor:
                futures = [executor.submit(_run_subprocess, cmd) for cmd in cmds]
                results = [fut.result() for fut in futures]
        else:
            results = [_run_subprocess(_build_command(args, args.sources))]
    except OSError as exc:
        print(f"ERROR: failed to execute '{args.clang_tidy}': {exc}", file=sys.stderr)
        return 1

    merged_stdout = _join_chunks([proc.stdout for proc in results])
    merged_stderr = _join_chunks([proc.stderr for proc in results])

    if merged_stdout:
        sys.stdout.write(merged_stdout)
    if merged_stderr:
        sys.stderr.write(merged_stderr)

    combined = "\n".join(part for part in (merged_stdout, merged_stderr) if part)
    if combined and not combined.endswith("\n"):
        combined += "\n"

    if args.text:
        text_path = Path(args.text)
        text_path.parent.mkdir(parents=True, exist_ok=True)
        text_path.write_text(combined, encoding="utf-8")

    first_nonzero_rc = 0
    for proc in results:
        if proc.returncode != 0:
            first_nonzero_rc = proc.returncode
            break

    missing_rationale_entries: list[dict[str, object]] = []
    if needs_compliance and (first_nonzero_rc == 0 or args.sarif):
        assert catalog is not None and suppression_manifest is not None
        records = parse_diagnostics(combined)
        include_system_headers = _config_requests_system_headers(args.config_file, args.extra_arg)
        scan_files: list[str] = list(args.sources)
        for rec in records:
            rec_file = str(rec["file"])
            if rec_file not in scan_files:
                scan_files.append(rec_file)
        try:
            nolint_entries = scan_nolint_sources(
                scan_files,
                build_dir=args.build_dir,
                compiler_args=args.compiler_arg,
                header_filter=args.header_filter,
                include_system_headers=include_system_headers,
                compiler=args.compiler,
                clang_tidy=args.clang_tidy,
            )
        except ValueError as exc:
            print(f"ERROR: {exc}", file=sys.stderr)
            if first_nonzero_rc == 0:
                return 2
            nolint_entries = []
        missing_rationale_entries = [e for e in nolint_entries if not e.get("has_rationale")]

        if args.sarif:
            sarif_doc = build_sarif(
                records,
                taxonomy_catalog=catalog,
                nolint_entries=nolint_entries,
            )
            sarif_path = Path(args.sarif)
            sarif_path.parent.mkdir(parents=True, exist_ok=True)
            sarif_path.write_text(json.dumps(sarif_doc, indent=2) + "\n", encoding="utf-8")

    if first_nonzero_rc != 0:
        if needs_matrix or args.deviation_register:
            print(
                f"ERROR: clang-tidy exited with status {first_nonzero_rc}; "
                "refusing to write compliance matrix or deviation register artifacts.",
                file=sys.stderr,
            )
        return first_nonzero_rc

    if needs_compliance:
        assert catalog is not None and suppression_manifest is not None
        if needs_matrix:
            try:
                enabled_checks = query_enabled_checks(args, args.sources)
            except (OSError, RuntimeError) as exc:
                print(f"ERROR: {exc}", file=sys.stderr)
                return 1
            matrix = build_compliance_matrix(
                records,
                catalog,
                suppression_manifest=suppression_manifest,
                nolint_entries=nolint_entries,
                config_file=args.config_file,
                sources=args.sources,
                enabled_checks=enabled_checks,
            )
            if args.compliance_matrix:
                mat_path = Path(args.compliance_matrix)
                mat_path.parent.mkdir(parents=True, exist_ok=True)
                mat_path.write_text(json.dumps(matrix, indent=2) + "\n", encoding="utf-8")
            if args.compliance_matrix_md:
                md_path = Path(args.compliance_matrix_md)
                md_path.parent.mkdir(parents=True, exist_ok=True)
                md_path.write_text(format_compliance_matrix_markdown(matrix), encoding="utf-8")
            if args.compliance_matrix_csv:
                csv_path = Path(args.compliance_matrix_csv)
                csv_path.parent.mkdir(parents=True, exist_ok=True)
                csv_path.write_text(format_compliance_matrix_csv(matrix), encoding="utf-8")

        if args.deviation_register:
            dev_reg = build_deviation_register(
                suppression_manifest,
                nolint_entries,
                catalog,
                config_file=args.config_file,
                strict_mode=bool(args.strict_deviations),
            )
            dev_path = Path(args.deviation_register)
            dev_path.parent.mkdir(parents=True, exist_ok=True)
            dev_path.write_text(json.dumps(dev_reg, indent=2) + "\n", encoding="utf-8")

    if args.strict_deviations and missing_rationale_entries:
        for entry in missing_rationale_entries:
            checks = ", ".join(str(c) for c in entry.get("checks", ["*"]))
            print(
                f"ERROR: {entry['file']}:{entry['line']}: {entry['directive']}({checks}) "
                "lacks a rationale comment (--strict-deviations).",
                file=sys.stderr,
            )
        return 1

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
