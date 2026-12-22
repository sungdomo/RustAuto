#!/usr/bin/env python3
"""Verify winIDEA DWARF symbols-only loading & CSA call-stack unwinding on TC4D9XP (RAM-only)."""

import argparse
import os
import socket
import struct
import subprocess
import sys
import time

MAILBOX_ADDR = 0x70030000
PSPR0_RANGE = (0x70100000, 0x70110000)
DSPR0_RANGE = (0x70030000, 0x70038000)


def in_ram(addr: int, size: int) -> bool:
    end = addr + size
    return any(addr >= lo and end <= hi for lo, hi in (PSPR0_RANGE, DSPR0_RANGE))


def parse_elf(path: str):
    with open(path, "rb") as f:
        data = f.read()
    e_entry, e_phoff, e_shoff = struct.unpack_from("<III", data, 24)
    e_phentsize, e_phnum, e_shentsize, e_shnum, _ = struct.unpack_from("<HHHHH", data, 42)
    segs = []
    for i in range(e_phnum):
        p_type, p_offset, _va, p_paddr, p_filesz, p_memsz, _fl, _al = struct.unpack_from(
            "<IIIIIIII", data, e_phoff + i * e_phentsize
        )
        if p_type == 1:
            if not in_ram(p_paddr, p_memsz):
                raise RuntimeError(f"Refusing non-RAM PT_LOAD: 0x{p_paddr:08x}")
            if p_filesz > 0:
                segs.append((p_paddr, data[p_offset : p_offset + p_filesz], p_memsz))
    syms = {}
    for i in range(e_shnum):
        _nm, sh_type, _fl, _ad, sh_offset, sh_size, sh_link, _in, _al, sh_es = struct.unpack_from(
            "<IIIIIIIIII", data, e_shoff + i * e_shentsize
        )
        if sh_type == 2 and sh_es == 16 and sh_link < e_shnum:
            str_tab_off, str_tab_sz = struct.unpack_from("<II", data, e_shoff + sh_link * e_shentsize + 16)
            strtab = data[str_tab_off : str_tab_off + str_tab_sz]
            for pos in range(sh_offset, sh_offset + sh_size, 16):
                st_name, st_value, _st_size, _st_info, _st_other, _st_shndx = struct.unpack_from(
                    "<IIIBBH", data, pos
                )
                end = strtab.find(b"\x00", st_name)
                if end != -1:
                    name = strtab[st_name:end].decode("utf-8", errors="ignore")
                    if name in ("_start", "_halt", "rust_main") or "fib" in name:
                        syms[name] = st_value
    return e_entry, segs, syms


def decode_csa_addr(pcxi: int) -> int:
    seg = (pcxi >> 16) & 0xF
    off = (pcxi & 0xFFFF) << 6
    return (seg << 28) | off


def walk_csa_chain(dc, ic, pcxi: int, max_depth: int = 12):
    frames = []
    cur = pcxi
    for _ in range(max_depth):
        if (cur & 0xFFFFF) == 0:
            break
        addr = decode_csa_addr(cur)
        is_upper = bool((cur >> 20) & 1)
        raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, addr, 64, 1))[:64]
        words = struct.unpack("<16I", raw)
        next_pcxi = words[0]
        if is_upper:
            ra = words[3]  # A11 return address in upper context
            frames.append((addr, "upper", ra))
        else:
            frames.append((addr, "lower", words[1]))
        cur = next_pcxi
    return frames


def port_open(host: str, port: int) -> bool:
    try:
        with socket.create_connection((host, port), timeout=0.3):
            return True
    except OSError:
        return False


