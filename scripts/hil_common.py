#!/usr/bin/env python3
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
    return elf32_util.in_ram(addr, size, (pspr0_range, dspr0_range))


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

    def reboot_flash(self) -> None:
        """Resume PFLASH firmware on target."""
        if hasattr(self.ec, "resetAndRun"):
            self.ec.resetAndRun()
        else:
            self.ec.reset()
            self.ec.run()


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


def log_elf_segments(elf: Elf32Info, halt_addr: int | None = None) -> None:
    """Log ELF entry point, _halt symbol address, and validated RAM PT_LOAD segments."""
    if halt_addr is None:
        halt_addr = elf.symbols.get("_halt")
    halt_str = hex(halt_addr) if halt_addr is not None else None
    print(f"ELF entry=0x{elf.entry:08x} _halt={halt_str} segs={len(elf.segments)}")
    for paddr, blob, memsz in elf.segments:
        print(f"  PT_LOAD paddr=0x{paddr:08x} filesz={len(blob)} memsz={memsz} (RAM OK)")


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

    elf = parse_elf32(args.elf, check_ram=True, dspr0_range=dspr0_range, symbols=symbols)
    halt_addr = elf.symbols.get("_halt")
    if on_elf_parsed is not None:
        on_elf_parsed(elf)
    else:
        log_elf_segments(elf, halt_addr)

    try:
        with WinIdeaSession.from_args(args, verbose=session_verbose) as session:
            if before_halt is not None:
                before_halt(session, elf)
            do_reset = reset_halt if reset_halt is not None else bool(getattr(args, "reset_halt", False))
            session.halt_cpu0(reset=do_reset)
            if after_halt is not None:
                after_halt(session, elf)

            session.write_segments(elf.segments)
            session.zero_mailbox(mailbox_zero_size, addr=mailbox_addr)
            if after_upload is not None:
                after_upload(session, elf)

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
