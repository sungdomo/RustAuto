#!/usr/bin/env python3
"""Check tracked repository files for whitespace, EOF newline, and YAML hygiene.

Enforces the same file-hygiene checks as `.pre-commit-config.yaml` without
requiring remote pre-commit hook downloads in CI:
- No trailing whitespace on tracked text files (excluding `patches/` and `tests/mcdc/target/`).
- Non-empty tracked text files end with a newline (excluding `patches/` and `tests/mcdc/target/`).
- All tracked `.yml` and `.yaml` files parse cleanly with `yaml.safe_load_all`.
- GitHub Actions workflow and composite action `run:` blocks do not interpolate `${{ ... }}`.
"""

from __future__ import annotations

import pathlib
import subprocess
import sys

try:
    import yaml
except ImportError as exc:
    print(
        "ERROR: PyYAML is required for scripts/check-hygiene.py "
        "(install with: python3 -m pip install --user pyyaml==6.0.2)",
        file=sys.stderr,
    )
    raise SystemExit(1) from exc

ROOT = pathlib.Path(__file__).resolve().parent.parent
WHITESPACE_EXCLUDED_PREFIXES = (
    "patches/",
    "tests/mcdc/target/",
)
GITHUB_ACTIONS_PREFIXES = (
    ".github/workflows/",
    ".github/actions/",
)


def check_workflow_run_expressions(rel_path: str, docs: list[object]) -> list[str]:
    """Fail if any GitHub Actions `run:` script block contains `${{` interpolation."""
    errors: list[str] = []

    def _walk(node: object) -> None:
        if isinstance(node, dict):
            run_script = node.get("run")
            if isinstance(run_script, str) and "${{" in run_script:
                step_label = node.get("name") or node.get("id") or "<unnamed step>"
                errors.append(
                    f"{rel_path}: step '{step_label}' contains GitHub Actions expression "
                    "'${{' inside 'run:' (pass values via env: instead)"
                )
            for value in node.values():
                _walk(value)
        elif isinstance(node, list):
            for item in node:
                _walk(item)

    for doc in docs:
        _walk(doc)

    return errors


def list_tracked_files(root: pathlib.Path) -> list[str]:
    """Return git-tracked file paths relative to `root`."""
    output = subprocess.check_output(
        ["git", "-C", str(root), "ls-files", "-z"],
        stderr=subprocess.PIPE,
    )
    return [entry for entry in output.decode("utf-8").split("\0") if entry]


def check_repository(root: pathlib.Path = ROOT) -> list[str]:
    """Run hygiene checks on tracked files under `root` and return error messages."""
    errors: list[str] = []
    tracked_files = list_tracked_files(root)

    for rel_path in tracked_files:
        file_path = root / rel_path
        if file_path.is_symlink() or not file_path.is_file():
            continue

        raw = file_path.read_bytes()

        if rel_path.endswith((".yml", ".yaml")):
            try:
                docs = list(yaml.safe_load_all(raw.decode("utf-8")))
            except (UnicodeDecodeError, yaml.YAMLError) as exc:
                errors.append(f"{rel_path}: invalid YAML: {exc}")
            else:
                if rel_path.startswith(GITHUB_ACTIONS_PREFIXES):
                    errors.extend(check_workflow_run_expressions(rel_path, docs))

        if rel_path.startswith(WHITESPACE_EXCLUDED_PREFIXES):
            continue

        if b"\x00" in raw:
            continue

        try:
            text = raw.decode("utf-8")
        except UnicodeDecodeError:
            continue

        if not text:
            continue

        if not text.endswith("\n"):
            errors.append(f"{rel_path}: missing trailing newline at end of file")

        for lineno, line in enumerate(text.splitlines(), start=1):
            if line.endswith((" ", "\t", "\r")):
                errors.append(f"{rel_path}:{lineno}: trailing whitespace")

    return errors


def main() -> int:
    errors = check_repository(ROOT)
    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        print(f"File hygiene check failed with {len(errors)} issue(s).", file=sys.stderr)
        return 1

    print("File hygiene checks passed (trailing whitespace, EOF newlines, YAML, CI run expressions).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
