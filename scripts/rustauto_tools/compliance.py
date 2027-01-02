"""Shared ISO 26262-6 compliance report builders for clang-tidy and Clippy runners.

Zero external Python dependencies; provides deterministic SARIF 2.1.0,
compliance matrix (JSON/Markdown/CSV), taxonomy catalog loading, and
deviation register generation shared across C/C++ and Rust static analysis.
"""

from __future__ import annotations

from collections.abc import Iterable, Sequence
import csv
from dataclasses import dataclass
import datetime
import fnmatch
import io
import json
from pathlib import Path
import posixpath
import re

WILDCARD_CHECK_TOKENS: frozenset[str] = frozenset(
    {
        "*",
        "allow-all",
        "nolint-all",
        "warnings",
        "all",
        "clippy",
        "clippy::all",
        "clippy::correctness",
        "clippy::suspicious",
        "clippy::style",
        "clippy::complexity",
        "clippy::perf",
        "clippy::pedantic",
        "clippy::restriction",
        "clippy::nursery",
        "clippy::cargo",
        "unused",
        "nonstandard_style",
        "bad_style",
        "future_incompatible",
        "rust_2018_compatibility",
        "rust_2018_idioms",
        "rust_2021_compatibility",
        "rust_2024_compatibility",
        "keyword_idents",
        "let_underscore",
        "refining_impl_traits",
        "deprecated_safe",
        "unknown_or_malformed_diagnostic_attributes",
        "linker_messages",
        "tail_expr_drop_order",
        "edition_2024_expr_fragment_specifier",
    }
)

# Known Rust/Clippy lint groups that directly contain Mandatory taxonomy lints.
LINT_GROUP_MEMBERS: dict[str, frozenset[str]] = {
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
    "unused": frozenset(
        {
            "unused_must_use",
            "dead_code",
            "unreachable_code",
        }
    ),
}

GLOB_META_CHARS: frozenset[str] = frozenset({"*", "?", "[", "]"})

VALID_PERMIT_STATUSES: frozenset[str] = frozenset({"approved", "draft", "revoked"})

DEFAULT_PERMIT_ID_RE = re.compile(
    r"\b(?:DEV|PERMIT|PERM|WAIVER|DPR)-[A-Z0-9]+(?:-[A-Z0-9]+)*\b"
)
ISO_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")

MIN_RATIONALE_NON_WS_CHARS = 12
MIN_RATIONALE_WORDS = 2


def is_wildcard_check(check_id: str) -> bool:
    """Return True if check_id represents a wildcard/catch-all or lint-group suppression token."""
    token = check_id.strip()
    if token in WILDCARD_CHECK_TOKENS:
        return True
    if token.replace("-", "_") in WILDCARD_CHECK_TOKENS:
        return True
    return False


def _is_permit_wildcard_token(token: str) -> bool:
    """Return True if token is a wildcard, lint group, or glob pattern forbidden in deviation permits."""
    cleaned = token.strip()
    if is_wildcard_check(cleaned):
        return True
    return any(ch in GLOB_META_CHARS for ch in cleaned)


def _has_parent_traversal(raw_path: str) -> bool:
    """Return True if raw_path contains any '..' path segment."""
    parts = str(raw_path).replace("\\", "/").split("/")
    return any(part == ".." for part in parts)


def parse_as_of_date(value: str | datetime.date | None = None) -> datetime.date:
    """Parse an ISO YYYY-MM-DD evaluation date, defaulting to today when omitted."""
    if value is None:
        return datetime.date.today()
    if isinstance(value, datetime.datetime):
        return value.date()
    if isinstance(value, datetime.date):
        return value
    raw = str(value).strip()
    if not ISO_DATE_RE.match(raw):
        raise ValueError(f"Invalid --as-of-date '{value}': expected YYYY-MM-DD format")
    try:
        return datetime.date.fromisoformat(raw)
    except ValueError as exc:
        raise ValueError(f"Invalid --as-of-date '{value}': {exc}") from exc


def extract_permit_ids(
    rationale: str,
    known_permit_ids: Iterable[str] | None = None,
) -> list[str]:
    """Extract referenced deviation permit IDs from a rationale string in first-seen order."""
    found: list[str] = []
    seen: set[str] = set()
    if not rationale:
        return found

    if known_permit_ids:
        known_matches: list[tuple[int, str]] = []
        for pid in known_permit_ids:
            pid_str = str(pid).strip()
            if not pid_str:
                continue
            pattern = re.compile(rf"(?<![A-Za-z0-9_-]){re.escape(pid_str)}(?![A-Za-z0-9_-])")
            m = pattern.search(rationale)
            if m is not None:
                known_matches.append((m.start(), pid_str))
        known_matches.sort(key=lambda item: item[0])
        for _pos, pid_str in known_matches:
            if pid_str not in seen:
                seen.add(pid_str)
                found.append(pid_str)

    for m in DEFAULT_PERMIT_ID_RE.finditer(rationale):
        token = m.group(0)
        if token not in seen:
            seen.add(token)
            found.append(token)

    return found


def validate_rationale(
    rationale: str,
    *,
    min_non_ws: int = MIN_RATIONALE_NON_WS_CHARS,
    min_words: int = MIN_RATIONALE_WORDS,
    known_permit_ids: Iterable[str] | None = None,
) -> dict[str, object]:
    """Validate that a suppression rationale is substantive and extract referenced permit IDs.

    Requires at least ``min_non_ws`` non-whitespace characters and ``min_words`` alphanumeric words.
    """
    text = " ".join(str(rationale or "").strip().split())
    non_ws_count = sum(1 for ch in text if not ch.isspace())
    words = [tok for tok in text.split() if any(ch.isalnum() for ch in tok)]
    word_count = len(words)
    is_valid = non_ws_count >= min_non_ws and word_count >= min_words
    permit_ids = extract_permit_ids(text, known_permit_ids=known_permit_ids)
    if is_valid:
        reason = ""
    elif not text:
        reason = "missing rationale"
    else:
        reason = (
            f"insufficient rationale ({non_ws_count} non-whitespace chars, {word_count} words; "
            f"minimum {min_non_ws} non-whitespace characters and {min_words} words required)"
        )
    return {
        "valid": is_valid,
        "rationale": text,
        "non_ws_chars": non_ws_count,
        "word_count": word_count,
        "permit_ids": permit_ids,
        "reason": reason,
    }


def _iter_all_mandatory_rules(
    taxonomy_catalog: dict[str, object],
    checks_field: str | None = None,
) -> list[tuple[str, str, list[str]]]:
    """Return (standard, rule_id, mapped_checks) for ALL Mandatory rules in taxonomy_catalog."""
    results: list[tuple[str, str, list[str]]] = []
    raw_taxonomies = taxonomy_catalog.get("taxonomies", [])
    if not isinstance(raw_taxonomies, list):
        return results
    candidate_fields = [checks_field] if checks_field else ["clang_tidy_checks", "clippy_lints"]
    for tax in raw_taxonomies:
        if not isinstance(tax, dict):
            continue
        std_name = str(tax.get("name", ""))
        raw_taxa = tax.get("taxa", [])
        if not isinstance(raw_taxa, list):
            continue
        for taxon in raw_taxa:
            if not isinstance(taxon, dict):
                continue
            if str(taxon.get("category", "")) != "Mandatory":
                continue
            mapped: list[str] = []
            for field in candidate_fields:
                raw_checks = taxon.get(field)
                if isinstance(raw_checks, list):
                    mapped = [str(c) for c in raw_checks if isinstance(c, str)]
                    if mapped:
                        break
            results.append((std_name, str(taxon.get("id", "")), mapped))
    return results


