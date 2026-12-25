#!/usr/bin/env python3
"""Extended RAM-only HIL runner for RustAuto TC1.8 on AURIX TC4D9XP via winIDEA."""

import argparse
import struct
import sys

from hil_common import (
    DSPR0_RANGE_UPPER,
    MAILBOX_ADDR,
    PSPR0_RANGE,
    WinIdeaConnectionError,
    WinIdeaSession,
    add_winidea_args,
    parse_elf32,
)


def main() -> int:
    parser = argparse.ArgumentParser(description="Run extended TC4D9XP RAM-only HIL suite")
    parser.add_argument("--elf", default="build/rustc/tricore_tc4d9_hil_ext_O2.elf")
    add_winidea_args(
        parser,
        default_timeout_ms=5000,
        include_reset_halt=True,
    )
    args = parser.parse_args()

    elf = parse_elf32(
        args.elf,
        dspr0_range=DSPR0_RANGE_UPPER,
        symbols=("_start", "_halt", "__TRAP_TABLE"),
    )
    entry, segs, syms = elf.entry, elf.segments, elf.symbols
    halt_addr = syms.get("_halt")
    trap_addr = syms.get("__TRAP_TABLE")
    text_bytes = sum(len(b) for p, b, _ in segs if PSPR0_RANGE[0] <= p < PSPR0_RANGE[1])
    print(
        f"ELF={args.elf} entry=0x{entry:08x} _halt={hex(halt_addr) if halt_addr else None} "
        f"__TRAP_TABLE={hex(trap_addr) if trap_addr else None} pspr0_bytes={text_bytes}"
    )

    try:
        with WinIdeaSession.from_args(args) as session:
            session.halt_cpu0(reset=args.reset_halt)
            session.write_segments(segs)
            session.zero_mailbox(128)
            session.set_entry(entry)
            session.run_to_halt(halt_addr, args.timeout_ms, fallback_run=False)

            pc_post = session.read_register("PC")
            print(f"POST-RUN: PC=0x{pc_post:08x}")

            raw = session.read_memory(MAILBOX_ADDR, 72)
            names = (
                "magic",
                "done",
                "atom_u32",
                "atom_u16",
                "atom_u8",
                "trap_btv_orig",
                "trap_btv_after",
                "trap_count",
                "last_tin",
                "fp_edge_mask",
                "hp_bits",
                "hp_roundtrip_bits",
                "sda_val",
                "sret_fold",
                "bench_crc",
                "bench_cycles",
                "cctrl_orig",
                "cctrl_active",
            )
            got = dict(zip(names, struct.unpack("<18I", raw)))

            exp = {
                "magic": 0x45585431,
                "done": 0xCAFEBABE,
                "atom_u32": 67,
                "atom_u16": 40,
                "atom_u8": 57,
                "fp_edge_mask": 0x0FFF,
                "hp_bits": 0x3E00,
                "hp_roundtrip_bits": 0x3FC00000,
                "sda_val": 0x12345678,
                "sret_fold": 709,
            }
            if trap_addr is not None and got["trap_btv_after"] == trap_addr:
                exp["trap_count"] = 1
                exp["last_tin"] = 3

            mismatches = []
            for name in names:
                val = got[name]
                if name in exp:
                    ok = val == exp[name]
                    tag = "PASS" if ok else "FAIL"
                    print(f"  {tag} {name:18s} = 0x{val:08x} (expected 0x{exp[name]:08x})")
                    if not ok:
                        mismatches.append(name)
                else:
                    print(f"  INFO {name:18s} = 0x{val:08x} ({val})")

            if got["trap_btv_after"] != trap_addr:
                print(
                    f"  NOTE BTV unchanged (0x{got['trap_btv_after']:08x} != 0x{trap_addr:08x}); "
                    "ENDINIT protected on TC4D9XP (WDT untouched)."
                )

            if mismatches:
                print(f"HIL EXT FAILED: {mismatches}", file=sys.stderr)
                return 1
            print(
                f"HIL EXT PASSED (bench_crc=0x{got['bench_crc']:08x}, "
                f"bench_cycles={got['bench_cycles']}, pspr0_bytes={text_bytes})"
            )
            return 0
    except WinIdeaConnectionError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
