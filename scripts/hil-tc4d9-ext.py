#!/usr/bin/env python3
"""Extended RAM-only HIL runner for RustAuto TC1.8 on AURIX TC4D9XP via winIDEA."""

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
    return (
        elf.e_entry,
        elf.load_segments("tc4d9"),
        elf.symbols(("_start", "_halt", "__TRAP_TABLE")),
    )


def port_open(host: str, port: int) -> bool:
    try:
        with socket.create_connection((host, port), timeout=0.3):
            return True
    except OSError:
        return False


def to_wine_path(path: str) -> str:
    return "Z:" + os.path.abspath(path).replace("/", "\\")


def main() -> int:
    parser = argparse.ArgumentParser(description="Run extended TC4D9XP RAM-only HIL suite")
    parser.add_argument("--elf", default="build/rustc/tricore_tc4d9_hil_ext_O2.elf")
    parser.add_argument("--workspace", default=os.path.expanduser("~/Documents/RustAuto.xjrf"))
    parser.add_argument("--winidea", default="/snap/bin/winidea")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=5315)
    parser.add_argument("--launch", action=argparse.BooleanOptionalAction, default=True)
    parser.add_argument("--reset-halt", action="store_true")
    parser.add_argument("--timeout-ms", type=int, default=5000)
    args = parser.parse_args()

    import isystem.connect as ic

    entry, segs, syms = parse_elf(args.elf)
    halt_addr = syms.get("_halt")
    trap_addr = syms.get("__TRAP_TABLE")
    text_bytes = sum(len(b) for p, b, _ in segs if PSPR0_RANGE[0] <= p < PSPR0_RANGE[1])
    print(
        f"ELF={args.elf} entry=0x{entry:08x} _halt={hex(halt_addr) if halt_addr else None} "
        f"__TRAP_TABLE={hex(trap_addr) if trap_addr else None} pspr0_bytes={text_bytes}"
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
        if args.reset_halt:
            ec.reset()
        else:
            ec.stop()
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

        raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 72, 1))[:72]
        names = (
            "magic",
            "done",
            "atom_u32",
            "atom_u16",
            "atom_u8",
            "trap_btv_orig",
            "trap_btv_after",
            "trap_count",
            "last_tin",
            "fp_edge_mask",
            "hp_bits",
            "hp_roundtrip_bits",
            "sda_val",
            "sret_fold",
            "bench_crc",
            "bench_cycles",
            "cctrl_orig",
            "cctrl_active",
        )
        got = dict(zip(names, struct.unpack("<18I", raw)))

        exp = {
            "magic": 0x45585431,
            "done": 0xCAFEBABE,
            "atom_u32": 67,
            "atom_u16": 40,
            "atom_u8": 57,
            "fp_edge_mask": 0x0FFF,
            "hp_bits": 0x3E00,
            "hp_roundtrip_bits": 0x3FC00000,
            "sda_val": 0x12345678,
            "sret_fold": 709,
        }
        if trap_addr is not None and got["trap_btv_after"] == trap_addr:
            exp["trap_count"] = 1
            exp["last_tin"] = 3

        mismatches = []
        for name in names:
            val = got[name]
            if name in exp:
                ok = val == exp[name]
                tag = "PASS" if ok else "FAIL"
                print(f"  {tag} {name:18s} = 0x{val:08x} (expected 0x{exp[name]:08x})")
                if not ok:
                    mismatches.append(name)
            else:
                print(f"  INFO {name:18s} = 0x{val:08x} ({val})")

        if got["trap_btv_after"] != trap_addr:
            print(
                f"  NOTE BTV unchanged (0x{got['trap_btv_after']:08x} != 0x{trap_addr:08x}); "
                "ENDINIT protected on TC4D9XP (WDT untouched)."
            )

        if mismatches:
            print(f"HIL EXT FAILED: {mismatches}", file=sys.stderr)
            return 1
        print(
            f"HIL EXT PASSED (bench_crc=0x{got['bench_crc']:08x}, "
            f"bench_cycles={got['bench_cycles']}, pspr0_bytes={text_bytes})"
        )
        return 0
    finally:
        if cmgr is not None:
            try:
                cmgr.disconnect(ic.IConnectDebug.fClose if hasattr(ic.IConnectDebug, "fClose") else 0)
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
