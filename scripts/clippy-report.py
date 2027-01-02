#!/usr/bin/env python3
"""Run cargo clippy and export text, SARIF 2.1.0, compliance matrix, and deviation reports.

Zero external Python dependencies; shares taxonomy, SARIF 2.1.0, compliance matrix,
and deviation register schemas with `scripts/clang-tidy-report.py` via
`scripts/rustauto_tools/compliance.py`.
"""

from __future__ import annotations

import argparse
import contextlib
import importlib
import io
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
import tomllib

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

_compliance = importlib.import_module("rustauto_tools.compliance")

CLIPPY_BOUNDARY_NOTICE = (
    "Clippy and rustc provide automated static checks for a safety-critical Rust subset only. "
    "They do NOT provide full ISO 26262-6 or Ferrocene Language Specification (FLS) verification on their own. "
    "Rules marked 'external_analyzer_required' (including worst-case stack/CSA budgeting, WCET, "
    "and multi-core concurrency/memory-ordering proofs) MUST be verified with dedicated tools "
    "(such as rustauto-stack-analyzer --strict and target HIL), and rules marked 'manual_review_required' "
    "(including unsafe soundness, MMIO volatility, and inline assembly invariants) MUST be verified by formal review."
)

# Default-enabled rustc and Clippy lints (before explicit Cargo.toml / CLI overrides).
DEFAULT_RUSTC_LINTS = frozenset(
    {
        "unused_must_use",
        "dead_code",
        "unreachable_code",
        "non_snake_case",
        "non_camel_case_types",
        "non_upper_case_globals",
    }
)

DEFAULT_CLIPPY_LINTS = frozenset(
    {
        "clippy::too_many_arguments",
        "clippy::empty_loop",
    }
)

CLIPPY_GROUP_MEMBERS: dict[str, frozenset[str]] = {
    "clippy::all": DEFAULT_CLIPPY_LINTS,
    "clippy::complexity": frozenset({"clippy::too_many_arguments"}),
    "clippy::style": frozenset({"clippy::empty_loop"}),
    "clippy::pedantic": frozenset(
        {
            "clippy::cast_possible_truncation",
            "clippy::cast_sign_loss",
            "clippy::cast_possible_wrap",
            "clippy::cast_lossless",
            "clippy::float_cmp",
            "clippy::ptr_as_ptr",
            "clippy::transmute_ptr_to_ptr",
            "clippy::large_stack_arrays",
        }
    ),
    "clippy::restriction": frozenset(
        {
            "clippy::panic",
            "clippy::unwrap_used",
            "clippy::expect_used",
            "clippy::indexing_slicing",
            "clippy::unreachable",
            "clippy::unimplemented",
            "clippy::todo",
            "clippy::undocumented_unsafe_blocks",
            "clippy::multiple_unsafe_ops_per_block",
            "clippy::fn_to_numeric_cast_any",
            "clippy::mem_forget",
        }
    ),
    "clippy::nursery": frozenset({"clippy::cognitive_complexity"}),
}

SKIP_SOURCE_DIRS = frozenset({"target", ".git", "build", "upstream", "vendor", "__pycache__"})

ERROR_CODE_RE = re.compile(r"^E\d{4}$")


def discover_taxonomy_path(manifest_path: str | None = None) -> Path | None:
    """Locate Rust rule-taxonomies.json alongside Cargo.toml, repo qualification/clippy/, or installed share/."""
    candidates: list[Path] = []
    if manifest_path:
        candidates.append(Path(manifest_path).resolve().parent / "rule-taxonomies.json")
    script_root = Path(__file__).resolve().parent.parent
    candidates.extend(
        [
            script_root / "qualification" / "clippy" / "rule-taxonomies.json",
            script_root / "share" / "rustauto" / "clippy" / "rule-taxonomies.json",
        ]
    )
    for cand in candidates:
        if cand.is_file():
            return cand
    return None


def discover_suppressions_path(manifest_path: str | None = None) -> Path | None:
    """Locate nostd-automotive.suppressions.json alongside Cargo.toml, repo qualification/clippy/, or share/."""
    candidates: list[Path] = []
    if manifest_path:
        candidates.append(Path(manifest_path).resolve().parent / "nostd-automotive.suppressions.json")
    script_root = Path(__file__).resolve().parent.parent
    candidates.extend(
        [
            script_root / "qualification" / "clippy" / "nostd-automotive.suppressions.json",
            script_root / "share" / "rustauto" / "clippy" / "nostd-automotive.suppressions.json",
        ]
    )
    for cand in candidates:
        if cand.is_file():
            return cand
    return None


def load_taxonomy_catalog(
    path: str | Path | None = None,
    manifest_path: str | None = None,
) -> dict[str, object]:
    """Load the versioned Rust rule-taxonomy JSON catalog."""
    resolved = discover_taxonomy_path(manifest_path) if path is None else None
    return _compliance.load_taxonomy_catalog(
        path,
        fallback_paths=[resolved] if resolved is not None else [],
    )


def load_suppression_manifest(
    path: str | Path | None = None,
    manifest_path: str | None = None,
) -> dict[str, object]:
    """Load the preset suppression manifest JSON."""
    resolved = discover_suppressions_path(manifest_path) if path is None else None
    return _compliance.load_suppression_manifest(
        path,
        fallback_paths=[resolved] if resolved is not None else [],
    )


def resolve_check_mappings(
    check_id: str,
    catalog: dict[str, object],
) -> list[dict[str, object]]:
    """Map a Clippy or rustc lint ID to standard taxonomy rules."""
    return _compliance.resolve_check_mappings(check_id, catalog)


def _normalize_lint_name(raw_name: str, default_namespace: str | None = None) -> str:
    name = raw_name.strip().replace("-", "_")
    if "::" in name:
        return name
    if default_namespace:
        return f"{default_namespace}::{name}"
    return name


def parse_cargo_json_diagnostics(output: str) -> tuple[list[dict[str, object]], list[str]]:
    """Parse newline-delimited `cargo clippy --message-format=json` output.

    Returns (deduplicated_sorted_records, rendered_text_blocks).
    """
    records: list[dict[str, object]] = []
    rendered_blocks: list[str] = []
    seen: set[tuple[str, int, int, str, str, str]] = set()

    for raw_line in output.splitlines():
        stripped = raw_line.strip()
        if not stripped or not stripped.startswith("{"):
            continue
        try:
            payload = json.loads(stripped)
        except json.JSONDecodeError:
            continue
        if not isinstance(payload, dict) or payload.get("reason") != "compiler-message":
            continue
        msg = payload.get("message")
        if not isinstance(msg, dict):
            continue

        rendered = msg.get("rendered")
        if isinstance(rendered, str) and rendered.strip():
            rendered_blocks.append(rendered.rstrip("\n"))

        raw_level = str(msg.get("level", "")).lower()
        if raw_level in ("note", "help", "failure-note", ""):
            continue

        code_obj = msg.get("code")
        raw_code = ""
        if isinstance(code_obj, dict) and isinstance(code_obj.get("code"), str):
            raw_code = code_obj["code"].strip()

        spans = msg.get("spans")
        span_list = spans if isinstance(spans, list) else []
        primary_span: dict[str, object] | None = None
        for sp in span_list:
            if isinstance(sp, dict) and sp.get("is_primary"):
                primary_span = sp
                break
        if primary_span is None and span_list and isinstance(span_list[0], dict):
            primary_span = span_list[0]

        # Skip Cargo/rustc summary lines ("aborting due to N previous errors", "N warnings emitted").
        if not raw_code and primary_span is None:
            continue

        is_error = raw_level == "error" or raw_level.startswith("error:")
        norm_level = "error" if is_error else "warning"
        if raw_code:
            rule_id = raw_code
        else:
            rule_id = "rustc-error" if is_error else "rustc-warning"

        file_path = str(primary_span.get("file_name", "<unknown>")) if primary_span else "<unknown>"
        line_no = int(primary_span.get("line_start", 1)) if primary_span else 1
        col_no = int(primary_span.get("column_start", 1)) if primary_span else 1
        message_text = str(msg.get("message", "")).strip()

        key = (file_path, line_no, col_no, norm_level, rule_id, message_text)
        if key in seen:
            continue
        seen.add(key)
        records.append(
            {
                "file": file_path,
                "line": line_no,
                "col": col_no,
                "level": norm_level,
                "message": message_text,
                "rule_id": rule_id,
            }
        )

    records.sort(
        key=lambda r: (
            str(r["file"]),
            int(r["line"]),
            int(r["col"]),
            str(r["level"]),
            str(r["rule_id"]),
            str(r["message"]),
        )
    )
    return records, rendered_blocks


