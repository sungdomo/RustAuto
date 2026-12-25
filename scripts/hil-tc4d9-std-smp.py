#!/usr/bin/env python3
"""Compatibility shim for TC4D9XP Rust std SMP HIL runner (delegates to scripts/hil.py)."""

import sys

from hil.cli import main

if __name__ == "__main__":
    raise SystemExit(main(["--target", "tc4d9", "--suite", "std-smp", *sys.argv[1:]]))
