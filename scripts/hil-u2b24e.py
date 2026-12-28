#!/usr/bin/env python3
"""RAM-only HIL runner for RustAuto RH850/U2B24E (G4MH) via dry-run, winIDEA, or GDB."""

import argparse
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile

_SCRIPTS_DIR = os.path.dirname(os.path.abspath(__file__))
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

import elf32_util  # noqa: E402

MAILBOX_ADDR = 0xFDE00000
MAILBOX_SIZE = 64
DEFAULT_GDB_TIMEOUT_S = 30
LOCAL_RAM_RANGE = elf32_util.U2B24E_LOCAL_RAM_RANGE
CLUSTER_RAM_RANGE = elf32_util.U2B24E_CLUSTER_RAM_RANGE
REQUIRED_SYMBOLS = ("_start", "_halt", "rust_main", "HIL_MAILBOX")


def _allowed_u2b24e_ram_text() -> str:
    windows = elf32_util.resolve_ram_ranges("u2b24e")
    return ", ".join(f"0x{lo:08x}..0x{hi:08x}" for lo, hi in windows)


def validate_ram_addr(label: str, addr: int, size: int = 1) -> int:
    """Validate that [addr, addr + size) lies wholly within an allowed U2B24E RAM window."""
    if isinstance(addr, bool) or not isinstance(addr, int) or addr < 0:
        raise ValueError(
            f"Invalid U2B24E RAM address for {label}: {addr!r} "
            f"(expected non-negative integer within {_allowed_u2b24e_ram_text()})"
        )
    if isinstance(size, bool) or not isinstance(size, int) or size < 1:
        raise ValueError(
            f"Invalid U2B24E RAM span size for {label}: {size!r} (expected positive integer)"
        )
    if not elf32_util.in_ram(addr, size, "u2b24e"):
        allowed = _allowed_u2b24e_ram_text()
        if size == 1:
            raise ValueError(
                f"Refusing non-RAM {label} address 0x{addr:08x} "
                f"(allowed U2B24E RAM: {allowed})"
            )
        raise ValueError(
            f"Refusing non-RAM {label} range 0x{addr:08x}..0x{addr + size:08x} "
            f"({size} bytes; allowed U2B24E RAM: {allowed})"
        )
    return addr


def validate_u2b24e_ram_addresses(
    e_entry: int,
    syms,
    *,
    require_all_symbols: bool = True,
) -> tuple[int, int]:
    """Validate e_entry, required code symbols, and the full HIL_MAILBOX span against U2B24E RAM."""
    validate_ram_addr("e_entry", e_entry, 1)

    if require_all_symbols:
        for req in REQUIRED_SYMBOLS:
            if req not in syms:
                raise ValueError(f"Missing required symbol in ELF: {req}")
        validate_ram_addr("_start", syms["_start"], 1)
        validate_ram_addr("rust_main", syms["rust_main"], 1)
        halt_addr = validate_ram_addr("_halt", syms["_halt"], 1)
        mb_addr = validate_ram_addr("HIL_MAILBOX", syms["HIL_MAILBOX"], MAILBOX_SIZE)
        return mb_addr, halt_addr

    if "_halt" not in syms:
        raise ValueError("Missing required symbol in ELF: _halt")
    if "_start" in syms:
        validate_ram_addr("_start", syms["_start"], 1)
    if "rust_main" in syms:
        validate_ram_addr("rust_main", syms["rust_main"], 1)
    halt_addr = validate_ram_addr("_halt", syms["_halt"], 1)
    mb_addr = validate_ram_addr(
        "HIL_MAILBOX",
        syms.get("HIL_MAILBOX", MAILBOX_ADDR),
        MAILBOX_SIZE,
    )
    return mb_addr, halt_addr

CFLASH_RANGE = (0x00000000, 0x01800000)
OPBT_AREA_RANGE = (0xFF320080, 0xFF3200A0)
OPBT0_OCD_ENABLE_BIT = 1 << 31


def parse_elf(path: str):
    elf = elf32_util.parse_elf32(path, expected_machine=elf32_util.EM_V800)
    return elf.e_entry, elf.e_flags, elf.load_segments("u2b24e"), elf.symbols()


