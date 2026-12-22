#!/usr/bin/env python3
"""RAM-only HIL runner for RustAuto TriCore TC1.8 on AURIX TC4D9XP via winIDEA."""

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
CPU0_CSFR_BASE = 0xF8810000


def in_ram(addr: int, size: int) -> bool:
    end = addr + size
    return any(addr >= lo and end <= hi for lo, hi in (PSPR0_RANGE, DSPR0_RANGE))


def parse_elf(path: str):
    with open(path, "rb") as f:
        data = f.read()
    if data[:4] != b"\x7fELF":
        raise ValueError(f"{path} is not an ELF file")
    if data[4] != 1 or data[5] != 1:
        raise ValueError(f"{path} is not ELF32 little-endian")

    e_entry, e_phoff, e_shoff = struct.unpack_from("<III", data, 24)
    e_phentsize, e_phnum, e_shentsize, e_shnum, _e_shstrndx = struct.unpack_from(
        "<HHHHH", data, 42
    )

    segs = []
    for i in range(e_phnum):
        off = e_phoff + i * e_phentsize
        p_type, p_offset, _p_vaddr, p_paddr, p_filesz, p_memsz, _p_flags, _p_align = (
            struct.unpack_from("<IIIIIIII", data, off)
        )
        if p_type == 1:  # PT_LOAD
            if not in_ram(p_paddr, p_memsz):
                raise RuntimeError(
                    f"Refusing non-RAM PT_LOAD segment: paddr=0x{p_paddr:08x} "
                    f"memsz=0x{p_memsz:x} (allowed: PSPR0/upper DSPR0 only)"
                )
            if p_filesz > 0:
                segs.append((p_paddr, data[p_offset : p_offset + p_filesz], p_memsz))

    syms = {}
    for i in range(e_shnum):
        off = e_shoff + i * e_shentsize
        _sh_name, sh_type, _sh_flags, _sh_addr, sh_offset, sh_size, sh_link, _info, _al, sh_es = (
            struct.unpack_from("<IIIIIIIIII", data, off)
        )
        if sh_type == 2 and sh_es == 16 and sh_link < e_shnum:  # SHT_SYMTAB
            str_off = e_shoff + sh_link * e_shentsize
            str_tab_off, str_tab_sz = struct.unpack_from("<II", data, str_off + 16)
            strtab = data[str_tab_off : str_tab_off + str_tab_sz]
            for pos in range(sh_offset, sh_offset + sh_size, 16):
                st_name, st_value, _st_size, _st_info, _st_other, _st_shndx = (
                    struct.unpack_from("<IIIBBH", data, pos)
                )
                if st_name < len(strtab):
                    end = strtab.find(b"\x00", st_name)
                    if end != -1:
                        name = strtab[st_name:end].decode("utf-8", errors="ignore")
                        if name in ("_start", "_halt"):
                            syms[name] = st_value

    return e_entry, segs, syms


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


def port_open(host: str, port: int) -> bool:
    try:
        with socket.create_connection((host, port), timeout=0.3):
            return True
    except OSError:
        return False


def to_wine_path(path: str) -> str:
    abs_path = os.path.abspath(path)
    return "Z:" + abs_path.replace("/", "\\")


def main() -> int:
    parser = argparse.ArgumentParser(description="Run RAM-only RustAuto TC1.8 HIL test on TC4D9XP")
    parser.add_argument("--elf", default="build/rustc/tricore_tc4d9_hil.elf")
    parser.add_argument("--workspace", default=os.path.expanduser("~/Documents/RustAuto.xjrf"))
    parser.add_argument("--winidea", default="/snap/bin/winidea")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=5315)
    parser.add_argument("--launch", action=argparse.BooleanOptionalAction, default=True)
    parser.add_argument("--reset-halt", action="store_true")
    parser.add_argument("--reboot-flash", action="store_true")
    parser.add_argument("--timeout-ms", type=int, default=3000)
    args = parser.parse_args()

    try:
        import isystem.connect as ic
    except ImportError as exc:
        print(f"ERROR: isystem.connect not available ({exc}). Use build/venv-hil/bin/python.", file=sys.stderr)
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
            win_ws = to_wine_path(args.workspace)
            env = os.environ.copy()
            env.setdefault("DISPLAY", ":0")
            print(f"Launching {args.winidea} {win_ws} ...")
            proc = subprocess.Popen(
                [args.winidea, win_ws],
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
        ide = ic.CIDEController(cmgr)
        print("WINIDEA_VER:", ide.getWinIDEAVersion().toString())
        print("EMULATOR:", ide.getOptionStr("/iOPEN/Hardware.Emulator"))

        sess = ic.CSessionCtrl(cmgr)
        ec = ic.CExecutionController(cmgr)
        dc = ic.CDataController(cmgr)

        sess.begin_attach()
        if args.reset_halt:
            print("Resetting and halting CPU0 (no PFLASH modified)...")
            ec.reset()
        else:
            ec.stop()
        ec.waitUntilStopped(5000)

        def rd_reg(name: str) -> str:
            try:
                v = dc.readRegister(ic.IConnectDebug.fMonitor, name).getLong()
                return f"0x{v & 0xFFFFFFFF:08x}"
            except Exception as exc:
                return f"ERR({str(exc).splitlines()[0]})"

        def rd_mem32(addr: int) -> str:
            raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, addr, 4, 1))[:4]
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

        for paddr, blob, _memsz in segs:
            dc.writeMemory(ic.IConnectDebug.fMonitor, 0, paddr, len(blob), 1, ic.VectorBYTE(blob))
        dc.writeMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 64, 1, ic.VectorBYTE(bytes(64)))

        rb = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, entry, 16, 1))[:16]
        if rb != segs[0][1][:16]:
            raise RuntimeError(f"PSPR0 readback mismatch: {rb.hex()} != {segs[0][1][:16].hex()}")
        print("PSPR0 write/readback verified.")

        dc.writeRegister(ic.IConnectDebug.fMonitor, "PSW", ic.CValueType(32, 0x00000B80))
        dc.writeRegister(ic.IConnectDebug.fMonitor, "PC", ic.CValueType(32, entry))

        stopped = False
        if halt_addr is not None:
            try:
                ec.runUntilAddress(0, halt_addr)
                stopped = ec.waitUntilStopped(args.timeout_ms)
            except Exception as exc:
                print(f"runUntilAddress note: {str(exc).splitlines()[0]}; falling back to run+stop")
        if not stopped:
            ec.run()
            stopped = ec.waitUntilStopped(min(args.timeout_ms, 500))
            if not stopped:
                time.sleep(0.2)
                ec.stop()
                ec.waitUntilStopped(2000)

        pc_post = dc.readRegister(ic.IConnectDebug.fMonitor, "PC").getLong() & 0xFFFFFFFF
        print(
            f"POST-RUN: PC=0x{pc_post:08x} PSW={rd_reg('PSW')} "
            f"A10={rd_reg('A10')} PCXI={rd_reg('PCXI')}"
        )
        if halt_addr is not None and pc_post not in (halt_addr, halt_addr + 2):
            print(f"WARNING: PC 0x{pc_post:08x} is not at _halt (0x{halt_addr:08x})")

        raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 56, 1))[:56]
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
            ec.resetAndRun()

        if mismatches:
            print(f"HIL FAILED: mismatched fields: {mismatches}")
            return 1
        print(f"HIL PASSED: {len(exp)}/{len(exp)} assertions verified on live TC4D9XP silicon!")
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