def _is_compiler_or_parse_error(records: list[dict[str, object]]) -> bool:
    """Return True if diagnostics contain a hard rustc compile/parse error (not a denied lint)."""
    return _compliance.has_parse_or_tool_error(
        records,
        error_rule_prefixes=("rustc-error",),
        error_rule_patterns=(ERROR_CODE_RE,),
    )


def _skip_rust_raw_string(text: str, start: int) -> tuple[int, int] | None:
    """If text[start:] starts a Rust raw string (r#\"...\"#), return (end_idx, newlines_crossed)."""
    n = len(text)
    i = start
    if i < n and text[i] in ("b", "c"):
        i += 1
    if i >= n or text[i] != "r":
        return None
    i += 1
    hashes = 0
    while i < n and text[i] == "#":
        hashes += 1
        i += 1
    if i >= n or text[i] != '"':
        return None
    i += 1
    newlines = 0
    closing = '"' + ("#" * hashes)
    close_pos = text.find(closing, i)
    if close_pos == -1:
        newlines += text[i:].count("\n")
        return n, newlines
    newlines += text[i:close_pos].count("\n")
    return close_pos + len(closing), newlines


def _skip_rust_char_literal(text: str, start: int) -> tuple[int, int] | None:
    """If text[start:] starts a Rust char/byte literal ('a', '\\n', b'x'), return (end_idx, newlines).

    Distinguishes char literals from Rust lifetimes ('a, 'static).
    """
    n = len(text)
    i = start
    if i < n and text[i] == "b":
        i += 1
    if i >= n or text[i] != "'":
        return None
    if i + 1 >= n:
        return None
    if text[i + 1] == "\\":
        j = i + 2
        while j < n and text[j] != "'" and text[j] != "\n":
            j += 1
        if j < n and text[j] == "'":
            return j + 1, 0
        return None
    if i + 2 < n and text[i + 2] == "'" and text[i + 1] != "\n":
        return i + 3, 0
    return None


def _clean_rationale(raw: str) -> str:
    text = " ".join(raw.strip().split())
    text = re.sub(r"^(?:--|-|:|;|//)+", "", text).strip()
    return text


def _split_top_level_csv(text: str) -> list[str]:
    """Split a Rust attribute argument list by top-level commas, respecting parens and strings."""
    parts: list[str] = []
    cur: list[str] = []
    depth = 0
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        raw_str = _skip_rust_raw_string(text, i)
        if raw_str is not None:
            end_idx, _ = raw_str
            cur.append(text[i:end_idx])
            i = end_idx
            continue
        if ch == '"':
            j = i + 1
            while j < n:
                if text[j] == "\\" and j + 1 < n:
                    j += 2
                    continue
                if text[j] == '"':
                    j += 1
                    break
                j += 1
            cur.append(text[i:j])
            i = j
            continue
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth = max(0, depth - 1)
        elif ch == "," and depth == 0:
            part = "".join(cur).strip()
            if part:
                parts.append(part)
            cur = []
            i += 1
            continue
        cur.append(ch)
        i += 1
    tail = "".join(cur).strip()
    if tail:
        parts.append(tail)
    return parts


def _unescape_rust_string_literal(raw_val: str) -> str:
    val = raw_val.strip()
    raw_match = re.match(r'^r(#*)"(.*)"\1$', val, re.DOTALL)
    if raw_match:
        return raw_match.group(2)
    if len(val) >= 2 and val[0] == '"' and val[-1] == '"':
        inner = val[1:-1]
        inner = inner.replace(r"\"", '"').replace(r"\\", "\\").replace(r"\n", " ").replace(r"\t", " ")
        return inner
    return val


def _extract_trailing_comment(source_text: str, after_bracket_idx: int) -> str:
    """Extract a trailing // or /* ... */ comment on the same line after an attribute's closing ']'."""
    n = len(source_text)
    i = after_bracket_idx
    while i < n and source_text[i] in (" ", "\t"):
        i += 1
    if i + 1 < n and source_text[i : i + 2] == "//":
        end = source_text.find("\n", i + 2)
        comment_body = source_text[i + 2 : n if end == -1 else end]
        return _clean_rationale(comment_body)
    if i + 1 < n and source_text[i : i + 2] == "/*":
        end = source_text.find("*/", i + 2)
        comment_body = source_text[i + 2 : n if end == -1 else end]
        return _clean_rationale(comment_body)
    return ""


def _parse_suppression_attribute_body(
    attr_body: str,
    is_inner: bool,
) -> tuple[str, list[str], str] | None:
    """Parse allow(...)/expect(...) (or cfg_attr(..., allow/expect(...))) attribute body.

    Returns (directive, checks, reason_str) or None if not an allow/expect attribute.
    """
    stripped = attr_body.strip()
    inner_call = stripped
    if stripped.startswith("cfg_attr"):
        open_idx = stripped.find("(")
        close_idx = stripped.rfind(")")
        if open_idx == -1 or close_idx <= open_idx:
            return None
        cfg_parts = _split_top_level_csv(stripped[open_idx + 1 : close_idx])
        if len(cfg_parts) < 2:
            return None
        # Check remaining cfg_attr sub-attributes for allow/expect.
        for sub in cfg_parts[1:]:
            parsed = _parse_suppression_attribute_body(sub, is_inner)
            if parsed is not None:
                return parsed
        return None

    match = re.match(r"^(allow|expect)\s*\((.*)\)$", inner_call, re.DOTALL)
    if not match:
        return None
    kind = match.group(1)
    args_text = match.group(2)
    directive = f"#![{kind}]" if is_inner else f"#[{kind}]"

    checks: list[str] = []
    reason = ""
    for item in _split_top_level_csv(args_text):
        reason_match = re.match(r"^reason\s*=\s*(.+)$", item, re.DOTALL)
        if reason_match:
            reason = _clean_rationale(_unescape_rust_string_literal(reason_match.group(1)))
            continue
        # Strip inline comments inside multi-line attribute lists.
        cleaned_item = re.sub(r"//[^\n]*", "", item)
        cleaned_item = re.sub(r"/\*.*?\*/", "", cleaned_item, flags=re.DOTALL).strip()
        if cleaned_item:
            checks.append(_normalize_lint_name(cleaned_item))

    if not checks:
        checks = ["*"]
    return directive, checks, reason


def scan_rust_suppressions_text(source_text: str, file_label: str) -> list[dict[str, object]]:
    """Scan Rust source text for #[allow(...)], #![allow(...)], #[expect(...)], and #![expect(...)].

    Ignores attributes inside line/block comments and normal/raw string literals.
    """
    entries: list[dict[str, object]] = []
    n = len(source_text)
    i = 0
    line = 1

    while i < n:
        ch = source_text[i]

        # Line comment.
        if ch == "/" and i + 1 < n and source_text[i + 1] == "/":
            end = source_text.find("\n", i + 2)
            if end == -1:
                break
            line += 1
            i = end + 1
            continue

        # Nested block comment.
        if ch == "/" and i + 1 < n and source_text[i + 1] == "*":
            depth = 1
            i += 2
            while i < n and depth > 0:
                if source_text[i] == "/" and i + 1 < n and source_text[i + 1] == "*":
                    depth += 1
                    i += 2
                elif source_text[i] == "*" and i + 1 < n and source_text[i + 1] == "/":
                    depth -= 1
                    i += 2
                else:
                    if source_text[i] == "\n":
                        line += 1
                    i += 1
            continue

        # Raw string literal.
        raw_str = _skip_rust_raw_string(source_text, i)
        if raw_str is not None:
            end_idx, nl = raw_str
            line += nl
            i = end_idx
            continue

        # Normal string literal.
        if ch == '"' or (ch in ("b", "c") and i + 1 < n and source_text[i + 1] == '"'):
            i += 2 if ch in ("b", "c") else 1
            while i < n:
                if source_text[i] == "\\" and i + 1 < n:
                    if source_text[i + 1] == "\n":
                        line += 1
                    i += 2
                    continue
                if source_text[i] == "\n":
                    line += 1
                if source_text[i] == '"':
                    i += 1
                    break
                i += 1
            continue

        # Char/byte literal (without misclassifying lifetimes).
        char_lit = _skip_rust_char_literal(source_text, i)
        if char_lit is not None:
            end_idx, nl = char_lit
            line += nl
            i = end_idx
            continue

        # Attribute: #[ ... ] or #![ ... ]
        if ch == "#" and i + 1 < n and (
            source_text[i + 1] == "[" or (source_text[i + 1] == "!" and i + 2 < n and source_text[i + 2] == "[")
        ):
            start_line = line
            is_inner = source_text[i + 1] == "!"
            i += 3 if is_inner else 2
            body_start = i
            bracket_depth = 1
            while i < n and bracket_depth > 0:
                c = source_text[i]
                if c == "/" and i + 1 < n and source_text[i + 1] == "/":
                    end = source_text.find("\n", i + 2)
                    if end == -1:
                        i = n
                        break
                    line += 1
                    i = end + 1
                    continue
                if c == "/" and i + 1 < n and source_text[i + 1] == "*":
                    b_depth = 1
                    i += 2
                    while i < n and b_depth > 0:
                        if source_text[i] == "/" and i + 1 < n and source_text[i + 1] == "*":
                            b_depth += 1
                            i += 2
                        elif source_text[i] == "*" and i + 1 < n and source_text[i + 1] == "/":
                            b_depth -= 1
                            i += 2
                        else:
                            if source_text[i] == "\n":
                                line += 1
                            i += 1
                    continue
                r_str = _skip_rust_raw_string(source_text, i)
                if r_str is not None:
                    end_idx, nl = r_str
                    line += nl
                    i = end_idx
                    continue
                if c == '"':
                    i += 1
                    while i < n:
                        if source_text[i] == "\\" and i + 1 < n:
                            if source_text[i + 1] == "\n":
                                line += 1
                            i += 2
                            continue
                        if source_text[i] == "\n":
                            line += 1
                        if source_text[i] == '"':
                            i += 1
                            break
                        i += 1
                    continue
                if c == "[":
                    bracket_depth += 1
                elif c == "]":
                    bracket_depth -= 1
                    if bracket_depth == 0:
                        body_end = i
                        end_line = line
                        i += 1
                        parsed = _parse_suppression_attribute_body(source_text[body_start:body_end], is_inner)
                        if parsed is not None:
                            directive, checks, reason = parsed
                            if not reason:
                                reason = _extract_trailing_comment(source_text, i)
                            rat_info = _compliance.validate_rationale(reason)
                            entries.append(
                                {
                                    "file": file_label,
                                    "line": start_line,
                                    "end_line": end_line if end_line != start_line else None,
                                    "directive": directive,
                                    "checks": checks,
                                    "rationale": str(rat_info["rationale"]),
                                    "has_rationale": bool(rat_info["valid"]),
                                    "rationale_error": str(rat_info["reason"]),
                                    "permit_ids": list(rat_info["permit_ids"]),
                                }
                            )
                        break
                elif c == "\n":
                    line += 1
                i += 1
            continue

        if ch == "\n":
            line += 1
        i += 1

    entries.sort(
        key=lambda e: (
            str(e["file"]),
            int(e["line"]),
            str(e["directive"]),
            tuple(str(c) for c in e.get("checks", [])),
        )
    )
    return entries


