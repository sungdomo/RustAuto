#!/usr/bin/env python3
"""RAM-only Rust std + panic=unwind HIL runner on Infineon AURIX TC4D9XP."""

import sys

from hil_common import (
    DSPR0_RANGE_STD,
    parse_elf32 as parse_elf32,
    parse_tc4d9_args,
    run_tc4d9_mailbox_test,
)

EXPECTED = {
    "magic": 0x57D1C4D9, "core_id": 0, "collections_sum": 1489, "aligned_ok": 1,
    "sync_tls_val": 176, "println_ok": 1, "unwind_drop_trace": 0x00000321,
    "resume_ok": 99, "stress_caught": 20, "dfpu_int": 63,
}


def main() -> int:
    args = parse_tc4d9_args(
        "Run RAM-only Rust std + panic=unwind HIL test on TC4D9XP",
        "build/rustc-std/tc4d9_hil_std.elf",
        default_timeout_ms=8000,
        include_reboot_flash=True,
    )

    def on_post_run(session, _elf, _halt_addr: int | None) -> None:
        regs = [session.read_register(r) for r in ("PC", "PSW", "D2", "A10", "A11", "PCXI", "D15")]
        print(
            f"POST-RUN: PC=0x{regs[0]:08x} PSW=0x{regs[1]:08x} D2=0x{regs[2]:08x} "
            f"A10=0x{regs[3]:08x} A11=0x{regs[4]:08x} PCXI=0x{regs[5]:08x} D15=0x{regs[6]:08x}"
        )

    return run_tc4d9_mailbox_test(
        args,
        expected=EXPECTED,
        suite_label="Rust std+unwind HIL",
        dspr0_range=DSPR0_RANGE_STD,
        name_width=18,
        fallback_sleep_s=0.5,
        on_post_run=on_post_run,
    )


if __name__ == "__main__":
    sys.exit(main())
