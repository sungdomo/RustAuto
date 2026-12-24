#!/usr/bin/env python3
"""RAM-only HIL runner for RustAuto RH850/U2B24E (G4MH) via dry-run, winIDEA, or GDB."""

import argparse
import os
import struct
import sys

MAILBOX_ADDR = 0xFDE00000
LOCAL_RAM_RANGE = (0xFDE00000, 0xFDE10000)
CLUSTER_RAM_RANGE = (0xFE000000, 0xFE060000)


def in_ram(addr: int, size: int) -> bool:
    end = addr + size
    return any(addr >= lo and end <= hi for lo, hi in (LOCAL_RAM_RANGE, CLUSTER_RAM_RANGE))


def parse_elf(path: str):
    with open(path, "rb") as f:
        data = f.read()
    if data[:4] != b"\x7fELF":
        raise ValueError(f"{path} is not an ELF file")
    if data[4] != 1 or data[5] != 1:
        raise ValueError(f"{path} is not ELF32 little-endian")

    e_machine = struct.unpack_from("<H", data, 18)[0]
    if e_machine != 36:  # EM_V800
        raise ValueError(f"{path}: unexpected e_machine={e_machine} (expected 36 / EM_V800)")

    e_entry, e_phoff, e_shoff, e_flags = struct.unpack_from("<IIII", data, 24)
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
                    f"memsz=0x{p_memsz:x} (allowed: LOCAL_RAM/CLUSTER_RAM only)"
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
            for j in range(0, sh_size, 16):
                st_name, st_value, _st_size, _st_info, _st_other, _st_shndx = (
                    struct.unpack_from("<IIIBBH", data, sh_offset + j)
                )
                if st_name < len(strtab):
                    end = strtab.find(b"\0", st_name)
                    name = strtab[st_name:end].decode("ascii", errors="ignore")
                    if name:
                        syms[name] = st_value

    return e_entry, e_flags, segs, syms


def decode_mailbox(mode: str, raw: bytes) -> bool:
    if mode == "base":
        fields = struct.unpack_from("<11I", raw, 0)
        (magic, ver, peid, fib10, s64l, s64h, f32b, f64l, f64h, crc, status) = fields
        print(
            f"  magic=0x{magic:08x} ver={ver} peid={peid} fib10={fib10} "
            f"sum64=0x{(s64h << 32) | s64l:016x} f32=0x{f32b:08x} "
            f"f64=0x{(f64h << 32) | f64l:016x} crc=0x{crc:08x} status=0x{status:08x}"
        )
        return magic == 0x52483835 and status == 1
    if mode == "ext":
        fields = struct.unpack_from("<14I", raw, 0)
        (
            magic, ver, a32, a16, a8, tcnt, eiic, fp_mask,
            sda, sret, crc, cyc_lo, cyc_hi, status,
        ) = fields
        print(
            f"  magic=0x{magic:08x} ver={ver} atom=({a32},{a16},{a8}) "
            f"traps={tcnt} eiic=0x{eiic:x} fp_mask=0x{fp_mask:04x} "
            f"sda=0x{sda:08x} sret={sret} bench_crc=0x{crc:08x} "
            f"cycles={(cyc_hi << 32) | cyc_lo} status=0x{status:08x}"
        )
        return magic == 0x52484558 and status == 1
    if mode == "hv":
        fields = struct.unpack_from("<9I", raw, 0)
        magic, ver, hvcfg, pswh, gmpeid, cnt, last_vec, guest_post, status = fields
        print(
            f"  magic=0x{magic:08x} ver={ver} hvcfg=0x{hvcfg:x} pswh=0x{pswh:08x} "
            f"gmpeid={gmpeid} hvtrap_count={cnt} last_vec={last_vec} "
            f"guest_post=0x{guest_post:x} status=0x{status:08x}"
        )
        return magic == 0x52484856 and status == 1
    if mode == "std":
        fields = struct.unpack_from("<11I", raw, 0)
        (
            magic, ver, coll, aligned, sync_tls, println_ok,
            unwind_trace, resume_ok, stress_caught, dfpu_int, status,
        ) = fields
        print(
            f"  magic=0x{magic:08x} ver={ver} collections={coll} aligned={aligned} "
            f"sync_tls={sync_tls} println={println_ok} unwind_trace=0x{unwind_trace:04x} "
            f"resume={resume_ok} stress={stress_caught} dfpu={dfpu_int} status=0x{status:08x}"
        )
        return magic == 0x52485354 and status == 1
    raise ValueError(f"Unknown mode: {mode}")


