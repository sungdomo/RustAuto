"""Shared winIDEA backend driver with guarded isystem.connect imports."""

from __future__ import annotations

from dataclasses import dataclass
import os
import socket
import struct
import subprocess
import time
from typing import Any

from .elf import ElfImage, fmt_addr
from .profiles import (
    TC4D9_CPU0_CSFR_BASE,
    TC4D9_MAILBOX_ADDR,
    TC4D9_PSPR0_RANGE,
    U2B24E_MAILBOX_ADDR,
    SuiteProfile,
)
from .suites import (
    TC4D9_MAILBOX_SIZES,
    decode_csa_addr,
    decode_u2b24e_mailbox,
    verify_tc4d9_mailbox,
)


class BackendUnavailableError(Exception):
    """Raised when the winIDEA backend or isystem.connect bindings are unavailable (exit code 2)."""


class HilRuntimeError(Exception):
    """Raised when a live HIL execution check fails cleanly (exit code 1)."""


@dataclass(frozen=True)
class RunOptions:
    """Resolved runtime options passed to the winIDEA backend driver."""

    workspace: str
    winidea: str
    host: str
    port: int
    launch: bool
    reset_halt: bool
    reboot_flash: bool
    timeout_ms: int


def import_isystem() -> Any:
    """Import isystem.connect with a guarded error pointing to build/venv-hil/bin/python."""
    try:
        import isystem.connect as ic  # type: ignore
    except ImportError as exc:
        raise BackendUnavailableError(
            f"isystem.connect not available ({exc}). Use build/venv-hil/bin/python."
        ) from exc
    return ic


def port_open(host: str, port: int) -> bool:
    """Return True if a TCP listener is accepting connections on host:port."""
    try:
        with socket.create_connection((host, port), timeout=0.3):
            return True
    except OSError:
        return False


def to_wine_path(path: str) -> str:
    """Convert a POSIX path to a Wine Z: drive path for winIDEA."""
    return "Z:" + os.path.abspath(path).replace("/", "\\")


def _walk_csa_chain(dc: Any, ic: Any, pcxi: int, max_depth: int = 12) -> list[tuple[int, str, int]]:
    frames: list[tuple[int, str, int]] = []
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