def _parse_cargo_package_filters(extra_args: list[str] | None) -> tuple[list[str], list[str], bool]:
    """Parse Cargo package selection flags from --extra-arg values.

    Returns (selected_packages, excluded_packages, select_all_workspace).
    """
    selected: list[str] = []
    excluded: list[str] = []
    select_all = False
    if not extra_args:
        return selected, excluded, select_all

    def _pkg_name(raw: str) -> str:
        spec = raw.strip()
        if not spec:
            return ""
        if "#" in spec:
            prefix, frag = spec.rsplit("#", 1)
            frag_name = frag.split("@", 1)[0].split(":", 1)[0].strip()
            if frag_name and not frag_name[0].isdigit():
                return frag_name
            tail = prefix.rstrip("/").rsplit("/", 1)[-1]
            return tail.split("@", 1)[0].split(":", 1)[0].strip()
        return spec.split("@", 1)[0].split(":", 1)[0].strip()

    i = 0
    while i < len(extra_args):
        arg = extra_args[i]
        if arg == "--":
            break
        if arg in ("--workspace", "--all"):
            select_all = True
            i += 1
            continue
        if arg in ("-p", "--package") and i + 1 < len(extra_args):
            name = _pkg_name(extra_args[i + 1])
            if name:
                selected.append(name)
            i += 2
            continue
        if arg.startswith("--package="):
            name = _pkg_name(arg[len("--package=") :])
            if name:
                selected.append(name)
            i += 1
            continue
        if arg.startswith("-p="):
            name = _pkg_name(arg[3:])
            if name:
                selected.append(name)
            i += 1
            continue
        if arg.startswith("-p") and len(arg) > 2:
            name = _pkg_name(arg[2:])
            if name:
                selected.append(name)
            i += 1
            continue
        if arg == "--exclude" and i + 1 < len(extra_args):
            name = _pkg_name(extra_args[i + 1])
            if name:
                excluded.append(name)
            i += 2
            continue
        if arg.startswith("--exclude="):
            name = _pkg_name(arg[len("--exclude=") :])
            if name:
                excluded.append(name)
            i += 1
            continue
        i += 1
    return selected, excluded, select_all


def _path_has_skipped_component(path: Path, base_dir: Path) -> bool:
    resolved_path = path.resolve()
    resolved_base = base_dir.resolve()
    try:
        rel_parts = resolved_path.relative_to(resolved_base).parts
    except ValueError:
        try:
            rel_parts = Path(os.path.relpath(resolved_path, resolved_base)).parts
        except ValueError:
            rel_parts = resolved_path.parts
    return any(part in SKIP_SOURCE_DIRS for part in rel_parts)


def _expand_workspace_patterns(
    ws_root: Path,
    patterns: object,
    *,
    require_manifest: bool,
) -> list[Path]:
    """Expand Cargo workspace path/glob entries relative to ws_root."""
    if not isinstance(patterns, list):
        return []
    resolved_root = ws_root.resolve()
    matched: set[Path] = set()
    for raw_pat in patterns:
        if not isinstance(raw_pat, str):
            continue
        pat = raw_pat.strip()
        if not pat:
            continue
        if pat in (".", "./"):
            candidates = [resolved_root]
        else:
            cleaned = pat.rstrip("/")
            if not cleaned or Path(cleaned).is_absolute():
                continue
            try:
                candidates = list(resolved_root.glob(cleaned))
            except (OSError, ValueError, NotImplementedError):
                continue
        for cand in candidates:
            if not cand.is_dir():
                continue
            resolved_cand = cand.resolve()
            if require_manifest:
                if _path_has_skipped_component(resolved_cand, resolved_root):
                    continue
                if not (resolved_cand / "Cargo.toml").is_file():
                    continue
            matched.add(resolved_cand)
    return sorted(matched, key=lambda p: str(p))


def _is_excluded_dir(path: Path, excluded_dirs: set[Path]) -> bool:
    return any(path == ex or path.is_relative_to(ex) for ex in excluded_dirs)


def _read_package_name(crate_dir: Path) -> str | None:
    manifest = crate_dir / "Cargo.toml"
    if not manifest.is_file():
        return None
    try:
        doc = tomllib.loads(manifest.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError):
        return None
    pkg = doc.get("package")
    if isinstance(pkg, dict) and isinstance(pkg.get("name"), str) and pkg["name"].strip():
        return pkg["name"].strip()
    return None


def _resolve_workspace_scan_dirs(
    ws_root: Path,
    doc: dict[str, object],
    extra_args: list[str] | None,
) -> tuple[list[Path], set[Path], set[Path]]:
    """Determine which workspace member directories to scan based on Cargo.toml and --extra-arg."""
    ws = doc.get("workspace")
    assert isinstance(ws, dict)
    resolved_root = ws_root.resolve()
    excluded_dirs = set(_expand_workspace_patterns(resolved_root, ws.get("exclude"), require_manifest=False))

    member_dirs = [
        d
        for d in _expand_workspace_patterns(resolved_root, ws.get("members"), require_manifest=True)
        if not _is_excluded_dir(d, excluded_dirs)
    ]
    has_root_pkg = isinstance(doc.get("package"), dict)
    if has_root_pkg and resolved_root not in member_dirs:
        member_dirs = sorted([*member_dirs, resolved_root], key=lambda p: str(p))

    all_member_dirs = set(member_dirs)
    pkg_name_to_dir: dict[str, Path] = {}
    for mdir in member_dirs:
        pkg_name = _read_package_name(mdir)
        if pkg_name:
            pkg_name_to_dir[pkg_name] = mdir

    selected_pkgs, excluded_pkgs, select_all = _parse_cargo_package_filters(extra_args)
    if selected_pkgs:
        unknown_pkgs = list(dict.fromkeys(name for name in selected_pkgs if name not in pkg_name_to_dir))
        if unknown_pkgs:
            print(
                f"WARNING: workspace package(s) not found in {resolved_root / 'Cargo.toml'}: "
                f"{', '.join(unknown_pkgs)}",
                file=sys.stderr,
            )
        target_dirs = sorted(
            {pkg_name_to_dir[name] for name in selected_pkgs if name in pkg_name_to_dir},
            key=lambda p: str(p),
        )
        return target_dirs, excluded_dirs, all_member_dirs

    if select_all:
        excluded_pkg_set = set(excluded_pkgs)
        target_dirs = [
            mdir for mdir in member_dirs if _read_package_name(mdir) not in excluded_pkg_set
        ]
        return target_dirs, excluded_dirs, all_member_dirs

    default_members = ws.get("default-members")
    if isinstance(default_members, list):
        target_dirs = [
            d
            for d in _expand_workspace_patterns(resolved_root, default_members, require_manifest=True)
            if not _is_excluded_dir(d, excluded_dirs)
        ]
        return target_dirs, excluded_dirs, all_member_dirs

    if has_root_pkg:
        return [resolved_root], excluded_dirs, all_member_dirs

    return member_dirs, excluded_dirs, all_member_dirs