def _in_range(addr: int, size: int, bounds: tuple[int, int]) -> bool:
    return size >= 0 and bounds[0] <= addr and (addr + size) <= bounds[1]


def parse_flash_elf(path: str):
    """Parse and validate an RH850/U2B24E ELF for opt-in Code Flash programming."""
    elf = elf32_util.parse_elf32(path, expected_machine=elf32_util.EM_V800)
    segs = elf.load_segments(None)
    if not segs:
        raise RuntimeError("Refusing to flash RH850 ELF with no PT_LOAD segments")

    has_cflash = False
    for paddr, payload, _memsz in segs:
        if not payload:
            continue
        if _in_range(paddr, len(payload), CFLASH_RANGE):
            has_cflash = True
            continue
        if _in_range(paddr, len(payload), OPBT_AREA_RANGE):
            if len(payload) != 32:
                raise RuntimeError(
                    f"RH850 OPBT segment at 0x{paddr:08x} must be 32 bytes, got {len(payload)}"
                )
            words = struct.unpack("<8I", payload)
            if all(w == 0 for w in words):
                raise RuntimeError(
                    f"RH850 OPBT segment at 0x{paddr:08x} is all-zero; refusing to flash"
                )
            if (words[0] & OPBT0_OCD_ENABLE_BIT) == 0:
                raise RuntimeError(
                    f"RH850 OPBT0 (0x{words[0]:08x}) clears OCD enable bit; "
                    "refusing to lock out JTAG/OCD"
                )
            continue
        raise RuntimeError(
            f"PT_LOAD segment 0x{paddr:08x}..0x{paddr + len(payload):08x} is outside "
            "RH850 CFLASH/OPBT windows; refusing to flash"
        )

    if not has_cflash:
        raise RuntimeError(
            "ELF contains no PT_LOAD segments in RH850 CFLASH; refusing to flash RAM-only image"
        )
    return elf.e_entry, elf.e_flags, segs, elf.symbols()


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


def run_winidea(workspace: str, mode: str, e_entry: int, segs, syms):
    mb_addr, halt_addr = validate_u2b24e_ram_addresses(
        e_entry, syms, require_all_symbols=False
    )
    for paddr, payload, memsz in segs:
        validate_ram_addr("PT_LOAD segment", paddr, max(len(payload), memsz, 1))

    import isystem.connect as ic  # type: ignore

    cm = ic.ConnectionMgr()
    cm.connectMRU(workspace)
    dc = ic.CDebugFacade(cm)
    dc.resetAndStop()

    dc.writeMemory(ic.IConnectDebug.fRealTime, 0, mb_addr, MAILBOX_SIZE, [0] * MAILBOX_SIZE)

    for paddr, payload, memsz in segs:
        dc.writeMemory(ic.IConnectDebug.fRealTime, 0, paddr, len(payload), list(payload))
        if memsz > len(payload):
            pad = memsz - len(payload)
            dc.writeMemory(ic.IConnectDebug.fRealTime, 0, paddr + len(payload), pad, [0] * pad)

    dc.setBP(halt_addr)
    dc.writeRegister(ic.IConnectDebug.fRealTime, "PC", e_entry)
    dc.runUntilFunction("_halt")
    dc.deleteBP(halt_addr)

    raw = bytes(dc.readMemory(ic.IConnectDebug.fRealTime, 0, mb_addr, MAILBOX_SIZE))
    return decode_mailbox(mode, raw)


def run_winidea_flash(workspace: str, elf_path: str, mode: str, syms) -> bool:
    """Opt-in: program RH850 Code Flash via winIDEA and verify mailbox if _halt exists."""
    import isystem.connect as ic  # type: ignore

    cm = ic.ConnectionMgr()
    cm.connectMRU(workspace)
    dc = ic.CDebugFacade(cm)
    dc.resetAndStop()
    if hasattr(ic, "CLoaderController"):
        loader = ic.CLoaderController(cm)
        if hasattr(loader, "downloadFile"):
            loader.downloadFile("Z:" + os.path.abspath(elf_path).replace("/", "\\"))
        else:
            loader.download()
    else:
        dc.download()
    dc.resetAndStop()

    halt_addr = syms.get("_halt")
    if halt_addr is None:
        dc.run()
        return True

    mb_addr = syms.get("HIL_MAILBOX", MAILBOX_ADDR)
    dc.writeMemory(ic.IConnectDebug.fRealTime, 0, mb_addr, 64, [0] * 64)
    dc.setBP(halt_addr)
    dc.runUntilFunction("_halt")
    dc.deleteBP(halt_addr)
    raw = bytes(dc.readMemory(ic.IConnectDebug.fRealTime, 0, mb_addr, 64))
    return decode_mailbox(mode, raw)


