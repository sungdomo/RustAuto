#!/usr/bin/env python3
"""RAM-only C++17 HIL runner (DFPU, RTTI, .eh_frame EH, setjmp, SDA, errno) on AURIX TC4D9XP."""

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
    parser = argparse.ArgumentParser(description="Run RAM-only C++17 HIL test on TC4D9XP")
    parser.add_argument("--elf", default="build/clang-hil/tc4d9_hil_c.elf")
    add_winidea_args(
        parser,
        default_timeout_ms=5000,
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
                fallback_wait_ms=min(args.timeout_ms, 500),
                fallback_sleep_s=0.3,
            )

            pc_post = session.read_register("PC")
            print(f"POST-RUN: PC=0x{pc_post:08x}")

            names = (
                "magic",
                "core_id",
                "sda_combined",
                "rtti_tag",
                "eh_val",
                "setjmp_val",
                "dfpu_int",
                "errno_val",
            )
            raw = session.read_memory(MAILBOX_ADDR, 32)
            got = dict(zip(names, struct.unpack("<8I", raw)))
            exp = {
                "magic": 0xC11C1701,
                "core_id": 0,
                "sda_combined": 0x12345678,
                "rtti_tag": 0xCAFE,
                "eh_val": 0xE107 + 820,
                "setjmp_val": 42,
                "dfpu_int": 483,
                "errno_val": 17,
            }

            mismatches = []
            for name in names:
                val = got[name]
                ok = val == exp[name]
                tag = "PASS" if ok else "FAIL"
                print(f"  {tag} {name:14s} = 0x{val:08x} (expected 0x{exp[name]:08x})")
                if not ok:
                    mismatches.append(name)

            if args.reboot_flash:
                session.reboot_flash()

            if mismatches:
                print(f"C++17 HIL FAILED: mismatched fields: {mismatches}")
                return 1
            print(f"C++17 HIL PASSED: {len(exp)}/{len(exp)} assertions verified on live TC4D9XP silicon!")
            return 0
    except WinIdeaConnectionError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