def discover_crate_rust_sources(
    manifest_path: str | None = None,
    extra_args: list[str] | None = None,
) -> list[Path]:
    """Discover all .rs files belonging to the selected crate(s) in deterministic sorted order."""
    toml_path = Path(manifest_path).resolve() if manifest_path else (Path.cwd().resolve() / "Cargo.toml")
    base_dir = toml_path.parent
    if not base_dir.is_dir():
        return []

    scan_dirs: list[Path] = [base_dir]
    excluded_dirs: set[Path] = set()
    all_member_dirs: set[Path] = set()

    if toml_path.is_file():
        try:
            doc = tomllib.loads(toml_path.read_text(encoding="utf-8"))
        except (OSError, tomllib.TOMLDecodeError):
            doc = {}
        if isinstance(doc.get("workspace"), dict):
            scan_dirs, excluded_dirs, all_member_dirs = _resolve_workspace_scan_dirs(
                base_dir,
                doc,
                extra_args,
            )

    found: list[Path] = []
    seen: set[Path] = set()
    for scan_dir in scan_dirs:
        if not scan_dir.is_dir():
            continue
        resolved_scan = scan_dir.resolve()
        for root, dirs, files in os.walk(resolved_scan):
            root_path = Path(root).resolve()
            kept_dirs: list[str] = []
            for d in sorted(dirs):
                if d in SKIP_SOURCE_DIRS:
                    continue
                child = (root_path / d).resolve()
                if _is_excluded_dir(child, excluded_dirs):
                    continue
                if child != resolved_scan and child in all_member_dirs:
                    continue
                kept_dirs.append(d)
            dirs[:] = kept_dirs
            for fname in sorted(files):
                if fname.endswith(".rs"):
                    fpath = (root_path / fname).resolve()
                    if fpath not in seen:
                        seen.add(fpath)
                        found.append(fpath)
    found.sort(key=lambda p: str(p))
    return found


def scan_rust_sources(
    files: list[str | Path],
    *,
    base_dir: Path | None = None,
) -> list[dict[str, object]]:
    """Scan Rust source files for inline #[allow]/#![allow]/#[expect]/#![expect] attributes."""
    entries: list[dict[str, object]] = []
    seen_files: set[str] = set()
    for raw_file in files:
        path = Path(str(raw_file))
        if not path.is_file():
            continue
        dedup_key = str(path.resolve())
        if dedup_key in seen_files:
            continue
        seen_files.add(dedup_key)
        if base_dir is not None:
            try:
                file_label = str(path.resolve().relative_to(base_dir.resolve()))
            except ValueError:
                file_label = str(raw_file)
        else:
            file_label = str(raw_file)
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        entries.extend(scan_rust_suppressions_text(text, file_label))

    entries.sort(
        key=lambda e: (
            str(e["file"]),
            int(e["line"]),
            str(e["directive"]),
            tuple(str(c) for c in e.get("checks", [])),
        )
    )
    return entries


def _apply_lint_setting(enabled: set[str], lint_name: str, level: str) -> None:
    norm_level = level.strip().lower()
    targets = CLIPPY_GROUP_MEMBERS.get(lint_name, frozenset({lint_name}))
    if norm_level in ("warn", "deny", "forbid"):
        enabled.update(targets)
    elif norm_level == "allow":
        enabled.difference_update(targets)


def _extract_toml_lints(table: dict[str, object], enabled: set[str]) -> None:
    for section_key, namespace in (("clippy", "clippy"), ("rust", None)):
        sec = table.get(section_key)
        if not isinstance(sec, dict):
            continue
        for raw_name, raw_val in sec.items():
            lint_name = _normalize_lint_name(str(raw_name), namespace)
            if isinstance(raw_val, str):
                _apply_lint_setting(enabled, lint_name, raw_val)
            elif isinstance(raw_val, dict) and isinstance(raw_val.get("level"), str):
                _apply_lint_setting(enabled, lint_name, raw_val["level"])


def _find_nearest_workspace(start_dir: Path) -> dict[str, object] | None:
    cur = start_dir.resolve()
    for parent in [cur, *cur.parents]:
        cand = parent / "Cargo.toml"
        if not cand.is_file():
            continue
        try:
            doc = tomllib.loads(cand.read_text(encoding="utf-8"))
        except (OSError, tomllib.TOMLDecodeError):
            continue
        ws = doc.get("workspace")
        if isinstance(ws, dict):
            return ws
    return None


def _find_workspace_lints(start_dir: Path) -> dict[str, object] | None:
    ws = _find_nearest_workspace(start_dir)
    if ws is not None and isinstance(ws.get("lints"), dict):
        return ws["lints"]
    return None


def _find_workspace_package(start_dir: Path) -> dict[str, object] | None:
    ws = _find_nearest_workspace(start_dir)
    if ws is not None and isinstance(ws.get("package"), dict):
        return ws["package"]
    return None


def _parse_edition_year(raw_edition: object) -> int | None:
    if not isinstance(raw_edition, str):
        return None
    stripped = raw_edition.strip()
    if stripped.isascii() and stripped.isdigit():
        return int(stripped)
    return None


def _parse_crate_root_lint_attrs(source_files: list[Path], enabled: set[str]) -> None:
    crate_roots = [p for p in source_files if p.name in ("lib.rs", "main.rs")]
    attr_re = re.compile(r"#!\s*\[\s*(allow|warn|deny|forbid)\s*\(([^)]*)\)\s*\]", re.DOTALL)
    for root_file in crate_roots:
        try:
            text = root_file.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        for match in attr_re.finditer(text):
            level = match.group(1)
            for item in _split_top_level_csv(match.group(2)):
                if item.startswith("reason"):
                    continue
                _apply_lint_setting(enabled, _normalize_lint_name(item), level)


def _parse_cli_lint_flags(clippy_args: list[str], enabled: set[str]) -> None:
    flag_map = {
        "-W": "warn",
        "--warn": "warn",
        "-D": "deny",
        "--deny": "deny",
        "-F": "forbid",
        "--forbid": "forbid",
        "-A": "allow",
        "--allow": "allow",
    }
    i = 0
    while i < len(clippy_args):
        arg = clippy_args[i]
        if arg in flag_map and i + 1 < len(clippy_args):
            _apply_lint_setting(enabled, _normalize_lint_name(clippy_args[i + 1]), flag_map[arg])
            i += 2
            continue
        matched = False
        for flag, level in flag_map.items():
            if flag.startswith("--") and arg.startswith(flag + "="):
                _apply_lint_setting(enabled, _normalize_lint_name(arg[len(flag) + 1 :]), level)
                matched = True
                break
            if len(flag) == 2 and arg.startswith(flag) and len(arg) > 2:
                _apply_lint_setting(enabled, _normalize_lint_name(arg[2:]), level)
                matched = True
                break
        if matched:
            i += 1
            continue
        i += 1


def _discover_package_enabled_lints(
    toml_path: Path,
    *,
    workspace_doc: dict[str, object] | None = None,
    source_files: list[Path] | None = None,
    clippy_args: list[str] | None = None,
) -> set[str]:
    enabled: set[str] = set(DEFAULT_RUSTC_LINTS) | set(DEFAULT_CLIPPY_LINTS)
    ws_table = workspace_doc.get("workspace") if isinstance(workspace_doc, dict) else None
    if not isinstance(ws_table, dict):
        ws_table = None

    if toml_path.is_file():
        try:
            doc = tomllib.loads(toml_path.read_text(encoding="utf-8"))
        except (OSError, tomllib.TOMLDecodeError):
            doc = {}
        pkg = doc.get("package")
        raw_edition: object = None
        if isinstance(pkg, dict):
            raw_edition = pkg.get("edition")
            if isinstance(raw_edition, dict) and raw_edition.get("workspace") is True:
                ws_pkg = (
                    ws_table.get("package")
                    if ws_table is not None
                    else _find_workspace_package(toml_path.parent)
                )
                raw_edition = ws_pkg.get("edition") if isinstance(ws_pkg, dict) else None

        edition_year = _parse_edition_year(raw_edition)
        if edition_year is not None and edition_year >= 2024:
            enabled.add("unsafe_op_in_unsafe_fn")

        lints_table = doc.get("lints")
        if isinstance(lints_table, dict):
            if lints_table.get("workspace") is True:
                ws_lints = (
                    ws_table.get("lints")
                    if ws_table is not None
                    else _find_workspace_lints(toml_path.parent)
                )
                if isinstance(ws_lints, dict):
                    _extract_toml_lints(ws_lints, enabled)
            _extract_toml_lints(lints_table, enabled)

    if source_files:
        _parse_crate_root_lint_attrs(source_files, enabled)
    if clippy_args:
        _parse_cli_lint_flags(clippy_args, enabled)
    return enabled


