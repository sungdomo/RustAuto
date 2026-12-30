"""Shared standard-library CLI preflight, tool resolution, and error helpers.

Provides executable preflight checks, lazy llvm-dwarfdump resolution, and
consistent stderr error reporting so developer scripts fail fast with
actionable recovery hints instead of raw Python tracebacks.
"""

from __future__ import annotations

import argparse
from collections.abc import Sequence
from dataclasses import dataclass
import os
from pathlib import Path
import shutil
import subprocess
import sys
from typing import NoReturn


def default_jobs(cap: int = 8) -> int:
    """Return a bounded default worker count for parallel subprocess pools."""
    return min(cap, os.cpu_count() or 4)


def positive_int(value: str) -> int:
    """Argparse type validator accepting strictly positive integers (>= 1)."""
    try:
        parsed = int(value)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(f"invalid positive integer: {value!r}") from exc
    if parsed < 1:
        raise argparse.ArgumentTypeError(f"must be a positive integer (>= 1), got {parsed}")
    return parsed


@dataclass(frozen=True)
class ToolSpec:
    """Required executable and actionable recovery hint when missing."""

    name: str
    path: str | Path
    hint: str


def die(message: str, code: int = 1) -> NoReturn:
    """Print an error message to stderr and exit with a non-zero status."""
    print(f"ERROR: {message}", file=sys.stderr)
    raise SystemExit(code)


def _is_explicit_path(tool: str | Path) -> bool:
    raw = os.fspath(tool)
    if os.sep in raw:
        return True
    if os.altsep is not None and os.altsep in raw:
        return True
    return False


def resolve_tool(tool: str | Path, *, root: Path | None = None) -> str | None:
    """Return an executable path for ``tool`` or ``None`` if unavailable.

    Explicit paths (containing a directory separator) are checked directly as
    executable files, resolving relative paths against ``root`` when given.
    Bare command names are looked up on ``PATH`` via ``shutil.which``.
    """
    raw = os.fspath(tool)
    if not raw:
        return None
    if _is_explicit_path(raw):
        candidate = Path(raw)
        if not candidate.is_absolute() and root is not None:
            candidate = root / candidate
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return str(candidate)
        return None
    return shutil.which(raw)


def find_tool(
    override: str | Path | None,
    default_path: str | Path,
    name: str,
    *,
    root: Path | None = None,
) -> str | None:
    """Resolve an executable from an explicit override, a default path, or ``PATH``."""
    if override:
        return resolve_tool(override, root=root)
    resolved_default = resolve_tool(default_path, root=root)
    if resolved_default is not None:
        return resolved_default
    return resolve_tool(name, root=root)


def run_checked(
    cmd: Sequence[str | os.PathLike[str]],
    *,
    cwd: str | os.PathLike[str] | None = None,
    allow_fail: bool = False,
) -> subprocess.CompletedProcess[str]:
    """Run a command capturing text output, raising ``RuntimeError`` on failure unless allowed."""
    cmd_strs = [os.fspath(part) for part in cmd]
    proc = subprocess.run(cmd_strs, cwd=cwd, text=True, capture_output=True)
    if proc.returncode != 0 and not allow_fail:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd_strs)}\n"
            f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    return proc


def find_missing_tools(
    specs: Sequence[ToolSpec],
    *,
    root: Path | None = None,
) -> list[ToolSpec]:
    """Return all ``ToolSpec`` entries that are missing or not executable."""
    missing: list[ToolSpec] = []
    for spec in specs:
        if resolve_tool(spec.path, root=root) is None:
            missing.append(spec)
    return missing


def require_tools(
    specs: Sequence[ToolSpec],
    *,
    root: Path | None = None,
) -> None:
    """Verify all required tools exist and are executable, or exit non-zero."""
    missing = find_missing_tools(specs, root=root)
    if not missing:
        return
    lines = ["Missing required tool(s):"]
    for spec in missing:
        lines.append(f"  - {spec.name}: {os.fspath(spec.path)}")
        if spec.hint:
            lines.append(f"    Recovery: {spec.hint}")
    print("\n".join(lines), file=sys.stderr)
    raise SystemExit(1)


def resolve_dwarfdump(env_var: str = "LLVM_DWARFDUMP") -> str:
    """Lazily resolve ``llvm-dwarfdump`` without spawning subprocesses.

    Honors ``env_var`` when set and non-empty; otherwise prefers
    ``llvm-dwarfdump-22`` on ``PATH`` and falls back to ``llvm-dwarfdump``.
    """
    override = os.environ.get(env_var, "").strip()
    if override:
        return override
    if shutil.which("llvm-dwarfdump-22") is not None:
        return "llvm-dwarfdump-22"
    return "llvm-dwarfdump"