def _ensure_winidea_running(opts: RunOptions) -> subprocess.Popen[bytes] | None:
    if port_open(opts.host, opts.port):
        return None
    if not opts.launch:
        raise BackendUnavailableError(f"winIDEA not listening on {opts.host}:{opts.port}")
    win_ws = to_wine_path(opts.workspace)
    env = os.environ.copy()
    env.setdefault("DISPLAY", ":0")
    print(f"Launching {opts.winidea} {win_ws} ...")
    proc = subprocess.Popen(
        [opts.winidea, win_ws],
        cwd="/tmp",
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    for _ in range(60):
        if port_open(opts.host, opts.port):
            return proc
        time.sleep(0.5)
    proc.terminate()
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
    raise BackendUnavailableError(f"timed out waiting for winIDEA TCP {opts.port}")


def _write_tc4d9_ram_segments(
    dc: Any, ic: Any, elf: ElfImage, mailbox_clear_bytes: int
) -> None:
    for paddr, blob, _memsz in elf.segments:
        dc.writeMemory(ic.IConnectDebug.fMonitor, 0, paddr, len(blob), 1, ic.VectorBYTE(blob))
    dc.writeMemory(
        ic.IConnectDebug.fMonitor,
        0,
        TC4D9_MAILBOX_ADDR,
        mailbox_clear_bytes,
        1,
        ic.VectorBYTE(bytes(mailbox_clear_bytes)),
    )


def _run_tc4d9_dwarf(
    cmgr: Any,
    ic: Any,
    elf: ElfImage,
    opts: RunOptions,
) -> int:
    sess = ic.CSessionCtrl(cmgr)
    ec = ic.CExecutionController(cmgr)
    dc = ic.CDataController(cmgr)
    loader = ic.CLoaderController(cmgr)
    ac = ic.CAddressController(cmgr)
    bp = ic.CBreakpointController(cmgr)

    halt_addr = elf.symbols.get("_halt")
    fib_sym = next((k for k in elf.symbols if "fib" in k and k.startswith("_RNv")), None)
    fib_addr = elf.symbols.get(fib_sym) if fib_sym else None
    print(
        f"ELF={elf.path} entry=0x{elf.e_entry:08x} _halt={fmt_addr(halt_addr)} "
        f"fib={fib_sym}@{fmt_addr(fib_addr)}"
    )

    sess.begin_attach()
    if opts.reset_halt:
        ec.reset()
    else:
        ec.stop()
    ec.waitUntilStopped(5000)

    # Symbols-only load FIRST (downloadWithoutCode may initialize/reset core;
    # NEVER write to flash!).
    abs_elf = os.path.abspath(elf.path)
    dl_list = loader.getDownloadList(ic.CLoaderController.DLIST_PRIMARY, True)
    loader.clearDownloadList(ic.CLoaderController.DLIST_PRIMARY)
    loader.addToDownloadList(ic.CLoaderController.DLIST_PRIMARY, abs_elf, True, "")
    rc = loader.downloadWithoutCode()
    prev_len = len(dl_list) if hasattr(dl_list, "__len__") else "ok"
    print(
        f"downloadWithoutCode rc={rc} (symbols-only, zero flash writes; prev_list_len={prev_len})"
    )

    ec.stop()
    ec.waitUntilStopped(5000)

    # Write ELF segments strictly to RAM via OCDS monitor AFTER downloadWithoutCode
    _write_tc4d9_ram_segments(dc, ic, elf, 128)

    rust_main_addr = ac.getFunctionAddress("rust_main").getAddress()
    src_loc = ac.getSourceLineAtAddress(fib_addr) if fib_addr is not None else None
    print(f"DWARF rust_main=0x{rust_main_addr:08x}")
    if src_loc is not None:
        print(f"DWARF fib src={src_loc.getFileName()}:{src_loc.getLineNumber()}")

    bp.deleteAll()
    if fib_addr is None:
        raise HilRuntimeError("fib symbol not found in ELF")
    bp.setBP(0, fib_addr)
    dc.writeRegister(ic.IConnectDebug.fMonitor, "PSW", ic.CValueType(32, 0x00000B80))
    dc.writeRegister(ic.IConnectDebug.fMonitor, "PC", ic.CValueType(32, elf.e_entry))

    seen_d4: list[int] = []
    for depth in range(4):
        ec.run()
        if not ec.waitUntilStopped(opts.timeout_ms):
            raise HilRuntimeError(f"Timed out waiting for fib BP hit #{depth}")
        pc = dc.readRegister(ic.IConnectDebug.fMonitor, "PC").getLong() & 0xFFFFFFFF
        d4 = dc.readRegister(ic.IConnectDebug.fMonitor, "D4").getLong() & 0xFFFFFFFF
        pcxi = dc.readRegister(ic.IConnectDebug.fMonitor, "PCXI").getLong() & 0xFFFFFFFF
        seen_d4.append(d4)
        loc = ac.getSourceLineAtAddress(pc)
        csa_frames = _walk_csa_chain(dc, ic, pcxi)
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
                    frame = sf[i]
                    fn = frame.getFunction()
                    fn_name = fn.getName() if hasattr(fn, "getName") else str(fn)
                    print(
                        f"   winIDEA[{i}] PC=0x{frame.getAddress():08x} "
                        f"fn={fn_name} file={frame.getFileName()}:{frame.getLineNumber()}"
                    )
            except Exception as exc:
                print(f"winIDEA getStackFrames note: {str(exc).splitlines()[0]}")

    bp.deleteAll()
    stopped = False
    if halt_addr is not None:
        ec.runUntilAddress(0, halt_addr)
        stopped = ec.waitUntilStopped(opts.timeout_ms)
    if not stopped:
        ec.run()
        stopped = ec.waitUntilStopped(min(opts.timeout_ms, 500))
        if not stopped:
            ec.stop()
            ec.waitUntilStopped(2000)

    fib10 = struct.unpack(
        "<I",
        bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, TC4D9_MAILBOX_ADDR + 44, 4, 1))[:4],
    )[0]
    print(f"FINAL fib10={fib10} seen_d4={seen_d4}")

    if opts.reboot_flash:
        print("Resuming PFLASH firmware via resetAndRun()...")
        ec.resetAndRun()

    if seen_d4 != [10, 9, 8, 7] or fib10 != 55:
        raise HilRuntimeError(
            f"DWARF/CSA CHECK FAILED (seen_d4={seen_d4}, fib10={fib10})"
        )
    print("DWARF + CSA UNWINDING PASSED")
    return 0