def _find_permit_mandatory_hits(
    permit: dict[str, object],
    taxonomy_catalog: dict[str, object],
    *,
    checks_field: str | None = None,
) -> list[dict[str, str]]:
    """Return Mandatory taxonomy rules targeted by permit['rules'] or permit['checks']."""
    all_mandatory = _iter_all_mandatory_rules(taxonomy_catalog, checks_field=checks_field)
    if not all_mandatory:
        return []
    permit_rules = {str(r).strip() for r in permit.get("rules", [])} if isinstance(permit.get("rules"), list) else set()
    permit_checks = [str(c).strip() for c in permit.get("checks", [])] if isinstance(permit.get("checks"), list) else []

    hits: list[dict[str, str]] = []
    seen: set[tuple[str, str]] = set()
    for std_name, rule_id, mapped_checks in all_mandatory:
        matched = (
            rule_id in permit_rules
            or f"{std_name}:{rule_id}" in permit_rules
        )
        if not matched and permit_checks and mapped_checks:
            for pat in permit_checks:
                norm_pat = pat.replace("-", "_")
                group_members = LINT_GROUP_MEMBERS.get(pat) or LINT_GROUP_MEMBERS.get(norm_pat)
                if group_members and any(chk in group_members for chk in mapped_checks):
                    matched = True
                    break
                if any(check_matches_pattern(chk, pat) for chk in mapped_checks):
                    matched = True
                    break
        if matched:
            key = (std_name, rule_id)
            if key not in seen:
                seen.add(key)
                hits.append({"standard": std_name, "rule_id": rule_id})
    return hits


def validate_permits_against_taxonomy(
    permit_catalog: dict[str, object],
    taxonomy_catalog: dict[str, object],
    *,
    checks_field: str | None = None,
    source_label: str = "deviation permit catalog",
) -> None:
    """Reject any deviation permit that targets a Mandatory rule or Mandatory check."""
    raw_permits = permit_catalog.get("permits", [])
    if not isinstance(raw_permits, list):
        return
    for item in raw_permits:
        if not isinstance(item, dict):
            continue
        pid = str(item.get("permit_id", ""))
        mand_hits = _find_permit_mandatory_hits(item, taxonomy_catalog, checks_field=checks_field)
        if mand_hits:
            labels = ", ".join(f"{h['standard']}:{h['rule_id']}" for h in mand_hits)
            raise ValueError(
                f"Invalid {source_label}: permit '{pid}' must not authorize Mandatory rule(s): {labels}"
            )


def load_deviation_permits(
    path: str | Path,
    *,
    taxonomy_catalog: dict[str, object] | None = None,
    checks_field: str | None = None,
) -> dict[str, object]:
    """Load and validate a version-controlled JSON deviation permit catalog."""
    p = Path(path)
    data = load_json_dict(p, "deviation permit catalog")
    raw_permits = data.get("permits")
    if not isinstance(raw_permits, list):
        raise ValueError(f"Invalid deviation permit catalog '{p}': expected a 'permits' list")

    validated_permits: list[dict[str, object]] = []
    seen_ids: set[str] = set()
    for idx, item in enumerate(raw_permits):
        if not isinstance(item, dict):
            raise ValueError(f"Invalid deviation permit catalog '{p}': permits[{idx}] must be an object")

        permit_id = item.get("permit_id")
        if not isinstance(permit_id, str) or not permit_id.strip():
            raise ValueError(f"Invalid deviation permit catalog '{p}': permits[{idx}] missing non-empty 'permit_id'")
        permit_id = permit_id.strip()
        if permit_id in seen_ids:
            raise ValueError(f"Invalid deviation permit catalog '{p}': duplicate permit_id '{permit_id}'")
        seen_ids.add(permit_id)

        status = item.get("status")
        if not isinstance(status, str) or status not in VALID_PERMIT_STATUSES:
            raise ValueError(
                f"Invalid deviation permit catalog '{p}': permit '{permit_id}' has invalid status {status!r} "
                f"(expected one of {sorted(VALID_PERMIT_STATUSES)})"
            )

        raw_rules = item.get("rules")
        raw_checks = item.get("checks")
        if raw_rules is not None and (
            not isinstance(raw_rules, list) or not all(isinstance(r, str) and r.strip() for r in raw_rules)
        ):
            raise ValueError(
                f"Invalid deviation permit catalog '{p}': permit '{permit_id}' 'rules' must be a list of non-empty strings"
            )
        if raw_checks is not None and (
            not isinstance(raw_checks, list) or not all(isinstance(c, str) and c.strip() for c in raw_checks)
        ):
            raise ValueError(
                f"Invalid deviation permit catalog '{p}': permit '{permit_id}' 'checks' must be a list of non-empty strings"
            )
        rules_list = [r.strip() for r in raw_rules] if isinstance(raw_rules, list) else []
        checks_list = [c.strip() for c in raw_checks] if isinstance(raw_checks, list) else []
        if not rules_list and not checks_list:
            raise ValueError(
                f"Invalid deviation permit catalog '{p}': permit '{permit_id}' must specify non-empty 'rules' or 'checks'"
            )
        for tok in rules_list:
            if _is_permit_wildcard_token(tok):
                raise ValueError(
                    f"Invalid deviation permit catalog '{p}': permit '{permit_id}' must not use wildcard or lint-group token '{tok}' in 'rules'"
                )
        for tok in checks_list:
            if _is_permit_wildcard_token(tok):
                raise ValueError(
                    f"Invalid deviation permit catalog '{p}': permit '{permit_id}' must not use wildcard or lint-group token '{tok}' in 'checks'"
                )

        raw_scope = item.get("scope")
        if (
            not isinstance(raw_scope, list)
            or not raw_scope
            or not all(isinstance(s, str) and s.strip() for s in raw_scope)
        ):
            raise ValueError(
                f"Invalid deviation permit catalog '{p}': permit '{permit_id}' must specify a non-empty 'scope' list of file globs"
            )
        scope_list = [s.strip() for s in raw_scope]
        for sc in scope_list:
            if _has_parent_traversal(sc):
                raise ValueError(
                    f"Invalid deviation permit catalog '{p}': permit '{permit_id}' scope '{sc}' must not contain '..' path traversal"
                )

        approver = item.get("approver")
        if not isinstance(approver, str) or not approver.strip():
            raise ValueError(
                f"Invalid deviation permit catalog '{p}': permit '{permit_id}' missing non-empty 'approver'"
            )

        parsed_dates: dict[str, datetime.date] = {}
        for date_field in ("approved_date", "expires_on"):
            raw_date = item.get(date_field)
            if not isinstance(raw_date, str) or not ISO_DATE_RE.match(raw_date.strip()):
                raise ValueError(
                    f"Invalid deviation permit catalog '{p}': permit '{permit_id}' has invalid '{date_field}' {raw_date!r} (expected YYYY-MM-DD)"
                )
            try:
                parsed_dates[date_field] = datetime.date.fromisoformat(raw_date.strip())
            except ValueError as exc:
                raise ValueError(
                    f"Invalid deviation permit catalog '{p}': permit '{permit_id}' has invalid '{date_field}': {exc}"
                ) from exc
        if parsed_dates["approved_date"] > parsed_dates["expires_on"]:
            raise ValueError(
                f"Invalid deviation permit catalog '{p}': permit '{permit_id}' has approved_date "
                f"'{parsed_dates['approved_date'].isoformat()}' after expires_on '{parsed_dates['expires_on'].isoformat()}'"
            )

        justification = item.get("justification")
        if not isinstance(justification, str) or not justification.strip():
            raise ValueError(
                f"Invalid deviation permit catalog '{p}': permit '{permit_id}' missing non-empty 'justification'"
            )

        validated_permits.append(
            {
                "permit_id": permit_id,
                "status": status,
                "rules": rules_list,
                "checks": checks_list,
                "scope": scope_list,
                "approver": approver.strip(),
                "approved_date": parsed_dates["approved_date"].isoformat(),
                "expires_on": parsed_dates["expires_on"].isoformat(),
                "justification": justification.strip(),
            }
        )

    catalog_obj: dict[str, object] = {
        "schema_version": str(data.get("schema_version", "1.0.0")),
        "base_dir": str(p.resolve().parent),
        "permits": validated_permits,
    }
    if taxonomy_catalog is not None:
        validate_permits_against_taxonomy(
            catalog_obj,
            taxonomy_catalog,
            checks_field=checks_field,
            source_label=f"deviation permit catalog '{p}'",
        )
    return catalog_obj