def resolve_gdb_bin(cli_gdb_bin: str = "") -> str:
    explicit = cli_gdb_bin.strip() or os.environ.get("RH850_GDB", "").strip()
    if explicit:
        if os.path.isfile(explicit) and os.access(explicit, os.X_OK):
            return explicit
        found = shutil.which(explicit)
        if found:
            return found
        raise SystemExit(
            f"Configured GDB binary '{explicit}' not found or not executable "
            "(check --gdb-bin or RH850_GDB)."
        )

    for candidate in ("gdb-multiarch", "rh850-elf-gdb", "v850-elf-gdb", "gdb"):
        found = shutil.which(candidate)
        if found:
            return found

    raise SystemExit(
        "No compatible GDB binary found on PATH (tried gdb-multiarch, rh850-elf-gdb, "
        "v850-elf-gdb, gdb). Install gdb-multiarch or pass --gdb-bin / RH850_GDB."
    )


_IPV6_HOST_RE = re.compile(r"^[0-9A-Fa-f:.]+(?:%[A-Za-z0-9._-]+)?$")
_HOST_RE = re.compile(r"^[A-Za-z0-9._][A-Za-z0-9._-]*$")
_SERIAL_POSIX_RE = re.compile(r"^/[A-Za-z0-9._/-]+$")
_SERIAL_COM_RE = re.compile(r"^COM[0-9]+$", re.IGNORECASE)


def _parse_gdb_port(port_str: str) -> int:
    if not port_str.isascii() or not port_str.isdigit():
        raise ValueError(
            f"invalid port '{port_str}' in GDB target (expected 1..=65535)"
        )
    port = int(port_str)
    if port < 1 or port > 65535:
        raise ValueError(
            f"invalid port '{port_str}' in GDB target (expected 1..=65535)"
        )
    return port


def validate_gdb_target(target: str) -> None:
    if not target:
        raise ValueError("GDB target must not be empty")
    if target.startswith("|"):
        raise ValueError("GDB pipe targets starting with '|' are not allowed")
    if any((not ch.isascii()) or ord(ch) < 0x20 or ord(ch) == 0x7F or ch.isspace() for ch in target):
        raise ValueError(
            "GDB target must not contain whitespace, newlines, or control characters"
        )

    if target.startswith("["):
        if "]:" not in target[1:]:
            raise ValueError(
                f"invalid IPv6 GDB target '{target}' (expected [ipv6]:<port>)"
            )
        addr, port_str = target[1:].split("]:", 1)
        if ":" not in addr or not _IPV6_HOST_RE.fullmatch(addr):
            raise ValueError(
                f"invalid IPv6 address in GDB target '{target}' (expected [ipv6]:<port>)"
            )
        _parse_gdb_port(port_str)
        return

    if _SERIAL_POSIX_RE.fullmatch(target) or _SERIAL_COM_RE.fullmatch(target):
        return

    if ":" in target:
        host, port_str = target.split(":", 1)
        if ":" in port_str:
            raise ValueError(
                f"invalid GDB target '{target}' (use [ipv6]:<port> for IPv6 addresses)"
            )
        if host and not _HOST_RE.fullmatch(host):
            raise ValueError(
                f"invalid host '{host}' in GDB target '{target}' "
                "(expected <host>:<port>, [ipv6]:<port>, or serial device path)"
            )
        _parse_gdb_port(port_str)
        return

    raise ValueError(
        f"invalid GDB target '{target}' "
        "(expected <host>:<port>, [ipv6]:<port>, or serial device path)"
    )


