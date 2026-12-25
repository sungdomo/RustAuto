#!/usr/bin/env python3
"""RAM-only dual-core CPU0+CPU1 Rust std + panic=unwind SMP HIL runner on TC4D9XP."""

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
        description="Run RAM-only dual-core Rust std + panic=unwind SMP HIL test on TC4D9XP"
    )
    parser.add_argument("--elf", default="build/rustc-std/tc4d9_hil_std_smp.elf")
    add_winidea_args(
        parser,
        default_timeout_ms=10000,
        include_reset_halt=True,
        include_reboot_flash=True,
    )
    args = parser.parse_args()

    elf = parse_elf32(
        args.elf,
        dspr0_range=DSPR0_RANGE_STD,
        symbols=("_start", "_halt", "__DATA_BEGIN", "__TRAP_TABLE"),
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
                fallback_wait_ms=min(args.timeout_ms, 1000),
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
            if halt_addr is not None and pc_post != halt_addr:
                tt = syms.get("__TRAP_TABLE")
                if tt is not None and tt <= pc_post < tt + 0x100:
                    print(
                        f"  TRAP_CLASS={(pc_post - tt) >> 5} (table=0x{tt:08x}) "
                        f"TIN={d15_post} fault_A11=0x{a11_post:08x}"
                    )
                data_beg = syms.get("__DATA_BEGIN")
                if data_beg is not None:
                    d_raw = session.read_memory(data_beg, 96)
                    dw = struct.unpack("<24I", d_raw)
                    print(f"  DATA+BSS @ 0x{data_beg:08x}: " + " ".join(f"{v:08x}" for v in dw[:12]))
                    print(f"  DATA+BSS @ 0x{data_beg+48:08x}: " + " ".join(f"{v:08x}" for v in dw[12:]))
                try:
                    btv = session.read_register("BTV")
                    print(f"  BTV=0x{btv:08x}")
                except Exception:
                    pass
                cur_pcxi = pcxi_post
                for i in range(8):
                    link = cur_pcxi & 0xFFFFF
                    ul = (cur_pcxi >> 20) & 1
                    if link == 0:
                        break
                    csa_addr = ((link & 0xF0000) << 12) | ((link & 0xFFFF) << 6)
                    c_raw = session.read_memory(csa_addr, 64)
                    w = struct.unpack("<16I", c_raw)
                    print(
                        f"  CSA[{i}] @ 0x{csa_addr:08x} ul={ul} pcxi=0x{w[0]:08x} "
                        f"psw=0x{w[1]:08x} a10=0x{w[2]:08x} a11=0x{w[3]:08x} d15=0x{w[15]:08x}"
                    )
                    cur_pcxi = w[0]

            names = (
                "magic",
                "cpu0_id",
                "cpu1_id",
                "mutex_sum",
                "rwlock_sum",
                "once_val",
                "cpu0_tls",
                "cpu1_tls",
                "cpu0_heap_ok",
                "cpu1_heap_ok",
                "cpu0_unwind_sum",
                "cpu1_unwind_sum",
            )
            raw = session.read_memory(MAILBOX_ADDR, 48)
            got = dict(zip(names, struct.unpack("<12I", raw)))
            exp = {
                "magic": 0x53545350,
                "cpu0_id": 0,
                "cpu1_id": 1,
                "mutex_sum": 4000,
                "rwlock_sum": 2000,
                "once_val": 0x00000777,
                "cpu0_tls": 101,
                "cpu1_tls": 202,
                "cpu0_heap_ok": 64,
                "cpu1_heap_ok": 64,
                "cpu0_unwind_sum": 210,
                "cpu1_unwind_sum": 2100,
            }

            mismatches = []
            for name in names:
                val = got[name]
                ok = val == exp[name]
                tag = "PASS" if ok else "FAIL"
                print(f"  {tag} {name:16s} = 0x{val:08x} (expected 0x{exp[name]:08x})")
                if not ok:
                    mismatches.append(name)

            if args.reboot_flash:
                session.reboot_flash()

            if mismatches:
                print(f"Rust std SMP HIL FAILED: mismatched fields: {mismatches}")
                return 1
            print(
                f"Rust std SMP HIL PASSED: {len(exp)}/{len(exp)} CPU0+CPU1 assertions verified on "
                "live TC4D9XP silicon!"
            )
            return 0
    except WinIdeaConnectionError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