def _glob_segment_to_regex(segment: str) -> str:
    """Translate a single path segment glob (*, ?, [...]) to a regex that never crosses '/'."""
    out: list[str] = []
    i = 0
    n = len(segment)
    while i < n:
        ch = segment[i]
        if ch == "*":
            out.append("[^/]*")
            i += 1
        elif ch == "?":
            out.append("[^/]")
            i += 1
        elif ch == "[":
            j = i + 1
            if j < n and segment[j] in ("!", "^"):
                j += 1
            if j < n and segment[j] == "]":
                j += 1
            while j < n and segment[j] != "]":
                j += 1
            if j >= n:
                out.append(re.escape(ch))
                i += 1
            else:
                body = segment[i + 1 : j]
                if body.startswith("!"):
                    body = "^" + body[1:]
                if body.startswith("^"):
                    # Negated character class must also exclude '/'.
                    out.append(f"[{body}/]")
                else:
                    body_no_slash = body.replace("/", "")
                    if not body_no_slash:
                        out.append(r"(?!)")
                    else:
                        out.append(f"[{body_no_slash}]")
                i = j + 1
        else:
            out.append(re.escape(ch))
            i += 1
    return "".join(out)


def _compile_scope_glob(raw_pat: str) -> tuple[bool, re.Pattern[str]] | None:
    """Compile a scope glob into (is_absolute, regex) with segment-aware '*' and '**' support."""
    pat = str(raw_pat).replace("\\", "/").strip()
    if not pat or _has_parent_traversal(pat):
        return None
    is_abs = pat.startswith("/")
    if not is_abs:
        while pat.startswith("./"):
            pat = pat[2:]
    if not pat:
        return None
    segments = [seg for seg in pat.split("/") if seg and seg != "."]
    if not segments:
        return None

    regex_parts: list[str] = ["^"]
    if is_abs:
        regex_parts.append("/")
    for idx, seg in enumerate(segments):
        is_last = idx == len(segments) - 1
        if seg == "**":
            if is_last:
                if idx > 0 and not (len(regex_parts) == 2 and is_abs):
                    regex_parts.append("(?:.+)?")
                else:
                    regex_parts.append(".+")
            else:
                regex_parts.append("(?:[^/]+/)*")
        else:
            regex_parts.append(_glob_segment_to_regex(seg))
            if not is_last:
                regex_parts.append("/")
    regex_parts.append("$")
    return is_abs, re.compile("".join(regex_parts))


def _file_matches_scope(
    file_path: str,
    scope_globs: list[str],
    *,
    scope_root: str | Path | Iterable[str | Path] | None = None,
) -> bool:
    """Return True if file_path matches any scope glob without '..', '*' crossing '/', or suffix matching."""
    raw = str(file_path).replace("\\", "/").strip()
    if not raw:
        return False
    is_file_abs = raw.startswith("/")
    norm_file = posixpath.normpath(raw)
    if norm_file in ("", ".", "..") or norm_file.startswith("../"):
        return False

    rel_candidates: list[str] = []
    if not is_file_abs:
        rel_candidates.append(norm_file)
    else:
        roots: list[Path] = []
        if scope_root is None:
            roots.append(Path.cwd().resolve())
        elif isinstance(scope_root, (str, Path)):
            roots.append(Path(scope_root).resolve())
        else:
            for item in scope_root:
                resolved_root = Path(item).resolve()
                if resolved_root not in roots:
                    roots.append(resolved_root)
        resolved_file = Path(norm_file).resolve()
        for root in roots:
            try:
                rel = resolved_file.relative_to(root).as_posix()
                if rel and rel != "." and not rel.startswith("../") and rel not in rel_candidates:
                    rel_candidates.append(rel)
            except ValueError:
                continue

    for raw_pat in scope_globs:
        compiled = _compile_scope_glob(raw_pat)
        if compiled is None:
            continue
        is_pat_abs, pat_re = compiled
        if is_pat_abs:
            if is_file_abs and pat_re.match(norm_file):
                return True
        else:
            for cand in rel_candidates:
                if pat_re.match(cand):
                    return True
    return False


def _iter_enforceable_mandatory_rules(
    taxonomy_catalog: dict[str, object],
    checks_field: str | None = None,
) -> list[tuple[str, str, list[str]]]:
    """Return (standard, rule_id, mapped_checks) for all enforceable Mandatory rules in taxonomy_catalog."""
    results: list[tuple[str, str, list[str]]] = []
    raw_taxonomies = taxonomy_catalog.get("taxonomies", [])
    if not isinstance(raw_taxonomies, list):
        return results
    candidate_fields = [checks_field] if checks_field else ["clang_tidy_checks", "clippy_lints"]
    for tax in raw_taxonomies:
        if not isinstance(tax, dict):
            continue
        std_name = str(tax.get("name", ""))
        raw_taxa = tax.get("taxa", [])
        if not isinstance(raw_taxa, list):
            continue
        for taxon in raw_taxa:
            if not isinstance(taxon, dict):
                continue
            if str(taxon.get("category", "")) != "Mandatory":
                continue
            coverage = str(taxon.get("coverage", "enforced"))
            if coverage in ("external_analyzer_required", "manual_review_required"):
                continue
            mapped: list[str] = []
            for field in candidate_fields:
                raw_checks = taxon.get(field)
                if isinstance(raw_checks, list):
                    mapped = [str(c) for c in raw_checks if isinstance(c, str)]
                    if mapped:
                        break
            if mapped:
                results.append((std_name, str(taxon.get("id", "")), mapped))
    return results


def _find_mandatory_rule_hits(
    check_patterns: list[str],
    taxonomy_catalog: dict[str, object],
    *,
    enabled_checks: set[str] | frozenset[str] | None = None,
    checks_field: str | None = None,
) -> list[dict[str, str]]:
    """Return Mandatory taxonomy rules violated by check_patterns (including wildcard suppressions)."""
    mandatory_rules = _iter_enforceable_mandatory_rules(taxonomy_catalog, checks_field=checks_field)
    if not mandatory_rules:
        return []

    has_wildcard = any(is_wildcard_check(str(pat)) for pat in check_patterns)
    explicit_patterns = [str(pat) for pat in check_patterns if not is_wildcard_check(str(pat))]
    expanded_group_lints: set[str] = set()
    for pat in check_patterns:
        raw_pat = str(pat).strip()
        members = LINT_GROUP_MEMBERS.get(raw_pat) or LINT_GROUP_MEMBERS.get(raw_pat.replace("-", "_"))
        if members:
            expanded_group_lints.update(members)

    hits: list[dict[str, str]] = []
    seen: set[tuple[str, str]] = set()
    for std_name, rule_id, mapped_checks in mandatory_rules:
        rule_enabled = (
            True
            if enabled_checks is None
            else any(chk in enabled_checks for chk in mapped_checks)
        )
        matched = False
        if has_wildcard and rule_enabled:
            matched = True
        elif expanded_group_lints and any(chk in expanded_group_lints for chk in mapped_checks):
            matched = True
        elif explicit_patterns and any(
            check_matches_pattern(chk, pat)
            for pat in explicit_patterns
            for chk in mapped_checks
        ):
            matched = True

        if matched:
            key = (std_name, rule_id)
            if key not in seen:
                seen.add(key)
                hits.append({"standard": std_name, "rule_id": rule_id})
    return hits


def _permit_covers_checks(
    permit: dict[str, object],
    check_list: list[str],
    taxonomy_catalog: dict[str, object],
) -> bool:
    """Return True if every check in check_list is explicitly covered by permit['checks'] or permit['rules']."""
    if not check_list:
        return False
    raw_checks = [str(c).strip() for c in permit.get("checks", [])] if isinstance(permit.get("checks"), list) else []
    raw_rules = [str(r).strip() for r in permit.get("rules", [])] if isinstance(permit.get("rules"), list) else []
    permit_checks = {c for c in raw_checks if c and not _is_permit_wildcard_token(c)}
    permit_rules = {r for r in raw_rules if r and not _is_permit_wildcard_token(r)}
    raw_checks_map = taxonomy_catalog.get("checks", {})
    checks_map = raw_checks_map if isinstance(raw_checks_map, dict) else {}

    for chk in check_list:
        cleaned = str(chk).strip()
        if not cleaned or _is_permit_wildcard_token(cleaned):
            return False
        if cleaned in permit_checks:
            continue
        if permit_rules:
            raw_mapped = checks_map.get(cleaned, [])
            mapped = [m for m in raw_mapped if isinstance(m, dict)] if isinstance(raw_mapped, list) else []
            if any(
                str(m.get("rule_id", "")) in permit_rules
                or f"{m.get('taxonomy', '')}:{m.get('rule_id', '')}" in permit_rules
                for m in mapped
            ):
                continue
        return False
    return True


