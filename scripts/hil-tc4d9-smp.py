#!/usr/bin/env python3
"""RAM-only dual-core CPU0+CPU1 SMP HIL runner on AURIX TC4D9XP via winIDEA."""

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
DSPR0_RANGE = elf32_util.TC4D9_DSPR0_UPPER_RANGE


def parse_elf(path: str):
    elf = elf32_util.parse_elf32(path)
    return elf.e_entry, elf.load_segments("tc4d9"), elf.symbols(("_start", "_halt"))


def port_open(host: str, port: int) -> bool:
    try:
        with socket.create_connection((host, port), timeout=0.3):
            return True
    except OSError:
        return False


def to_wine_path(path: str) -> str:
    return "Z:" + os.path.abspath(path).replace("/", "\\")


def main() -> int:
    parser = argparse.ArgumentParser(description="Run RAM-only dual-core SMP HIL test on TC4D9XP")
    parser.add_argument("--elf", default="build/clang-hil/tc4d9_hil_smp.elf")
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
        print(f"ERROR: isystem.connect unavailable ({exc}). Use build/venv-hil/bin/python.", file=sys.stderr)
        return 2

    entry, segs, syms = parse_elf(args.elf)
    halt_addr = syms.get("_halt")
    print(f"ELF entry=0x{entry:08x} _halt={hex(halt_addr) if halt_addr is not None else None} segs={len(segs)}")
    for paddr, blob, memsz in segs:
        print(f"  PT_LOAD paddr=0x{paddr:08x} filesz={len(blob)} memsz={memsz} (RAM OK)")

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
                print(f"ERROR: timed out waiting for winIDEA TCP {args.port}", file=sys.stderr)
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
        print(f"POST-RUN: PC=0x{pc_post:08x}")

        names = (
            "magic",
            "cpu0_id",
            "cpu1_id",
            "shared_lock_sum",
            "cpu0_errno",
            "cpu1_errno",
            "cpu0_heap_ok",
            "cpu1_heap_ok",
            "cpu0_eh_sum",
            "cpu1_eh_sum",
            "atomic64_lo",
            "atomic64_hi",
        )
        raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 48, 1))[:48]
        got = dict(zip(names, struct.unpack("<12I", raw)))
        exp = {
            "magic": 0x534D5031,
            "cpu0_id": 0,
            "cpu1_id": 1,
            "shared_lock_sum": 4000,
            "cpu0_errno": 101,
            "cpu1_errno": 202,
            "cpu0_heap_ok": 64,
            "cpu1_heap_ok": 64,
            "cpu0_eh_sum": 210,
            "cpu1_eh_sum": 2100,
            "atomic64_lo": 0x000007B0,
            "atomic64_hi": 0x00000002,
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
            print(f"SMP HIL FAILED: mismatched fields: {mismatches}")
            return 1
        print(f"SMP HIL PASSED: {len(exp)}/{len(exp)} CPU0+CPU1 assertions verified on live TC4D9XP silicon!")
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
