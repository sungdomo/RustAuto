#!/usr/bin/env python3
"""Verify bidirectional ISO 26262-8 traceability (FLS <-> REQ-* <-> tests <-> gates <-> TQR)."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import sys
import tempfile

SCRIPT_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402

DEFAULT_JSON = ROOT_DIR / "qualification" / "traceability.json"
DEFAULT_MD = ROOT_DIR / "qualification" / "TRACEABILITY_MATRIX.md"
REQ_ROW_RE = re.compile(r"^\|\s*(REQ-[A-Z0-9-]+)\s*\|", re.MULTILINE)
MAKE_TARGET_RE = re.compile(r"^([A-Za-z0-9_.-]+)\s*:(?![=])", re.MULTILINE)


def collect_make_targets(root: Path = ROOT_DIR) -> set[str]:
    targets: set[str] = set()
    files = [root / "Makefile"]
    mk_dir = root / "mk"
    if mk_dir.is_dir():
        files.extend(sorted(mk_dir.glob("*.mk")))
    for path in files:
        if not path.is_file():
            continue
        text = path.read_text(encoding="utf-8")
        for m in MAKE_TARGET_RE.finditer(text):
            name = m.group(1)
            if name.startswith(".") or name in ("define", "export", "include"):
                continue
            targets.add(name)
        for phony in re.findall(r"^\.PHONY:\s*(.*)$", text, re.MULTILINE):
            for tok in phony.split():
                if not tok.startswith("$"):
                    targets.add(tok)
    return targets


def parse_matrix_reqs(md_text: str) -> list[str]:
    return REQ_ROW_RE.findall(md_text)


def _resolve_fls_test_file(test_file: str, *, root: Path, prefix: Path | None) -> Path:
    if prefix is not None:
        return prefix / "share" / "rustauto" / "validation" / Path(test_file).name
    return root / test_file


def verify_traceability(
    data: dict,
    md_text: str,
    *,
    root: Path = ROOT_DIR,
    prefix: Path | None = None,
    tqr: dict | None = None,
    fls_report: dict | None = None,
) -> list[str]:
    errors: list[str] = []
    if data.get("schema_version") != "1.0":
        errors.append(f"unexpected schema_version: {data.get('schema_version')!r}")

    reqs = data.get("requirements")
    if not isinstance(reqs, list) or not reqs:
        errors.append("'requirements' must be a non-empty list")
        return errors

    installed_mode = prefix is not None
    md_reqs = parse_matrix_reqs(md_text)
    md_set = set(md_reqs)
    make_targets = set() if installed_mode else collect_make_targets(root)

    seen_reqs: set[str] = set()
    for idx, req in enumerate(reqs):
        if not isinstance(req, dict):
            errors.append(f"requirements[{idx}]: must be an object")
            continue
        rid = req.get("id")
        if not isinstance(rid, str) or not rid.startswith("REQ-"):
            errors.append(f"requirements[{idx}]: invalid id {rid!r}")
            continue
        if rid in seen_reqs:
            errors.append(f"{rid}: duplicate requirement ID in traceability.json")
        seen_reqs.add(rid)

        for field in (
            "category",
            "summary",
            "iso_clauses",
            "fls_clauses",
            "v1_qualified_scope",
            "implementation_files",
            "test_artifacts",
            "make_gates",
            "qkit_gates",
            "status",
        ):
            if field not in req:
                errors.append(f"{rid}: missing required field '{field}'")

        for key in ("implementation_files", "test_artifacts"):
            items = req.get(key)
            if not isinstance(items, list) or not items:
                errors.append(f"{rid}: '{key}' must be a non-empty list")
                continue
            if not installed_mode:
                for rel_path in items:
                    if "*" in rel_path or "?" in rel_path:
                        if not any(root.glob(rel_path)):
                            errors.append(f"{rid}: {key} glob '{rel_path}' matched no files")
                    elif not (root / rel_path).exists():
                        errors.append(f"{rid}: {key} path '{rel_path}' does not exist on disk")

        gates = req.get("make_gates")
        if not isinstance(gates, list) or not gates:
            errors.append(f"{rid}: 'make_gates' must be a non-empty list")
        elif not installed_mode:
            for g in gates:
                if g not in make_targets:
                    errors.append(f"{rid}: make_gate '{g}' not found in Makefile or mk/*.mk")

        if tqr is not None:
            tqr_gate_map = {g["id"]: g["status"] for g in tqr.get("gates", [])}
            for qg in req.get("qkit_gates", []):
                if qg not in tqr_gate_map:
                    errors.append(f"{rid}: qkit_gate '{qg}' missing from TQR.json")
                elif tqr_gate_map[qg] != "PASS":
                    errors.append(
                        f"{rid}: qkit_gate '{qg}' has non-PASS status '{tqr_gate_map[qg]}'"
                    )
            for oqg in req.get("optional_qkit_gates", []):
                if oqg in tqr_gate_map and tqr_gate_map[oqg] != "PASS":
                    errors.append(
                        f"{rid}: optional_qkit_gate '{oqg}' has non-PASS status '{tqr_gate_map[oqg]}'"
                    )

    missing_in_json = sorted(md_set - seen_reqs)
    extra_in_json = sorted(seen_reqs - md_set)
    if missing_in_json:
        errors.append(
            f"traceability.json missing REQ-* from TRACEABILITY_MATRIX.md: "
            f"{', '.join(missing_in_json)}"
        )
    if extra_in_json:
        errors.append(
            f"traceability.json has extra REQ-* not in TRACEABILITY_MATRIX.md: "
            f"{', '.join(extra_in_json)}"
        )

    fls_entries = data.get("fls_mapping")
    if not isinstance(fls_entries, list) or not fls_entries:
        errors.append("'fls_mapping' must be a non-empty list")
    else:
        seen_fls: set[str] = set()
        for entry in fls_entries:
            cid = entry.get("clause")
            if not isinstance(cid, str) or not cid.startswith("FLS-"):
                errors.append(f"fls_mapping: invalid clause {cid!r}")
                continue
            if cid in seen_fls:
                errors.append(f"fls_mapping: duplicate clause '{cid}'")
            seen_fls.add(cid)
            for rid in entry.get("req_ids", []):
                if rid not in seen_reqs:
                    errors.append(f"{cid}: references unknown req_id '{rid}'")
            test_file = entry.get("test_file", "")
            symbol = entry.get("symbol", "")
            tf_path = _resolve_fls_test_file(test_file, root=root, prefix=prefix)
            if not test_file or not tf_path.is_file():
                errors.append(f"{cid}: test_file '{test_file}' does not exist ({tf_path})")
            elif symbol and symbol not in tf_path.read_text(encoding="utf-8"):
                errors.append(f"{cid}: symbol '{symbol}' not found in '{test_file}'")

        if fls_report is not None:
            if fls_report.get("verdict") != "PASS" or fls_report.get("failed", 1) != 0:
                errors.append(
                    f"FLS report verdict is not PASS (verdict={fls_report.get('verdict')}, "
                    f"failed={fls_report.get('failed')})"
                )
            rep_clauses = {
                c.get("id") for c in fls_report.get("fls_clauses", []) if isinstance(c, dict)
            }
            missing_fls = sorted(seen_fls - rep_clauses)
            if missing_fls:
                errors.append(
                    f"FLS report missing mapped clause(s): {', '.join(missing_fls)}"
                )

    if tqr is not None and tqr.get("verdict") != "PASS":
        errors.append(f"TQR.json verdict is '{tqr.get('verdict')}', expected 'PASS'")

    return errors


def _run_self_test() -> int:
    auto_prefix = cli_util.detect_installed_prefix(SCRIPT_DIR)
    qual_dir = cli_util.find_qualification_dir(ROOT_DIR, auto_prefix)
    json_path = qual_dir / "traceability.json"
    md_path = qual_dir / "TRACEABILITY_MATRIX.md"
    data = json.loads(json_path.read_text(encoding="utf-8"))
    md_text = md_path.read_text(encoding="utf-8")
    errs = verify_traceability(data, md_text, root=ROOT_DIR, prefix=auto_prefix)
    if errs:
        print(f"[traceability-selftest] FAIL: live check failed: {errs}", file=sys.stderr)
        return 1

    # Drift check: remove a requirement from JSON
    bad = json.loads(json.dumps(data))
    removed = bad["requirements"].pop()
    drift_errs = verify_traceability(bad, md_text, root=ROOT_DIR, prefix=auto_prefix)
    if not any(removed["id"] in e for e in drift_errs):
        print("[traceability-selftest] FAIL: failed to detect missing REQ-*", file=sys.stderr)
        return 1

    # Failed TQR gate must fail closed
    bad_tqr = {
        "verdict": "FAIL",
        "gates": [{"id": "QKIT-SAFETY-CHECK", "status": "FAIL"}],
    }
    tqr_errs = verify_traceability(
        data, md_text, root=ROOT_DIR, prefix=auto_prefix, tqr=bad_tqr
    )
    if not any("FAIL" in e for e in tqr_errs):
        print("[traceability-selftest] FAIL: failed to reject failing TQR", file=sys.stderr)
        return 1

    # Failed FLS report must fail closed
    bad_fls = {"verdict": "FAIL", "failed": 1, "fls_clauses": []}
    fls_errs = verify_traceability(
        data, md_text, root=ROOT_DIR, prefix=auto_prefix, fls_report=bad_fls
    )
    if not any("FLS report" in e for e in fls_errs):
        print("[traceability-selftest] FAIL: failed to reject failing FLS report", file=sys.stderr)
        return 1

    # Installed-prefix mode check (no Makefile or repo tree)
    with tempfile.TemporaryDirectory(prefix="rustauto-trace-selftest-") as td:
        mock_prefix = Path(td) / "installed"
        val_dir = mock_prefix / "share" / "rustauto" / "validation"
        val_dir.mkdir(parents=True)
        for entry in data.get("fls_mapping", []):
            tf_name = Path(entry["test_file"]).name
            sym = entry.get("symbol", "")
            dst = val_dir / tf_name
            existing = dst.read_text(encoding="utf-8") if dst.is_file() else ""
            if sym and sym not in existing:
                dst.write_text(existing + f"fn {sym}() {{}}\n", encoding="utf-8")
            elif not dst.is_file():
                dst.write_text("// staged\n", encoding="utf-8")

        all_qkit_gates = sorted(
            {g for r in data["requirements"] for g in r.get("qkit_gates", [])}
        )
        ok_tqr = {
            "verdict": "PASS",
            "gates": [{"id": gid, "status": "PASS"} for gid in all_qkit_gates],
        }
        ok_fls = {
            "verdict": "PASS",
            "failed": 0,
            "fls_clauses": [{"id": e["clause"]} for e in data.get("fls_mapping", [])],
        }
        inst_errs = verify_traceability(
            data, md_text, root=Path(td), prefix=mock_prefix, tqr=ok_tqr, fls_report=ok_fls
        )
        if inst_errs:
            print(
                f"[traceability-selftest] FAIL: installed-prefix pass check failed: {inst_errs}",
                file=sys.stderr,
            )
            return 1
        inst_bad_tqr = verify_traceability(
            data, md_text, root=Path(td), prefix=mock_prefix, tqr=bad_tqr, fls_report=ok_fls
        )
        if not inst_bad_tqr:
            print(
                "[traceability-selftest] FAIL: installed-prefix mode did not reject failing TQR",
                file=sys.stderr,
            )
            return 1
        inst_bad_fls = verify_traceability(
            data, md_text, root=Path(td), prefix=mock_prefix, tqr=ok_tqr, fls_report=bad_fls
        )
        if not inst_bad_fls:
            print(
                "[traceability-selftest] FAIL: installed-prefix mode did not reject failing FLS report",
                file=sys.stderr,
            )
            return 1

    print(
        "[traceability-selftest] PASS "
        "(live parity, REQ drift, failing TQR, failing FLS, installed-prefix mode)"
    )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--prefix",
        type=Path,
        default=None,
        help="Installed RustAuto toolchain prefix (enables installed-prefix mode without repo Makefile/source checks).",
    )
    parser.add_argument("--json", type=Path, default=None)
    parser.add_argument("--md", type=Path, default=None)
    parser.add_argument("--tqr", type=Path, default=None, help="Cross-check against TQR.json.")
    parser.add_argument(
        "--fls-report",
        type=Path,
        default=None,
        help="Cross-check against FLS validation report JSON.",
    )
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)

    if args.self_test:
        return _run_self_test()

    effective_prefix = cli_util.detect_installed_prefix(SCRIPT_DIR, args.prefix)
    if effective_prefix is not None:
        qual_dir = effective_prefix / "share" / "rustauto" / "qualification"
        json_path = args.json if args.json is not None else qual_dir / "traceability.json"
        md_path = args.md if args.md is not None else qual_dir / "TRACEABILITY_MATRIX.md"
    else:
        json_path = args.json if args.json is not None else DEFAULT_JSON
        md_path = args.md if args.md is not None else DEFAULT_MD

    if not json_path.is_file():
        print(f"ERROR: missing traceability JSON: {json_path}", file=sys.stderr)
        return 1
    if not md_path.is_file():
        print(f"ERROR: missing traceability matrix: {md_path}", file=sys.stderr)
        return 1

    data = json.loads(json_path.read_text(encoding="utf-8"))
    md_text = md_path.read_text(encoding="utf-8")
    tqr = json.loads(args.tqr.read_text(encoding="utf-8")) if args.tqr else None
    fls_report = (
        json.loads(args.fls_report.read_text(encoding="utf-8")) if args.fls_report else None
    )

    errors = verify_traceability(
        data,
        md_text,
        root=ROOT_DIR,
        prefix=effective_prefix,
        tqr=tqr,
        fls_report=fls_report,
    )
    if errors:
        print("Traceability verification FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(
        f"Traceability verification passed ({len(data['requirements'])} requirements, "
        f"{len(data['fls_mapping'])} FLS clauses)."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