def _build_permit_index(permit_catalog: dict[str, object] | None) -> dict[str, dict[str, object]]:
    """Index permit_catalog['permits'] by permit_id."""
    if not permit_catalog:
        return {}
    raw = permit_catalog.get("permits", [])
    if not isinstance(raw, list):
        return {}
    return {
        str(p["permit_id"]): p
        for p in raw
        if isinstance(p, dict) and p.get("permit_id")
    }


def evaluate_inline_suppression(
    entry: dict[str, object],
    taxonomy_catalog: dict[str, object],
    *,
    permit_catalog: dict[str, object] | None = None,
    as_of_date: str | datetime.date | None = None,
    enabled_checks: set[str] | frozenset[str] | None = None,
    checks_field: str | None = None,
) -> dict[str, object]:
    """Evaluate a single inline suppression for Mandatory blocking, rationale, and permit validity."""
    checks_raw = entry.get("checks", ["*"])
    check_list = [str(c) for c in checks_raw] if isinstance(checks_raw, list) and checks_raw else ["*"]
    file_path = str(entry.get("file", ""))
    rationale = str(entry.get("rationale", ""))

    permit_index = _build_permit_index(permit_catalog)
    eval_date = parse_as_of_date(as_of_date)

    rat_info = validate_rationale(rationale, known_permit_ids=permit_index.keys() or None)
    has_rationale = bool(rat_info["valid"])
    rationale_error = str(rat_info["reason"])
    cited_permit_ids = [str(p) for p in rat_info["permit_ids"]]

    mandatory_hits = _find_mandatory_rule_hits(
        check_list,
        taxonomy_catalog,
        enabled_checks=enabled_checks,
        checks_field=checks_field,
    )
    is_mandatory_violation = bool(mandatory_hits)

    permit_id: str | None = cited_permit_ids[0] if cited_permit_ids else None
    approver: str | None = None
    expires_on: str | None = None
    permit_status = "not_configured"
    validation_errors: list[str] = []
    matched_catalog_permit_ids: list[str] = []

    if is_mandatory_violation:
        rule_labels = ", ".join(f"{h['standard']}:{h['rule_id']}" for h in mandatory_hits)
        validation_errors.append(f"suppression of Mandatory rule(s) is forbidden: {rule_labels}")
        permit_status = "mandatory_forbidden"

    if not has_rationale:
        validation_errors.append(rationale_error)

    if permit_catalog is not None:
        raw_base = permit_catalog.get("base_dir")
        scope_roots: list[Path] = []
        if isinstance(raw_base, str) and raw_base.strip():
            scope_roots.append(Path(raw_base))
        scope_roots.append(Path.cwd())
        scope_root: list[Path] = scope_roots
        if not cited_permit_ids:
            if not is_mandatory_violation:
                permit_status = "missing"
            validation_errors.append("no deviation permit ID referenced in rationale")
        else:
            chosen_permit: dict[str, object] | None = None
            chosen_pid: str | None = None
            chosen_status = "unknown"
            chosen_errors: list[str] = []
            chosen_matched_target = False

            for pid in cited_permit_ids:
                p_obj = permit_index.get(pid)
                if p_obj is None:
                    if chosen_permit is None and not chosen_errors:
                        chosen_status = "unknown"
                        chosen_errors = [f"permit '{pid}' not found in deviation permit catalog"]
                    continue

                p_status = str(p_obj["status"])
                p_approved = datetime.date.fromisoformat(str(p_obj["approved_date"]))
                p_expires = datetime.date.fromisoformat(str(p_obj["expires_on"]))
                p_errors: list[str] = []
                cand_status = "approved"

                # Defense-in-depth: reject in-memory permits with wildcards or Mandatory targets.
                raw_p_checks = p_obj.get("checks", []) if isinstance(p_obj.get("checks"), list) else []
                raw_p_rules = p_obj.get("rules", []) if isinstance(p_obj.get("rules"), list) else []
                if any(_is_permit_wildcard_token(str(tok)) for tok in [*raw_p_checks, *raw_p_rules]):
                    cand_status = "invalid_permit"
                    p_errors.append(f"permit '{pid}' contains forbidden wildcard or lint-group token")
                p_mand_hits = _find_permit_mandatory_hits(p_obj, taxonomy_catalog, checks_field=checks_field)
                if p_mand_hits:
                    cand_status = "mandatory_forbidden"
                    p_mand_labels = ", ".join(f"{h['standard']}:{h['rule_id']}" for h in p_mand_hits)
                    p_errors.append(f"permit '{pid}' targets Mandatory rule(s): {p_mand_labels}")

                if p_status == "revoked":
                    if cand_status == "approved":
                        cand_status = "revoked"
                    p_errors.append(f"permit '{pid}' is revoked")
                elif p_status != "approved":
                    if cand_status == "approved":
                        cand_status = p_status
                    p_errors.append(f"permit '{pid}' has status '{p_status}' (must be 'approved')")

                if p_approved > p_expires:
                    if cand_status == "approved":
                        cand_status = "invalid_date_range"
                    p_errors.append(
                        f"permit '{pid}' has invalid date range (approved_date {p_obj['approved_date']} > expires_on {p_obj['expires_on']})"
                    )
                elif eval_date < p_approved:
                    if cand_status == "approved":
                        cand_status = "not_yet_effective"
                    p_errors.append(
                        f"permit '{pid}' is not effective until {p_obj['approved_date']} (as of {eval_date.isoformat()})"
                    )
                elif eval_date > p_expires:
                    if cand_status == "approved":
                        cand_status = "expired"
                    p_errors.append(f"permit '{pid}' expired on {p_obj['expires_on']} (as of {eval_date.isoformat()})")

                scope_ok = _file_matches_scope(file_path, list(p_obj.get("scope", [])), scope_root=scope_root)
                if not scope_ok:
                    if cand_status == "approved":
                        cand_status = "out_of_scope"
                    p_errors.append(f"file '{file_path}' is outside permit '{pid}' scope {p_obj['scope']}")

                checks_ok = _permit_covers_checks(p_obj, check_list, taxonomy_catalog)
                if not checks_ok:
                    if cand_status == "approved":
                        cand_status = "rule_mismatch"
                    p_errors.append(f"checks {check_list} are not authorized by permit '{pid}'")

                matched_target = scope_ok and checks_ok

                if not p_errors:
                    chosen_permit = p_obj
                    chosen_pid = pid
                    chosen_status = "approved"
                    chosen_errors = []
                    chosen_matched_target = True
                    permit_id = pid
                    break
                if chosen_permit is None:
                    chosen_permit = p_obj
                    chosen_pid = pid
                    chosen_status = cand_status
                    chosen_errors = p_errors
                    chosen_matched_target = matched_target
                    permit_id = pid

            if chosen_permit is not None:
                approver = str(chosen_permit["approver"])
                expires_on = str(chosen_permit["expires_on"])
                if chosen_pid is not None and chosen_matched_target:
                    matched_catalog_permit_ids.append(chosen_pid)
            if not is_mandatory_violation:
                permit_status = chosen_status
            validation_errors.extend(chosen_errors)

    # Determine SARIF suppression status: accepted ONLY when rationale, Mandatory guard, and permit all pass.
    if is_mandatory_violation:
        sarif_status = "rejected"
    elif permit_status in (
        "revoked",
        "expired",
        "not_yet_effective",
        "invalid_date_range",
        "invalid_permit",
        "mandatory_forbidden",
        "out_of_scope",
        "rule_mismatch",
        "unknown",
    ):
        sarif_status = "rejected"
    elif permit_status in ("missing", "draft") or not has_rationale:
        sarif_status = "underReview"
    else:
        sarif_status = "accepted"

    return {
        "has_rationale": has_rationale,
        "rationale_error": rationale_error,
        "cited_permit_ids": cited_permit_ids,
        "matched_catalog_permit_ids": matched_catalog_permit_ids,
        "mandatory_violation": is_mandatory_violation,
        "mandatory_rules": mandatory_hits,
        "permit_id": permit_id,
        "approver": approver,
        "expires_on": expires_on,
        "permit_status": permit_status,
        "validation_errors": validation_errors,
        "sarif_status": sarif_status,
    }