def build_gdb_batch_script(
    target: str,
    e_entry: int,
    mb_addr: int,
    halt_addr: int,
    zero_bin_path: str,
    seg_files: list[tuple[int, str]],
    out_bin_path: str,
) -> str:
    validate_gdb_target(target)
    validate_ram_addr("e_entry", e_entry, 1)
    validate_ram_addr("HIL_MAILBOX", mb_addr, MAILBOX_SIZE)
    validate_ram_addr("_halt", halt_addr, 1)
    for paddr, _seg_path in seg_files:
        validate_ram_addr("PT_LOAD segment", paddr, 1)
    lines = [
        "set pagination off",
        "set confirm off",
        f"target remote {target}",
        f"restore {zero_bin_path} binary 0x{mb_addr:08x}",
    ]
    for paddr, seg_path in seg_files:
        lines.append(f"restore {seg_path} binary 0x{paddr:08x}")
    lines.extend(
        [
            f"set $pc = 0x{e_entry:08x}",
            f"break *0x{halt_addr:08x}",
            "continue",
            f"dump binary memory {out_bin_path} 0x{mb_addr:08x} 0x{mb_addr + MAILBOX_SIZE:08x}",
            "detach",
            "quit",
        ]
    )
    return "\n".join(lines) + "\n"


def build_gdb_flash_batch_script(
    target: str,
    mb_addr: int,
    halt_addr: int | None,
    out_bin_path: str | None = None,
) -> str:
    """Build an opt-in GDB batch script that programs Flash via load + compare-sections."""
    validate_gdb_target(target)
    lines = [
        "set pagination off",
        "set confirm off",
        f"target remote {target}",
        "monitor reset halt",
        "load",
        "compare-sections",
    ]
    if halt_addr is not None and out_bin_path is not None:
        lines.extend(
            [
                "monitor reset halt",
                f"set {{char[{MAILBOX_SIZE}]}}0x{mb_addr:08x} = {{0}}",
                f"break *0x{halt_addr:08x}",
                "continue",
                f"dump binary memory {out_bin_path} 0x{mb_addr:08x} 0x{mb_addr + MAILBOX_SIZE:08x}",
            ]
        )
    else:
        lines.append("monitor reset")
    lines.extend(["detach", "quit"])
    return "\n".join(lines) + "\n"


def run_gdb(
    elf_path: str,
    target: str,
    mode: str,
    e_entry: int,
    segs,
    syms,
    *,
    gdb_bin: str = "",
    timeout_s: int = DEFAULT_GDB_TIMEOUT_S,
) -> bool:
    try:
        validate_gdb_target(target)
    except ValueError as exc:
        raise SystemExit(f"[hil-u2b24e] Invalid --gdb-target: {exc}") from exc
    mb_addr, halt_addr = validate_u2b24e_ram_addresses(
        e_entry, syms, require_all_symbols=False
    )
    for paddr, payload, memsz in segs:
        validate_ram_addr("PT_LOAD segment", paddr, max(len(payload), memsz, 1))
    gdb = resolve_gdb_bin(gdb_bin)

    with tempfile.TemporaryDirectory(prefix="rustauto-hil-gdb-") as tmpdir:
        zero_bin = os.path.join(tmpdir, "mailbox_zero.bin")
        out_bin = os.path.join(tmpdir, "mailbox_out.bin")
        script_path = os.path.join(tmpdir, "hil.gdb")

        with open(zero_bin, "wb") as f:
            f.write(b"\x00" * MAILBOX_SIZE)

        seg_files: list[tuple[int, str]] = []
        for idx, (paddr, payload, memsz) in enumerate(segs):
            seg_path = os.path.join(tmpdir, f"seg_{idx}.bin")
            data = payload
            if memsz > len(payload):
                data = payload + (b"\x00" * (memsz - len(payload)))
            with open(seg_path, "wb") as f:
                f.write(data)
            seg_files.append((paddr, seg_path))

        script = build_gdb_batch_script(
            target=target,
            e_entry=e_entry,
            mb_addr=mb_addr,
            halt_addr=halt_addr,
            zero_bin_path=zero_bin,
            seg_files=seg_files,
            out_bin_path=out_bin,
        )
        with open(script_path, "w", encoding="utf-8") as f:
            f.write(script)

        cmd = [gdb, "-nx", "-batch", "-x", script_path]
        try:
            proc = subprocess.run(
                cmd,
                text=True,
                capture_output=True,
                timeout=timeout_s,
                check=False,
            )
        except subprocess.TimeoutExpired as exc:
            raise SystemExit(
                f"[hil-u2b24e] GDB timed out after {timeout_s}s connecting to {target} "
                f"for {elf_path}"
            ) from exc

        if proc.returncode != 0:
            raise SystemExit(
                f"[hil-u2b24e] GDB ({gdb}) failed with exit code {proc.returncode} "
                f"for {elf_path} on {target}:\n"
                f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
            )

        if not os.path.isfile(out_bin):
            raise SystemExit(
                f"[hil-u2b24e] GDB did not produce mailbox dump {out_bin} "
                f"(STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr})"
            )

        with open(out_bin, "rb") as f:
            raw = f.read()
        if len(raw) < MAILBOX_SIZE:
            raise SystemExit(
                f"[hil-u2b24e] Expected {MAILBOX_SIZE}B mailbox dump, got {len(raw)}B"
            )

    return decode_mailbox(mode, raw[:MAILBOX_SIZE])


