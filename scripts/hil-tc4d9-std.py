#!/usr/bin/env python3
"""RAM-only Rust std + panic=unwind HIL runner on Infineon AURIX TC4D9XP."""

import argparse
import os
import socket
import struct
import subprocess
import sys
import time

_SCRIPTS_DIR = os.path.dirname(os.path.abspath(__file__))
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

import elf32_util

MAILBOX_ADDR = 0x70030000
PSPR0_RANGE = elf32_util.TC4D9_PSPR0_RANGE
DSPR0_RANGE = elf32_util.TC4D9_DSPR0_STD_RANGE


def parse_elf(path: str):
    elf = elf32_util.parse_elf32(path)
    return elf.e_entry, elf.load_segments("tc4d9-std"), elf.symbols(("_start", "_halt"))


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
        description="Run RAM-only Rust std + panic=unwind HIL test on TC4D9XP"
    )
    parser.add_argument("--elf", default="build/rustc-std/tc4d9_hil_std.elf")
    parser.add_argument("--workspace", default=os.path.expanduser("~/Documents/RustAuto.xjrf"))
    parser.add_argument("--winidea", default="/snap/bin/winidea")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=5315)
    parser.add_argument("--launch", action=argparse.BooleanOptionalAction, default=True)
    parser.add_argument("--reset-halt", action="store_true")
    parser.add_argument("--reboot-flash", action="store_true")
    parser.add_argument("--timeout-ms", type=int, default=8000)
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
            stopped = ec.waitUntilStopped(min(args.timeout_ms, 500))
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

        names = (
            "magic",
            "core_id",
            "collections_sum",
            "aligned_ok",
            "sync_tls_val",
            "println_ok",
            "unwind_drop_trace",
            "resume_ok",
            "stress_caught",
            "dfpu_int",
        )
        raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 40, 1))[:40]
        got = dict(zip(names, struct.unpack("<10I", raw)))
        exp = {
            "magic": 0x57D1C4D9,
            "core_id": 0,
            "collections_sum": 1489,
            "aligned_ok": 1,
            "sync_tls_val": 176,
            "println_ok": 1,
            "unwind_drop_trace": 0x00000321,
            "resume_ok": 99,
            "stress_caught": 20,
            "dfpu_int": 63,
        }

        mismatches = []
        for name in names:
            val = got[name]
            ok = val == exp[name]
            tag = "PASS" if ok else "FAIL"
            print(f"  {tag} {name:18s} = 0x{val:08x} (expected 0x{exp[name]:08x})")
            if not ok:
                mismatches.append(name)

        if args.reboot_flash:
            ec.resetAndRun()

        if mismatches:
            print(f"Rust std+unwind HIL FAILED: mismatched fields: {mismatches}")
            return 1
        print(
            f"Rust std+unwind HIL PASSED: {len(exp)}/{len(exp)} assertions verified on "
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
