#!/usr/bin/env python3
"""Generate standalone BSP .gdbinit files from shared templates under bsp/common/gdb/.

Usage:
  python3 scripts/gen-bsp-gdbinit.py           # Write all generated .gdbinit files
  python3 scripts/gen-bsp-gdbinit.py --check   # Verify committed .gdbinit files match templates
"""

from __future__ import annotations

import argparse
import difflib
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent.parent
CONFIG_REL = "bsp/common/gdb/targets.json"
RTT_TEMPLATE_REL = "bsp/common/gdb/rustauto_rtt.gdb.in"
PYTHON_LOADER_TEMPLATE_REL = "bsp/common/gdb/python_loader_and_connect.gdb.in"
REGEN_CMD = "python3 scripts/gen-bsp-gdbinit.py"

_IF_RE = re.compile(r"^\{\{@if\s+([A-Za-z0-9_]+)\}\}\n(.*?)\{\{@endif\}\}\n?", re.M | re.S)
_PLACEHOLDER_RE = re.compile(r"\{\{([^{}]+)\}\}")


def _generated_banner(template_rel: str) -> str:
    return (
        "# GENERATED FILE -- DO NOT EDIT DIRECTLY.\n"
        f"# Template:   {template_rel}\n"
        f"# Parameters: {CONFIG_REL}\n"
        f"# Regenerate: {REGEN_CMD}\n\n"
    )


def _expand_conditionals(text: str, flags: dict[str, bool]) -> str:
    def _replace(match: re.Match[str]) -> str:
        flag_name = match.group(1)
        body = match.group(2)
        if flag_name not in flags:
            raise ValueError(f"Unknown template flag: {flag_name}")
        return body if flags[flag_name] else ""

    return _IF_RE.sub(_replace, text)


def _replace_placeholders(text: str, variables: dict[str, str], template_rel: str) -> str:
    def _replace_var(match: re.Match[str]) -> str:
        key = match.group(1).strip()
        if key not in variables:
            raise ValueError(f"Unbound template variable '{{{{{key}}}}}' in {template_rel}")
        return variables[key]

    rendered = _PLACEHOLDER_RE.sub(_replace_var, text)
    leftover = _PLACEHOLDER_RE.search(rendered)
    if leftover is not None:
        raise ValueError(f"Unexpanded placeholder {leftover.group(0)!r} in {template_rel}")
    return rendered


def render_target(root: Path, target: dict[str, object]) -> str:
    """Render a single target BSP .gdbinit file deterministically."""
    template_rel = str(target["template"])
    template_path = root / template_rel
    template_text = template_path.read_text(encoding="utf-8")

    rtt_text = (root / RTT_TEMPLATE_REL).read_text(encoding="utf-8").rstrip("\n")
    python_loader_template = (root / PYTHON_LOADER_TEMPLATE_REL).read_text(
        encoding="utf-8"
    ).rstrip("\n")

    flags = {str(k): bool(v) for k, v in dict(target.get("flags", {})).items()}
    variables: dict[str, str] = {
        str(k): str(v) for k, v in dict(target.get("vars", {})).items()
    }

    header_comments = [str(line) for line in list(target.get("header_comments", []))]
    variables["HEADER_COMMENTS"] = "\n".join(header_comments)

    connect_comments = [str(line) for line in list(target.get("connect_comments", []))]
    if connect_comments:
        variables["CONNECT_COMMENTS"] = "\n".join(connect_comments)

    connect_breakpoints = [str(sym) for sym in list(target.get("connect_breakpoints", []))]
    if not connect_breakpoints:
        raise ValueError(f"{target.get('output')}: expected non-empty 'connect_breakpoints'")
    variables["CONNECT_BREAKPOINTS"] = "\n".join(
        f"    break {sym}" for sym in connect_breakpoints
    )

    variables["RUSTAUTO_RTT"] = rtt_text
    variables["PYTHON_LOADER_AND_CONNECT"] = _replace_placeholders(
        python_loader_template,
        variables,
        PYTHON_LOADER_TEMPLATE_REL,
    )

    rendered = _expand_conditionals(template_text, flags)
    rendered = _replace_placeholders(rendered, variables, template_rel)

    output = _generated_banner(template_rel) + rendered
    # Normalize to LF with a single trailing newline and verify no trailing whitespace.
    output = output.replace("\r\n", "\n").rstrip("\n") + "\n"
    for lineno, line in enumerate(output.splitlines(), start=1):
        if line.endswith((" ", "\t")):
            raise ValueError(
                f"Rendered output for {target['output']}:{lineno} has trailing whitespace"
            )
    return output


def load_targets(root: Path) -> list[dict[str, object]]:
    config_path = root / CONFIG_REL
    data = json.loads(config_path.read_text(encoding="utf-8"))
    targets = data.get("targets")
    if not isinstance(targets, list) or not targets:
        raise ValueError(f"{CONFIG_REL}: expected non-empty 'targets' list")
    return targets


def run_generator(root: Path, *, check: bool) -> int:
    targets = load_targets(root)
    drifted: list[tuple[str, str, str]] = []

    for target in targets:
        out_rel = str(target["output"])
        template_rel = str(target["template"])
        out_path = root / out_rel
        expected = render_target(root, target)

        if check:
            if not out_path.is_file():
                drifted.append((out_rel, template_rel, "file is missing"))
                continue
            actual = out_path.read_text(encoding="utf-8")
            if actual != expected:
                diff_lines = list(
                    difflib.unified_diff(
                        actual.splitlines(keepends=True),
                        expected.splitlines(keepends=True),
                        fromfile=f"a/{out_rel}",
                        tofile=f"b/{out_rel}",
                        n=2,
                    )
                )
                snippet = "".join(diff_lines[:30])
                if len(diff_lines) > 30:
                    snippet += f"... ({len(diff_lines) - 30} more diff lines)\n"
                drifted.append((out_rel, template_rel, snippet))
        else:
            out_path.parent.mkdir(parents=True, exist_ok=True)
            out_path.write_text(expected, encoding="utf-8", newline="\n")

    if check:
        if drifted:
            for out_rel, template_rel, detail in drifted:
                print(
                    f"ERROR: generated GDB init script out of sync: {out_rel}\n"
                    f"  Template:   {template_rel}\n"
                    f"  Parameters: {CONFIG_REL}\n"
                    f"  Fix:        {REGEN_CMD}\n"
                    f"{detail}",
                    file=sys.stderr,
                )
            print(
                f"[gen-bsp-gdbinit] FAIL: {len(drifted)}/{len(targets)} GDB init script(s) "
                f"differ from shared templates. Run `{REGEN_CMD}`.",
                file=sys.stderr,
            )
            return 1
        print(
            f"[gen-bsp-gdbinit] OK: all {len(targets)} generated BSP GDB init scripts match templates."
        )
        return 0

    print(f"[gen-bsp-gdbinit] Regenerated {len(targets)} BSP GDB init scripts.")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify committed BSP .gdbinit files match rendered template output without modifying files.",
    )
    parser.add_argument(
        "--root",
        type=Path,
        default=ROOT,
        help="Repository root directory (defaults to the RustAuto repo root).",
    )
    args = parser.parse_args(argv)
    return run_generator(args.root.resolve(), check=args.check)


if __name__ == "__main__":
    raise SystemExit(main())
