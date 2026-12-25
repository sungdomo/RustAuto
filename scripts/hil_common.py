#!/usr/bin/env python3
"""Shared TC4D9XP winIDEA HIL harness utilities for RustAuto."""

from __future__ import annotations

import argparse
from collections.abc import Callable, Iterable
from dataclasses import dataclass
import os
from pathlib import Path
import socket
import struct
import subprocess
import time
from typing import Any

MAILBOX_ADDR = 0x70030000
CPU0_CSFR_BASE = 0xF8810000
DEFAULT_PSW = 0x00000B80

PSPR0_RANGE: tuple[int, int] = (0x70100000, 0x70110000)
# Standard ram-hil.x upper DSPR0 window (hil-tc4d9*.py non-std suites).
DSPR0_RANGE_UPPER: tuple[int, int] = (0x70030000, 0x70038000)
# Vendor benchmark / ABI / iLLD / MC/DC DSPR0 window.
DSPR0_RANGE_VENDOR: tuple[int, int] = (0x70020000, 0x70038000)
# Extended Rust std (ram-hil-std.x) DSPR0 window.
DSPR0_RANGE_STD: tuple[int, int] = (0x70010000, 0x70038000)
# Default alias matching baseline ram-hil.x profile.
DSPR0_RANGE: tuple[int, int] = DSPR0_RANGE_UPPER


class WinIdeaConnectionError(RuntimeError):
    """Raised when winIDEA or isystem.connect cannot be initialized or reached."""


@dataclass(frozen=True)
class Elf32Info:
    """Parsed ELF32 little-endian metadata, RAM segments, symbols, and sections."""

    entry: int
    segments: list[tuple[int, bytes, int]]
    symbols: dict[str, int]
    symbol_sizes: dict[str, int]
    section_sizes: dict[str, int]


def in_ram(
    addr: int,
    size: int,
    dspr0_range: tuple[int, int] = DSPR0_RANGE_UPPER,
    pspr0_range: tuple[int, int] = PSPR0_RANGE,
) -> bool:
    """Return True iff [addr, addr + size) lies strictly inside PSPR0 or DSPR0."""
    if size < 0:
        return False
    end = addr + size
    return any(addr >= lo and end <= hi for lo, hi in (pspr0_range, dspr0_range))


