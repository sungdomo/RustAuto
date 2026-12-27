#!/usr/bin/env python3
"""Run clang-tidy and optionally export plain-text and SARIF 2.1.0 reports.

Zero external Python dependencies; designed for invocation from
`cmake/rustauto-clang-tidy.cmake` as well as standalone CI pipelines.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

DIAG_RE = re.compile(
    r"^(?P<file>.+?):(?P<line>\d+):(?P<col>\d+):\s+"
    r"(?P<level>warning|error|note):\s+(?P<message>.+?)"
    r"(?:\s+\[(?P<check>[^\]]+)\])?$"
)


def parse_diagnostics(output: str) -> list[dict[str, object]]:
    """Parse clang-tidy warning/error diagnostics into structured records."""
    records: list[dict[str, object]] = []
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
        records.append(
            {
                "file": match.group("file"),
                "line": int(match.group("line")),
                "col": int(match.group("col")),
                "level": "error" if level == "error" else "warning",
                "message": match.group("message"),
                "rule_id": rule_id,
            }
        )
    return records


def build_sarif(records: list[dict[str, object]], tool_version: str = "22.1.8") -> dict[str, object]:
    """Build a SARIF 2.1.0 document from parsed clang-tidy diagnostics."""
    rule_ids = sorted({str(r["rule_id"]) for r in records})
    rules = [
        {
            "id": rid,
            "name": rid,
            "shortDescription": {"text": f"clang-tidy check {rid}"},
        }
        for rid in rule_ids
    ]
    results = [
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
        for r in records
    ]
    return {
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [
            {
                "tool": {
                    "driver": {
                        "name": "clang-tidy",
                        "version": tool_version,
                        "informationUri": "https://clang.llvm.org/extra/clang-tidy/",
                        "rules": rules,
                    }
                },
                "results": results,
            }
        ],
    }


def run_self_test() -> int:
    """Verify diagnostic parsing and SARIF 2.1.0 serialization offline."""
    sample = "\n".join(
        [
            "/src/dsp_c.c:12:5: error: use of uninitialized value [clang-analyzer-core.uninitialized.Assign,-warnings-as-errors]",
            "/src/dsp_c.c:12:5: note: value is uninitialized",
            "/src/main.cpp:25:10: warning: narrowing conversion from 'int' to 'float' [bugprone-narrowing-conversions]",
        ]
    )
    records = parse_diagnostics(sample)
    if len(records) != 2:
        print(f"ERROR: expected 2 diagnostics, got {len(records)}", file=sys.stderr)
        return 1
    if records[0]["rule_id"] != "clang-analyzer-core.uninitialized.Assign":
        print(f"ERROR: unexpected rule_id {records[0]['rule_id']!r}", file=sys.stderr)
        return 1
    if records[0]["level"] != "error" or records[1]["level"] != "warning":
        print("ERROR: unexpected severity mapping", file=sys.stderr)
        return 1

    sarif = build_sarif(records)
    if sarif["version"] != "2.1.0":
        print("ERROR: unexpected SARIF version", file=sys.stderr)
        return 1
    run = sarif["runs"][0]  # type: ignore[index]
    if len(run["results"]) != 2 or len(run["tool"]["driver"]["rules"]) != 2:
        print("ERROR: unexpected SARIF results/rules count", file=sys.stderr)
        return 1

    with tempfile.TemporaryDirectory() as tmp:
        out_sarif = Path(tmp) / "out.sarif"
        out_sarif.write_text(json.dumps(sarif, indent=2) + "\n", encoding="utf-8")
        reloaded = json.loads(out_sarif.read_text(encoding="utf-8"))
        if reloaded["runs"][0]["results"][1]["locations"][0]["physicalLocation"]["region"]["startLine"] != 25:
            print("ERROR: SARIF round-trip mismatch", file=sys.stderr)
            return 1

    print("clang-tidy-report.py self-test PASSED.")
    return 0


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run clang-tidy and export plain-text and/or SARIF 2.1.0 reports.",
    )
    parser.add_argument("--self-test", action="store_true", help="Run built-in unit self-test and exit.")
    parser.add_argument("--clang-tidy", default="clang-tidy", help="Path to clang-tidy executable.")
    parser.add_argument("-p", "--build-dir", dest="build_dir", help="Path to build directory with compile_commands.json.")
    parser.add_argument("--config-file", help="Path to .clang-tidy configuration file.")
    parser.add_argument("--header-filter", help="Regex matching headers to report diagnostics from.")
    parser.add_argument("--warnings-as-errors", help="Value passed to clang-tidy --warnings-as-errors=...")
    parser.add_argument("--text", help="Write plain-text diagnostic report to this file.")
    parser.add_argument("--sarif", help="Write SARIF 2.1.0 JSON report to this file.")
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

    cmd = [args.clang_tidy]
    if args.build_dir:
        cmd.extend(["-p", args.build_dir])
    if args.config_file:
        cmd.append(f"--config-file={args.config_file}")
    if args.header_filter is not None:
        cmd.append(f"--header-filter={args.header_filter}")
    if args.warnings_as_errors is not None:
        cmd.append(f"--warnings-as-errors={args.warnings_as_errors}")
    cmd.extend(args.extra_arg)
    cmd.extend(args.sources)
    if args.compiler_arg:
        cmd.append("--")
        cmd.extend(args.compiler_arg)

    try:
        proc = subprocess.run(cmd, text=True, capture_output=True, check=False)
    except OSError as exc:
        print(f"ERROR: failed to execute '{args.clang_tidy}': {exc}", file=sys.stderr)
        return 1

    if proc.stdout:
        sys.stdout.write(proc.stdout)
    if proc.stderr:
        sys.stderr.write(proc.stderr)

    combined = "\n".join(part for part in (proc.stdout, proc.stderr) if part)
    if combined and not combined.endswith("\n"):
        combined += "\n"

    if args.text:
        text_path = Path(args.text)
        text_path.parent.mkdir(parents=True, exist_ok=True)
        text_path.write_text(combined, encoding="utf-8")

    if args.sarif:
        records = parse_diagnostics(combined)
        sarif_doc = build_sarif(records)
        sarif_path = Path(args.sarif)
        sarif_path.parent.mkdir(parents=True, exist_ok=True)
        sarif_path.write_text(json.dumps(sarif_doc, indent=2) + "\n", encoding="utf-8")

    return proc.returncode


if __name__ == "__main__":
    raise SystemExit(main())