def run_gdb_flash(
    elf_path: str,
    target: str,
    mode: str,
    syms,
    *,
    gdb_bin: str = "",
    timeout_s: int = DEFAULT_GDB_TIMEOUT_S,
) -> bool:
    """Opt-in: program RH850 Code Flash via GDB load + compare-sections."""
    try:
        validate_gdb_target(target)
    except ValueError as exc:
        raise SystemExit(f"[hil-u2b24e] Invalid --gdb-target: {exc}") from exc
    gdb = resolve_gdb_bin(gdb_bin)
    mb_addr = syms.get("HIL_MAILBOX", MAILBOX_ADDR)
    halt_addr = syms.get("_halt")

    with tempfile.TemporaryDirectory(prefix="rustauto-hil-gdb-flash-") as tmpdir:
        out_bin = os.path.join(tmpdir, "mailbox_out.bin") if halt_addr is not None else None
        script_path = os.path.join(tmpdir, "hil_flash.gdb")
        script = build_gdb_flash_batch_script(
            target=target,
            mb_addr=mb_addr,
            halt_addr=halt_addr,
            out_bin_path=out_bin,
        )
        with open(script_path, "w", encoding="utf-8") as f:
            f.write(script)

        cmd = [gdb, "-nx", "-batch", "-x", script_path, elf_path]
        try:
            proc = subprocess.run(
                cmd,
                text=True,
                capture_output=True,
                timeout=timeout_s,
                check=False,
            )
        except subprocess.TimeoutExpired as exc:
            raise SystemExit(
                f"[hil-u2b24e] GDB flash timed out after {timeout_s}s connecting to {target} "
                f"for {elf_path}"
            ) from exc

        if proc.returncode != 0:
            raise SystemExit(
                f"[hil-u2b24e] GDB flash ({gdb}) failed with exit code {proc.returncode} "
                f"for {elf_path} on {target}:\n"
                f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
            )

        if out_bin is None:
            return True

        if not os.path.isfile(out_bin):
            raise SystemExit(
                f"[hil-u2b24e] GDB did not produce mailbox dump {out_bin} "
                f"(STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr})"
            )
        with open(out_bin, "rb") as f:
            raw = f.read()
        if len(raw) < MAILBOX_SIZE:
            raise SystemExit(
                f"[hil-u2b24e] Expected {MAILBOX_SIZE}B mailbox dump, got {len(raw)}B"
            )

    return decode_mailbox(mode, raw[:MAILBOX_SIZE])


