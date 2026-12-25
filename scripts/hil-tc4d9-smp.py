#!/usr/bin/env python3
"""RAM-only dual-core CPU0+CPU1 SMP HIL runner on AURIX TC4D9XP via winIDEA."""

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
    parser = argparse.ArgumentParser(description="Run RAM-only dual-core SMP HIL test on TC4D9XP")
    parser.add_argument("--elf", default="build/clang-hil/tc4d9_hil_smp.elf")
    add_winidea_args(
        parser,
        default_timeout_ms=8000,
        include_reset_halt=True,
        include_reboot_flash=True,
    )
    args = parser.parse_args()

    elf = parse_elf32(
        args.elf,
        dspr0_range=DSPR0_RANGE_UPPER,
        symbols=("_start", "_halt"),
    )
    entry, segs, syms = elf.entry, elf.segments, elf.symbols
    halt_addr = syms.get("_halt")
    print(f"ELF entry=0x{entry:08x} _halt={hex(halt_addr) if halt_addr is not None else None} segs={len(segs)}")
    for paddr, blob, memsz in segs:
        print(f"  PT_LOAD paddr=0x{paddr:08x} filesz={len(blob)} memsz={memsz} (RAM OK)")

    try:
        with WinIdeaSession.from_args(args) as session:
            session.halt_cpu0(reset=args.reset_halt)
            session.write_segments(segs)
            session.zero_mailbox(64)
            session.set_entry(entry)
            session.run_to_halt(
                halt_addr,
                args.timeout_ms,
                fallback_wait_ms=min(args.timeout_ms, 1000),
                fallback_sleep_s=0.5,
            )

            pc_post = session.read_register("PC")
            print(f"POST-RUN: PC=0x{pc_post:08x}")

            names = (
                "magic",
                "cpu0_id",
                "cpu1_id",
                "shared_lock_sum",
                "cpu0_errno",
                "cpu1_errno",
                "cpu0_heap_ok",
                "cpu1_heap_ok",
                "cpu0_eh_sum",
                "cpu1_eh_sum",
                "atomic64_lo",
                "atomic64_hi",
            )
            raw = session.read_memory(MAILBOX_ADDR, 48)
            got = dict(zip(names, struct.unpack("<12I", raw)))
            exp = {
                "magic": 0x534D5031,
                "cpu0_id": 0,
                "cpu1_id": 1,
                "shared_lock_sum": 4000,
                "cpu0_errno": 101,
                "cpu1_errno": 202,
                "cpu0_heap_ok": 64,
                "cpu1_heap_ok": 64,
                "cpu0_eh_sum": 210,
                "cpu1_eh_sum": 2100,
                "atomic64_lo": 0x000007B0,
                "atomic64_hi": 0x00000002,
            }

            mismatches = []
            for name in names:
                val = got[name]
                ok = val == exp[name]
                tag = "PASS" if ok else "FAIL"
                print(f"  {tag} {name:16s} = 0x{val:08x} (expected 0x{exp[name]:08x})")
                if not ok:
                    mismatches.append(name)

            if args.reboot_flash:
                session.reboot_flash()

            if mismatches:
                print(f"SMP HIL FAILED: mismatched fields: {mismatches}")
                return 1
            print(f"SMP HIL PASSED: {len(exp)}/{len(exp)} CPU0+CPU1 assertions verified on live TC4D9XP silicon!")
            return 0
    except WinIdeaConnectionError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
