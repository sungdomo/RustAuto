"""Canonical RustAuto toolchain discovery and DWARF verification helpers."""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess


def find_rustc(
    root_dir: Path,
    prefix: Path | None = None,
    *,
    prefer_stage1: bool = False,
    required: bool = True,
) -> Path | None:
    """Locate the RustAuto cross-compiling ``rustc`` binary."""
    candidates: list[Path] = []
    if prefix is not None:
        candidates.append(prefix / "bin" / "rustc")
    toolchain_bin = root_dir / "build" / "toolchain" / "bin" / "rustc"
    stage1_bin = (
        root_dir
        / "upstream"
        / "rust"
        / "build"
        / "x86_64-unknown-linux-gnu"
        / "stage1"
        / "bin"
        / "rustc"
    )
    if prefer_stage1:
        candidates.extend([stage1_bin, toolchain_bin])
    else:
        candidates.extend([toolchain_bin, stage1_bin])
    for cand in candidates:
        if cand.is_file() and os.access(cand, os.X_OK):
            return cand
    if required:
        raise RuntimeError(f"Could not locate RustAuto rustc (checked: {candidates})")
    return None


def find_host_rustc(purpose: str = "") -> str:
    """Locate the host ``rustc`` executable for differential oracles."""
    env_rustc = os.environ.get("RUSTC")
    if env_rustc and shutil.which(env_rustc):
        return env_rustc
    found = shutil.which("rustc")
    if found:
        return found
    alt = Path.home() / ".cargo" / "bin" / "rustc"
    if alt.is_file():
        return str(alt)
    suffix = f" {purpose}" if purpose else ""
    raise RuntimeError(f"Could not locate host rustc{suffix}.")


def find_sysroot(
    root_dir: Path,
    target: str,
    prefix: Path | None = None,
    *,
    require_alloc: bool = False,
    required: bool = True,
) -> Path | None:
    """Locate the compiled RustAuto sysroot ``lib/`` directory for ``target``."""
    candidates: list[Path] = []
    if prefix is not None:
        candidates.append(prefix / "lib" / "rustlib" / target / "lib")
    candidates.extend(
        [
            root_dir / "build" / "toolchain" / "lib" / "rustlib" / target / "lib",
            root_dir / "build" / "sysroot" / target,
        ]
    )
    req_rlibs = ("libcore.rlib", "libcompiler_builtins.rlib") + (
        ("liballoc.rlib",) if require_alloc else ()
    )
    for cand in candidates:
        if all((cand / rlib).is_file() for rlib in req_rlibs):
            return cand
    if required:
        label = "core/alloc sysroot" if require_alloc else "sysroot"
        raise RuntimeError(f"Could not locate {label} for {target} (checked: {candidates})")
    return None


def verify_dwarf(dwarfdump: str, elf_path: Path) -> str | None:
    """Run ``llvm-dwarfdump --verify`` on ``elf_path``; return error string or ``None``."""
    proc = subprocess.run(
        [dwarfdump, "--verify", str(elf_path)],
        text=True,
        capture_output=True,
        check=False,
    )
    if proc.returncode != 0:
        detail = (proc.stdout + proc.stderr).strip()[:300]
        return f"llvm-dwarfdump --verify failed: {detail}"
    return None