def discover_enabled_lints(
    manifest_path: str | None = None,
    source_files: list[Path] | None = None,
    clippy_args: list[str] | None = None,
    extra_args: list[str] | None = None,
) -> set[str]:
    """Determine which Clippy and rustc lints are actively enabled for the crate.

    Fails closed: restriction/pedantic lints are only marked enabled when explicitly
    configured in Cargo.toml [lints.*], crate-root attributes, or --clippy-arg flags.
    For Cargo workspaces, evaluates each selected member package and returns the
    intersection of their enabled lint sets so member-level omissions or overrides
    cannot falsely report `pass`.
    """
    toml_path = Path(manifest_path).resolve() if manifest_path else (Path.cwd().resolve() / "Cargo.toml")

    if toml_path.is_file():
        try:
            doc = tomllib.loads(toml_path.read_text(encoding="utf-8"))
        except (OSError, tomllib.TOMLDecodeError):
            doc = {}
        if isinstance(doc.get("workspace"), dict):
            target_dirs, _excluded_dirs, all_member_dirs = _resolve_workspace_scan_dirs(
                toml_path.parent,
                doc,
                extra_args,
            )
            if not target_dirs:
                return set()

            resolved_sources = [(p, p.resolve()) for p in source_files] if source_files else []
            per_member_enabled: list[set[str]] = []
            for mdir in target_dirs:
                nested_members = [
                    other for other in all_member_dirs if other != mdir and other.is_relative_to(mdir)
                ]
                member_sources = (
                    [
                        orig
                        for orig, resolved in resolved_sources
                        if resolved.is_relative_to(mdir)
                        and not any(resolved.is_relative_to(nested) for nested in nested_members)
                    ]
                    if source_files is not None
                    else None
                )
                per_member_enabled.append(
                    _discover_package_enabled_lints(
                        mdir / "Cargo.toml",
                        workspace_doc=doc,
                        source_files=member_sources,
                        clippy_args=clippy_args,
                    )
                )
            return set.intersection(*per_member_enabled)

    return _discover_package_enabled_lints(
        toml_path,
        source_files=source_files,
        clippy_args=clippy_args,
    )


def load_deviation_permits(
    path: str | Path,
    *,
    taxonomy_catalog: dict[str, object] | None = None,
) -> dict[str, object]:
    """Load and validate a version-controlled JSON deviation permit catalog."""
    return _compliance.load_deviation_permits(
        path,
        taxonomy_catalog=taxonomy_catalog,
        checks_field="clippy_lints",
    )


def build_sarif(
    records: list[dict[str, object]],
    tool_version: str = "1.101.0",
    taxonomy_catalog: dict[str, object] | None = None,
    suppression_entries: list[dict[str, object]] | None = None,
    permit_catalog: dict[str, object] | None = None,
    as_of_date: str | None = None,
    enabled_checks: set[str] | frozenset[str] | None = None,
) -> dict[str, object]:
    """Build a SARIF 2.1.0 document enriched with Rust taxonomies, relationships, and suppressions."""
    catalog = taxonomy_catalog if taxonomy_catalog is not None else load_taxonomy_catalog()
    return _compliance.build_sarif(
        records,
        tool_name="clippy",
        tool_version=tool_version,
        tool_info_uri="https://rust-lang.github.io/rust-clippy/",
        rule_desc_prefix="Clippy / rustc lint",
        taxonomy_catalog=catalog,
        inline_suppressions=suppression_entries,
        wildcard_rule_id="allow-all",
        default_directive="#[allow]",
        missing_justification="Missing reason attribute or rationale comment",
        permit_catalog=permit_catalog,
        as_of_date=as_of_date,
        enabled_checks=enabled_checks,
        checks_field="clippy_lints",
    )


def build_compliance_matrix(
    records: list[dict[str, object]],
    taxonomy_catalog: dict[str, object],
    suppression_manifest: dict[str, object] | None = None,
    suppression_entries: list[dict[str, object]] | None = None,
    manifest_path: str | None = None,
    sources: list[str] | None = None,
    enabled_checks: set[str] | frozenset[str] | None = None,
    analysis_error: bool = False,
) -> dict[str, object]:
    """Build a per-rule ISO 26262-6 compliance matrix for Rust / Clippy."""
    return _compliance.build_compliance_matrix(
        records,
        taxonomy_catalog,
        tool_name="clippy",
        checks_field="clippy_lints",
        boundary_notice_key="clippy_boundary_notice",
        boundary_notice=CLIPPY_BOUNDARY_NOTICE,
        suppression_manifest=suppression_manifest,
        inline_suppressions=suppression_entries,
        config_file=manifest_path,
        sources=sources,
        enabled_checks=enabled_checks,
        analysis_error=analysis_error,
        error_rule_prefixes=("rustc-error",),
        error_rule_patterns=(ERROR_CODE_RE,),
        include_manual_review=True,
    )


def format_compliance_matrix_markdown(matrix: dict[str, object]) -> str:
    """Render a Clippy compliance matrix dictionary as a human-readable Markdown report."""
    return _compliance.format_compliance_matrix_markdown(
        matrix,
        boundary_notice_key="clippy_boundary_notice",
        default_boundary_notice=CLIPPY_BOUNDARY_NOTICE,
        checks_column_label="Mapped Clippy / `rustc` Lints",
    )


def format_compliance_matrix_csv(matrix: dict[str, object]) -> str:
    """Render a Clippy compliance matrix dictionary as CSV."""
    return _compliance.format_compliance_matrix_csv(matrix)


def build_deviation_register(
    suppression_manifest: dict[str, object],
    suppression_entries: list[dict[str, object]],
    taxonomy_catalog: dict[str, object],
    manifest_path: str | None = None,
    strict_mode: bool = False,
    permit_catalog: dict[str, object] | None = None,
    as_of_date: str | None = None,
    enabled_checks: set[str] | frozenset[str] | None = None,
    records: list[dict[str, object]] | None = None,
) -> dict[str, object]:
    """Build a combined ISO 26262-6 deviation register covering preset and inline Rust suppressions."""
    return _compliance.build_deviation_register(
        suppression_manifest,
        suppression_entries,
        taxonomy_catalog,
        config_file=manifest_path,
        strict_mode=strict_mode,
        inline_count_key="inline_suppressions",
        permit_catalog=permit_catalog,
        as_of_date=as_of_date,
        enabled_checks=enabled_checks,
        checks_field="clippy_lints",
        records=records,
    )


def _build_cargo_command(args: argparse.Namespace) -> list[str]:
    cmd = [args.cargo, "clippy", "--message-format=json"]
    if args.manifest_path:
        cmd.extend(["--manifest-path", args.manifest_path])
    if args.target:
        cmd.extend(["--target", args.target])
    if args.offline:
        cmd.append("--offline")
    cmd.extend(args.extra_arg)
    if args.clippy_arg:
        cmd.append("--")
        cmd.extend(args.clippy_arg)
    return cmd


def _run_subprocess(cmd: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, text=True, capture_output=True, check=False)