def run_tc4d9_winidea(
    profile: SuiteProfile,
    elf: ElfImage,
    opts: RunOptions,
    *,
    ic: Any = None,
) -> int:
    """Execute a TriCore TC4D9XP HIL suite on live silicon via winIDEA."""
    if ic is None:
        ic = import_isystem()

    halt_addr = elf.symbols.get("_halt")
    text_bytes = sum(
        len(b)
        for p, b, _ in elf.segments
        if TC4D9_PSPR0_RANGE[0] <= p < TC4D9_PSPR0_RANGE[1]
    )

    proc: subprocess.Popen[bytes] | None = None
    cmgr: Any = None
    try:
        if ic is not None and not hasattr(ic, "_skip_socket_check"):
            proc = _ensure_winidea_running(opts)

        cmgr = ic.ConnectionMgr()
        cmgr.connect(opts.host, opts.port)

        if profile.name == "dwarf":
            return _run_tc4d9_dwarf(cmgr, ic, elf, opts)

        if profile.name == "base":
            ide = ic.CIDEController(cmgr)
            print("WINIDEA_VER:", ide.getWinIDEAVersion().toString())
            print("EMULATOR:", ide.getOptionStr("/iOPEN/Hardware.Emulator"))

        sess = ic.CSessionCtrl(cmgr)
        ec = ic.CExecutionController(cmgr)
        dc = ic.CDataController(cmgr)

        sess.begin_attach()
        if opts.reset_halt:
            if profile.name == "base":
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

        if profile.name == "base":
            print("INITIAL REGS:", {r: rd_reg(r) for r in ("PC", "PSW", "A10", "PCXI")})
            csfrs = {
                name: rd_mem32(TC4D9_CPU0_CSFR_BASE + off)
                for name, off in (
                    ("SYSCON", 0xFE14),
                    ("CPU_ID", 0xFE18),
                    ("CORE_ID", 0xFE1C),
                    ("VCON0", 0xB000),
                )
            }
            print("CSFRs:", csfrs)

        _write_tc4d9_ram_segments(dc, ic, elf, profile.mailbox_clear_bytes)

        if profile.name == "base" and elf.segments:
            entry_seg = next(
                (
                    blob[elf.e_entry - paddr : elf.e_entry - paddr + 16]
                    for paddr, blob, _ in elf.segments
                    if paddr <= elf.e_entry < paddr + len(blob)
                ),
                elf.segments[0][1][:16],
            )
            if entry_seg:
                rb = bytes(
                    dc.readMemory(ic.IConnectDebug.fMonitor, 0, elf.e_entry, len(entry_seg), 1)
                )[: len(entry_seg)]
                if rb != entry_seg:
                    raise HilRuntimeError(
                        f"PSPR0 readback mismatch: {rb.hex()} != {entry_seg.hex()}"
                    )
                print("PSPR0 write/readback verified.")

        dc.writeRegister(ic.IConnectDebug.fMonitor, "PSW", ic.CValueType(32, 0x00000B80))
        dc.writeRegister(ic.IConnectDebug.fMonitor, "PC", ic.CValueType(32, elf.e_entry))

        stopped = False
        if halt_addr is not None:
            try:
                ec.runUntilAddress(0, halt_addr)
                stopped = ec.waitUntilStopped(opts.timeout_ms)
            except Exception as exc:
                print(f"runUntilAddress note: {str(exc).splitlines()[0]}; falling back")
        if not stopped:
            if profile.name in ("ext", "hv"):
                ec.stop()
                ec.waitUntilStopped(2000)
            else:
                ec.run()
                fallback_wait = 1000 if profile.name in ("smp", "std-smp") else 500
                stopped = ec.waitUntilStopped(min(opts.timeout_ms, fallback_wait))
                if not stopped:
                    time.sleep(0.2 if profile.name == "base" else 0.3 if profile.name == "c" else 0.5)
                    ec.stop()
                    ec.waitUntilStopped(2000)

        pc_post = dc.readRegister(ic.IConnectDebug.fMonitor, "PC").getLong() & 0xFFFFFFFF
        if profile.name == "base":
            print(
                f"POST-RUN: PC=0x{pc_post:08x} PSW={rd_reg('PSW')} "
                f"A10={rd_reg('A10')} PCXI={rd_reg('PCXI')}"
            )
            if halt_addr is not None and pc_post not in (halt_addr, halt_addr + 2):
                print(f"WARNING: PC 0x{pc_post:08x} is not at _halt ({fmt_addr(halt_addr)})")
        elif profile.name in ("std", "std-smp"):
            psw_post = dc.readRegister(ic.IConnectDebug.fMonitor, "PSW").getLong() & 0xFFFFFFFF
            d2_post = dc.readRegister(ic.IConnectDebug.fMonitor, "D2").getLong() & 0xFFFFFFFF
            a10_post = dc.readRegister(ic.IConnectDebug.fMonitor, "A10").getLong() & 0xFFFFFFFF
            a11_post = dc.readRegister(ic.IConnectDebug.fMonitor, "A11").getLong() & 0xFFFFFFFF
            pcxi_post = dc.readRegister(ic.IConnectDebug.fMonitor, "PCXI").getLong() & 0xFFFFFFFF
            d15_post = dc.readRegister(ic.IConnectDebug.fMonitor, "D15").getLong() & 0xFFFFFFFF
            print(
                f"POST-RUN: PC=0x{pc_post:08x} PSW=0x{psw_post:08x} D2=0x{d2_post:08x} "
                f"A10=0x{a10_post:08x} A11=0x{a11_post:08x} PCXI=0x{pcxi_post:08x} "
                f"D15=0x{d15_post:08x}"
            )
            if profile.name == "std-smp" and halt_addr is not None and pc_post != halt_addr:
                tt = elf.symbols.get("__TRAP_TABLE")
                if tt is not None and tt <= pc_post < tt + 0x100:
                    print(
                        f"  TRAP_CLASS={(pc_post - tt) >> 5} (table={fmt_addr(tt)}) "
                        f"TIN={d15_post} fault_A11=0x{a11_post:08x}"
                    )
                data_beg = elf.symbols.get("__DATA_BEGIN")
                if data_beg is not None:
                    d_raw = bytes(
                        dc.readMemory(ic.IConnectDebug.fMonitor, 0, data_beg, 96, 1)
                    )[:96]
                    dw = struct.unpack("<24I", d_raw)
                    print(
                        f"  DATA+BSS @ 0x{data_beg:08x}: "
                        + " ".join(f"{v:08x}" for v in dw[:12])
                    )
                    print(
                        f"  DATA+BSS @ 0x{data_beg + 48:08x}: "
                        + " ".join(f"{v:08x}" for v in dw[12:])
                    )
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
                    csa_addr = decode_csa_addr(cur_pcxi)
                    c_raw = bytes(
                        dc.readMemory(ic.IConnectDebug.fMonitor, 0, csa_addr, 64, 1)
                    )[:64]
                    w = struct.unpack("<16I", c_raw)
                    print(
                        f"  CSA[{i}] @ 0x{csa_addr:08x} ul={ul} pcxi=0x{w[0]:08x} "
                        f"psw=0x{w[1]:08x} a10=0x{w[2]:08x} a11=0x{w[3]:08x} d15=0x{w[15]:08x}"
                    )
                    cur_pcxi = w[0]
        else:
            print(f"POST-RUN: PC=0x{pc_post:08x}")

        mb_size = TC4D9_MAILBOX_SIZES[profile.name]
        raw = bytes(
            dc.readMemory(ic.IConnectDebug.fMonitor, 0, TC4D9_MAILBOX_ADDR, mb_size, 1)
        )[:mb_size]
        passed, _mismatches = verify_tc4d9_mailbox(
            profile.name, raw, elf.symbols, text_bytes=text_bytes
        )

        if opts.reboot_flash:
            print("Resuming PFLASH firmware via resetAndRun()...")
            ec.resetAndRun()

        return 0 if passed else 1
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


