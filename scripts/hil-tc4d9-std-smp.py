#!/usr/bin/env python3
"""RAM-only dual-core CPU0+CPU1 Rust std + panic=unwind SMP HIL runner on TC4D9XP."""

import argparse
import os
import socket
import struct
import subprocess
import sys
import time

MAILBOX_ADDR = 0x70030000
PSPR0_RANGE = (0x70100000, 0x70110000)
DSPR0_RANGE = (0x70010000, 0x70038000)


def in_ram(addr: int, size: int) -> bool:
    end = addr + size
    return any(addr >= lo and end <= hi for lo, hi in (PSPR0_RANGE, DSPR0_RANGE))


def parse_elf(path: str):
    with open(path, "rb") as f:
        data = f.read()
    if data[:4] != b"\x7fELF" or data[4] != 1 or data[5] != 1:
        raise ValueError(f"{path} is not ELF32 little-endian")

    e_entry, e_phoff, e_shoff = struct.unpack_from("<III", data, 24)
    e_phentsize, e_phnum, e_shentsize, e_shnum, _ = struct.unpack_from("<HHHHH", data, 42)

    segs = []
    for i in range(e_phnum):
        p_type, p_offset, _va, p_paddr, p_filesz, p_memsz, _fl, _al = struct.unpack_from(
            "<IIIIIIII", data, e_phoff + i * e_phentsize
        )
        if p_type == 1:
            if not in_ram(p_paddr, p_memsz):
                raise RuntimeError(
                    f"Refusing non-RAM PT_LOAD segment: paddr=0x{p_paddr:08x} memsz=0x{p_memsz:x}"
                )
            if p_filesz > 0:
                segs.append((p_paddr, data[p_offset : p_offset + p_filesz], p_memsz))

    syms = {}
    for i in range(e_shnum):
        _n, sh_type, _f, _a, sh_off, sh_sz, sh_link, _i, _al, sh_es = struct.unpack_from(
            "<IIIIIIIIII", data, e_shoff + i * e_shentsize
        )
        if sh_type == 2 and sh_es == 16 and sh_link < e_shnum:
            str_off, str_sz = struct.unpack_from("<II", data, e_shoff + sh_link * e_shentsize + 16)
            strtab = data[str_off : str_off + str_sz]
            for pos in range(sh_off, sh_off + sh_sz, 16):
                st_name, st_value, _sz, _inf, _oth, _shn = struct.unpack_from("<IIIBBH", data, pos)
                end = strtab.find(b"\x00", st_name)
                if end != -1:
                    name = strtab[st_name:end].decode("utf-8", errors="ignore")
                    if name in ("_start", "_halt", "__DATA_BEGIN", "__TRAP_TABLE"):
                        syms[name] = st_value
    return e_entry, segs, syms


def port_open(host: str, port: int) -> bool:
    try:
        with socket.create_connection((host, port), timeout=0.3):
            return True
    except OSError:
        return False


