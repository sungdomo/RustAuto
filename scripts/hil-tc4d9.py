#!/usr/bin/env python3
"""RAM-only HIL runner for RustAuto TriCore TC1.8 on AURIX TC4D9XP via winIDEA."""

import struct
import sys

from hil_common import (
    CPU0_CSFR_BASE,
    DSPR0_RANGE_UPPER,
    parse_elf32 as parse_elf32,
    parse_tc4d9_args,
    run_tc4d9_mailbox_test,
)


def trunc_div(a: int, b: int) -> int:
    q = abs(a) // abs(b)
    return -q if (a < 0) ^ (b < 0) else q


def trunc_rem(a: int, b: int) -> int:
    return a - trunc_div(a, b) * b


def host_fnv1a_32(b: bytes) -> int:
    h = 0x811C9DC5
    for byte in b:
        h ^= byte
        h = (h * 0x01000193) & 0xFFFFFFFF
    return h


def expected_values():
    fnv = host_fnv1a_32(b"RustAuto-TC1.8-TC4D9XP")
    u64_val = ((0x12345678 * 0x9ABCDEF1) & 0xFFFFFFFFFFFFFFFF) ^ 0x0F0FF0F013579BDF

    sd = trunc_div(-1_000_000_000_007, 123_456_789)
    sr = trunc_rem(-1_000_000_000_013, 123_456_791)
    ud = 10_000_000_000_019 // 987_654_321
    ur = 10_000_000_000_023 % 987_654_323
    div64_fold = (sd + sr + ud + ur) & 0xFFFFFFFF

    f_res = (3.5 * 4.0 + 2.0) / 2.0
    fpu_bits = struct.unpack("<I", struct.pack("<f", f_res))[0]

    d_res = (3.5 * 2.25 + 1.125) / 2.0
    d_bits = struct.unpack("<Q", struct.pack("<d", d_res))[0]

    add_h = 0x0007000C
    adds_h = 0x7FFF0015
    subs_h = 0x8000000B
    mul_q = ((0x40000000 * 0x40000000) << 1) >> 32  # 0x20000000
    dsp_fold = add_h ^ adds_h ^ subs_h ^ mul_q

    return {
        "magic": 0x52555354,
        "done": 0xCAFEBABE,
        "fnv1a": fnv,
        "u64_lo": u64_val & 0xFFFFFFFF,
        "u64_hi": (u64_val >> 32) & 0xFFFFFFFF,
        "div64_fold": div64_fold,
        "fpu_bits": fpu_bits,
        "fpu_int": int(f_res),
        "dfpu_lo": d_bits & 0xFFFFFFFF,
        "dfpu_hi": (d_bits >> 32) & 0xFFFFFFFF,
        "dsp_fold": dsp_fold,
        "fib10": 55,
    }


MAILBOX_FIELDS = (
    "magic", "done", "fnv1a", "u64_lo", "u64_hi", "div64_fold",
    "fpu_bits", "fpu_int", "dfpu_lo", "dfpu_hi", "dsp_fold", "fib10",
    "cpu_id", "core_id",
)


def main() -> int:
    args = parse_tc4d9_args(
        "Run RAM-only RustAuto TC1.8 HIL test on TC4D9XP",
        "build/rustc/tricore_tc4d9_hil.elf",
        default_timeout_ms=3000,
        include_reboot_flash=True,
    )

    def rd_reg(session, name: str) -> str:
        try:
            return f"0x{session.read_register(name):08x}"
        except Exception as exc:
            return f"ERR({str(exc).splitlines()[0]})"

    def before_halt(session, _elf) -> None:
        ide = session.ic.CIDEController(session.cmgr)
        print("WINIDEA_VER:", ide.getWinIDEAVersion().toString())
        print("EMULATOR:", ide.getOptionStr("/iOPEN/Hardware.Emulator"))
        if args.reset_halt:
            print("Resetting and halting CPU0 (no PFLASH modified)...")

    def after_halt(session, _elf) -> None:
        print("INITIAL REGS:", {r: rd_reg(session, r) for r in ("PC", "PSW", "A10", "PCXI")})
        csfrs = {
            name: f"0x{struct.unpack('<I', session.read_memory(CPU0_CSFR_BASE + off, 4))[0]:08x}"
            for name, off in (
                ("SYSCON", 0xFE14),
                ("CPU_ID", 0xFE18),
                ("CORE_ID", 0xFE1C),
                ("VCON0", 0xB000),
            )
        }
        print("CSFRs:", csfrs)

    def after_upload(session, elf) -> None:
        rb = session.read_memory(elf.entry, 16)
        if rb != elf.segments[0][1][:16]:
            raise RuntimeError(f"PSPR0 readback mismatch: {rb.hex()} != {elf.segments[0][1][:16].hex()}")
        print("PSPR0 write/readback verified.")

    def on_post_run(session, _elf, halt_addr: int | None) -> None:
        pc_post = session.read_register("PC")
        print(
            f"POST-RUN: PC=0x{pc_post:08x} PSW={rd_reg(session, 'PSW')} "
            f"A10={rd_reg(session, 'A10')} PCXI={rd_reg(session, 'PCXI')}"
        )
        if halt_addr is not None and pc_post not in (halt_addr, halt_addr + 2):
            print(f"WARNING: PC 0x{pc_post:08x} is not at _halt (0x{halt_addr:08x})")

    return run_tc4d9_mailbox_test(
        args,
        fields=MAILBOX_FIELDS,
        expected=expected_values(),
        suite_label="HIL",
        dspr0_range=DSPR0_RANGE_UPPER,
        name_width=12,
        session_verbose=True,
        fallback_sleep_s=0.2,
        reboot_flash_message="Resuming PFLASH firmware via resetAndRun()...",
        before_halt=before_halt,
        after_halt=after_halt,
        after_upload=after_upload,
        on_post_run=on_post_run,
    )


if __name__ == "__main__":
    sys.exit(main())
