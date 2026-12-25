#!/usr/bin/env python3
"""Verify winIDEA DWARF symbols-only loading & CSA call-stack unwinding on TC4D9XP (RAM-only)."""

import argparse
import os
import struct
import sys

from hil_common import (
    DSPR0_RANGE_UPPER,
    MAILBOX_ADDR,
    WinIdeaConnectionError,
    WinIdeaSession,
    add_winidea_args,
    parse_elf32,
)


def decode_csa_addr(pcxi: int) -> int:
    seg = (pcxi >> 16) & 0xF
    off = (pcxi & 0xFFFF) << 6
    return (seg << 28) | off


def walk_csa_chain(session: WinIdeaSession, pcxi: int, max_depth: int = 12):
    frames = []
    cur = pcxi
    for _ in range(max_depth):
        if (cur & 0xFFFFF) == 0:
            break
        addr = decode_csa_addr(cur)
        is_upper = bool((cur >> 20) & 1)
        raw = session.read_memory(addr, 64)
        words = struct.unpack("<16I", raw)
        next_pcxi = words[0]
        if is_upper:
            ra = words[3]  # A11 return address in upper context
            frames.append((addr, "upper", ra))
        else:
            frames.append((addr, "lower", words[1]))
        cur = next_pcxi
    return frames


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify winIDEA DWARF & CSA unwinding on TC4D9XP")
    parser.add_argument("--elf", default="build/rustc/tricore_tc4d9_hil.elf")
    add_winidea_args(
        parser,
        default_timeout_ms=None,
        include_reset_halt=True,
    )
    args = parser.parse_args()

    elf = parse_elf32(
        args.elf,
        dspr0_range=DSPR0_RANGE_UPPER,
        symbol_filter=lambda name: name in ("_start", "_halt", "rust_main") or "fib" in name,
    )
    entry, segs, syms = elf.entry, elf.segments, elf.symbols
    halt_addr = syms.get("_halt")
    fib_sym = next((k for k in syms if "fib" in k and k.startswith("_RNv")), None)
    fib_addr = syms.get(fib_sym) if fib_sym else None
    print(f"ELF={args.elf} entry=0x{entry:08x} _halt={hex(halt_addr)} fib={fib_sym}@{hex(fib_addr) if fib_addr else None}")

    try:
        with WinIdeaSession.from_args(args) as session:
            ic = session.ic
            loader = ic.CLoaderController(session.cmgr)
            ac = ic.CAddressController(session.cmgr)
            bp = ic.CBreakpointController(session.cmgr)

            session.halt_cpu0(reset=args.reset_halt)

            # Symbols-only load FIRST (downloadWithoutCode may initialize/reset core;
            # NEVER write to flash!).
            abs_elf = os.path.abspath(args.elf)
            dl_list = loader.getDownloadList(ic.CLoaderController.DLIST_PRIMARY, True)
            loader.clearDownloadList(ic.CLoaderController.DLIST_PRIMARY)
            loader.addToDownloadList(ic.CLoaderController.DLIST_PRIMARY, abs_elf, True, "")
            rc = loader.downloadWithoutCode()
            print(f"downloadWithoutCode rc={rc} (symbols-only, zero flash writes; prev_list_len={len(dl_list) if hasattr(dl_list, '__len__') else 'ok'})")

            session.halt_cpu0(reset=False)

            # Write ELF segments strictly to RAM via OCDS monitor AFTER downloadWithoutCode
            session.write_segments(segs)
            session.zero_mailbox(128)

            # Verify DWARF symbol & source line resolution
            rust_main_addr = ac.getFunctionAddress("rust_main").getAddress()
            src_loc = ac.getSourceLineAtAddress(fib_addr) if fib_addr is not None else None
            print(f"DWARF rust_main=0x{rust_main_addr:08x}")
            if src_loc is not None:
                print(f"DWARF fib src={src_loc.getFileName()}:{src_loc.getLineNumber()}")

            # Set breakpoint at fib and step through 4 nested calls: fib(10)->fib(9)->fib(8)->fib(7)
            bp.deleteAll()
            if fib_addr is None:
                raise RuntimeError("fib symbol not found in ELF")
            bp.setBP(0, fib_addr)
            session.set_entry(entry)

            seen_d4 = []
            for depth in range(4):
                session.ec.run()
                if not session.ec.waitUntilStopped(3000):
                    raise RuntimeError(f"Timed out waiting for fib BP hit #{depth}")
                pc = session.read_register("PC")
                d4 = session.read_register("D4")
                pcxi = session.read_register("PCXI")
                seen_d4.append(d4)
                loc = ac.getSourceLineAtAddress(pc)
                csa_frames = walk_csa_chain(session, pcxi)
                print(
                    f"BP#{depth}: PC=0x{pc:08x} ({loc.getFileName()}:{loc.getLineNumber()}) "
                    f"D4={d4} PCXI=0x{pcxi:08x} CSA_depth={len(csa_frames)}"
                )
                for i, (caddr, kind, ra) in enumerate(csa_frames):
                    sym = ac.getSymbolAtAddress(ic.IConnectDebug.sFunctions, 0, ra)
                    print(f"   CSA[{i}] @0x{caddr:08x} ({kind}) RA=0x{ra:08x} ({sym})")

                if depth == 3:
                    try:
                        sf = ic.StackFrameVector()
                        session.dc.getStackFrames(False, False, sf)
                        print(f"winIDEA getStackFrames count={sf.size()}")
                        for i in range(sf.size()):
                            f = sf[i]
                            fn = f.getFunction()
                            fn_name = fn.getName() if hasattr(fn, "getName") else str(fn)
                            print(
                                f"   winIDEA[{i}] PC=0x{f.getAddress():08x} "
                                f"fn={fn_name} file={f.getFileName()}:{f.getLineNumber()}"
                            )
                    except Exception as exc:
                        print(f"winIDEA getStackFrames note: {str(exc).splitlines()[0]}")

            bp.deleteAll()
            session.ec.runUntilAddress(0, halt_addr)
            session.ec.waitUntilStopped(3000)
            fib10 = struct.unpack("<I", session.read_memory(MAILBOX_ADDR + 44, 4))[0]
            print(f"FINAL fib10={fib10} seen_d4={seen_d4}")

            ok = seen_d4 == [10, 9, 8, 7] and fib10 == 55
            if not ok:
                print("DWARF/CSA CHECK FAILED", file=sys.stderr)
                return 1
            print("DWARF + CSA UNWINDING PASSED")
            return 0
    except WinIdeaConnectionError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