def main():
    ap = argparse.ArgumentParser(description="RAM-only RH850/U2B24E HIL runner")
    ap.add_argument("--elf", required=True, help="Path to RAM-only RH850/U2B24E ELF")
    ap.add_argument("--mode", choices=["base", "ext", "hv", "std"], default="base")
    ap.add_argument("--backend", choices=["dry-run", "winidea", "gdb"], default="dry-run")
    ap.add_argument("--workspace", default="", help="winIDEA workspace (.xjrf)")
    ap.add_argument("--gdb-target", default="localhost:2331", help="GDB server host:port")
    ap.add_argument(
        "--gdb-bin",
        default="",
        help="GDB executable path or name (overrides RH850_GDB env var)",
    )
    ap.add_argument(
        "--gdb-timeout",
        type=int,
        default=DEFAULT_GDB_TIMEOUT_S,
        help=f"GDB batch timeout in seconds (default: {DEFAULT_GDB_TIMEOUT_S})",
    )
    ap.add_argument(
        "--flash",
        action="store_true",
        default=False,
        help="Opt-in: program RH850 Code Flash instead of RAM-only upload (default: RAM-only)",
    )
    args = ap.parse_args()

    if args.backend == "gdb":
        try:
            validate_gdb_target(args.gdb_target)
        except ValueError as exc:
            raise SystemExit(f"[hil-u2b24e] Invalid --gdb-target: {exc}") from exc

    if not os.path.isfile(args.elf):
        raise SystemExit(f"ELF not found: {args.elf}")

    if args.flash:
        e_entry, e_flags, segs, syms = parse_flash_elf(args.elf)
    else:
        e_entry, e_flags, segs, syms = parse_elf(args.elf)
    total_bytes = sum(len(payload) for _pa, payload, _ms in segs)
    seg_kind = "flash_segs" if args.flash else "ram_segs"
    seg_tag = "FLASH OK" if args.flash else "RAM OK"
    print(
        f"[hil-u2b24e] {args.elf} mode={args.mode} backend={args.backend} "
        f"flash={args.flash} entry=0x{e_entry:08x} e_flags=0x{e_flags:08x} "
        f"{seg_kind}={len(segs)} bytes={total_bytes}"
    )
    required_syms = ("_start",) if args.flash else REQUIRED_SYMBOLS
    for req in required_syms:
        if req not in syms:
            raise SystemExit(f"Missing required symbol in ELF: {req}")
        print(f"  sym {req:12s} = 0x{syms[req]:08x}")
    if not args.flash:
        try:
            validate_u2b24e_ram_addresses(e_entry, syms, require_all_symbols=True)
        except ValueError as exc:
            raise SystemExit(f"[hil-u2b24e] {exc}") from exc
    for paddr, payload, memsz in segs:
        print(
            f"  PT_LOAD 0x{paddr:08x} filesz=0x{len(payload):x} "
            f"memsz=0x{memsz:x} [{seg_tag}]"
        )

    if args.backend == "dry-run":
        if args.flash:
            print("[hil-u2b24e] DRY-RUN PASS (opt-in Flash PT_LOAD & OPBT verified)")
        else:
            print("[hil-u2b24e] DRY-RUN PASS (strict RAM-only PT_LOAD & symbols verified)")
        return
    if args.backend == "winidea":
        if not args.workspace:
            raise SystemExit("--workspace is required for --backend winidea")
        if args.flash:
            ok = run_winidea_flash(args.workspace, args.elf, args.mode, syms)
        else:
            ok = run_winidea(args.workspace, args.mode, e_entry, segs, syms)
        if not ok:
            raise SystemExit("[hil-u2b24e] FAIL: mailbox verification failed")
        print("[hil-u2b24e] PASS")
        return
    if args.backend == "gdb":
        if args.flash:
            ok = run_gdb_flash(
                args.elf,
                args.gdb_target,
                args.mode,
                syms,
                gdb_bin=args.gdb_bin,
                timeout_s=args.gdb_timeout,
            )
        else:
            ok = run_gdb(
                args.elf,
                args.gdb_target,
                args.mode,
                e_entry,
                segs,
                syms,
                gdb_bin=args.gdb_bin,
                timeout_s=args.gdb_timeout,
            )
        if not ok:
            raise SystemExit("[hil-u2b24e] FAIL: mailbox verification failed")
        print("[hil-u2b24e] PASS")
        return


if __name__ == "__main__":
    main()