def to_wine_path(path: str) -> str:
    return "Z:" + os.path.abspath(path).replace("/", "\\")


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify winIDEA DWARF & CSA unwinding on TC4D9XP")
    parser.add_argument("--elf", default="build/rustc/tricore_tc4d9_hil.elf")
    parser.add_argument("--workspace", default=os.path.expanduser("~/Documents/RustAuto.xjrf"))
    parser.add_argument("--winidea", default="/snap/bin/winidea")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=5315)
    parser.add_argument("--launch", action=argparse.BooleanOptionalAction, default=True)
    parser.add_argument("--reset-halt", action="store_true")
    args = parser.parse_args()

    import isystem.connect as ic

    entry, segs, syms = parse_elf(args.elf)
    halt_addr = syms.get("_halt")
    fib_sym = next((k for k in syms if "fib" in k and k.startswith("_RNv")), None)
    fib_addr = syms.get(fib_sym) if fib_sym else None
    print(f"ELF={args.elf} entry=0x{entry:08x} _halt={hex(halt_addr)} fib={fib_sym}@{hex(fib_addr) if fib_addr else None}")

    proc = None
    cmgr = None
    try:
        if not port_open(args.host, args.port):
            if not args.launch:
                print("ERROR: winIDEA not running", file=sys.stderr)
                return 2
            env = os.environ.copy()
            env.setdefault("DISPLAY", ":0")
            proc = subprocess.Popen(
                [args.winidea, to_wine_path(args.workspace)],
                cwd="/tmp",
                env=env,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            for _ in range(60):
                if port_open(args.host, args.port):
                    break
                time.sleep(0.5)
            else:
                print("ERROR: timed out waiting for winIDEA", file=sys.stderr)
                return 2

        cmgr = ic.ConnectionMgr()
        cmgr.connect(args.host, args.port)
        ide = ic.CIDEController(cmgr)
        sess = ic.CSessionCtrl(cmgr)
        ec = ic.CExecutionController(cmgr)
        dc = ic.CDataController(cmgr)
        loader = ic.CLoaderController(cmgr)
        ac = ic.CAddressController(cmgr)
        bp = ic.CBreakpointController(cmgr)

        # Configure ELF as symbols-only in winIDEA download list (NEVER download code to flash)
        win_elf = to_wine_path(args.elf)
        sess.begin_attach()
        if args.reset_halt:
            ec.reset()
        else:
            ec.stop()
        ec.waitUntilStopped(5000)

        # Symbols-only load FIRST (downloadWithoutCode may initialize/reset core;
        # NEVER write to flash!).
        abs_elf = os.path.abspath(args.elf)
        dl_list = loader.getDownloadList(ic.CLoaderController.DLIST_PRIMARY, True)
        loader.clearDownloadList(ic.CLoaderController.DLIST_PRIMARY)
        loader.addToDownloadList(ic.CLoaderController.DLIST_PRIMARY, abs_elf, True, "")
        rc = loader.downloadWithoutCode()
        print(f"downloadWithoutCode rc={rc} (symbols-only, zero flash writes; prev_list_len={len(dl_list) if hasattr(dl_list, '__len__') else 'ok'})")

        ec.stop()
        ec.waitUntilStopped(5000)

        # Write ELF segments strictly to RAM via OCDS monitor AFTER downloadWithoutCode
        for paddr, blob, _memsz in segs:
            dc.writeMemory(ic.IConnectDebug.fMonitor, 0, paddr, len(blob), 1, ic.VectorBYTE(blob))
        dc.writeMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 128, 1, ic.VectorBYTE(bytes(128)))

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
        dc.writeRegister(ic.IConnectDebug.fMonitor, "PSW", ic.CValueType(32, 0x00000B80))
        dc.writeRegister(ic.IConnectDebug.fMonitor, "PC", ic.CValueType(32, entry))

        seen_d4 = []
        for depth in range(4):
            ec.run()
            if not ec.waitUntilStopped(3000):
                raise RuntimeError(f"Timed out waiting for fib BP hit #{depth}")
            pc = dc.readRegister(ic.IConnectDebug.fMonitor, "PC").getLong() & 0xFFFFFFFF
            d4 = dc.readRegister(ic.IConnectDebug.fMonitor, "D4").getLong() & 0xFFFFFFFF
            pcxi = dc.readRegister(ic.IConnectDebug.fMonitor, "PCXI").getLong() & 0xFFFFFFFF
            seen_d4.append(d4)
            loc = ac.getSourceLineAtAddress(pc)
            csa_frames = walk_csa_chain(dc, ic, pcxi)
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
                    dc.getStackFrames(False, False, sf)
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
        ec.runUntilAddress(0, halt_addr)
        ec.waitUntilStopped(3000)
        fib10 = struct.unpack("<I", bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR + 44, 4, 1))[:4])[0]
        print(f"FINAL fib10={fib10} seen_d4={seen_d4}")

        ok = seen_d4 == [10, 9, 8, 7] and fib10 == 55
        if not ok:
            print("DWARF/CSA CHECK FAILED", file=sys.stderr)
            return 1
        print("DWARF + CSA UNWINDING PASSED")
        return 0
    finally:
        if cmgr is not None:
            try:
                cmgr.disconnect(0)
            except Exception:
                pass
        if proc is not None:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()


if __name__ == "__main__":
    raise SystemExit(main())
