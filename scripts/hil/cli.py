"""Unified CLI for RustAuto TriCore TC4D9XP and RH850/U2B24E HIL runners."""

from __future__ import annotations

import argparse
import sys
from typing import Any

from .elf import ElfError, fmt_addr, parse_elf
from .profiles import BOARDS, SUITES, get_board_profile, get_suite_profile
from .winidea import (
    BackendUnavailableError,
    HilRuntimeError,
    RunOptions,
    run_tc4d9_winidea,
    run_u2b24e_winidea,
)

SUPPORTED_BACKENDS = ("dry-run", "winidea")


def build_parser() -> argparse.ArgumentParser:
    """Build the unified argparse parser shared across all targets and suites."""
    tc4d9_suites = ", ".join(SUITES["tc4d9"])
    u2b24e_suites = ", ".join(SUITES["u2b24e"])
    parser = argparse.ArgumentParser(
        prog="hil.py",
        description=(
            "Unified RAM-only Hardware-in-the-Loop (HIL) runner for RustAuto "
            "(TriCore TC4D9XP and RH850/U2B24E)."
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog=(
            "Suites by target:\n"
            f"  tc4d9 : {tc4d9_suites}\n"
            f"  u2b24e: {u2b24e_suites}\n"
        ),
    )
    parser.add_argument(
        "--target",
        required=True,
        choices=tuple(BOARDS),
        help="Target board profile.",
    )
    parser.add_argument(
        "--suite",
        required=True,
        help="HIL verification suite name (validated per --target).",
    )
    parser.add_argument(
        "--elf",
        default=None,
        help="Path to RAM-only ELF executable (defaults to the suite profile's ELF path).",
    )
    parser.add_argument(
        "--backend",
        default="winidea",
        metavar="{dry-run,winidea}",
        help="Execution backend: dry-run or winidea (default: winidea).",
    )
    parser.add_argument(
        "--workspace",
        default=None,
        help="winIDEA workspace (.xjrf) path (defaults to the board profile's workspace).",
    )
    parser.add_argument(
        "--winidea",
        default="/snap/bin/winidea",
        help="Path to winIDEA launcher executable (default: /snap/bin/winidea).",
    )
    parser.add_argument(
        "--host",
        default="127.0.0.1",
        help="winIDEA TCP host (default: 127.0.0.1).",
    )
    parser.add_argument(
        "--port",
        type=int,
        default=5315,
        help="winIDEA TCP port (default: 5315).",
    )
    parser.add_argument(
        "--launch",
        action=argparse.BooleanOptionalAction,
        default=True,
        help="Launch winIDEA automatically if not listening on host:port (default: --launch).",
    )
    parser.add_argument(
        "--reset-halt",
        action=argparse.BooleanOptionalAction,
        default=None,
        help=(
            "Reset and halt the target before RAM loading; --no-reset-halt stops without reset "
            "(defaults to suite profile: --reset-halt for tc4d9/hv and u2b24e, "
            "--no-reset-halt for other tc4d9 suites)."
        ),
    )
    parser.add_argument(
        "--reboot-flash",
        action="store_true",
        default=False,
        help="Resume PFLASH firmware via resetAndRun() after HIL verification completes.",
    )
    parser.add_argument(
        "--timeout-ms",
        type=int,
        default=None,
        help="Target execution wait timeout in milliseconds (defaults to suite profile).",
    )
    return parser


def main(argv: list[str] | None = None, *, ic: Any = None) -> int:
    """Parse CLI arguments, validate the ELF, and execute the selected backend."""
    parser = build_parser()
    args = parser.parse_args(argv)

    if args.backend == "gdb":
        print(
            "ERROR: backend 'gdb' is not supported yet (no live GDB RSP client is implemented). "
            "Use --backend dry-run or --backend winidea.",
            file=sys.stderr,
        )
        return 2
    if args.backend not in SUPPORTED_BACKENDS:
        valid = ", ".join(SUPPORTED_BACKENDS)
        print(
            f"ERROR: unsupported backend {args.backend!r}. Supported backends: {valid}.",
            file=sys.stderr,
        )
        return 2

    try:
        board = get_board_profile(args.target)
        profile = get_suite_profile(args.target, args.suite)
    except KeyError as exc:
        print(f"ERROR: {exc.args[0]}", file=sys.stderr)
        return 2

    elf_path = args.elf if args.elf is not None else profile.default_elf
    workspace = args.workspace if args.workspace is not None else board.default_workspace
    reset_halt = (
        args.reset_halt if args.reset_halt is not None else profile.default_reset_halt
    )
    timeout_ms = (
        args.timeout_ms if args.timeout_ms is not None else profile.default_timeout_ms
    )

    try:
        elf = parse_elf(
            elf_path,
            expected_machine=board.e_machine,
            ram_ranges=profile.ram_ranges,
            ram_label=profile.ram_label,
        )
    except ElfError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    missing = [sym for sym in profile.required_symbols if sym not in elf.symbols]
    if missing:
        print(
            f"ERROR: Missing required symbol(s) in {elf.path} for "
            f"{profile.target}/{profile.name}: {', '.join(missing)}",
            file=sys.stderr,
        )
        return 1

    total_bytes = sum(len(payload) for _pa, payload, _ms in elf.segments)
    print(
        f"[hil:{profile.target}/{profile.name}] {elf.path} backend={args.backend} "
        f"entry=0x{elf.e_entry:08x} e_flags=0x{elf.e_flags:08x} "
        f"ram_segs={len(elf.segments)} bytes={total_bytes}"
    )
    for sym in profile.required_symbols:
        print(f"  sym {sym:16s} = {fmt_addr(elf.symbols.get(sym))}")
    for sym in profile.optional_symbols:
        if sym in elf.symbols:
            print(f"  sym {sym:16s} = {fmt_addr(elf.symbols.get(sym))} (optional)")
    for paddr, payload, memsz in elf.segments:
        print(
            f"  PT_LOAD 0x{paddr:08x} filesz=0x{len(payload):x} "
            f"memsz=0x{memsz:x} [RAM OK]"
        )

    if args.backend == "dry-run":
        print(
            f"[hil:{profile.target}/{profile.name}] DRY-RUN PASS "
            "(strict RAM-only PT_LOAD & symbols verified)"
        )
        return 0

    opts = RunOptions(
        workspace=workspace,
        winidea=args.winidea,
        host=args.host,
        port=args.port,
        launch=args.launch,
        reset_halt=reset_halt,
        reboot_flash=args.reboot_flash,
        timeout_ms=timeout_ms,
    )

    try:
        if profile.target == "tc4d9":
            return run_tc4d9_winidea(profile, elf, opts, ic=ic)
        return run_u2b24e_winidea(profile, elf, opts, ic=ic)
    except BackendUnavailableError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2
    except HilRuntimeError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1
