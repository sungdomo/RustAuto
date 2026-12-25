#!/usr/bin/env python3
"""RAM-only Rust std + panic=unwind HIL runner on Infineon AURIX TC4D9XP."""

import argparse
import struct
import sys

from hil_common import (
    DSPR0_RANGE_STD,
    MAILBOX_ADDR,
    WinIdeaConnectionError,
    WinIdeaSession,
    add_winidea_args,
    parse_elf32,
)


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Run RAM-only Rust std + panic=unwind HIL test on TC4D9XP"
    )
    parser.add_argument("--elf", default="build/rustc-std/tc4d9_hil_std.elf")
    add_winidea_args(
        parser,
        default_timeout_ms=8000,
        include_reset_halt=True,
        include_reboot_flash=True,
    )
    args = parser.parse_args()

    elf = parse_elf32(
        args.elf,
        dspr0_range=DSPR0_RANGE_STD,
        symbols=("_start", "_halt"),
    )
    entry, segs, syms = elf.entry, elf.segments, elf.symbols
    halt_addr = syms.get("_halt")
    print(
        f"ELF entry=0x{entry:08x} _halt={hex(halt_addr) if halt_addr is not None else None} "
        f"segs={len(segs)}"
    )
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
                fallback_sleep_s=0.5,
            )

            pc_post = session.read_register("PC")
            psw_post = session.read_register("PSW")
            d2_post = session.read_register("D2")
            a10_post = session.read_register("A10")
            a11_post = session.read_register("A11")
            pcxi_post = session.read_register("PCXI")
            d15_post = session.read_register("D15")
            print(
                f"POST-RUN: PC=0x{pc_post:08x} PSW=0x{psw_post:08x} D2=0x{d2_post:08x} "
                f"A10=0x{a10_post:08x} A11=0x{a11_post:08x} PCXI=0x{pcxi_post:08x} D15=0x{d15_post:08x}"
            )

            names = (
                "magic",
                "core_id",
                "collections_sum",
                "aligned_ok",
                "sync_tls_val",
                "println_ok",
                "unwind_drop_trace",
                "resume_ok",
                "stress_caught",
                "dfpu_int",
            )
            raw = session.read_memory(MAILBOX_ADDR, 40)
            got = dict(zip(names, struct.unpack("<10I", raw)))
            exp = {
                "magic": 0x57D1C4D9,
                "core_id": 0,
                "collections_sum": 1489,
                "aligned_ok": 1,
                "sync_tls_val": 176,
                "println_ok": 1,
                "unwind_drop_trace": 0x00000321,
                "resume_ok": 99,
                "stress_caught": 20,
                "dfpu_int": 63,
            }

            mismatches = []
            for name in names:
                val = got[name]
                ok = val == exp[name]
                tag = "PASS" if ok else "FAIL"
                print(f"  {tag} {name:18s} = 0x{val:08x} (expected 0x{exp[name]:08x})")
                if not ok:
                    mismatches.append(name)

            if args.reboot_flash:
                session.reboot_flash()

            if mismatches:
                print(f"Rust std+unwind HIL FAILED: mismatched fields: {mismatches}")
                return 1
            print(
                f"Rust std+unwind HIL PASSED: {len(exp)}/{len(exp)} assertions verified on "
                "live TC4D9XP silicon!"
            )
            return 0
    except WinIdeaConnectionError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