def load_json_dict(path: Path, label: str) -> dict[str, object]:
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
    *,
    fallback_paths: list[Path] | None = None,
) -> dict[str, object]:
    """Load a versioned rule-taxonomy JSON catalog.

    Raises FileNotFoundError or ValueError when an explicit path is missing or invalid.
    Falls back to an empty schema only when path is omitted and auto-discovery finds nothing.
    """
    if path is not None:
        return load_json_dict(Path(path), "taxonomy catalog")
    for cand in fallback_paths or []:
        if cand.is_file():
            return load_json_dict(cand, "taxonomy catalog")
    return {
        "schema_version": "1.0.0",
        "taxonomies": [],
        "checks": {},
        "family_fallbacks": {},
    }


def load_suppression_manifest(
    path: str | Path | None = None,
    *,
    fallback_paths: list[Path] | None = None,
) -> dict[str, object]:
    """Load a preset suppression manifest JSON if present.

    Raises FileNotFoundError or ValueError when an explicit path is missing or invalid.
    Falls back to an empty schema only when path is omitted and auto-discovery finds nothing.
    """
    if path is not None:
        return load_json_dict(Path(path), "suppression manifest")
    for cand in fallback_paths or []:
        if cand.is_file():
            return load_json_dict(cand, "suppression manifest")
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
    """Map a tool check/lint ID to standard taxonomy rules (exact or family fallback)."""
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


def check_matches_pattern(check_id: str, pattern: str) -> bool:
    """Return True if check_id matches a literal or glob pattern."""
    if pattern == check_id:
        return True
    return fnmatch.fnmatchcase(check_id, pattern)


def build_sarif_taxonomies(
    catalog: dict[str, object],
    *,
    default_info_uri: str = "https://clang.llvm.org/extra/clang-tidy/",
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
            "informationUri": str(tax.get("informationUri", default_info_uri)),
            "taxa": sarif_taxa,
        }
        sarif_taxonomies.append(tax_component)
        supported_taxonomies.append({"name": tax_name, "index": tax_idx})

    return sarif_taxonomies, supported_taxonomies, taxon_index_map


