#!/usr/bin/env python3
"""Run one or more TriCore ELF32 binaries on QEMU tc37x and assert halt d2 values.

Usage:
  scripts/run-qemu-check.py [--symbol _halt] SPEC [SPEC ...]

Each SPEC has the form:
  ELF=EXPECTED[:LABEL]

EXPECTED is either:
  - an integer literal (decimal or 0x... hex)
  - @exit:HOST_BIN  (runs HOST_BIN and uses its process exit code)
  - @HOST_BIN       (runs HOST_BIN and parses its decimal/hex stdout)
"""

from __future__ import annotations

import argparse
import importlib.util
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent


def _load_qemu_runner():
    path = ROOT / "scripts" / "c-differential-qemu.py"
    spec = importlib.util.spec_from_file_location("c_differential_qemu", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Failed to load {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _resolve_expected(raw: str) -> int:
    if raw.startswith("@exit:"):
        bin_path = raw[len("@exit:") :]
        proc = subprocess.run([bin_path], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        return proc.returncode
    if raw.startswith("@"):
        bin_path = raw[1:]
        out = subprocess.check_output([bin_path], text=True).strip()
        return int(out, 0)
    return int(raw, 0)


def _parse_spec(spec: str) -> tuple[str, int, str]:
    if "=" not in spec:
        raise ValueError(f"Invalid spec '{spec}' (expected ELF=EXPECTED[:LABEL])")
    elf, rhs = spec.split("=", 1)
    # Split optional :LABEL from the right, ignoring ':' in '@exit:PATH'.
    if rhs.startswith("@exit:"):
        rest = rhs[len("@exit:") :]
        if ":" in rest:
            bin_path, label = rest.rsplit(":", 1)
            expected_raw = f"@exit:{bin_path}"
        else:
            expected_raw, label = rhs, elf
    elif ":" in rhs:
        expected_raw, label = rhs.rsplit(":", 1)
    else:
        expected_raw, label = rhs, elf
    return elf, _resolve_expected(expected_raw), label


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--symbol", default="_halt", help="Halt symbol name (default: _halt)")
    parser.add_argument("specs", nargs="+", metavar="ELF=EXPECTED[:LABEL]")
    args = parser.parse_args(argv)

    runner = _load_qemu_runner()
    for raw in args.specs:
        elf, expected, label = _parse_spec(raw)
        pc = runner.find_symbol(elf, args.symbol)
        got = runner.run_qemu_tricore(elf, pc)
        if got != expected:
            print(
                f"ERROR: {label} mismatch: tc37x d2={got} != expected={expected}",
                file=sys.stderr,
            )
            return 1
        print(f"{label} QEMU tc37x PASS: d2={got} == expected={expected}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
