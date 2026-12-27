#!/usr/bin/env python3
"""RAM-only dual-core CPU0+CPU1 SMP HIL runner on AURIX TC4D9XP via winIDEA."""

import sys

from hil_common import (
    DSPR0_RANGE_UPPER,
    parse_elf32 as parse_elf32,
    parse_tc4d9_args,
    run_tc4d9_mailbox_test,
)

EXPECTED = {
    "magic": 0x534D5031, "cpu0_id": 0, "cpu1_id": 1, "shared_lock_sum": 4000,
    "cpu0_errno": 101, "cpu1_errno": 202, "cpu0_heap_ok": 64, "cpu1_heap_ok": 64,
    "cpu0_eh_sum": 210, "cpu1_eh_sum": 2100, "atomic64_lo": 0x000007B0, "atomic64_hi": 0x00000002,
}


def main() -> int:
    args = parse_tc4d9_args(
        "Run RAM-only dual-core SMP HIL test on TC4D9XP",
        "build/clang-hil/tc4d9_hil_smp.elf",
        default_timeout_ms=8000,
        include_reboot_flash=True,
    )
    return run_tc4d9_mailbox_test(
        args,
        expected=EXPECTED,
        suite_label="SMP HIL",
        dspr0_range=DSPR0_RANGE_UPPER,
        name_width=16,
        fallback_wait_cap_ms=1000,
        fallback_sleep_s=0.5,
        pass_message=lambda _elf, _got, exp: (
            f"SMP HIL PASSED: {len(exp)}/{len(exp)} CPU0+CPU1 assertions verified on live TC4D9XP silicon!"
        ),
    )


if __name__ == "__main__":
    sys.exit(main())