def _write_fake_cargo(path: Path) -> None:
    script = """#!/usr/bin/env python3
import json
import os
import sys

args = sys.argv[1:]
mode = os.environ.get("FAKE_CARGO_MODE", "clean")
log_path = os.environ.get("FAKE_CARGO_LOG")
if log_path:
    with open(log_path, "a", encoding="utf-8") as fh:
        fh.write(" ".join(args) + "\\n")

if mode == "compile-error":
    msg = {
        "reason": "compiler-message",
        "message": {
            "rendered": "error[E0308]: mismatched types\\n",
            "message": "mismatched types",
            "code": {"code": "E0308", "explanation": None},
            "level": "error",
            "spans": [{"file_name": "src/main.rs", "line_start": 4, "column_start": 5, "is_primary": True}],
        },
    }
    print(json.dumps(msg))
    sys.exit(101)

if mode == "lint-fail":
    msg = {
        "reason": "compiler-message",
        "message": {
            "rendered": "error: used `unwrap()` on an `Option` value\\n",
            "message": "used `unwrap()` on an `Option` value",
            "code": {"code": "clippy::unwrap_used", "explanation": None},
            "level": "error",
            "spans": [{"file_name": "src/main.rs", "line_start": 10, "column_start": 9, "is_primary": True}],
        },
    }
    print(json.dumps(msg))
    sys.exit(101)

if mode == "warning":
    msg = {
        "reason": "compiler-message",
        "message": {
            "rendered": "warning: casting `u64` to `u32` may truncate the value\\n",
            "message": "casting `u64` to `u32` may truncate the value",
            "code": {"code": "clippy::cast_possible_truncation", "explanation": None},
            "level": "warning",
            "spans": [{"file_name": "src/lib.rs", "line_start": 12, "column_start": 5, "is_primary": True}],
        },
    }
    print(json.dumps(msg))
    sys.exit(0)

print(json.dumps({"reason": "build-finished", "success": True}))
sys.exit(0)
"""
    path.write_text(script, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def run_self_test() -> int:
    """Verify Cargo JSON parsing, SARIF 2.1.0, taxonomy mapping, and Rust suppression auditing offline."""
    sample_json = "\n".join(
        [
            json.dumps(
                {
                    "reason": "compiler-message",
                    "message": {
                        "rendered": "error: used `unwrap()` on an `Option` value",
                        "message": "used `unwrap()` on an `Option` value",
                        "code": {"code": "clippy::unwrap_used"},
                        "level": "error",
                        "spans": [
                            {"file_name": "src/main.rs", "line_start": 18, "column_start": 12, "is_primary": True}
                        ],
                    },
                }
            ),
            json.dumps(
                {
                    "reason": "compiler-message",
                    "message": {
                        "rendered": "warning: casting `u64` to `u32` may truncate",
                        "message": "casting `u64` to `u32` may truncate",
                        "code": {"code": "clippy::cast_possible_truncation"},
                        "level": "warning",
                        "spans": [
                            {"file_name": "src/dsp.rs", "line_start": 9, "column_start": 5, "is_primary": True}
                        ],
                    },
                }
            ),
            # Duplicate of the first diagnostic to verify deduplication.
            json.dumps(
                {
                    "reason": "compiler-message",
                    "message": {
                        "rendered": "error: used `unwrap()` on an `Option` value",
                        "message": "used `unwrap()` on an `Option` value",
                        "code": {"code": "clippy::unwrap_used"},
                        "level": "error",
                        "spans": [
                            {"file_name": "src/main.rs", "line_start": 18, "column_start": 12, "is_primary": True}
                        ],
                    },
                }
            ),
            # Summary message without code/spans must be ignored.
            json.dumps(
                {
                    "reason": "compiler-message",
                    "message": {
                        "rendered": "error: aborting due to 1 previous error",
                        "message": "aborting due to 1 previous error",
                        "code": None,
                        "level": "error",
                        "spans": [],
                    },
                }
            ),
        ]
    )
    records, rendered = parse_cargo_json_diagnostics(sample_json)
    if len(records) != 2:
        print(f"ERROR: expected 2 deduplicated diagnostics, got {len(records)}", file=sys.stderr)
        return 1
    if [r["file"] for r in records] != ["src/dsp.rs", "src/main.rs"]:
        print(f"ERROR: diagnostics not deterministically sorted: {records}", file=sys.stderr)
        return 1
    if not rendered:
        print("ERROR: expected rendered text blocks", file=sys.stderr)
        return 1

    catalog = load_taxonomy_catalog()
    manifest = load_suppression_manifest()

    sarif = build_sarif(records, taxonomy_catalog=catalog)
    if sarif["version"] != "2.1.0":
        print("ERROR: unexpected SARIF version", file=sys.stderr)
        return 1
    run = sarif["runs"][0]  # type: ignore[index]
    tax_names = {t["name"] for t in run.get("taxonomies", [])}
    expected_taxes = {"ISO-26262-6-2018", "SAFETY-CRITICAL-RUST", "FLS"}
    if not expected_taxes.issubset(tax_names):
        print(f"ERROR: missing SARIF taxonomies: expected {expected_taxes}, got {tax_names}", file=sys.stderr)
        return 1
    rules_by_id = {r["id"]: r for r in run["tool"]["driver"]["rules"]}
    unwrap_rels = {
        (rel["target"]["toolComponent"]["name"], rel["target"]["id"])
        for rel in rules_by_id["clippy::unwrap_used"].get("relationships", [])
    }
    if ("ISO-26262-6-2018", "Table1-1b") not in unwrap_rels or ("SAFETY-CRITICAL-RUST", "SCR-PANIC-01") not in unwrap_rels:
        print(f"ERROR: unexpected relationships for clippy::unwrap_used: {unwrap_rels}", file=sys.stderr)
        return 1

    # Verify Rust inline suppression scanning (reason=, trailing comment, missing rationale, strings/comments ignored).
    rust_sample = "\n".join(
        [
            'const IGNORED_STR: &str = "#[allow(clippy::unwrap_used)]";',
            'const IGNORED_RAW: &str = r#"#[expect(clippy::panic)]"#;',
            "// #[allow(clippy::expect_used)]",
            "/* #[allow(clippy::indexing_slicing)] */",
            "fn lifetime_check<'a>(x: &'a u32) -> &'a u32 { x }",
            '#[allow(dead_code, reason = "DEV-2027-001 reserved for HAL callback")]',
            "fn ok_reason() {}",
            "#[expect(non_snake_case)] // DEV-2027-002 AUTOSAR C ABI symbol",
            "fn ok_comment() {}",
            "#[allow(clippy::too_many_arguments)]",
            "fn missing_rationale() {}",
            '#[allow(clippy::panic, reason = "DEV-2027-001 forbidden mandatory suppression")]',
            "fn forbidden_mandatory() {}",
        ]
    )
    supps = scan_rust_suppressions_text(rust_sample, "src/sample.rs")
    if len(supps) != 4:
        print(f"ERROR: expected 4 inline Rust suppressions, got {len(supps)}: {supps}", file=sys.stderr)
        return 1
    if not supps[0]["has_rationale"] or "reserved for HAL callback" not in str(supps[0]["rationale"]):
        print(f"ERROR: unexpected suppression[0]: {supps[0]}", file=sys.stderr)
        return 1
    if supps[1]["directive"] != "#[expect]" or not supps[1]["has_rationale"]:
        print(f"ERROR: unexpected suppression[1]: {supps[1]}", file=sys.stderr)
        return 1
    if supps[2]["has_rationale"]:
        print(f"ERROR: expected missing rationale on suppression[2]: {supps[2]}", file=sys.stderr)
        return 1

    # Single-character rationale must be rejected by the shared rationale validator.
    trivial = scan_rust_suppressions_text('#[allow(dead_code, reason = "x")]\nfn t() {}\n', "src/trivial.rs")
    if trivial[0]["has_rationale"]:
        print(f"ERROR: single-character rationale 'x' must be rejected: {trivial[0]}", file=sys.stderr)
        return 1

    sarif_supp = build_sarif(records, taxonomy_catalog=catalog, suppression_entries=supps)
    in_source = [r for r in sarif_supp["runs"][0]["results"] if "suppressions" in r]
    if [r["suppressions"][0]["status"] for r in in_source] != ["accepted", "accepted", "underReview", "rejected"]:
        print(f"ERROR: unexpected SARIF suppression statuses: {in_source}", file=sys.stderr)
        return 1

    # Verify fail-closed compliance matrix (Mandatory blocking, unenabled lints -> not_checked, uncovered -> manual/external).
    matrix = build_compliance_matrix(
        records,
        catalog,
        suppression_manifest=manifest,
        suppression_entries=supps,
        manifest_path="Cargo.toml",
        sources=["src/sample.rs"],
        enabled_checks={"clippy::unwrap_used", "clippy::panic", "clippy::cast_possible_truncation", "unused_must_use"},
    )
    rows_by_key = {(r["standard"], r["rule_id"]): r for r in matrix["rules"]}
    if rows_by_key[("SAFETY-CRITICAL-RUST", "SCR-PANIC-01")]["status"] != "fail":
        print("ERROR: SCR-PANIC-01 should be fail when clippy::unwrap_used fires or clippy::panic is suppressed", file=sys.stderr)
        return 1
    if rows_by_key[("SAFETY-CRITICAL-RUST", "SCR-PANIC-01")]["mandatory_violation"] < 1:
        print("ERROR: SCR-PANIC-01 should record mandatory_violation >= 1", file=sys.stderr)
        return 1
    if matrix["summary"]["mandatory_violation"] < 1:
        print("ERROR: matrix summary should record mandatory_violation >= 1", file=sys.stderr)
        return 1
    if rows_by_key[("SAFETY-CRITICAL-RUST", "SCR-BOUNDS-01")]["status"] != "not_checked":
        print("ERROR: SCR-BOUNDS-01 should be not_checked when clippy::indexing_slicing is not enabled", file=sys.stderr)
        return 1
    if rows_by_key[("SAFETY-CRITICAL-RUST", "SCR-ERR-01")]["status"] != "pass":
        print("ERROR: SCR-ERR-01 should be pass when unused_must_use is enabled with 0 diagnostics", file=sys.stderr)
        return 1
    if rows_by_key[("SAFETY-CRITICAL-RUST", "SCR-UNSAFE-02")]["status"] != "manual_review_required":
        print("ERROR: SCR-UNSAFE-02 must be manual_review_required", file=sys.stderr)
        return 1
    if rows_by_key[("SAFETY-CRITICAL-RUST", "SCR-WCET-01")]["status"] != "external_analyzer_required":
        print("ERROR: SCR-WCET-01 must be external_analyzer_required", file=sys.stderr)
        return 1

    md_out = format_compliance_matrix_markdown(matrix)
    csv_out = format_compliance_matrix_csv(matrix)
    if "manual_review_required" not in md_out or "external_analyzer_required" not in csv_out:
        print("ERROR: markdown/csv compliance matrix missing boundary statuses", file=sys.stderr)
        return 1

    dev_reg = build_deviation_register(manifest, supps, catalog, manifest_path="Cargo.toml", strict_mode=True)
    if dev_reg["summary"]["missing_rationale_count"] != 1 or dev_reg["summary"]["mandatory_violations"] != 1:
        print(f"ERROR: unexpected deviation register summary: {dev_reg['summary']}", file=sys.stderr)
        return 1

    # End-to-end mock cargo CLI verification.
    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        fake_cargo = tmp_path / "fake-cargo"
        _write_fake_cargo(fake_cargo)

        crate_dir = tmp_path / "demo_crate"
        (crate_dir / "src").mkdir(parents=True)
        crate_toml = crate_dir / "Cargo.toml"
        crate_toml.write_text(
            '[package]\nname = "demo_crate"\nversion = "0.1.0"\nedition = "2024"\n\n'
            '[lints.clippy]\npanic = "deny"\nunwrap_used = "deny"\nexpect_used = "deny"\n',
            encoding="utf-8",
        )
        src_rs = crate_dir / "src" / "main.rs"
        src_rs.write_text("#[allow(dead_code)]\nfn f() {}\n", encoding="utf-8")

        out_sarif = tmp_path / "out.sarif"
        out_mat = tmp_path / "matrix.json"
        out_md = tmp_path / "matrix.md"
        out_csv = tmp_path / "matrix.csv"
        out_dev = tmp_path / "deviations.json"
        permits_json = tmp_path / "permits.json"
        permits_json.write_text(
            json.dumps(
                {
                    "schema_version": "1.0.0",
                    "permits": [
                        {
                            "permit_id": "DEV-2027-001",
                            "status": "approved",
                            "checks": ["dead_code"],
                            "scope": ["src/*.rs"],
                            "approver": "Safety Manager",
                            "approved_date": "2027-01-01",
                            "expires_on": "2027-12-31",
                            "justification": "Reserved HAL callback entry point",
                        }
                    ],
                },
                indent=2,
            ),
            encoding="utf-8",
        )

        old_mode = os.environ.get("FAKE_CARGO_MODE")
        try:
            os.environ["FAKE_CARGO_MODE"] = "clean"
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                rc_strict_fail = main(
                    [
                        "--cargo",
                        str(fake_cargo),
                        "--manifest-path",
                        str(crate_toml),
                        "--target",
                        "tricore-tc18-unknown-none-eabi",
                        "--offline",
                        "--sarif",
                        str(out_sarif),
                        "--compliance-matrix",
                        str(out_mat),
                        "--compliance-matrix-md",
                        str(out_md),
                        "--compliance-matrix-csv",
                        str(out_csv),
                        "--deviation-register",
                        str(out_dev),
                        "--strict-deviations",
                    ]
                )
            if rc_strict_fail != 1:
                print(f"ERROR: expected exit code 1 for undocumented #[allow], got {rc_strict_fail}", file=sys.stderr)
                return 1
            if not (out_sarif.is_file() and out_mat.is_file() and out_md.is_file() and out_csv.is_file() and out_dev.is_file()):
                print("ERROR: expected compliance artifacts to be written on strict deviation failure", file=sys.stderr)
                return 1

            # Approved permit passes on active date, fails after expiry.
            src_rs.write_text(
                '#[allow(dead_code, reason = "DEV-2027-001 reserved HAL callback entry")]\nfn f() {}\n',
                encoding="utf-8",
            )
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                rc_strict_ok = main(
                    [
                        "--cargo",
                        str(fake_cargo),
                        "--manifest-path",
                        str(crate_toml),
                        "--offline",
                        "--deviation-permits",
                        str(permits_json),
                        "--as-of-date",
                        "2027-06-01",
                        "--strict-deviations",
                    ]
                )
            if rc_strict_ok != 0:
                print(f"ERROR: expected exit code 0 with approved active permit, got {rc_strict_ok}", file=sys.stderr)
                return 1

            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                rc_expired = main(
                    [
                        "--cargo",
                        str(fake_cargo),
                        "--manifest-path",
                        str(crate_toml),
                        "--offline",
                        "--deviation-permits",
                        str(permits_json),
                        "--as-of-date",
                        "2028-01-01",
                        "--strict-deviations",
                    ]
                )
            if rc_expired != 1:
                print(f"ERROR: expected exit code 1 for expired permit, got {rc_expired}", file=sys.stderr)
                return 1

            # Mandatory rule suppression always fails with exit code 1 even with reason.
            src_rs.write_text(
                '#[allow(clippy::panic, reason = "DEV-2027-001 attempting mandatory bypass")]\nfn f() {}\n',
                encoding="utf-8",
            )
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                rc_mandatory = main(
                    [
                        "--cargo",
                        str(fake_cargo),
                        "--manifest-path",
                        str(crate_toml),
                        "--offline",
                        "--compliance-matrix",
                        str(out_mat),
                    ]
                )
            if rc_mandatory != 1:
                print(f"ERROR: expected exit code 1 for Mandatory rule suppression, got {rc_mandatory}", file=sys.stderr)
                return 1
        finally:
            if old_mode is None:
                os.environ.pop("FAKE_CARGO_MODE", None)
            else:
                os.environ["FAKE_CARGO_MODE"] = old_mode

    print("clippy-report.py self-test PASSED.")
    return 0


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run cargo clippy and export text, SARIF 2.1.0, compliance matrix, and deviation reports.",
    )
    parser.add_argument("--self-test", action="store_true", help="Run built-in offline unit self-test and exit.")
    parser.add_argument("--cargo", default="cargo", help="Path to cargo executable (default: cargo).")
    parser.add_argument("--target", help="Target triple passed to `cargo clippy --target <triple>`.")
    parser.add_argument("--manifest-path", help="Path to Cargo.toml manifest.")
    parser.add_argument("--offline", action="store_true", help="Pass --offline to cargo clippy.")
    parser.add_argument("--text", help="Write plain-text rendered diagnostic report to this file.")
    parser.add_argument("--sarif", help="Write SARIF 2.1.0 JSON report to this file.")
    parser.add_argument(
        "--taxonomy",
        help="Path to Rust rule-taxonomies.json catalog (auto-discovered by default).",
    )
    parser.add_argument(
        "--suppressions",
        help="Path to preset suppressions JSON manifest (auto-discovered by default).",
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
        help="Write combined preset + inline Rust suppression deviation register JSON to this file.",
    )
    parser.add_argument(
        "--deviation-permits",
        help="Path to version-controlled JSON deviation permit catalog.",
    )
    parser.add_argument(
        "--as-of-date",
        help="Reference date (YYYY-MM-DD) used to evaluate deviation permit expiry (default: today).",
    )
    parser.add_argument(
        "--strict-deviations",
        action="store_true",
        help="Fail with exit code 1 if any inline #[allow]/#[expect] lacks a substantive rationale, fails permit validation, or is stale.",
    )
    parser.add_argument(
        "--extra-arg",
        action="append",
        default=[],
        help="Additional argument forwarded directly to `cargo clippy` (may be repeated).",
    )
    parser.add_argument(
        "--clippy-arg",
        action="append",
        default=[],
        help="Additional rustc/clippy argument forwarded after '--' (may be repeated).",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.self_test:
        return run_self_test()

    if args.manifest_path and not Path(args.manifest_path).is_file():
        print(f"ERROR: manifest not found: {args.manifest_path}", file=sys.stderr)
        return 2

    needs_compliance = any(
        (
            args.sarif,
            args.compliance_matrix,
            args.compliance_matrix_md,
            args.compliance_matrix_csv,
            args.deviation_register,
            args.deviation_permits,
            args.strict_deviations,
        )
    )
    needs_matrix = bool(args.compliance_matrix or args.compliance_matrix_md or args.compliance_matrix_csv)

    catalog: dict[str, object] | None = None
    suppression_manifest: dict[str, object] | None = None
    permit_catalog: dict[str, object] | None = None
    eval_date_str: str | None = None
    try:
        if args.as_of_date is not None:
            eval_date_str = _compliance.parse_as_of_date(args.as_of_date).isoformat()
        if args.taxonomy is not None or needs_compliance:
            catalog = load_taxonomy_catalog(args.taxonomy, args.manifest_path)
        if args.suppressions is not None or needs_compliance:
            suppression_manifest = load_suppression_manifest(args.suppressions, args.manifest_path)
        if args.deviation_permits is not None:
            permit_catalog = load_deviation_permits(args.deviation_permits, taxonomy_catalog=catalog)
    except (FileNotFoundError, ValueError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2

    cmd = _build_cargo_command(args)
    try:
        proc = _run_subprocess(cmd)
    except OSError as exc:
        print(f"ERROR: failed to execute '{args.cargo}': {exc}", file=sys.stderr)
        return 1

    records, rendered_blocks = parse_cargo_json_diagnostics(proc.stdout)

    rendered_text = "\n".join(rendered_blocks)
    if rendered_text and not rendered_text.endswith("\n"):
        rendered_text += "\n"
    if rendered_text:
        sys.stdout.write(rendered_text)
    if proc.stderr:
        sys.stderr.write(proc.stderr)

    if args.text:
        combined_text = "\n".join(part for part in (rendered_text.rstrip("\n"), proc.stderr.rstrip("\n")) if part)
        if combined_text:
            combined_text += "\n"
        text_path = Path(args.text)
        text_path.parent.mkdir(parents=True, exist_ok=True)
        text_path.write_text(combined_text, encoding="utf-8")

    # Distinguish hard compile/tool failures from lint violations (e.g. denied Clippy lints).
    outcome = _compliance.classify_analysis_outcome(
        [(proc.returncode, records)],
        error_rule_prefixes=("rustc-error",),
        error_rule_patterns=(ERROR_CODE_RE,),
    )

    crate_dir = Path(args.manifest_path).resolve().parent if args.manifest_path else Path.cwd().resolve()
    source_paths = (
        discover_crate_rust_sources(args.manifest_path, extra_args=args.extra_arg)
        if needs_compliance
        else []
    )
    source_labels = [
        str(p.resolve().relative_to(crate_dir)) if p.resolve().is_relative_to(crate_dir) else str(p)
        for p in source_paths
    ]
    suppression_entries = scan_rust_sources(source_paths, base_dir=crate_dir) if needs_compliance else []
    enabled_checks: set[str] | None = None
    if needs_compliance:
        enabled_checks = discover_enabled_lints(
            args.manifest_path,
            source_files=source_paths,
            clippy_args=args.clippy_arg,
            extra_args=args.extra_arg,
        )

    if needs_compliance and args.sarif:
        assert catalog is not None
        sarif_doc = build_sarif(
            records,
            taxonomy_catalog=catalog,
            suppression_entries=suppression_entries,
            permit_catalog=permit_catalog,
            as_of_date=eval_date_str,
            enabled_checks=enabled_checks,
        )
        sarif_path = Path(args.sarif)
        sarif_path.parent.mkdir(parents=True, exist_ok=True)
        sarif_path.write_text(json.dumps(sarif_doc, indent=2) + "\n", encoding="utf-8")

    if not outcome.allow_compliance_artifacts:
        if needs_matrix or args.deviation_register:
            print(
                f"ERROR: cargo clippy failed with compiler/tool error (exit {outcome.first_nonzero_rc}); "
                "refusing to write compliance matrix or deviation register artifacts.",
                file=sys.stderr,
            )
        return outcome.resolve_exit_code()

    dev_reg: dict[str, object] | None = None
    if needs_compliance:
        assert catalog is not None and suppression_manifest is not None
        if needs_matrix:
            matrix = build_compliance_matrix(
                records,
                catalog,
                suppression_manifest=suppression_manifest,
                suppression_entries=suppression_entries,
                manifest_path=args.manifest_path,
                sources=source_labels,
                enabled_checks=enabled_checks,
                analysis_error=False,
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

        dev_reg = build_deviation_register(
            suppression_manifest,
            suppression_entries,
            catalog,
            manifest_path=args.manifest_path,
            strict_mode=bool(args.strict_deviations),
            permit_catalog=permit_catalog,
            as_of_date=eval_date_str,
            enabled_checks=enabled_checks,
            records=records,
        )
        if args.deviation_register:
            dev_path = Path(args.deviation_register)
            dev_path.parent.mkdir(parents=True, exist_ok=True)
            dev_path.write_text(json.dumps(dev_reg, indent=2) + "\n", encoding="utf-8")

    has_mandatory_violation = False
    enforcement_failed = False
    missing_rationale_entries: list[dict[str, object]] = []
    if dev_reg is not None:
        mandatory_violations = dev_reg.get("mandatory_violations", [])
        if isinstance(mandatory_violations, list) and mandatory_violations:
            has_mandatory_violation = True
            for item in mandatory_violations:
                if item.get("source") == "preset":
                    print(
                        f"ERROR: preset suppression '{item['check_id']}' violates Mandatory rule(s): "
                        f"{'; '.join(item.get('validation_errors', []))}",
                        file=sys.stderr,
                    )
                else:
                    checks = ", ".join(str(c) for c in item.get("checks", ["*"]))
                    print(
                        f"ERROR: {item['file']}:{item['line']}: {item['directive']}({checks}) "
                        f"violates Mandatory rule(s): {'; '.join(item.get('validation_errors', []))}",
                        file=sys.stderr,
                    )

        raw_missing = dev_reg.get("missing_rationale", [])
        if isinstance(raw_missing, list):
            missing_rationale_entries = raw_missing

        if args.strict_deviations:
            for entry in missing_rationale_entries:
                checks = ", ".join(str(c) for c in entry.get("checks", ["*"]))
                reason_err = entry.get("rationale_error") or "lacks a substantive rationale"
                print(
                    f"ERROR: {entry['file']}:{entry['line']}: {entry['directive']}({checks}) "
                    f"{reason_err} (--strict-deviations).",
                    file=sys.stderr,
                )
                enforcement_failed = True
            for entry in dev_reg.get("stale_suppressions", []):
                print(
                    f"ERROR: {entry['file']}:{entry['line']}: stale suppression ({entry['kind']}): "
                    f"{entry['message']} (--strict-deviations).",
                    file=sys.stderr,
                )
                enforcement_failed = True

        if args.deviation_permits is not None or args.strict_deviations:
            flag_label = "--strict-deviations" if args.strict_deviations else "--deviation-permits"
            for entry in dev_reg.get("invalid_permits", []):
                if entry.get("source") == "preset":
                    print(
                        f"ERROR: preset suppression '{entry['check_id']}' failed permit validation: "
                        f"{'; '.join(entry.get('validation_errors', []))} ({flag_label}).",
                        file=sys.stderr,
                    )
                else:
                    checks = ", ".join(str(c) for c in entry.get("checks", ["*"]))
                    print(
                        f"ERROR: {entry['file']}:{entry['line']}: {entry['directive']}({checks}) "
                        f"failed permit validation ({entry.get('permit_status')}): "
                        f"{'; '.join(entry.get('validation_errors', []))} ({flag_label}).",
                        file=sys.stderr,
                    )
                enforcement_failed = True
            for entry in dev_reg.get("expired_permits", []):
                if entry.get("source") == "catalog":
                    print(
                        f"ERROR: {entry.get('reason', 'expired catalog permit')} ({flag_label}).",
                        file=sys.stderr,
                    )
                elif entry.get("source") == "preset":
                    print(
                        f"ERROR: preset suppression '{entry['check_id']}' references expired permit "
                        f"'{entry.get('permit_id')}' (expired {entry.get('expires_on')}) ({flag_label}).",
                        file=sys.stderr,
                    )
                else:
                    print(
                        f"ERROR: {entry['file']}:{entry['line']}: permit '{entry.get('permit_id')}' "
                        f"expired on {entry.get('expires_on')} ({flag_label}).",
                        file=sys.stderr,
                    )
                enforcement_failed = True
            for entry in dev_reg.get("stale_permits", []):
                print(
                    f"ERROR: stale deviation permit '{entry['permit_id']}' has zero matching source suppressions "
                    f"({flag_label}).",
                    file=sys.stderr,
                )
                enforcement_failed = True

    return outcome.resolve_exit_code(
        strict_deviations=bool(args.strict_deviations),
        has_missing_rationale=bool(missing_rationale_entries),
        has_mandatory_violation=has_mandatory_violation,
        has_deviation_error=enforcement_failed,
    )


if __name__ == "__main__":
    raise SystemExit(main())