def parse_elf32(
    path: str | Path,
    *,
    check_ram: bool = True,
    dspr0_range: tuple[int, int] = DSPR0_RANGE_UPPER,
    pspr0_range: tuple[int, int] = PSPR0_RANGE,
    symbols: Iterable[str] | None = None,
    symbol_filter: Callable[[str], bool] | None = None,
    include_sections: bool = False,
) -> Elf32Info:
    """Parse an ELF32 little-endian file, enforcing RAM-only PT_LOAD bounds when enabled."""
    elf_path = Path(path)
    data = elf_path.read_bytes()
    if len(data) < 52 or data[:4] != b"\x7fELF":
        raise ValueError(f"{elf_path} is not an ELF file")
    if data[4] != 1 or data[5] != 1:
        raise ValueError(f"{elf_path} is not ELF32 little-endian")

    e_entry, e_phoff, e_shoff = struct.unpack_from("<III", data, 24)
    e_phentsize, e_phnum, e_shentsize, e_shnum, e_shstrndx = struct.unpack_from(
        "<HHHHH", data, 42
    )

    segs: list[tuple[int, bytes, int]] = []
    for i in range(e_phnum):
        off = e_phoff + i * e_phentsize
        p_type, p_offset, _p_vaddr, p_paddr, p_filesz, p_memsz, _p_flags, _p_align = (
            struct.unpack_from("<IIIIIIII", data, off)
        )
        if p_type == 1:  # PT_LOAD
            if check_ram and not in_ram(
                p_paddr, p_memsz, dspr0_range=dspr0_range, pspr0_range=pspr0_range
            ):
                raise RuntimeError(
                    f"Refusing non-RAM PT_LOAD segment in {elf_path}: "
                    f"paddr=0x{p_paddr:08x} memsz=0x{p_memsz:x} "
                    f"(allowed: PSPR0=0x{pspr0_range[0]:08x}..0x{pspr0_range[1]:08x}, "
                    f"DSPR0=0x{dspr0_range[0]:08x}..0x{dspr0_range[1]:08x})"
                )
            if p_filesz > 0:
                segs.append((p_paddr, data[p_offset : p_offset + p_filesz], p_memsz))

    wanted_syms = set(symbols) if symbols is not None else None
    shstrtab = b""
    if include_sections and e_shnum > 0 and e_shstrndx < e_shnum:
        sh_str_off, sh_str_sz = struct.unpack_from(
            "<II", data, e_shoff + e_shstrndx * e_shentsize + 16
        )
        shstrtab = data[sh_str_off : sh_str_off + sh_str_sz]

    sec_sizes: dict[str, int] = {}
    syms: dict[str, int] = {}
    sym_sizes: dict[str, int] = {}

    for i in range(e_shnum):
        off = e_shoff + i * e_shentsize
        (
            sh_name,
            sh_type,
            _sh_flags,
            _sh_addr,
            sh_offset,
            sh_size,
            sh_link,
            _sh_info,
            _sh_align,
            sh_es,
        ) = struct.unpack_from("<IIIIIIIIII", data, off)

        if include_sections and sh_name < len(shstrtab):
            end = shstrtab.find(b"\x00", sh_name)
            sname = shstrtab[sh_name:end].decode("utf-8", errors="ignore") if end != -1 else ""
            sec_sizes[sname] = sec_sizes.get(sname, 0) + sh_size

        if sh_type == 2 and sh_es == 16 and sh_link < e_shnum:  # SHT_SYMTAB
            str_off, str_sz = struct.unpack_from(
                "<II", data, e_shoff + sh_link * e_shentsize + 16
            )
            strtab = data[str_off : str_off + str_sz]
            for pos in range(sh_offset, sh_offset + sh_size, 16):
                st_name, st_value, st_size, _st_info, _st_other, _st_shndx = (
                    struct.unpack_from("<IIIBBH", data, pos)
                )
                if st_name < len(strtab):
                    end = strtab.find(b"\x00", st_name)
                    if end != -1:
                        name = strtab[st_name:end].decode("utf-8", errors="ignore")
                        if not name:
                            continue
                        if wanted_syms is not None and name not in wanted_syms:
                            continue
                        if symbol_filter is not None and not symbol_filter(name):
                            continue
                        syms[name] = st_value
                        sym_sizes[name] = st_size

    return Elf32Info(
        entry=e_entry,
        segments=segs,
        symbols=syms,
        symbol_sizes=sym_sizes,
        section_sizes=sec_sizes,
    )


def port_open(host: str, port: int, timeout: float = 0.3) -> bool:
    """Return True if a TCP connection can be established to host:port."""
    try:
        with socket.create_connection((host, port), timeout=timeout):
            return True
    except OSError:
        return False


def to_wine_path(path: str | Path) -> str:
    """Convert a POSIX path to a Wine Z:\\ Windows path."""
    return "Z:" + os.path.abspath(str(path)).replace("/", "\\")


def add_winidea_args(
    parser: argparse.ArgumentParser,
    *,
    default_timeout_ms: int | None = 5000,
    include_reset_halt: bool = False,
    reset_halt_default: bool = False,
    include_reboot_flash: bool = False,
) -> None:
    """Register standard winIDEA CLI flags and defaults on an ArgumentParser."""
    parser.add_argument(
        "--workspace", default=os.path.expanduser("~/Documents/RustAuto.xjrf")
    )
    parser.add_argument("--winidea", default="/snap/bin/winidea")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=5315)
    parser.add_argument("--launch", action=argparse.BooleanOptionalAction, default=True)
    if include_reset_halt:
        parser.add_argument(
            "--reset-halt", action="store_true", default=reset_halt_default
        )
    if include_reboot_flash:
        parser.add_argument("--reboot-flash", action="store_true")
    if default_timeout_ms is not None:
        parser.add_argument("--timeout-ms", type=int, default=default_timeout_ms)


