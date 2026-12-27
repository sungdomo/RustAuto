#!/usr/bin/env python3
"""RAM-only TC1.8 virtualization (+hv) HIL runner for AURIX TC4D9XP via winIDEA."""

from hil_common import (
    DSPR0_RANGE_UPPER,
    parse_elf32 as parse_elf32,
    parse_tc4d9_args,
    run_tc4d9_mailbox_test,
)

MAILBOX_FIELDS = (
    "magic", "done", "vcon0_orig", "vcon0_after", "vcon1_in_hv", "bhv_after",
    "dpr0_lo", "dpr0_hi", "cpr0_lo", "cpr0_hi",
    "hv_call_count", "first_tin", "last_tin", "hv_reply", "guest_resumed", "guest_post",
)


def main() -> int:
    args = parse_tc4d9_args(
        "Run TC1.8 +hv RAM-only HIL test on TC4D9XP",
        "build/rustc/tricore_tc4d9_hil_hv.elf",
        default_timeout_ms=5000,
        reset_halt_default=True,
    )

    def on_elf_parsed(elf) -> None:
        halt_addr = elf.symbols.get("_halt")
        hv_table = elf.symbols.get("__HV_TRAP_TABLE")
        print(
            f"ELF={args.elf} entry=0x{elf.entry:08x} _halt={hex(halt_addr) if halt_addr else None} "
            f"__HV_TRAP_TABLE={hex(hv_table) if hv_table else None}"
        )

    def build_expected(elf, _got: dict[str, int]) -> dict[str, int | None]:
        return {
            "magic": 0x48563138,
            "done": 0xCAFEBABE,
            "vcon0_after": 1,
            "vcon1_in_hv": 0,
            "bhv_after": elf.symbols.get("__HV_TRAP_TABLE"),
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

    return run_tc4d9_mailbox_test(
        args,
        fields=MAILBOX_FIELDS,
        expected=build_expected,
        suite_label="HV HIL",
        dspr0_range=DSPR0_RANGE_UPPER,
        symbols=("_start", "_halt", "__HV_TRAP_TABLE"),
        mailbox_zero_size=128,
        name_width=15,
        reset_halt=True,
        fallback_run=False,
        fail_to_stderr=True,
        fail_message=lambda mismatches: f"HV HIL FAILED: {mismatches}",
        pass_message=lambda _elf, _got, exp: (
            f"HV HIL PASSED: {len(exp)}/{len(exp)} TC1.8 +hv assertions verified on live TC4D9XP silicon!"
        ),
        on_elf_parsed=on_elf_parsed,
    )


if __name__ == "__main__":
    raise SystemExit(main())
