#!/usr/bin/env python3
"""RAM-only dual-core CPU0+CPU1 Rust std + panic=unwind SMP HIL runner on TC4D9XP."""

import struct
import sys

from hil_common import (
    DSPR0_RANGE_STD,
    parse_elf32 as parse_elf32,
    parse_tc4d9_args,
    run_tc4d9_mailbox_test,
    walk_csa_chain,
)

EXPECTED = {
    "magic": 0x53545350, "cpu0_id": 0, "cpu1_id": 1, "mutex_sum": 4000,
    "rwlock_sum": 2000, "once_val": 0x00000777, "cpu0_tls": 101, "cpu1_tls": 202,
    "cpu0_heap_ok": 64, "cpu1_heap_ok": 64, "cpu0_unwind_sum": 210, "cpu1_unwind_sum": 2100,
}


def main() -> int:
    args = parse_tc4d9_args(
        "Run RAM-only dual-core Rust std + panic=unwind SMP HIL test on TC4D9XP",
        "build/rustc-std/tc4d9_hil_std_smp.elf",
        default_timeout_ms=10000,
        include_reboot_flash=True,
    )

    def on_post_run(session, elf, halt_addr: int | None) -> None:
        pc_post, psw_post, d2_post, a10_post, a11_post, pcxi_post, d15_post = (
            session.read_register(r) for r in ("PC", "PSW", "D2", "A10", "A11", "PCXI", "D15")
        )
        print(
            f"POST-RUN: PC=0x{pc_post:08x} PSW=0x{psw_post:08x} D2=0x{d2_post:08x} "
            f"A10=0x{a10_post:08x} A11=0x{a11_post:08x} PCXI=0x{pcxi_post:08x} D15=0x{d15_post:08x}"
        )
        if halt_addr is not None and pc_post != halt_addr:
            tt = elf.symbols.get("__TRAP_TABLE")
            if tt is not None and tt <= pc_post < tt + 0x100:
                print(
                    f"  TRAP_CLASS={(pc_post - tt) >> 5} (table=0x{tt:08x}) "
                    f"TIN={d15_post} fault_A11=0x{a11_post:08x}"
                )
            data_beg = elf.symbols.get("__DATA_BEGIN")
            if data_beg is not None:
                dw = struct.unpack("<24I", session.read_memory(data_beg, 96))
                print(f"  DATA+BSS @ 0x{data_beg:08x}: " + " ".join(f"{v:08x}" for v in dw[:12]))
                print(f"  DATA+BSS @ 0x{data_beg+48:08x}: " + " ".join(f"{v:08x}" for v in dw[12:]))
            try:
                print(f"  BTV=0x{session.read_register('BTV'):08x}")
            except Exception:
                pass
            for i, frame in enumerate(walk_csa_chain(session, pcxi_post, max_depth=8)):
                w = frame.words
                print(
                    f"  CSA[{i}] @ 0x{frame.addr:08x} ul={int(frame.is_upper)} pcxi=0x{w[0]:08x} "
                    f"psw=0x{w[1]:08x} a10=0x{w[2]:08x} a11=0x{w[3]:08x} d15=0x{w[15]:08x}"
                )

    return run_tc4d9_mailbox_test(
        args,
        expected=EXPECTED,
        suite_label="Rust std SMP HIL",
        dspr0_range=DSPR0_RANGE_STD,
        symbols=("_start", "_halt", "__DATA_BEGIN", "__TRAP_TABLE"),
        name_width=16,
        fallback_wait_cap_ms=1000,
        fallback_sleep_s=0.5,
        pass_message=lambda _elf, _got, exp: (
            f"Rust std SMP HIL PASSED: {len(exp)}/{len(exp)} CPU0+CPU1 assertions verified on "
            "live TC4D9XP silicon!"
        ),
        on_post_run=on_post_run,
    )


if __name__ == "__main__":
    sys.exit(main())
