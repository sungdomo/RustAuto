#!/usr/bin/env python3
"""RAM-only TC1.8 virtualization (+hv) HIL runner for AURIX TC4D9XP via winIDEA."""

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
        _nm, sh_type, _fl, _ad, sh_offset, sh_size, sh_link, _in, _al, sh_es = struct.unpack_from(
            "<IIIIIIIIII", data, e_shoff + i * e_shentsize
        )
        if sh_type == 2 and sh_es == 16 and sh_link < e_shnum:
            str_tab_off, str_tab_sz = struct.unpack_from(
                "<II", data, e_shoff + sh_link * e_shentsize + 16
            )
            strtab = data[str_tab_off : str_tab_off + str_tab_sz]
            for pos in range(sh_offset, sh_offset + sh_size, 16):
                st_name, st_value, _st_size, _st_info, _st_other, _st_shndx = struct.unpack_from(
                    "<IIIBBH", data, pos
                )
                end = strtab.find(b"\x00", st_name)
                if end != -1:
                    name = strtab[st_name:end].decode("utf-8", errors="ignore")
                    if name in ("_start", "_halt", "__HV_TRAP_TABLE"):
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
    parser = argparse.ArgumentParser(description="Run TC1.8 +hv RAM-only HIL test on TC4D9XP")
    parser.add_argument("--elf", default="build/rustc/tricore_tc4d9_hil_hv.elf")
    parser.add_argument("--workspace", default=os.path.expanduser("~/Documents/RustAuto.xjrf"))
    parser.add_argument("--winidea", default="/snap/bin/winidea")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=5315)
    parser.add_argument("--launch", action=argparse.BooleanOptionalAction, default=True)
    parser.add_argument("--reset-halt", action="store_true", default=True)
    parser.add_argument("--timeout-ms", type=int, default=5000)
    args = parser.parse_args()

    import isystem.connect as ic

    entry, segs, syms = parse_elf(args.elf)
    halt_addr = syms.get("_halt")
    hv_table = syms.get("__HV_TRAP_TABLE")
    print(
        f"ELF={args.elf} entry=0x{entry:08x} _halt={hex(halt_addr) if halt_addr else None} "
        f"__HV_TRAP_TABLE={hex(hv_table) if hv_table else None}"
    )

    proc = None
    cmgr = None
    try:
        if not port_open(args.host, args.port):
            if not args.launch:
                print(f"ERROR: winIDEA not listening on {args.host}:{args.port}", file=sys.stderr)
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
                print("ERROR: timed out waiting for winIDEA TCP", file=sys.stderr)
                return 2

        cmgr = ic.ConnectionMgr()
        cmgr.connect(args.host, args.port)
        sess = ic.CSessionCtrl(cmgr)
        ec = ic.CExecutionController(cmgr)
        dc = ic.CDataController(cmgr)

        sess.begin_attach()
        ec.reset()
        ec.waitUntilStopped(5000)

        for paddr, blob, _memsz in segs:
            dc.writeMemory(ic.IConnectDebug.fMonitor, 0, paddr, len(blob), 1, ic.VectorBYTE(blob))
        dc.writeMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 128, 1, ic.VectorBYTE(bytes(128)))

        dc.writeRegister(ic.IConnectDebug.fMonitor, "PSW", ic.CValueType(32, 0x00000B80))
        dc.writeRegister(ic.IConnectDebug.fMonitor, "PC", ic.CValueType(32, entry))

        stopped = False
        if halt_addr is not None:
            ec.runUntilAddress(0, halt_addr)
            stopped = ec.waitUntilStopped(args.timeout_ms)
        if not stopped:
            ec.stop()
            ec.waitUntilStopped(2000)

        pc_post = dc.readRegister(ic.IConnectDebug.fMonitor, "PC").getLong() & 0xFFFFFFFF
        print(f"POST-RUN: PC=0x{pc_post:08x}")

        raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 64, 1))[:64]
        names = (
            "magic",
            "done",
            "vcon0_orig",
            "vcon0_after",
            "vcon1_in_hv",
            "bhv_after",
            "dpr0_lo",
            "dpr0_hi",
            "cpr0_lo",
            "cpr0_hi",
            "hv_call_count",
            "first_tin",
            "last_tin",
            "hv_reply",
            "guest_resumed",
            "guest_post",
        )
        got = dict(zip(names, struct.unpack("<16I", raw)))

        exp = {
            "magic": 0x48563138,
            "done": 0xCAFEBABE,
            "vcon0_after": 1,
            "vcon1_in_hv": 0,
            "bhv_after": hv_table,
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

        mismatches = []
        for name in names:
            val = got[name]
            if name in exp:
                ok = val == exp[name]
                tag = "PASS" if ok else "FAIL"
                print(f"  {tag} {name:15s} = 0x{val:08x} (expected 0x{exp[name]:08x})")
                if not ok:
                    mismatches.append(name)
            else:
                print(f"  INFO {name:15s} = 0x{val:08x} ({val})")

        if mismatches:
            print(f"HV HIL FAILED: {mismatches}", file=sys.stderr)
            return 1
        print(f"HV HIL PASSED: {len(exp)}/{len(exp)} TC1.8 +hv assertions verified on live TC4D9XP silicon!")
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
