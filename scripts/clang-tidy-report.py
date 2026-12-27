#!/usr/bin/env python3
"""Run clang-tidy and optionally export plain-text and SARIF 2.1.0 reports.

Zero external Python dependencies; designed for invocation from
`cmake/rustauto-clang-tidy.cmake` as well as standalone CI pipelines.
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import contextlib
import io
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile

DIAG_RE = re.compile(
    r"^(?P<file>.+?):(?P<line>\d+):(?P<col>\d+):\s+"
    r"(?P<level>warning|error|note):\s+(?P<message>.+?)"
    r"(?:\s+\[(?P<check>[^\]]+)\])?$"
)

SERIAL_FALLBACK_FLAGS = frozenset({"fix", "fix-errors", "fix-notes", "export-fixes"})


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


def _run_subprocess(cmd: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, text=True, capture_output=True, check=False)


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
    parser.add_argument("-p", "--build-dir", dest="build_dir", help="Path to build directory with compile_commands.json.")
    parser.add_argument("--config-file", help="Path to .clang-tidy configuration file.")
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

    if args.sarif:
        records = parse_diagnostics(combined)
        sarif_doc = build_sarif(records)
        sarif_path = Path(args.sarif)
        sarif_path.parent.mkdir(parents=True, exist_ok=True)
        sarif_path.write_text(json.dumps(sarif_doc, indent=2) + "\n", encoding="utf-8")

    for proc in results:
        if proc.returncode != 0:
            return proc.returncode
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
