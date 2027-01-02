"""Shared ISO 26262-6 compliance report builders for clang-tidy and Clippy runners.

Zero external Python dependencies; provides deterministic SARIF 2.1.0,
compliance matrix (JSON/Markdown/CSV), taxonomy catalog loading, and
deviation register generation shared across C/C++ and Rust static analysis.
"""

from __future__ import annotations

from collections.abc import Sequence
import csv
from dataclasses import dataclass
import fnmatch
import io
import json
from pathlib import Path
import re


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
        primary_rule = wildcard_rule_id if check_list[0] == "*" else check_list[0]
        directive = str(entry.get("directive", default_directive))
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
                        "justification": rationale if has_rationale else missing_justification,
                    }
                ],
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
                    elif coverage == "external_analyzer_required" or not mapped_checks:
                        status = "external_analyzer_required"
                        enabled_mapped = []
                        diag_count = 0
                        supp_count = 0
                    else:
                        enabled_mapped = [c for c in mapped_checks if c in active_checks]
                        diag_count = sum(diag_counts_by_check.get(c, 0) for c in mapped_checks)
                        preset_hits = sum(
                            1
                            for pat in preset_patterns
                            if any(check_matches_pattern(c, pat) for c in mapped_checks)
                        )
                        inline_hits = 0
                        for entry in supp_list:
                            entry_checks = entry.get("checks", [])
                            if isinstance(entry_checks, list) and any(
                                any(check_matches_pattern(c, str(ec)) for c in mapped_checks)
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
        "",
        "## Standard Summary",
        "",
        header,
        divider,
    ]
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
    for entry in inline_suppressions:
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
            inline_count_key: len(inline_entries),
            "missing_rationale_count": len(missing_rationale),
        },
        "preset_suppressions": preset_entries,
        "inline_suppressions": inline_entries,
        "missing_rationale": missing_rationale,
    }