class WinIdeaSession:
    """Context manager for launching/connecting to winIDEA and controlling TC4D9XP CPU0."""

    def __init__(
        self,
        *,
        workspace: str,
        winidea: str = "/snap/bin/winidea",
        host: str = "127.0.0.1",
        port: int = 5315,
        launch: bool = True,
        connect_retries: int = 60,
        retry_interval_s: float = 0.5,
        attach: bool = True,
        verbose: bool = False,
    ) -> None:
        self.workspace = workspace
        self.winidea = winidea
        self.host = host
        self.port = port
        self.launch = launch
        self.connect_retries = connect_retries
        self.retry_interval_s = retry_interval_s
        self.attach = attach
        self.verbose = verbose

        self.ic: Any = None
        self.proc: subprocess.Popen[bytes] | None = None
        self.cmgr: Any = None
        self.sess: Any = None
        self.ec: Any = None
        self.dc: Any = None

    @classmethod
    def from_args(cls, args: argparse.Namespace, **kwargs: Any) -> WinIdeaSession:
        """Construct a WinIdeaSession from parsed argparse arguments."""
        return cls(
            workspace=args.workspace,
            winidea=args.winidea,
            host=args.host,
            port=args.port,
            launch=args.launch,
            **kwargs,
        )

    def __enter__(self) -> WinIdeaSession:
        try:
            import isystem.connect as ic
        except ImportError as exc:
            raise WinIdeaConnectionError(
                f"isystem.connect not available ({exc}). Use build/venv-hil/bin/python."
            ) from exc

        self.ic = ic
        try:
            if not port_open(self.host, self.port):
                if not self.launch:
                    raise WinIdeaConnectionError(
                        f"winIDEA not listening on {self.host}:{self.port}"
                    )
                win_ws = to_wine_path(self.workspace)
                env = os.environ.copy()
                env.setdefault("DISPLAY", ":0")
                if self.verbose:
                    print(f"Launching {self.winidea} {win_ws} ...")
                self.proc = subprocess.Popen(
                    [self.winidea, win_ws],
                    cwd="/tmp",
                    env=env,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
                for _ in range(self.connect_retries):
                    if port_open(self.host, self.port):
                        break
                    time.sleep(self.retry_interval_s)
                else:
                    raise WinIdeaConnectionError(
                        f"timed out waiting for winIDEA TCP {self.port}"
                    )

            self.cmgr = ic.ConnectionMgr()
            self.cmgr.connect(self.host, self.port)
            self.sess = ic.CSessionCtrl(self.cmgr)
            self.ec = ic.CExecutionController(self.cmgr)
            self.dc = ic.CDataController(self.cmgr)
            if self.attach:
                self.sess.begin_attach()
            return self
        except Exception:
            self.close()
            raise

    def close(self) -> None:
        """Disconnect winIDEA with fClose when available and terminate any spawned process."""
        if self.cmgr is not None:
            cmgr = self.cmgr
            self.cmgr = None
            try:
                ic = self.ic
                flag = (
                    ic.IConnectDebug.fClose
                    if ic is not None and hasattr(ic.IConnectDebug, "fClose")
                    else 0
                )
                cmgr.disconnect(flag)
            except Exception:
                pass
        if self.proc is not None:
            proc = self.proc
            self.proc = None
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

    def __exit__(self, exc_type: Any, exc_val: Any, exc_tb: Any) -> None:
        self.close()

    def halt_cpu0(self, *, reset: bool = False, timeout_ms: int = 5000) -> bool:
        """Reset or stop CPU0 and wait until halted."""
        if reset:
            self.ec.reset()
        else:
            self.ec.stop()
        return bool(self.ec.waitUntilStopped(timeout_ms))

    def write_memory(self, addr: int, data: bytes) -> None:
        """Write raw bytes to target memory via OCDS monitor."""
        self.dc.writeMemory(
            self.ic.IConnectDebug.fMonitor,
            0,
            addr,
            len(data),
            1,
            self.ic.VectorBYTE(data),
        )

    def read_memory(self, addr: int, size: int) -> bytes:
        """Read raw bytes from target memory via OCDS monitor."""
        return bytes(
            self.dc.readMemory(self.ic.IConnectDebug.fMonitor, 0, addr, size, 1)
        )[:size]

    def write_segments(
        self,
        segments: Iterable[tuple[int, bytes, int]],
        *,
        zero_bss: bool = False,
    ) -> None:
        """Upload ELF PT_LOAD segments to RAM, optionally zeroing BSS tail (memsz > filesz)."""
        for paddr, blob, memsz in segments:
            self.write_memory(paddr, blob)
            if zero_bss and memsz > len(blob):
                self.write_memory(paddr + len(blob), bytes(memsz - len(blob)))

    def zero_mailbox(self, size: int = 64, addr: int = MAILBOX_ADDR) -> None:
        """Zero out the RAM mailbox region."""
        self.write_memory(addr, bytes(size))

    def write_register(self, name: str, value: int, bits: int = 32) -> None:
        """Write a CPU0 register via OCDS monitor."""
        self.dc.writeRegister(
            self.ic.IConnectDebug.fMonitor,
            name,
            self.ic.CValueType(bits, value),
        )

    def read_register(self, name: str) -> int:
        """Read a 32-bit CPU0 register via OCDS monitor."""
        return (
            self.dc.readRegister(self.ic.IConnectDebug.fMonitor, name).getLong()
            & 0xFFFFFFFF
        )

    def set_entry(self, entry: int, psw: int = DEFAULT_PSW) -> None:
        """Initialize CPU0 PSW and PC to the ELF entry point."""
        self.write_register("PSW", psw)
        self.write_register("PC", entry)

    def run_to_halt(
        self,
        halt_addr: int | None,
        timeout_ms: int = 5000,
        *,
        allow_fallback: bool = True,
        fallback_run: bool = True,
        fallback_wait_ms: int | None = None,
        fallback_sleep_s: float = 0.3,
        stop_timeout_ms: int = 2000,
        log_note: bool = True,
    ) -> bool:
        """Run CPU0 to halt_addr with optional run/sleep/stop fallback."""
        stopped = False
        if halt_addr is not None:
            if allow_fallback:
                try:
                    self.ec.runUntilAddress(0, halt_addr)
                    stopped = bool(self.ec.waitUntilStopped(timeout_ms))
                except Exception as exc:
                    if log_note:
                        print(
                            f"runUntilAddress note: {str(exc).splitlines()[0]}; falling back"
                        )
            else:
                self.ec.runUntilAddress(0, halt_addr)
                stopped = bool(self.ec.waitUntilStopped(timeout_ms))

        if not stopped and allow_fallback:
            if fallback_run:
                self.ec.run()
                wait_ms = (
                    fallback_wait_ms
                    if fallback_wait_ms is not None
                    else min(timeout_ms, 500)
                )
                stopped = bool(self.ec.waitUntilStopped(wait_ms))
                if not stopped:
                    if fallback_sleep_s > 0:
                        time.sleep(fallback_sleep_s)
                    self.ec.stop()
                    self.ec.waitUntilStopped(stop_timeout_ms)
            else:
                self.ec.stop()
                self.ec.waitUntilStopped(stop_timeout_ms)
        return stopped

    def reboot_flash(self) -> None:
        """Resume PFLASH firmware on target."""
        if hasattr(self.ec, "resetAndRun"):
            self.ec.resetAndRun()
        else:
            self.ec.reset()
            self.ec.run()
