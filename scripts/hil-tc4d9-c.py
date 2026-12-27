#!/usr/bin/env python3
"""RAM-only C++17 HIL runner (DFPU, RTTI, .eh_frame EH, setjmp, SDA, errno) on AURIX TC4D9XP."""

import sys

from hil_common import (
    DSPR0_RANGE_UPPER,
    parse_elf32 as parse_elf32,
    parse_tc4d9_args,
    run_tc4d9_mailbox_test,
)

EXPECTED = {
    "magic": 0xC11C1701, "core_id": 0, "sda_combined": 0x12345678, "rtti_tag": 0xCAFE,
    "eh_val": 0xE107 + 820, "setjmp_val": 42, "dfpu_int": 483, "errno_val": 17,
}


def main() -> int:
    args = parse_tc4d9_args(
        "Run RAM-only C++17 HIL test on TC4D9XP",
        "build/clang-hil/tc4d9_hil_c.elf",
        default_timeout_ms=5000,
        include_reboot_flash=True,
    )
    return run_tc4d9_mailbox_test(
        args,
        expected=EXPECTED,
        suite_label="C++17 HIL",
        dspr0_range=DSPR0_RANGE_UPPER,
        name_width=14,
    )


if __name__ == "__main__":
    sys.exit(main())
