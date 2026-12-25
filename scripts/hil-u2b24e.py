#!/usr/bin/env python3
"""Compatibility shim for RH850/U2B24E HIL runner (delegates to scripts/hil.py)."""

import sys

from hil.cli import main


def _translate_args(argv: list[str]) -> list[str]:
    forwarded: list[str] = ["--target", "u2b24e"]
    has_suite = False
    has_backend = False
    has_help = any(arg in ("-h", "--help") for arg in argv)

    for arg in argv:
        if arg == "--mode":
            forwarded.append("--suite")
            has_suite = True
        elif arg.startswith("--mode="):
            forwarded.append("--suite=" + arg.split("=", 1)[1])
            has_suite = True
        else:
            if arg == "--suite" or arg.startswith("--suite="):
                has_suite = True
            if arg == "--backend" or arg.startswith("--backend="):
                has_backend = True
            forwarded.append(arg)

    if not has_help:
        if not has_suite:
            forwarded.extend(["--suite", "base"])
        if not has_backend:
            forwarded.extend(["--backend", "dry-run"])
    return forwarded


if __name__ == "__main__":
    raise SystemExit(main(_translate_args(sys.argv[1:])))