def build_sarif(
    records: list[dict[str, object]],
    *,
    tool_name: str,
    tool_version: str,
    tool_info_uri: str,
    rule_desc_prefix: str,
    taxonomy_catalog: dict[str, object],
    inline_suppressions: list[dict[str, object]] | None = None,
    wildcard_rule_id: str = "nolint-all",
    default_directive: str = "NOLINT",
    missing_justification: str = "Missing rationale comment",
    permit_catalog: dict[str, object] | None = None,
    as_of_date: str | datetime.date | None = None,
    enabled_checks: set[str] | frozenset[str] | None = None,
    checks_field: str | None = None,
) -> dict[str, object]:
    """Build a SARIF 2.1.0 document enriched with taxonomies, relationships, and suppressions."""
    sarif_taxonomies, supported_taxonomies, taxon_index_map = build_sarif_taxonomies(
        taxonomy_catalog,
        default_info_uri=tool_info_uri,
    )

    supp_list = list(inline_suppressions) if inline_suppressions else []

    rule_id_set: set[str] = {str(r["rule_id"]) for r in records}
    for entry in supp_list:
        checks = entry.get("checks", ["*"])
        if isinstance(checks, list) and checks:
            primary_check = str(checks[0])
            rule_id_set.add(wildcard_rule_id if primary_check == "*" else primary_check)
    rule_ids = sorted(rule_id_set)

    rules: list[dict[str, object]] = []
    for rid in rule_ids:
        rule_obj: dict[str, object] = {
            "id": rid,
            "name": rid,
            "shortDescription": {"text": f"{rule_desc_prefix} {rid}"},
        }
        relationships: list[dict[str, object]] = []
        for mapping in resolve_check_mappings(rid, taxonomy_catalog):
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

    for entry in supp_list:
        checks = entry.get("checks", ["*"])
        check_list = [str(c) for c in checks] if isinstance(checks, list) and checks else ["*"]
        primary_rule = wildcard_rule_id if is_wildcard_check(check_list[0]) else check_list[0]
        directive = str(entry.get("directive", default_directive))
        rationale = str(entry.get("rationale", ""))
        eval_info = evaluate_inline_suppression(
            entry,
            taxonomy_catalog,
            permit_catalog=permit_catalog,
            as_of_date=as_of_date,
            enabled_checks=enabled_checks,
            checks_field=checks_field,
        )
        has_rationale = bool(eval_info["has_rationale"])
        sarif_status = str(eval_info["sarif_status"])
        validation_errors = [str(e) for e in eval_info["validation_errors"]]
        if sarif_status == "accepted":
            justification = rationale
        elif validation_errors:
            justification = f"{rationale} ({'; '.join(validation_errors)})" if rationale else "; ".join(validation_errors)
        else:
            justification = rationale if has_rationale else missing_justification
        suppression_obj: dict[str, object] = {
            "kind": "inSource",
            "status": sarif_status,
            "justification": justification,
        }
        if eval_info["permit_id"] is not None or permit_catalog is not None or eval_info["mandatory_violation"]:
            suppression_obj["properties"] = {
                "permit_id": eval_info["permit_id"],
                "approver": eval_info["approver"],
                "expires_on": eval_info["expires_on"],
                "permit_status": eval_info["permit_status"],
                "mandatory_violation": eval_info["mandatory_violation"],
            }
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
                "suppressions": [suppression_obj],
            }
        )

    driver: dict[str, object] = {
        "name": tool_name,
        "version": tool_version,
        "informationUri": tool_info_uri,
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


def has_parse_or_tool_error(
    records: Sequence[dict[str, object]],
    *,
    error_rule_prefixes: tuple[str, ...] = ("clang-diagnostic",),
    error_rule_patterns: tuple[re.Pattern[str], ...] = (),
) -> bool:
    """Return True if parsed diagnostics include a compiler/parse error."""
    for rec in records:
        if str(rec.get("level", "")) != "error":
            continue
        rid = str(rec.get("rule_id", ""))
        if any(rid.startswith(prefix) for prefix in error_rule_prefixes):
            return True
        if any(pattern.match(rid) for pattern in error_rule_patterns):
            return True
    return False


@dataclass(frozen=True)
class AnalysisOutcome:
    """Classification of a static analysis run for compliance artifact gating."""

    first_nonzero_rc: int
    hard_analysis_error: bool
    has_parse_error: bool
    has_silent_worker_failure: bool
    suppression_scan_error: bool

    @property
    def allow_compliance_artifacts(self) -> bool:
        """Return True when compliance matrices and deviation registers may be written."""
        return not self.hard_analysis_error

    def resolve_exit_code(
        self,
        *,
        strict_deviations: bool = False,
        has_missing_rationale: bool = False,
        has_mandatory_violation: bool = False,
        has_deviation_error: bool = False,
    ) -> int:
        """Return the final process exit code for this analysis outcome."""
        if self.hard_analysis_error:
            if self.first_nonzero_rc != 0:
                return self.first_nonzero_rc
            if self.suppression_scan_error:
                return 2
            return 1
        if self.first_nonzero_rc != 0:
            return self.first_nonzero_rc
        if has_mandatory_violation or has_deviation_error:
            return 1
        if strict_deviations and has_missing_rationale:
            return 1
        return 0


def classify_analysis_outcome(
    worker_outcomes: Sequence[tuple[int, Sequence[dict[str, object]]]],
    *,
    error_rule_prefixes: tuple[str, ...] = ("clang-diagnostic",),
    error_rule_patterns: tuple[re.Pattern[str], ...] = (),
    suppression_scan_error: bool = False,
) -> AnalysisOutcome:
    """Classify worker return codes and diagnostics into hard errors vs. lint violations.

    A run is classified as a hard analysis error (blocking compliance matrix and
    deviation register emission) when any of the following holds:
    - Any worker emitted a compiler/parse error diagnostic.
    - Any worker exited non-zero without any "error"-level diagnostics (tool crash/misconfiguration).
    - Inline suppression scanning failed.
    """
    first_nonzero_rc = 0
    has_parse_error = False
    has_silent_worker_failure = False

    for rc, records in worker_outcomes:
        if rc != 0 and first_nonzero_rc == 0:
            first_nonzero_rc = rc
        if has_parse_or_tool_error(
            records,
            error_rule_prefixes=error_rule_prefixes,
            error_rule_patterns=error_rule_patterns,
        ):
            has_parse_error = True
        if rc != 0 and not any(str(rec.get("level", "")) == "error" for rec in records):
            has_silent_worker_failure = True

    hard_analysis_error = bool(
        has_parse_error or has_silent_worker_failure or suppression_scan_error
    )
    return AnalysisOutcome(
        first_nonzero_rc=first_nonzero_rc,
        hard_analysis_error=hard_analysis_error,
        has_parse_error=has_parse_error,
        has_silent_worker_failure=has_silent_worker_failure,
        suppression_scan_error=bool(suppression_scan_error),
    )


def _make_summary_bucket(include_manual_review: bool) -> dict[str, int]:
    bucket = {
        "total_rules": 0,
        "pass": 0,
        "partially_checked": 0,
        "fail": 0,
        "suppressed": 0,
        "not_checked": 0,
        "analysis_error": 0,
        "external_analyzer_required": 0,
        "mandatory_violation": 0,
    }
    if include_manual_review:
        bucket["manual_review_required"] = 0
    return bucket


def build_compliance_matrix(
    records: list[dict[str, object]],
    taxonomy_catalog: dict[str, object],
    *,
    tool_name: str = "clang-tidy",
    checks_field: str = "clang_tidy_checks",
    boundary_notice_key: str = "misra_c_2012_boundary_notice",
    boundary_notice: str = "",
    suppression_manifest: dict[str, object] | None = None,
    inline_suppressions: list[dict[str, object]] | None = None,
    config_file: str | None = None,
    sources: list[str] | None = None,
    enabled_checks: set[str] | frozenset[str] | None = None,
    analysis_error: bool = False,
    error_rule_prefixes: tuple[str, ...] = ("clang-diagnostic",),
    error_rule_patterns: tuple[re.Pattern[str], ...] = (),
    include_manual_review: bool = False,
) -> dict[str, object]:
    """Build a per-rule ISO 26262-6 compliance matrix across all cataloged standards."""
    manifest = suppression_manifest or {}
    preset_suppressions = manifest.get("suppressions", [])
    if not isinstance(preset_suppressions, list):
        preset_suppressions = []
    supp_list = list(inline_suppressions) if inline_suppressions else []
    active_checks = set(enabled_checks) if enabled_checks is not None else set()
    effective_analysis_error = bool(
        analysis_error
        or has_parse_or_tool_error(
            records,
            error_rule_prefixes=error_rule_prefixes,
            error_rule_patterns=error_rule_patterns,
        )
    )

    diag_counts_by_check: dict[str, int] = {}
    for rec in records:
        rid = str(rec["rule_id"])
        diag_counts_by_check[rid] = diag_counts_by_check.get(rid, 0) + 1

    preset_patterns = [
        str(item["check_id"])
        for item in preset_suppressions
        if isinstance(item, dict) and item.get("check_id")
    ]

    raw_taxonomies = taxonomy_catalog.get("taxonomies", [])
    has_manual_review_taxa = include_manual_review
    if not has_manual_review_taxa and isinstance(raw_taxonomies, list):
        for tax in raw_taxonomies:
            if isinstance(tax, dict) and isinstance(tax.get("taxa"), list):
                for taxon in tax["taxa"]:
                    if isinstance(taxon, dict) and str(taxon.get("coverage", "")) == "manual_review_required":
                        has_manual_review_taxa = True
                        break
            if has_manual_review_taxa:
                break

    rule_rows: list[dict[str, object]] = []
    standards_summary: dict[str, dict[str, int]] = {}
    overall_summary = _make_summary_bucket(has_manual_review_taxa)

    if isinstance(raw_taxonomies, list):
        for tax in raw_taxonomies:
            if not isinstance(tax, dict):
                continue
            std_name = str(tax.get("name", ""))
            std_counts = _make_summary_bucket(has_manual_review_taxa)
            raw_taxa = tax.get("taxa", [])
            if isinstance(raw_taxa, list):
                for taxon in raw_taxa:
                    if not isinstance(taxon, dict):
                        continue
                    rule_id = str(taxon.get("id", ""))
                    title = str(taxon.get("name", rule_id))
                    category = str(taxon.get("category", "Required"))
                    coverage = str(taxon.get("coverage", "enforced"))
                    raw_checks = taxon.get(checks_field, [])
                    mapped_checks = [
                        str(c) for c in (raw_checks if isinstance(raw_checks, list) else []) if isinstance(c, str)
                    ]
                    notes = str(taxon.get("notes", ""))

                    if coverage == "manual_review_required":
                        status = "manual_review_required"
                        enabled_mapped: list[str] = []
                        diag_count = 0
                        supp_count = 0
                        mandatory_violation = 0
                    elif coverage == "external_analyzer_required" or not mapped_checks:
                        status = "external_analyzer_required"
                        enabled_mapped = []
                        diag_count = 0
                        supp_count = 0
                        mandatory_violation = 0
                    else:
                        enabled_mapped = [c for c in mapped_checks if c in active_checks]
                        diag_count = sum(diag_counts_by_check.get(c, 0) for c in mapped_checks)
                        preset_hits = 0
                        for pat in preset_patterns:
                            norm_pat = pat.strip().replace("-", "_")
                            group_members = LINT_GROUP_MEMBERS.get(pat.strip()) or LINT_GROUP_MEMBERS.get(norm_pat)
                            if group_members and any(c in group_members for c in mapped_checks):
                                preset_hits += 1
                            elif is_wildcard_check(pat) and enabled_mapped:
                                preset_hits += 1
                            elif not is_wildcard_check(pat) and any(
                                check_matches_pattern(c, pat) for c in mapped_checks
                            ):
                                preset_hits += 1
                        explicit_inline_hits = 0
                        wildcard_inline_hits = 0
                        for entry in supp_list:
                            entry_checks = entry.get("checks", [])
                            if not isinstance(entry_checks, list):
                                continue
                            has_wild = any(is_wildcard_check(str(ec)) for ec in entry_checks)
                            group_match = any(
                                (
                                    (LINT_GROUP_MEMBERS.get(str(ec).strip()) or LINT_GROUP_MEMBERS.get(str(ec).strip().replace("-", "_")))
                                    is not None
                                    and any(
                                        c
                                        in (
                                            LINT_GROUP_MEMBERS.get(str(ec).strip())
                                            or LINT_GROUP_MEMBERS.get(str(ec).strip().replace("-", "_"))
                                            or frozenset()
                                        )
                                        for c in mapped_checks
                                    )
                                )
                                for ec in entry_checks
                            )
                            explicit_match = group_match or any(
                                not is_wildcard_check(str(ec))
                                and any(check_matches_pattern(c, str(ec)) for c in mapped_checks)
                                for ec in entry_checks
                            )
                            if explicit_match:
                                explicit_inline_hits += 1
                            elif has_wild:
                                wildcard_inline_hits += 1
                        if enabled_mapped:
                            effective_inline_hits = explicit_inline_hits + wildcard_inline_hits
                        elif category == "Mandatory":
                            effective_inline_hits = explicit_inline_hits
                        else:
                            effective_inline_hits = 0
                        supp_count = preset_hits + effective_inline_hits
                        mandatory_violation = supp_count if category == "Mandatory" and supp_count > 0 else 0
                        if mandatory_violation > 0:
                            status = "fail"
                        elif diag_count > 0:
                            status = "fail"
                        elif effective_analysis_error:
                            status = "analysis_error"
                        elif preset_hits > 0:
                            status = "suppressed"
                        elif not enabled_mapped:
                            status = "not_checked"
                        elif effective_inline_hits > 0:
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
                        "mandatory_violation": mandatory_violation,
                        "notes": notes,
                    }
                    rule_rows.append(row)
                    std_counts["total_rules"] += 1
                    std_counts[status] += 1
                    std_counts["mandatory_violation"] += mandatory_violation
                    overall_summary["total_rules"] += 1
                    overall_summary[status] += 1
                    overall_summary["mandatory_violation"] += mandatory_violation

            standards_summary[std_name] = std_counts

    return {
        "schema_version": "1.0.0",
        "tool": tool_name,
        "config_file": config_file,
        "preset": manifest.get("preset"),
        "sources": list(sources) if sources else [],
        "analysis_error": effective_analysis_error,
        "enabled_checks_count": len(active_checks),
        boundary_notice_key: boundary_notice,
        "summary": overall_summary,
        "standards": standards_summary,
        "rules": rule_rows,
    }


