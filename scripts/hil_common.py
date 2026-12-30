"""Shared TC4D9XP winIDEA HIL harness utilities for RustAuto."""

from __future__ import annotations

import argparse
from collections.abc import Callable, Iterable, Mapping, Sequence
from dataclasses import dataclass
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import time
from typing import Any
import zlib

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

import elf32_util  # noqa: E402

MAILBOX_ADDR = 0x70030000
CPU0_CSFR_BASE = 0xF8810000
DEFAULT_PSW = 0x00000B80

PSPR0_RANGE: tuple[int, int] = elf32_util.TC4D9_PSPR0_RANGE
# Standard ram-hil.x upper DSPR0 window (hil-tc4d9*.py non-std suites).
DSPR0_RANGE_UPPER: tuple[int, int] = elf32_util.TC4D9_DSPR0_UPPER_RANGE
# Vendor benchmark / ABI / iLLD / MC/DC DSPR0 window.
DSPR0_RANGE_VENDOR: tuple[int, int] = elf32_util.TC4D9_DSPR0_VENDOR_RANGE
# Extended Rust std (ram-hil-std.x) DSPR0 window.
DSPR0_RANGE_STD: tuple[int, int] = elf32_util.TC4D9_DSPR0_STD_RANGE

# TC4D9XP Program Flash (cached 0x8000_0000 and uncached 0xA000_0000) & DMU UCB BMHD windows.
TC4D9_PFLASH_RANGES: tuple[tuple[int, int], ...] = (
    (0x80000000, 0x81400000),
    (0xA0000000, 0xA1400000),
)
TC4D9_BMHD_UCB_RANGE: tuple[int, int] = (0xAE404800, 0xAE406000)
TC4D9_UCB_BMHD0_ORIG = 0xAE404800
TC4D9_UCB_BMHD0_COPY = 0xAE405000
BMHD_SIZE = 512
BMHD_MAGIC = 0xB359
CONFIRMATION_UNLOCKED = 0x43211234
CONFIRMATION_CONFIRMED = 0x57B5327F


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
    return elf32_util.in_ram(addr, size, (pspr0_range, dspr0_range))


def _in_ranges(addr: int, size: int, ranges: Sequence[tuple[int, int]]) -> bool:
    if size < 0:
        return False
    end = addr + size
    return any(lo <= addr and end <= hi for lo, hi in ranges)