def run_u2b24e_winidea(
    profile: SuiteProfile,
    elf: ElfImage,
    opts: RunOptions,
    *,
    ic: Any = None,
) -> int:
    """Execute an RH850/U2B24E HIL suite on live silicon via winIDEA."""
    if not opts.workspace:
        raise BackendUnavailableError("--workspace is required for --target u2b24e --backend winidea")

    if ic is None:
        ic = import_isystem()

    cm = ic.ConnectionMgr()
    try:
        cm.connectMRU(opts.workspace)
        dc = ic.CDebugFacade(cm)
        if opts.reset_halt:
            dc.resetAndStop()
        else:
            dc.stop()

        mb_addr = elf.symbols.get("HIL_MAILBOX", U2B24E_MAILBOX_ADDR)
        dc.writeMemory(ic.IConnectDebug.fRealTime, 0, mb_addr, 64, [0] * 64)

        for paddr, payload, memsz in elf.segments:
            dc.writeMemory(
                ic.IConnectDebug.fRealTime, 0, paddr, len(payload), list(payload)
            )
            if memsz > len(payload):
                pad = memsz - len(payload)
                dc.writeMemory(
                    ic.IConnectDebug.fRealTime, 0, paddr + len(payload), pad, [0] * pad
                )

        halt_addr = elf.symbols.get("_halt")
        if halt_addr is not None:
            dc.setBP(halt_addr)
        dc.writeRegister(ic.IConnectDebug.fRealTime, "PC", elf.e_entry)
        dc.runUntilFunction("_halt")
        if halt_addr is not None:
            dc.deleteBP(halt_addr)

        raw = bytes(dc.readMemory(ic.IConnectDebug.fRealTime, 0, mb_addr, 64))
        ok = decode_u2b24e_mailbox(profile.name, raw)

        if opts.reboot_flash:
            dc.resetAndRun()

        if not ok:
            raise HilRuntimeError("[hil-u2b24e] FAIL: mailbox verification failed")
        print("[hil-u2b24e] PASS")
        return 0
    finally:
        try:
            cm.disconnect(0)
        except Exception:
            pass
