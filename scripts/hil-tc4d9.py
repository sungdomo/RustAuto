#!/usr/bin/env python3
"""RAM-only HIL runner for RustAuto TriCore TC1.8 on AURIX TC4D9XP via winIDEA."""

import argparse
import struct
import sys

from hil_common import (
    CPU0_CSFR_BASE,
    DSPR0_RANGE_UPPER,
    MAILBOX_ADDR,
    WinIdeaConnectionError,
    WinIdeaSession,
    add_winidea_args,
    parse_elf32,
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


def main() -> int:
    parser = argparse.ArgumentParser(description="Run RAM-only RustAuto TC1.8 HIL test on TC4D9XP")
    parser.add_argument("--elf", default="build/rustc/tricore_tc4d9_hil.elf")
    add_winidea_args(
        parser,
        default_timeout_ms=3000,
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
        with WinIdeaSession.from_args(args, verbose=True) as session:
            ide = session.ic.CIDEController(session.cmgr)
            print("WINIDEA_VER:", ide.getWinIDEAVersion().toString())
            print("EMULATOR:", ide.getOptionStr("/iOPEN/Hardware.Emulator"))

            if args.reset_halt:
                print("Resetting and halting CPU0 (no PFLASH modified)...")
            session.halt_cpu0(reset=args.reset_halt)

            def rd_reg(name: str) -> str:
                try:
                    return f"0x{session.read_register(name):08x}"
                except Exception as exc:
                    return f"ERR({str(exc).splitlines()[0]})"

            def rd_mem32(addr: int) -> str:
                raw = session.read_memory(addr, 4)
                return f"0x{struct.unpack('<I', raw)[0]:08x}"

            print("INITIAL REGS:", {r: rd_reg(r) for r in ("PC", "PSW", "A10", "PCXI")})
            csfrs = {
                name: rd_mem32(CPU0_CSFR_BASE + off)
                for name, off in (
                    ("SYSCON", 0xFE14),
                    ("CPU_ID", 0xFE18),
                    ("CORE_ID", 0xFE1C),
                    ("VCON0", 0xB000),
                )
            }
            print("CSFRs:", csfrs)

            session.write_segments(segs)
            session.zero_mailbox(64)

            rb = session.read_memory(entry, 16)
            if rb != segs[0][1][:16]:
                raise RuntimeError(f"PSPR0 readback mismatch: {rb.hex()} != {segs[0][1][:16].hex()}")
            print("PSPR0 write/readback verified.")

            session.set_entry(entry)
            session.run_to_halt(
                halt_addr,
                args.timeout_ms,
                fallback_wait_ms=min(args.timeout_ms, 500),
                fallback_sleep_s=0.2,
            )

            pc_post = session.read_register("PC")
            print(
                f"POST-RUN: PC=0x{pc_post:08x} PSW={rd_reg('PSW')} "
                f"A10={rd_reg('A10')} PCXI={rd_reg('PCXI')}"
            )
            if halt_addr is not None and pc_post not in (halt_addr, halt_addr + 2):
                print(f"WARNING: PC 0x{pc_post:08x} is not at _halt (0x{halt_addr:08x})")

            raw = session.read_memory(MAILBOX_ADDR, 56)
            names = (
                "magic",
                "done",
                "fnv1a",
                "u64_lo",
                "u64_hi",
                "div64_fold",
                "fpu_bits",
                "fpu_int",
                "dfpu_lo",
                "dfpu_hi",
                "dsp_fold",
                "fib10",
                "cpu_id",
                "core_id",
            )
            got = dict(zip(names, struct.unpack("<14I", raw)))
            exp = expected_values()

            mismatches = []
            for name in names:
                val = got[name]
                if name in exp:
                    ok = val == exp[name]
                    tag = "PASS" if ok else "FAIL"
                    print(f"  {tag} {name:12s} = 0x{val:08x} (expected 0x{exp[name]:08x})")
                    if not ok:
                        mismatches.append(name)
                else:
                    print(f"  INFO {name:12s} = 0x{val:08x} ({val})")

            if args.reboot_flash:
                print("Resuming PFLASH firmware via resetAndRun()...")
                session.reboot_flash()

            if mismatches:
                print(f"HIL FAILED: mismatched fields: {mismatches}")
                return 1
            print(f"HIL PASSED: {len(exp)}/{len(exp)} assertions verified on live TC4D9XP silicon!")
            return 0
    except WinIdeaConnectionError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
