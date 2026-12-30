"""Canonical RustAuto toolchain discovery and DWARF verification helpers.

Re-exports the shared implementations from ``cli_util`` so all scripts share
one authoritative implementation.
"""

from __future__ import annotations

from pathlib import Path

import cli_util


def find_rustc(
    root_dir: Path,
    prefix: Path | None = None,
    *,
    prefer_stage1: bool = False,
    required: bool = True,
) -> Path | None:
    """Locate the RustAuto cross-compiling ``rustc`` binary."""
    return cli_util.find_rustc(
        root_dir,
        prefix,
        prefer_stage1=prefer_stage1,
        required=required,
    )


def find_host_rustc(purpose: str = "") -> str:
    """Locate the host ``rustc`` executable for differential oracles."""
    return cli_util.find_host_rustc(purpose=purpose)


def find_sysroot(
    root_dir: Path,
    target: str,
    prefix: Path | None = None,
    *,
    require_alloc: bool = False,
    prefer_build_sysroot: bool = False,
    required: bool = True,
) -> Path | None:
    """Locate the compiled RustAuto sysroot ``lib/`` directory for ``target``."""
    return cli_util.find_sysroot(
        root_dir,
        target,
        prefix,
        require_alloc=require_alloc,
        prefer_build_sysroot=prefer_build_sysroot,
        required=required,
    )


def verify_dwarf(
    dwarfdump: str,
    elf_path: Path,
    *,
    max_output_chars: int = 300,
) -> str | None:
    """Run ``llvm-dwarfdump --verify`` on ``elf_path``; return error string or ``None``."""
    return cli_util.verify_dwarf(
        dwarfdump,
        elf_path,
        max_output_chars=max_output_chars,
    )
