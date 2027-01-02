#!/usr/bin/env python3
"""Generate standalone BSP linker scripts from shared templates under bsp/common/ld/.

Usage:
  python3 scripts/gen-bsp-linker-scripts.py           # Write all generated scripts
  python3 scripts/gen-bsp-linker-scripts.py --check   # Verify committed scripts match templates
"""

from __future__ import annotations

import argparse
import difflib
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent.parent
CONFIG_REL = "bsp/common/ld/targets.json"
REGEN_CMD = "python3 scripts/gen-bsp-linker-scripts.py"

_IF_RE = re.compile(r"^\{\{@if\s+([A-Za-z0-9_]+)\}\}\n(.*?)\{\{@endif\}\}\n?", re.M | re.S)
_FOR_RE = re.compile(
    r"^\{\{@for\s+([A-Za-z_][A-Za-z0-9_]*)\s+in\s+([A-Za-z0-9_]+)\}\}\n(.*?)^\{\{@endfor\}\}\n?",
    re.M | re.S,
)
_BLOCKS_RE = re.compile(
    r"^\{\{@blocks\s+([A-Za-z0-9_]+)\}\}\n(.*?)\{\{@endblocks\}\}",
    re.M | re.S,
)
_BLOCK_RE = re.compile(r"^\{\{@block\s+([A-Za-z0-9_]+)\}\}\n(.*?)\n\{\{@endblock\}\}", re.M | re.S)
_PLACEHOLDER_RE = re.compile(r"\{\{([^{}]+)\}\}")


def _format_memory_regions(groups: list[list[list[str]]]) -> str:
    rendered_groups: list[str] = []
    for group in groups:
        lines = [
            f"  {name:<14} {attrs:<5} : ORIGIN = {origin}, LENGTH = {length}"
            for name, attrs, origin, length in group
        ]
        rendered_groups.append("\n".join(lines))
    return "\n\n".join(rendered_groups)


def _generated_banner(template_rel: str) -> str:
    return (
        "/* GENERATED FILE -- DO NOT EDIT DIRECTLY.\n"
        f" * Template:   {template_rel}\n"
        f" * Parameters: {CONFIG_REL}\n"
        f" * Regenerate: {REGEN_CMD}\n"
        " */\n\n"
    )


def _expand_conditionals(text: str, flags: dict[str, bool]) -> str:
    def _replace(match: re.Match[str]) -> str:
        flag_name = match.group(1)
        body = match.group(2)
        if flag_name not in flags:
            raise ValueError(f"Unknown template flag: {flag_name}")
        return body if flags[flag_name] else ""

    return _IF_RE.sub(_replace, text)


def _expand_loops(text: str, loops_cfg: dict[str, list[str]]) -> str:
    def _replace(match: re.Match[str]) -> str:
        var_name = match.group(1)
        list_key = match.group(2)
        body = match.group(3)
        if "{{@for" in body:
            raise ValueError(f"Nested {{{{@for}}}} loops are not supported (loop '{list_key}')")
        if list_key not in loops_cfg:
            raise ValueError(f"Unknown template loop: {list_key}")
        items = loops_cfg[list_key]
        if not isinstance(items, list) or any(not isinstance(item, str) for item in items):
            raise ValueError(f"Template loop '{list_key}' must be a list of strings")
        placeholder = f"{{{{{var_name}}}}}"
        return "".join(body.replace(placeholder, item) for item in items)

    expanded = _FOR_RE.sub(_replace, text)
    if "{{@for" in expanded:
        raise ValueError("Unclosed or malformed {{@for}} directive")
    if "{{@endfor" in expanded:
        raise ValueError("Unexpected {{@endfor}} without matching {{@for}}")
    return expanded


def _expand_blocks(text: str, blocks_cfg: dict[str, list[str]]) -> str:
    def _replace(match: re.Match[str]) -> str:
        order_key = match.group(1)
        inner = match.group(2)
        if order_key not in blocks_cfg:
            raise ValueError(f"Missing block order configuration: {order_key}")
        defined: dict[str, str] = {}
        for block_match in _BLOCK_RE.finditer(inner):
            block_name = block_match.group(1)
            block_body = block_match.group(2)
            if block_name in defined:
                raise ValueError(f"Duplicate template block: {block_name}")
            defined[block_name] = block_body
        order = blocks_cfg[order_key]
        missing = [name for name in order if name not in defined]
        if missing:
            raise ValueError(f"Unknown block(s) in {order_key}: {missing}")
        unused = [name for name in defined if name not in order]
        if unused:
            raise ValueError(f"Unused block(s) in {order_key}: {unused}")
        return "\n\n".join(defined[name] for name in order)

    return _BLOCKS_RE.sub(_replace, text)


def render_target(root: Path, target: dict[str, object]) -> str:
    """Render a single target linker script deterministically."""
    template_rel = str(target["template"])
    template_path = root / template_rel
    template_text = template_path.read_text(encoding="utf-8")

    flags = {str(k): bool(v) for k, v in dict(target.get("flags", {})).items()}
    raw_loops = target.get("loops", {})
    if not isinstance(raw_loops, dict):
        raise ValueError(f"Target '{target['output']}' loops configuration must be an object")
    loops_cfg: dict[str, list[str]] = {}
    for k, v in raw_loops.items():
        if not isinstance(v, list) or any(not isinstance(item, str) for item in v):
            raise ValueError(f"Template loop '{k}' must be a list of strings")
        loops_cfg[str(k)] = list(v)
    blocks_cfg = {
        str(k): [str(item) for item in v]
        for k, v in dict(target.get("blocks", {})).items()
    }
    variables: dict[str, str] = {
        str(k): str(v) for k, v in dict(target.get("vars", {})).items()
    }

    header_comments = [str(line) for line in list(target.get("header_comments", []))]
    variables["HEADER_COMMENTS"] = "\n".join(header_comments)

    if "memory_groups" in target:
        variables["MEMORY_REGIONS"] = _format_memory_regions(target["memory_groups"])

    rendered = _expand_conditionals(template_text, flags)
    rendered = _expand_loops(rendered, loops_cfg)
    rendered = _expand_blocks(rendered, blocks_cfg)

    def _replace_var(match: re.Match[str]) -> str:
        key = match.group(1).strip()
        if key not in variables:
            raise ValueError(f"Unbound template variable '{{{{{key}}}}}' in {template_rel}")
        return variables[key]

    rendered = _PLACEHOLDER_RE.sub(_replace_var, rendered)

    leftover = _PLACEHOLDER_RE.search(rendered)
    if leftover is not None:
        raise ValueError(f"Unexpanded placeholder {leftover.group(0)!r} in {template_rel}")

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
                    f"ERROR: generated linker script out of sync: {out_rel}\n"
                    f"  Template:   {template_rel}\n"
                    f"  Parameters: {CONFIG_REL}\n"
                    f"  Fix:        {REGEN_CMD}\n"
                    f"{detail}",
                    file=sys.stderr,
                )
            print(
                f"[gen-bsp-linker-scripts] FAIL: {len(drifted)}/{len(targets)} linker script(s) "
                f"differ from shared templates. Run `{REGEN_CMD}`.",
                file=sys.stderr,
            )
            return 1
        print(
            f"[gen-bsp-linker-scripts] OK: all {len(targets)} generated BSP linker scripts match templates."
        )
        return 0

    print(f"[gen-bsp-linker-scripts] Regenerated {len(targets)} BSP linker scripts.")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify committed BSP linker scripts match rendered template output without modifying files.",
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
