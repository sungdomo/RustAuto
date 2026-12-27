#!/usr/bin/env python3
"""Extended RAM-only HIL runner for RustAuto TC1.8 on AURIX TC4D9XP via winIDEA."""

from hil_common import (
    DSPR0_RANGE_UPPER,
    PSPR0_RANGE,
    parse_elf32 as parse_elf32,
    parse_tc4d9_args,
    run_tc4d9_mailbox_test,
)

MAILBOX_FIELDS = (
    "magic", "done", "atom_u32", "atom_u16", "atom_u8",
    "trap_btv_orig", "trap_btv_after", "trap_count", "last_tin",
    "fp_edge_mask", "hp_bits", "hp_roundtrip_bits", "sda_val", "sret_fold",
    "bench_crc", "bench_cycles", "cctrl_orig", "cctrl_active",
)

BASE_EXPECTED = {
    "magic": 0x45585431, "done": 0xCAFEBABE, "atom_u32": 67, "atom_u16": 40, "atom_u8": 57,
    "fp_edge_mask": 0x0FFF, "hp_bits": 0x3E00, "hp_roundtrip_bits": 0x3FC00000,
    "sda_val": 0x12345678, "sret_fold": 709,
}


def main() -> int:
    args = parse_tc4d9_args(
        "Run extended TC4D9XP RAM-only HIL suite",
        "build/rustc/tricore_tc4d9_hil_ext_O2.elf",
        default_timeout_ms=5000,
    )

    def pspr0_bytes(elf) -> int:
        return sum(len(b) for p, b, _ in elf.segments if PSPR0_RANGE[0] <= p < PSPR0_RANGE[1])

    def on_elf_parsed(elf) -> None:
        halt_addr = elf.symbols.get("_halt")
        trap_addr = elf.symbols.get("__TRAP_TABLE")
        print(
            f"ELF={args.elf} entry=0x{elf.entry:08x} _halt={hex(halt_addr) if halt_addr else None} "
            f"__TRAP_TABLE={hex(trap_addr) if trap_addr else None} pspr0_bytes={pspr0_bytes(elf)}"
        )

    def build_expected(elf, got: dict[str, int]) -> dict[str, int]:
        exp = dict(BASE_EXPECTED)
        trap_addr = elf.symbols.get("__TRAP_TABLE")
        if trap_addr is not None and got["trap_btv_after"] == trap_addr:
            exp["trap_count"] = 1
            exp["last_tin"] = 3
        return exp

    def after_verify(_session, elf, got: dict[str, int], _mismatches: list[str]) -> None:
        trap_addr = elf.symbols.get("__TRAP_TABLE")
        if got["trap_btv_after"] != trap_addr:
            print(
                f"  NOTE BTV unchanged (0x{got['trap_btv_after']:08x} != 0x{trap_addr:08x}); "
                "ENDINIT protected on TC4D9XP (WDT untouched)."
            )

    return run_tc4d9_mailbox_test(
        args,
        fields=MAILBOX_FIELDS,
        expected=build_expected,
        suite_label="HIL EXT",
        dspr0_range=DSPR0_RANGE_UPPER,
        symbols=("_start", "_halt", "__TRAP_TABLE"),
        mailbox_zero_size=128,
        name_width=18,
        fallback_run=False,
        fail_to_stderr=True,
        fail_message=lambda mismatches: f"HIL EXT FAILED: {mismatches}",
        pass_message=lambda elf, got, _exp: (
            f"HIL EXT PASSED (bench_crc=0x{got['bench_crc']:08x}, "
            f"bench_cycles={got['bench_cycles']}, pspr0_bytes={pspr0_bytes(elf)})"
        ),
        on_elf_parsed=on_elf_parsed,
        after_verify=after_verify,
    )


if __name__ == "__main__":
    raise SystemExit(main())