def format_compliance_matrix_markdown(
    matrix: dict[str, object],
    *,
    boundary_notice_key: str = "misra_c_2012_boundary_notice",
    default_boundary_notice: str = "",
    checks_column_label: str = "Mapped `clang-tidy` Checks",
) -> str:
    """Render a compliance matrix dictionary as a human-readable Markdown report."""
    summary = matrix.get("summary", {})
    has_manual_review = isinstance(summary, dict) and "manual_review_required" in summary

    header = (
        "| Standard | Total Rules | Pass | Partially Checked | Fail | Suppressed | Not Checked | Analysis Error | External Analyzer Required |"
    )
    divider = "| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    if has_manual_review:
        header += " Manual Review Required |"
        divider += " ---: |"

    lines: list[str] = [
        "# RustAuto ISO 26262-6 Static Analysis Compliance Matrix",
        "",
        f"- **Preset**: `{matrix.get('preset') or 'custom'}`",
        f"- **Config File**: `{matrix.get('config_file') or 'default'}`",
        f"- **Boundary Notice**: {matrix.get(boundary_notice_key, default_boundary_notice)}",
    ]
    if isinstance(summary, dict) and int(summary.get("mandatory_violation", 0)) > 0:
        lines.append(f"- **Mandatory Violations**: {summary['mandatory_violation']}")
    lines.extend(
        [
            "",
            "## Standard Summary",
            "",
            header,
            divider,
        ]
    )
    standards = matrix.get("standards", {})
    if isinstance(standards, dict):
        for std_name, counts in standards.items():
            if not isinstance(counts, dict):
                continue
            row_line = (
                f"| `{std_name}` | {counts.get('total_rules', 0)} | {counts.get('pass', 0)} | "
                f"{counts.get('partially_checked', 0)} | {counts.get('fail', 0)} | "
                f"{counts.get('suppressed', 0)} | {counts.get('not_checked', 0)} | "
                f"{counts.get('analysis_error', 0)} | {counts.get('external_analyzer_required', 0)} |"
            )
            if has_manual_review:
                row_line += f" {counts.get('manual_review_required', 0)} |"
            lines.append(row_line)

    if isinstance(summary, dict):
        tot_line = (
            f"| **Total** | **{summary.get('total_rules', 0)}** | **{summary.get('pass', 0)}** | "
            f"**{summary.get('partially_checked', 0)}** | **{summary.get('fail', 0)}** | "
            f"**{summary.get('suppressed', 0)}** | **{summary.get('not_checked', 0)}** | "
            f"**{summary.get('analysis_error', 0)}** | **{summary.get('external_analyzer_required', 0)}** |"
        )
        if has_manual_review:
            tot_line += f" **{summary.get('manual_review_required', 0)}** |"
        lines.append(tot_line)

    lines.extend(
        [
            "",
            "## Per-Rule Compliance Matrix",
            "",
            f"| Standard | Rule ID | Category | Coverage | Status | Diagnostics | Suppressions | {checks_column_label} |",
            "| :--- | :--- | :--- | :--- | :--- | ---: | ---: | :--- |",
        ]
    )
    rules = matrix.get("rules", [])
    if isinstance(rules, list):
        for row in rules:
            if not isinstance(row, dict):
                continue
            mapped = row.get("mapped_checks", [])
            if mapped:
                checks = ", ".join(f"`{c}`" for c in mapped)
            elif row.get("status") == "manual_review_required":
                checks = "*(manual review required)*"
            else:
                checks = "*(external analyzer required)*"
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
    inline_suppressions: list[dict[str, object]],
    taxonomy_catalog: dict[str, object],
    *,
    config_file: str | None = None,
    strict_mode: bool = False,
    inline_count_key: str = "inline_nolint",
    permit_catalog: dict[str, object] | None = None,
    as_of_date: str | datetime.date | None = None,
    enabled_checks: set[str] | frozenset[str] | None = None,
    checks_field: str | None = None,
    records: list[dict[str, object]] | None = None,
) -> dict[str, object]:
    """Build a combined ISO 26262-6 deviation register covering preset and inline suppressions."""
    eval_date = parse_as_of_date(as_of_date)
    permit_index = _build_permit_index(permit_catalog)
    referenced_permit_ids: set[str] = set()
    reported_expired_permit_ids: set[str] = set()

    mandatory_violations: list[dict[str, object]] = []
    invalid_permits: list[dict[str, object]] = []
    expired_permits: list[dict[str, object]] = []
    stale_permits: list[dict[str, object]] = []
    stale_suppressions: list[dict[str, object]] = []

    preset_entries: list[dict[str, object]] = []
    raw_preset = suppression_manifest.get("suppressions", [])
    if isinstance(raw_preset, list):
        for item in raw_preset:
            if not isinstance(item, dict):
                continue
            check_id = str(item.get("check_id", ""))
            mandatory_hits = _find_mandatory_rule_hits(
                [check_id] if check_id else [],
                taxonomy_catalog,
                enabled_checks=enabled_checks,
                checks_field=checks_field,
            )
            is_mandatory_violation = bool(mandatory_hits)
            raw_pid = item.get("permit_id")
            preset_pid = str(raw_pid).strip() if isinstance(raw_pid, str) and raw_pid.strip() else None
            approver: str | None = None
            expires_on: str | None = None
            permit_status = "not_configured" if permit_catalog is None else "preset_exempt"
            p_errors: list[str] = []

            if is_mandatory_violation:
                permit_status = "mandatory_forbidden"
                rule_labels = ", ".join(f"{h['standard']}:{h['rule_id']}" for h in mandatory_hits)
                p_errors.append(f"preset suppression of Mandatory rule(s) is forbidden: {rule_labels}")

            if permit_catalog is not None and preset_pid is not None:
                p_obj = permit_index.get(preset_pid)
                if p_obj is None:
                    if not is_mandatory_violation:
                        permit_status = "unknown"
                    p_errors.append(f"permit '{preset_pid}' not found in deviation permit catalog")
                else:
                    approver = str(p_obj["approver"])
                    expires_on = str(p_obj["expires_on"])
                    p_stat = str(p_obj["status"])
                    p_approved = datetime.date.fromisoformat(str(p_obj["approved_date"]))
                    p_exp = datetime.date.fromisoformat(expires_on)
                    cand_status = "approved"

                    raw_p_checks = p_obj.get("checks", []) if isinstance(p_obj.get("checks"), list) else []
                    raw_p_rules = p_obj.get("rules", []) if isinstance(p_obj.get("rules"), list) else []
                    if any(_is_permit_wildcard_token(str(tok)) for tok in [*raw_p_checks, *raw_p_rules]):
                        cand_status = "invalid_permit"
                        p_errors.append(f"permit '{preset_pid}' contains forbidden wildcard or lint-group token")
                    p_mand_hits = _find_permit_mandatory_hits(p_obj, taxonomy_catalog, checks_field=checks_field)
                    if p_mand_hits:
                        cand_status = "mandatory_forbidden"
                        p_mand_labels = ", ".join(f"{h['standard']}:{h['rule_id']}" for h in p_mand_hits)
                        p_errors.append(f"permit '{preset_pid}' targets Mandatory rule(s): {p_mand_labels}")

                    if p_stat == "revoked":
                        if cand_status == "approved":
                            cand_status = "revoked"
                        p_errors.append(f"permit '{preset_pid}' is revoked")
                    elif p_stat != "approved":
                        if cand_status == "approved":
                            cand_status = p_stat
                        p_errors.append(f"permit '{preset_pid}' has status '{p_stat}' (must be 'approved')")

                    if p_approved > p_exp:
                        if cand_status == "approved":
                            cand_status = "invalid_date_range"
                        p_errors.append(
                            f"permit '{preset_pid}' has invalid date range "
                            f"(approved_date {p_obj['approved_date']} > expires_on {expires_on})"
                        )
                    elif eval_date < p_approved:
                        if cand_status == "approved":
                            cand_status = "not_yet_effective"
                        p_errors.append(
                            f"permit '{preset_pid}' is not effective until {p_obj['approved_date']} (as of {eval_date.isoformat()})"
                        )
                    elif eval_date > p_exp:
                        if cand_status == "approved":
                            cand_status = "expired"
                        p_errors.append(
                            f"permit '{preset_pid}' expired on {expires_on} (as of {eval_date.isoformat()})"
                        )

                    checks_ok = bool(check_id) and _permit_covers_checks(p_obj, [check_id], taxonomy_catalog)
                    if not checks_ok:
                        if cand_status == "approved":
                            cand_status = "rule_mismatch"
                        p_errors.append(f"check '{check_id}' is not authorized by permit '{preset_pid}'")
                    else:
                        referenced_permit_ids.add(preset_pid)

                    if not is_mandatory_violation:
                        permit_status = cand_status

            preset_record: dict[str, object] = {
                "source": "preset",
                "check_id": check_id,
                "scope": str(item.get("scope", "global_preset")),
                "targets": list(item.get("targets", [])),
                "iso26262_reference": str(item.get("iso26262_reference", "")),
                "rationale": str(item.get("rationale", "")),
                "mapped_rules": list(item.get("mapped_rules", [])),
                "permit_id": preset_pid,
                "approver": approver,
                "expires_on": expires_on,
                "permit_status": permit_status,
                "mandatory_violation": is_mandatory_violation,
                "mandatory_rules": mandatory_hits,
                "validation_errors": p_errors,
            }
            preset_entries.append(preset_record)
            if is_mandatory_violation:
                mandatory_violations.append(preset_record)
            elif permit_catalog is not None and preset_pid is not None:
                if permit_status == "expired":
                    expired_permits.append(preset_record)
                    reported_expired_permit_ids.add(preset_pid)
                elif permit_status != "approved":
                    invalid_permits.append(preset_record)
                if permit_status != "expired" and expires_on:
                    if eval_date > datetime.date.fromisoformat(expires_on):
                        expired_permits.append(preset_record)
                        reported_expired_permit_ids.add(preset_pid)

    inline_entries: list[dict[str, object]] = []
    missing_rationale: list[dict[str, object]] = []
    for entry in inline_suppressions:
        checks = entry.get("checks", ["*"])
        check_list = [str(c) for c in checks] if isinstance(checks, list) and checks else ["*"]
        mapped_rules: list[dict[str, str]] = []
        seen_mapped: set[tuple[str, str]] = set()
        for chk in check_list:
            if is_wildcard_check(chk):
                continue
            for m in resolve_check_mappings(chk, taxonomy_catalog):
                key = (str(m.get("taxonomy", "")), str(m.get("rule_id", "")))
                if key not in seen_mapped:
                    seen_mapped.add(key)
                    mapped_rules.append({"standard": key[0], "rule_id": key[1]})

        eval_info = evaluate_inline_suppression(
            entry,
            taxonomy_catalog,
            permit_catalog=permit_catalog,
            as_of_date=eval_date,
            enabled_checks=enabled_checks,
            checks_field=checks_field,
        )
        for pid in eval_info["matched_catalog_permit_ids"]:
            referenced_permit_ids.add(str(pid))

        record: dict[str, object] = {
            "source": "inline",
            "file": str(entry["file"]),
            "line": int(entry["line"]),
            "end_line": entry.get("end_line"),
            "directive": str(entry["directive"]),
            "checks": check_list,
            "rationale": str(entry.get("rationale", "")),
            "has_rationale": bool(eval_info["has_rationale"]),
            "rationale_error": str(eval_info["rationale_error"]),
            "mapped_rules": mapped_rules,
            "permit_id": eval_info["permit_id"],
            "approver": eval_info["approver"],
            "expires_on": eval_info["expires_on"],
            "permit_status": str(eval_info["permit_status"]),
            "mandatory_violation": bool(eval_info["mandatory_violation"]),
            "mandatory_rules": list(eval_info["mandatory_rules"]),
            "validation_errors": list(eval_info["validation_errors"]),
        }
        inline_entries.append(record)

        if not record["has_rationale"]:
            missing_rationale.append(record)
        if record["mandatory_violation"]:
            mandatory_violations.append(record)
        elif permit_catalog is not None:
            p_stat = str(record["permit_status"])
            rec_pid = str(record["permit_id"]) if record["permit_id"] else None
            if p_stat == "expired":
                expired_permits.append(record)
                if rec_pid:
                    reported_expired_permit_ids.add(rec_pid)
            elif p_stat != "approved":
                invalid_permits.append(record)
            # Also record expiry if permit was both e.g. out_of_scope/revoked AND expired.
            if p_stat != "expired" and record["expires_on"]:
                if eval_date > datetime.date.fromisoformat(str(record["expires_on"])):
                    expired_permits.append(record)
                    if rec_pid:
                        reported_expired_permit_ids.add(rec_pid)

        # Unmatched NOLINTBEGIN directive without a closing NOLINTEND.
        if str(entry.get("directive", "")) == "NOLINTBEGIN" and entry.get("end_line") is None:
            stale_suppressions.append(
                {
                    "kind": "unmatched_nolintbegin",
                    "file": str(entry["file"]),
                    "line": int(entry["line"]),
                    "directive": "NOLINTBEGIN",
                    "checks": check_list,
                    "message": "Unmatched NOLINTBEGIN directive without closing NOLINTEND",
                }
            )

    # Rust unfulfilled_lint_expectations diagnostics indicate stale #[expect(...)] suppressions.
    for rec in records or []:
        if str(rec.get("rule_id", "")) == "unfulfilled_lint_expectations":
            stale_suppressions.append(
                {
                    "kind": "unfulfilled_lint_expectations",
                    "file": str(rec.get("file", "")),
                    "line": int(rec.get("line", 0)),
                    "directive": "#[expect]",
                    "checks": ["unfulfilled_lint_expectations"],
                    "message": str(rec.get("message", "unfulfilled lint expectation")),
                }
            )

    # Catalog permits: check for wildcards/Mandatory targets (defense-in-depth), staleness, and expiry.
    if permit_catalog is not None:
        raw_permits = permit_catalog.get("permits", [])
        if isinstance(raw_permits, list):
            for p_obj in raw_permits:
                if not isinstance(p_obj, dict):
                    continue
                pid = str(p_obj.get("permit_id", ""))
                if not pid:
                    continue
                p_exp_str = str(p_obj.get("expires_on", ""))
                is_expired = bool(p_exp_str and eval_date > datetime.date.fromisoformat(p_exp_str))
                if pid not in referenced_permit_ids:
                    stale_entry: dict[str, object] = {
                        "permit_id": pid,
                        "status": str(p_obj.get("status", "")),
                        "approver": str(p_obj.get("approver", "")),
                        "approved_date": str(p_obj.get("approved_date", "")),
                        "expires_on": p_exp_str,
                        "scope": list(p_obj.get("scope", [])),
                        "rules": list(p_obj.get("rules", [])),
                        "checks": list(p_obj.get("checks", [])),
                        "expired": is_expired,
                        "reason": "zero matching source suppressions",
                    }
                    stale_permits.append(stale_entry)
                if is_expired and pid not in reported_expired_permit_ids:
                    reported_expired_permit_ids.add(pid)
                    expired_permits.append(
                        {
                            "source": "catalog",
                            "permit_id": pid,
                            "approver": str(p_obj.get("approver", "")),
                            "expires_on": p_exp_str,
                            "permit_status": "expired",
                            "reason": f"permit '{pid}' expired on {p_exp_str} (as of {eval_date.isoformat()})",
                        }
                    )

    return {
        "schema_version": "1.0.0",
        "config_file": config_file,
        "preset": suppression_manifest.get("preset"),
        "strict_mode": strict_mode,
        "as_of_date": eval_date.isoformat(),
        "summary": {
            "total_deviations": len(preset_entries) + len(inline_entries),
            "preset_suppressions": len(preset_entries),
            inline_count_key: len(inline_entries),
            "missing_rationale_count": len(missing_rationale),
            "mandatory_violations": len(mandatory_violations),
            "invalid_permits": len(invalid_permits),
            "expired_permits": len(expired_permits),
            "stale_permits": len(stale_permits),
            "stale_suppressions": len(stale_suppressions),
        },
        "preset_suppressions": preset_entries,
        "inline_suppressions": inline_entries,
        "missing_rationale": missing_rationale,
        "mandatory_violations": mandatory_violations,
        "invalid_permits": invalid_permits,
        "expired_permits": expired_permits,
        "stale_permits": stale_permits,
        "stale_suppressions": stale_suppressions,
    }