def run_winidea(elf_path: str, workspace: str, mode: str, e_entry: int, segs, syms):
    import isystem.connect as ic  # type: ignore

    cm = ic.ConnectionMgr()
    cm.connectMRU(workspace)
    dc = ic.CDebugFacade(cm)
    dc.resetAndStop()

    mb_addr = syms.get("HIL_MAILBOX", MAILBOX_ADDR)
    dc.writeMemory(ic.IConnectDebug.fRealTime, 0, mb_addr, 64, [0] * 64)

    for paddr, payload, memsz in segs:
        dc.writeMemory(ic.IConnectDebug.fRealTime, 0, paddr, len(payload), list(payload))
        if memsz > len(payload):
            pad = memsz - len(payload)
            dc.writeMemory(ic.IConnectDebug.fRealTime, 0, paddr + len(payload), pad, [0] * pad)

    halt_addr = syms["_halt"]
    dc.setBP(halt_addr)
    dc.writeRegister(ic.IConnectDebug.fRealTime, "PC", e_entry)
    dc.runUntilFunction("_halt")
    dc.deleteBP(halt_addr)

    raw = bytes(dc.readMemory(ic.IConnectDebug.fRealTime, 0, mb_addr, 64))
    return decode_mailbox(mode, raw)


def run_gdb(elf_path: str, target: str, mode: str, segs, syms):
    raise SystemExit(
        f"GDB backend ({target}) ready for live E2/J-Link probe: "
        f"load RAM-only {len(segs)} segment(s) from {elf_path}, "
        f"break _halt (0x{syms.get('_halt', 0):08x}), dump 64B @ "
        f"0x{syms.get('HIL_MAILBOX', MAILBOX_ADDR):08x} for mode={mode}."
    )


def main():
    ap = argparse.ArgumentParser(description="RAM-only RH850/U2B24E HIL runner")
    ap.add_argument("--elf", required=True, help="Path to RAM-only RH850/U2B24E ELF")
    ap.add_argument("--mode", choices=["base", "ext", "hv", "std"], default="base")
    ap.add_argument("--backend", choices=["dry-run", "winidea", "gdb"], default="dry-run")
    ap.add_argument("--workspace", default="", help="winIDEA workspace (.xjrf)")
    ap.add_argument("--gdb-target", default="localhost:2331", help="GDB server host:port")
    args = ap.parse_args()

    if not os.path.isfile(args.elf):
        raise SystemExit(f"ELF not found: {args.elf}")

    e_entry, e_flags, segs, syms = parse_elf(args.elf)
    total_bytes = sum(len(payload) for _pa, payload, _ms in segs)
    print(
        f"[hil-u2b24e] {args.elf} mode={args.mode} backend={args.backend} "
        f"entry=0x{e_entry:08x} e_flags=0x{e_flags:08x} ram_segs={len(segs)} "
        f"bytes={total_bytes}"
    )
    for req in ("_start", "_halt", "rust_main", "HIL_MAILBOX"):
        if req not in syms:
            raise SystemExit(f"Missing required symbol in ELF: {req}")
        print(f"  sym {req:12s} = 0x{syms[req]:08x}")
    for paddr, payload, memsz in segs:
        print(f"  PT_LOAD 0x{paddr:08x} filesz=0x{len(payload):x} memsz=0x{memsz:x} [RAM OK]")

    if args.backend == "dry-run":
        print("[hil-u2b24e] DRY-RUN PASS (strict RAM-only PT_LOAD & symbols verified)")
        return
    if args.backend == "winidea":
        if not args.workspace:
            raise SystemExit("--workspace is required for --backend winidea")
        ok = run_winidea(args.elf, args.workspace, args.mode, e_entry, segs, syms)
        if not ok:
            raise SystemExit("[hil-u2b24e] FAIL: mailbox verification failed")
        print("[hil-u2b24e] PASS")
        return
    if args.backend == "gdb":
        run_gdb(args.elf, args.gdb_target, args.mode, segs, syms)


if __name__ == "__main__":
    main()