def validate_tc4d9_flash_elf(
    elf: Elf32Info,
    *,
    allow_confirmed_ucb: bool = False,
) -> None:
    """Validate that an ELF is safe to program into TC4D9XP PFLASH/UCB."""
    if not elf.segments:
        raise RuntimeError("Refusing to flash ELF with no PT_LOAD segments")

    has_pflash = False
    for paddr, blob, _memsz in elf.segments:
        if not blob:
            continue
        if _in_ranges(paddr, len(blob), TC4D9_PFLASH_RANGES):
            has_pflash = True
            continue
        if _in_ranges(paddr, len(blob), (TC4D9_BMHD_UCB_RANGE,)):
            if paddr % BMHD_SIZE != 0:
                raise RuntimeError(
                    f"TC4xx BMHD segment at 0x{paddr:08x} is not {BMHD_SIZE}-byte aligned"
                )
            if len(blob) != BMHD_SIZE:
                raise RuntimeError(
                    f"TC4xx BMHD segment at 0x{paddr:08x} must be exactly {BMHD_SIZE}B "
                    f"(got {len(blob)}B)"
                )
            sal, _bmi, bmhdid, stad, crcbmhd, crcbmhd_n = struct.unpack_from("<IHHIII", blob, 0)
            if sal != paddr:
                raise RuntimeError(
                    f"Invalid TC4xx BMHD SAL at 0x{paddr:08x}: got 0x{sal:08x}, "
                    f"expected 0x{paddr:08x}"
                )
            if bmhdid != BMHD_MAGIC:
                raise RuntimeError(
                    f"Invalid AURIX BMHDID at 0x{paddr:08x}: got 0x{bmhdid:04x}, "
                    f"expected 0x{BMHD_MAGIC:04x}"
                )
            if not _in_ranges(stad, 1, TC4D9_PFLASH_RANGES):
                raise RuntimeError(
                    f"Invalid TC4xx BMHD STAD at 0x{paddr:08x}: 0x{stad:08x} is outside "
                    "TC4D9XP PFLASH"
                )
            if stad != elf.entry:
                alias_hint = (
                    " (cached 0x80000000 vs uncached 0xA0000000 PFLASH alias mismatch)"
                    if (stad ^ elf.entry) == 0x20000000
                    else ""
                )
                raise RuntimeError(
                    f"Invalid TC4xx BMHD STAD at 0x{paddr:08x}: 0x{stad:08x} does not match "
                    f"ELF entry 0x{elf.entry:08x}{alias_hint}"
                )
            expected_crc = zlib.crc32(blob[:12]) & 0xFFFFFFFF
            if crcbmhd != expected_crc or crcbmhd_n != ((~expected_crc) & 0xFFFFFFFF):
                raise RuntimeError(
                    f"Invalid AURIX BMHD CRC-32 at 0x{paddr:08x}: "
                    f"got 0x{crcbmhd:08x}/0x{crcbmhd_n:08x}, expected 0x{expected_crc:08x}"
                )
            (confirmation,) = struct.unpack_from("<I", blob, 0x1F0)
            if confirmation == CONFIRMATION_CONFIRMED and not allow_confirmed_ucb:
                raise RuntimeError(
                    f"Refusing to program CONFIRMATION_CONFIRMED (0x{CONFIRMATION_CONFIRMED:08x}) "
                    f"UCB at 0x{paddr:08x} without --allow-confirmed-ucb"
                )
            if confirmation not in (CONFIRMATION_UNLOCKED, CONFIRMATION_CONFIRMED):
                raise RuntimeError(
                    f"Invalid AURIX UCB confirmation code 0x{confirmation:08x} at 0x{paddr:08x}"
                )
            continue
        raise RuntimeError(
            f"PT_LOAD segment 0x{paddr:08x}..0x{paddr + len(blob):08x} is outside "
            "TC4D9XP PFLASH/BMHD UCB windows; refusing to flash"
        )

    if not has_pflash:
        raise RuntimeError(
            "ELF contains no PT_LOAD segments in TC4D9XP PFLASH; refusing to flash RAM-only image"
        )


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
    elf = elf32_util.parse_elf32(Path(path))
    ram_windows = (pspr0_range, dspr0_range) if check_ram else None
    segs = elf.load_segments(ram_windows)
    raw_syms = elf.symbols_with_size(symbols, predicate=symbol_filter)
    syms = {name: val for name, (val, _sz) in raw_syms.items()}
    sym_sizes = {name: sz for name, (_val, sz) in raw_syms.items()}
    sec_sizes = elf.section_sizes() if include_sections else {}
    return Elf32Info(
        entry=elf.e_entry,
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
    parser.add_argument(
        "--flash",
        action="store_true",
        default=False,
        help="Opt-in: program target PFLASH instead of RAM-only upload (default: RAM-only)",
    )
    parser.add_argument(
        "--allow-confirmed-ucb",
        action="store_true",
        default=False,
        help="Allow programming CONFIRMATION_CONFIRMED (0x57B5327F) UCBs when --flash is set",
    )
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
        validated = list(segments)
        for paddr, blob, memsz in validated:
            if memsz < 0 or len(blob) > memsz:
                raise ValueError(
                    f"Refusing PT_LOAD segment with payload exceeding memsz: "
                    f"paddr=0x{paddr:08x} filesz=0x{len(blob):x} memsz=0x{memsz:x}"
                )
        for paddr, blob, memsz in validated:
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

    def _execute_vendor_mailbox_elf(
        self,
        elf: Elf32Info,
        halt_addr: int | None,
        *,
        timeout_ms: int = 10000,
        mailbox_zero_size: int = 64,
        mailbox_read_size: int = 64,
        mailbox_addr: int = MAILBOX_ADDR,
        zero_bss: bool = False,
        strict_halt: bool = True,
        fallback_wait_ms: int | None = None,
        fallback_sleep_s: float = 0.3,
        log_note: bool = True,
        label: str | None = None,
    ) -> bytes:
        self.halt_cpu0(reset=True)
        self.write_segments(elf.segments, zero_bss=zero_bss)
        self.zero_mailbox(mailbox_zero_size, addr=mailbox_addr)
        self.set_entry(elf.entry)

        if strict_halt:
            assert halt_addr is not None
            stopped = self.run_to_halt(halt_addr, timeout_ms, allow_fallback=False)
            pc_post = self.read_register("PC")
            if not stopped or pc_post != halt_addr:
                if label:
                    raise RuntimeError(
                        f"{label}: failed to stop at _halt=0x{halt_addr:08x} "
                        f"(stopped={stopped}, PC=0x{pc_post:08x})"
                    )
                raise RuntimeError(
                    f"Failed to stop at _halt=0x{halt_addr:08x} "
                    f"(stopped={stopped}, PC=0x{pc_post:08x})"
                )
        else:
            self.run_to_halt(
                halt_addr,
                timeout_ms,
                allow_fallback=True,
                fallback_wait_ms=fallback_wait_ms,
                fallback_sleep_s=fallback_sleep_s,
                log_note=log_note,
            )

        return self.read_memory(mailbox_addr, mailbox_read_size)

    def run_vendor_mailbox_elf(
        self,
        elf_path: str | Path,
        *,
        timeout_ms: int = 10000,
        mailbox_zero_size: int = 64,
        mailbox_read_size: int = 64,
        mailbox_addr: int = MAILBOX_ADDR,
        dspr0_range: tuple[int, int] = DSPR0_RANGE_VENDOR,
        zero_bss: bool = False,
        strict_halt: bool = True,
        halt_addr_fallback: Callable[[Path], int | None] | None = None,
        fallback_wait_ms: int | None = None,
        fallback_sleep_s: float = 0.3,
        log_note: bool = True,
        label: str | None = None,
    ) -> bytes:
        """Parse and execute a RAM-only TC4D9XP vendor ELF on this session and return mailbox bytes."""
        elf, halt_addr = _load_vendor_mailbox_elf(
            elf_path,
            dspr0_range=dspr0_range,
            strict_halt=strict_halt,
            halt_addr_fallback=halt_addr_fallback,
            label=label,
        )
        return self._execute_vendor_mailbox_elf(
            elf,
            halt_addr,
            timeout_ms=timeout_ms,
            mailbox_zero_size=mailbox_zero_size,
            mailbox_read_size=mailbox_read_size,
            mailbox_addr=mailbox_addr,
            zero_bss=zero_bss,
            strict_halt=strict_halt,
            fallback_wait_ms=fallback_wait_ms,
            fallback_sleep_s=fallback_sleep_s,
            log_note=log_note,
            label=label,
        )

    def reboot_flash(self) -> None:
        """Resume PFLASH firmware on target."""
        if hasattr(self.ec, "resetAndRun"):
            self.ec.resetAndRun()
        else:
            self.ec.reset()
            self.ec.run()

    def program_flash(self, elf_path: str | Path) -> None:
        """Opt-in: program an ELF image into target PFLASH via winIDEA loader."""
        win_elf = to_wine_path(elf_path)
        if hasattr(self.ic, "CLoaderController"):
            loader = self.ic.CLoaderController(self.cmgr)
            if hasattr(loader, "downloadFile"):
                loader.downloadFile(win_elf)
                return
            loader.download()
            return
        dbg = self.ic.CDebugFacade(self.cmgr)
        dbg.download()


@dataclass(frozen=True)
class CsaFrame:
    """Decoded TriCore Context Save Area (CSA) frame."""

    addr: int
    is_upper: bool
    words: tuple[int, ...]

    @property
    def kind(self) -> str:
        return "upper" if self.is_upper else "lower"

    @property
    def next_pcxi(self) -> int:
        return self.words[0]

    @property
    def return_addr(self) -> int:
        return self.words[3] if self.is_upper else self.words[1]


def decode_csa_addr(pcxi: int) -> int:
    """Decode a TriCore PCXI register value into a 32-bit CSA memory address."""
    return (((pcxi >> 16) & 0xF) << 28) | ((pcxi & 0xFFFF) << 6)


def walk_csa_chain(session: WinIdeaSession, pcxi: int, max_depth: int = 12) -> list[CsaFrame]:
    """Walk a TriCore PCXI CSA linked list and return decoded 16-word frames."""
    frames: list[CsaFrame] = []
    cur = pcxi
    for _ in range(max_depth):
        if (cur & 0xFFFFF) == 0:
            break
        addr = decode_csa_addr(cur)
        words = struct.unpack("<16I", session.read_memory(addr, 64))
        frames.append(CsaFrame(addr=addr, is_upper=bool((cur >> 20) & 1), words=words))
        cur = words[0]
    return frames


def parse_tc4d9_args(
    description: str,
    default_elf: str,
    *,
    default_timeout_ms: int | None = 5000,
    include_reset_halt: bool = True,
    reset_halt_default: bool = False,
    include_reboot_flash: bool = False,
    argv: Sequence[str] | None = None,
) -> argparse.Namespace:
    """Parse standard CLI arguments for a TC4D9XP HIL runner script."""
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("--elf", default=default_elf)
    add_winidea_args(
        parser,
        default_timeout_ms=default_timeout_ms,
        include_reset_halt=include_reset_halt,
        reset_halt_default=reset_halt_default,
        include_reboot_flash=include_reboot_flash,
    )
    return parser.parse_args(argv)


def log_elf_segments(
    elf: Elf32Info,
    halt_addr: int | None = None,
    *,
    flash: bool = False,
) -> None:
    """Log ELF entry point, _halt symbol address, and validated PT_LOAD segments."""
    if halt_addr is None:
        halt_addr = elf.symbols.get("_halt")
    halt_str = hex(halt_addr) if halt_addr is not None else None
    tag = "FLASH OK" if flash else "RAM OK"
    print(f"ELF entry=0x{elf.entry:08x} _halt={halt_str} segs={len(elf.segments)}")
    for paddr, blob, memsz in elf.segments:
        print(f"  PT_LOAD paddr=0x{paddr:08x} filesz={len(blob)} memsz={memsz} ({tag})")


def read_mailbox_u32(
    session: WinIdeaSession, fields: Iterable[str], addr: int = MAILBOX_ADDR
) -> dict[str, int]:
    """Read consecutive little-endian uint32 fields from the RAM mailbox."""
    names = tuple(fields)
    if not names:
        return {}
    raw = session.read_memory(addr, len(names) * 4)
    return dict(zip(names, struct.unpack(f"<{len(names)}I", raw)))


def verify_mailbox(
    fields: Iterable[str],
    got: Mapping[str, int],
    expected: Mapping[str, int | None],
    *,
    name_width: int = 16,
) -> list[str]:
    """Print PASS/FAIL/INFO status for each mailbox field and return mismatched names."""
    mismatches: list[str] = []
    for name in fields:
        val = got[name]
        if name in expected:
            exp_val = expected[name]
            ok = val == exp_val
            tag = "PASS" if ok else "FAIL"
            exp_fmt = f"0x{exp_val:08x}" if isinstance(exp_val, int) else str(exp_val)
            print(f"  {tag} {name:{name_width}s} = 0x{val:08x} (expected {exp_fmt})")
            if not ok:
                mismatches.append(name)
        else:
            print(f"  INFO {name:{name_width}s} = 0x{val:08x} ({val})")
    return mismatches


def run_tc4d9_mailbox_test(
    args: argparse.Namespace,
    *,
    expected: Mapping[str, int | None]
    | Callable[[Elf32Info, dict[str, int]], Mapping[str, int | None]],
    suite_label: str,
    fields: Sequence[str] | None = None,
    dspr0_range: tuple[int, int] = DSPR0_RANGE_UPPER,
    symbols: Iterable[str] = ("_start", "_halt"),
    mailbox_zero_size: int = 64,
    mailbox_addr: int = MAILBOX_ADDR,
    name_width: int = 16,
    reset_halt: bool | None = None,
    session_verbose: bool = False,
    fallback_run: bool = True,
    fallback_wait_cap_ms: int | None = 500,
    fallback_sleep_s: float = 0.3,
    reboot_flash_message: str | None = None,
    fail_to_stderr: bool = False,
    fail_message: Callable[[list[str]], str] | None = None,
    pass_message: Callable[[Elf32Info, dict[str, int], Mapping[str, int | None]], str] | None = None,
    on_elf_parsed: Callable[[Elf32Info], None] | None = None,
    before_halt: Callable[[WinIdeaSession, Elf32Info], None] | None = None,
    after_halt: Callable[[WinIdeaSession, Elf32Info], None] | None = None,
    after_upload: Callable[[WinIdeaSession, Elf32Info], None] | None = None,
    on_post_run: Callable[[WinIdeaSession, Elf32Info, int | None], None] | None = None,
    after_verify: Callable[[WinIdeaSession, Elf32Info, dict[str, int], list[str]], None] | None = None,
) -> int:
    """Run a RAM-only TC4D9XP mailbox HIL suite and return process exit code (0/1/2)."""
    if fields is None:
        if callable(expected):
            raise ValueError("fields must be provided when expected is callable")
        fields = tuple(expected.keys())

    flash_mode = bool(getattr(args, "flash", False))
    allow_confirmed_ucb = bool(getattr(args, "allow_confirmed_ucb", False))
    elf = parse_elf32(
        args.elf,
        check_ram=not flash_mode,
        dspr0_range=dspr0_range,
        symbols=symbols,
    )
    if flash_mode:
        validate_tc4d9_flash_elf(elf, allow_confirmed_ucb=allow_confirmed_ucb)
    halt_addr = elf.symbols.get("_halt")
    if on_elf_parsed is not None:
        on_elf_parsed(elf)
    else:
        log_elf_segments(elf, halt_addr, flash=flash_mode)

    try:
        with WinIdeaSession.from_args(args, verbose=session_verbose) as session:
            if before_halt is not None:
                before_halt(session, elf)
            do_reset = reset_halt if reset_halt is not None else bool(getattr(args, "reset_halt", False))
            session.halt_cpu0(reset=do_reset)
            if after_halt is not None:
                after_halt(session, elf)

            if flash_mode:
                session.program_flash(args.elf)
                session.halt_cpu0(reset=True)
            else:
                session.write_segments(elf.segments)
            session.zero_mailbox(mailbox_zero_size, addr=mailbox_addr)
            if after_upload is not None:
                after_upload(session, elf)

            if not flash_mode:
                session.set_entry(elf.entry)
            run_kwargs: dict[str, Any] = {"fallback_run": fallback_run}
            if fallback_run:
                if fallback_wait_cap_ms is not None:
                    run_kwargs["fallback_wait_ms"] = min(args.timeout_ms, fallback_wait_cap_ms)
                run_kwargs["fallback_sleep_s"] = fallback_sleep_s
            session.run_to_halt(halt_addr, args.timeout_ms, **run_kwargs)

            if on_post_run is not None:
                on_post_run(session, elf, halt_addr)
            else:
                print(f"POST-RUN: PC=0x{session.read_register('PC'):08x}")

            got = read_mailbox_u32(session, fields, addr=mailbox_addr)
            exp = expected(elf, got) if callable(expected) else expected
            mismatches = verify_mailbox(fields, got, exp, name_width=name_width)
            if after_verify is not None:
                after_verify(session, elf, got, mismatches)

            if getattr(args, "reboot_flash", False):
                if reboot_flash_message:
                    print(reboot_flash_message)
                session.reboot_flash()

            if mismatches:
                msg = fail_message(mismatches) if fail_message else f"{suite_label} FAILED: mismatched fields: {mismatches}"
                print(msg, file=sys.stderr if fail_to_stderr else sys.stdout)
                return 1
            msg = (
                pass_message(elf, got, exp)
                if pass_message
                else f"{suite_label} PASSED: {len(exp)}/{len(exp)} assertions verified on live TC4D9XP silicon!"
            )
            print(msg)
            return 0
    except WinIdeaConnectionError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2


def _load_vendor_mailbox_elf(
    elf_path: str | Path,
    *,
    dspr0_range: tuple[int, int] = DSPR0_RANGE_VENDOR,
    strict_halt: bool = True,
    halt_addr_fallback: Callable[[Path], int | None] | None = None,
    label: str | None = None,
) -> tuple[Elf32Info, int | None]:
    elf = parse_elf32(
        elf_path,
        check_ram=True,
        dspr0_range=dspr0_range,
        symbols=("_halt",),
    )
    halt_addr = elf.symbols.get("_halt")
    if halt_addr is None and halt_addr_fallback is not None:
        halt_addr = halt_addr_fallback(Path(elf_path))
    if strict_halt and halt_addr is None:
        prefix = f"{label}: " if label else ""
        raise RuntimeError(f"{prefix}missing _halt symbol in {elf_path}")
    return elf, halt_addr


def run_tc4d9_vendor_mailbox(
    elf_path: str | Path,
    *,
    workspace: str,
    winidea: str = "/snap/bin/winidea",
    host: str = "127.0.0.1",
    port: int = 5315,
    launch: bool = True,
    reboot_flash: bool = False,
    timeout_ms: int = 10000,
    mailbox_zero_size: int = 64,
    mailbox_read_size: int = 64,
    mailbox_addr: int = MAILBOX_ADDR,
    dspr0_range: tuple[int, int] = DSPR0_RANGE_VENDOR,
    zero_bss: bool = False,
    strict_halt: bool = True,
    halt_addr_fallback: Callable[[Path], int | None] | None = None,
    fallback_wait_ms: int | None = None,
    fallback_sleep_s: float = 0.3,
    log_note: bool = True,
    label: str | None = None,
) -> bytes:
    """Run a single RAM-only TC4D9XP vendor ELF in a winIDEA session and return mailbox bytes."""
    elf, halt_addr = _load_vendor_mailbox_elf(
        elf_path,
        dspr0_range=dspr0_range,
        strict_halt=strict_halt,
        halt_addr_fallback=halt_addr_fallback,
        label=label,
    )
    with WinIdeaSession(
        workspace=workspace,
        winidea=winidea,
        host=host,
        port=port,
        launch=launch,
    ) as session:
        raw = session._execute_vendor_mailbox_elf(
            elf,
            halt_addr,
            timeout_ms=timeout_ms,
            mailbox_zero_size=mailbox_zero_size,
            mailbox_read_size=mailbox_read_size,
            mailbox_addr=mailbox_addr,
            zero_bss=zero_bss,
            strict_halt=strict_halt,
            fallback_wait_ms=fallback_wait_ms,
            fallback_sleep_s=fallback_sleep_s,
            log_note=log_note,
            label=label,
        )
        if reboot_flash:
            session.reboot_flash()
        return raw
