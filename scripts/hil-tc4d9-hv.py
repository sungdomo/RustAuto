#!/usr/bin/env python3
"""RAM-only TC1.8 virtualization (+hv) HIL runner for AURIX TC4D9XP via winIDEA."""

import argparse
import struct
import sys

from hil_common import (
    DSPR0_RANGE_UPPER,
    MAILBOX_ADDR,
    WinIdeaConnectionError,
    WinIdeaSession,
    add_winidea_args,
    parse_elf32,
)


def main() -> int:
    parser = argparse.ArgumentParser(description="Run TC1.8 +hv RAM-only HIL test on TC4D9XP")
    parser.add_argument("--elf", default="build/rustc/tricore_tc4d9_hil_hv.elf")
    add_winidea_args(
        parser,
        default_timeout_ms=5000,
        include_reset_halt=True,
        reset_halt_default=True,
    )
    args = parser.parse_args()

    elf = parse_elf32(
        args.elf,
        dspr0_range=DSPR0_RANGE_UPPER,
        symbols=("_start", "_halt", "__HV_TRAP_TABLE"),
    )
    entry, segs, syms = elf.entry, elf.segments, elf.symbols
    halt_addr = syms.get("_halt")
    hv_table = syms.get("__HV_TRAP_TABLE")
    print(
        f"ELF={args.elf} entry=0x{entry:08x} _halt={hex(halt_addr) if halt_addr else None} "
        f"__HV_TRAP_TABLE={hex(hv_table) if hv_table else None}"
    )

    try:
        with WinIdeaSession.from_args(args) as session:
            session.halt_cpu0(reset=True)
            session.write_segments(segs)
            session.zero_mailbox(128)
            session.set_entry(entry)
            session.run_to_halt(halt_addr, args.timeout_ms, fallback_run=False)

            pc_post = session.read_register("PC")
            print(f"POST-RUN: PC=0x{pc_post:08x}")

            raw = session.read_memory(MAILBOX_ADDR, 64)
            names = (
                "magic",
                "done",
                "vcon0_orig",
                "vcon0_after",
                "vcon1_in_hv",
                "bhv_after",
                "dpr0_lo",
                "dpr0_hi",
                "cpr0_lo",
                "cpr0_hi",
                "hv_call_count",
                "first_tin",
                "last_tin",
                "hv_reply",
                "guest_resumed",
                "guest_post",
            )
            got = dict(zip(names, struct.unpack("<16I", raw)))

            exp = {
                "magic": 0x48563138,
                "done": 0xCAFEBABE,
                "vcon0_after": 1,
                "vcon1_in_hv": 0,
                "bhv_after": hv_table,
                "dpr0_lo": 0x70030000,
                "dpr0_hi": 0x70038000,
                "cpr0_lo": 0x70100000,
                "cpr0_hi": 0x70110000,
                "hv_call_count": 2,
                "first_tin": 7,
                "last_tin": 42,
                "hv_reply": 0x2337,
                "guest_resumed": 1,
                "guest_post": 0x2337 ^ 0x5A5A,
            }

            mismatches = []
            for name in names:
                val = got[name]
                if name in exp:
                    ok = val == exp[name]
                    tag = "PASS" if ok else "FAIL"
                    print(f"  {tag} {name:15s} = 0x{val:08x} (expected 0x{exp[name]:08x})")
                    if not ok:
                        mismatches.append(name)
                else:
                    print(f"  INFO {name:15s} = 0x{val:08x} ({val})")

            if mismatches:
                print(f"HV HIL FAILED: {mismatches}", file=sys.stderr)
                return 1
            print(f"HV HIL PASSED: {len(exp)}/{len(exp)} TC1.8 +hv assertions verified on live TC4D9XP silicon!")
            return 0
    except WinIdeaConnectionError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