def to_wine_path(path: str) -> str:
    return "Z:" + os.path.abspath(path).replace("/", "\\")


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Run RAM-only dual-core Rust std + panic=unwind SMP HIL test on TC4D9XP"
    )
    parser.add_argument("--elf", default="build/rustc-std/tc4d9_hil_std_smp.elf")
    parser.add_argument("--workspace", default=os.path.expanduser("~/Documents/RustAuto.xjrf"))
    parser.add_argument("--winidea", default="/snap/bin/winidea")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=5315)
    parser.add_argument("--launch", action=argparse.BooleanOptionalAction, default=True)
    parser.add_argument("--reset-halt", action="store_true")
    parser.add_argument("--reboot-flash", action="store_true")
    parser.add_argument("--timeout-ms", type=int, default=10000)
    args = parser.parse_args()

    try:
        import isystem.connect as ic
    except ImportError as exc:
        print(
            f"ERROR: isystem.connect unavailable ({exc}). Use build/venv-hil/bin/python.",
            file=sys.stderr,
        )
        return 2

    entry, segs, syms = parse_elf(args.elf)
    halt_addr = syms.get("_halt")
    print(
        f"ELF entry=0x{entry:08x} _halt={hex(halt_addr) if halt_addr is not None else None} "
        f"segs={len(segs)}"
    )
    for paddr, blob, memsz in segs:
        print(f"  PT_LOAD paddr=0x{paddr:08x} filesz={len(blob)} memsz={memsz} (RAM OK)")

    proc = None
    cmgr = None
    try:
        if not port_open(args.host, args.port):
            if not args.launch:
                print(
                    f"ERROR: winIDEA not listening on {args.host}:{args.port}",
                    file=sys.stderr,
                )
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
                print(
                    f"ERROR: timed out waiting for winIDEA TCP {args.port}",
                    file=sys.stderr,
                )
                return 2

        cmgr = ic.ConnectionMgr()
        cmgr.connect(args.host, args.port)
        sess = ic.CSessionCtrl(cmgr)
        ec = ic.CExecutionController(cmgr)
        dc = ic.CDataController(cmgr)

        sess.begin_attach()
        if args.reset_halt:
            ec.reset()
        else:
            ec.stop()
        ec.waitUntilStopped(5000)

        for paddr, blob, _memsz in segs:
            dc.writeMemory(ic.IConnectDebug.fMonitor, 0, paddr, len(blob), 1, ic.VectorBYTE(blob))
        dc.writeMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 64, 1, ic.VectorBYTE(bytes(64)))

        dc.writeRegister(ic.IConnectDebug.fMonitor, "PSW", ic.CValueType(32, 0x00000B80))
        dc.writeRegister(ic.IConnectDebug.fMonitor, "PC", ic.CValueType(32, entry))

        stopped = False
        if halt_addr is not None:
            try:
                ec.runUntilAddress(0, halt_addr)
                stopped = ec.waitUntilStopped(args.timeout_ms)
            except Exception as exc:
                print(f"runUntilAddress note: {str(exc).splitlines()[0]}; falling back")
        if not stopped:
            ec.run()
            stopped = ec.waitUntilStopped(min(args.timeout_ms, 1000))
            if not stopped:
                time.sleep(0.5)
                ec.stop()
                ec.waitUntilStopped(2000)

        pc_post = dc.readRegister(ic.IConnectDebug.fMonitor, "PC").getLong() & 0xFFFFFFFF
        psw_post = dc.readRegister(ic.IConnectDebug.fMonitor, "PSW").getLong() & 0xFFFFFFFF
        d2_post = dc.readRegister(ic.IConnectDebug.fMonitor, "D2").getLong() & 0xFFFFFFFF
        a10_post = dc.readRegister(ic.IConnectDebug.fMonitor, "A10").getLong() & 0xFFFFFFFF
        a11_post = dc.readRegister(ic.IConnectDebug.fMonitor, "A11").getLong() & 0xFFFFFFFF
        pcxi_post = dc.readRegister(ic.IConnectDebug.fMonitor, "PCXI").getLong() & 0xFFFFFFFF
        d15_post = dc.readRegister(ic.IConnectDebug.fMonitor, "D15").getLong() & 0xFFFFFFFF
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
                d_raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, data_beg, 96, 1))[:96]
                dw = struct.unpack("<24I", d_raw)
                print(f"  DATA+BSS @ 0x{data_beg:08x}: " + " ".join(f"{v:08x}" for v in dw[:12]))
                print(f"  DATA+BSS @ 0x{data_beg+48:08x}: " + " ".join(f"{v:08x}" for v in dw[12:]))
            try:
                btv = dc.readRegister(ic.IConnectDebug.fMonitor, "BTV").getLong() & 0xFFFFFFFF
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
                c_raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, csa_addr, 64, 1))[:64]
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
        raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 48, 1))[:48]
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
            ec.resetAndRun()

        if mismatches:
            print(f"Rust std SMP HIL FAILED: mismatched fields: {mismatches}")
            return 1
        print(
            f"Rust std SMP HIL PASSED: {len(exp)}/{len(exp)} CPU0+CPU1 assertions verified on "
            "live TC4D9XP silicon!"
        )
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
    sys.exit(main())
