"""RustAuto GDB Python decoders for Infineon TriCore (TC1.6.2 / TC1.8) and Renesas RH850.

Provides four GDB commands when sourced inside gdb-multiarch (built with Python):
  - rustauto-csa   : Walk a TriCore PCXI Context Save Area (CSA) chain.
  - rustauto-trap  : Decode TriCore Trap Class (0..7), TIN, A11, and PSW.
  - rustauto-exc   : Decode RH850 FEIC, EIIC, FEPC, EIPC, and PSW.
  - rustauto-watch : Configure hardware watchpoints (write, read, or access).

Pure decoding helpers are importable outside GDB for offline host unit tests.
"""

from __future__ import annotations

from dataclasses import dataclass
import importlib
import os
import shlex
import struct
import sys
from typing import Any, Callable, Iterator, Mapping, Sequence

try:
    import gdb  # type: ignore[import-not-found]
except ImportError:  # pragma: no cover - exercised in host unit tests
    gdb = None
else:
    if not hasattr(gdb, "Command"):  # pragma: no cover - ignore bsp/common/gdb/ namespace dir
        gdb = None


TRICORE_TRAP_CLASSES: dict[int, tuple[str, dict[int, str]]] = {
    0: (
        "MMU",
        {
            0: "VAF (Virtual Address Fill)",
            1: "VAP (Virtual Address Protection)",
        },
    ),
    1: (
        "Internal Protection",
        {
            1: "PRIV (Privileged Instruction)",
            2: "MPR (Memory Protection Read)",
            3: "MPW (Memory Protection Write)",
            4: "MPX (Memory Protection Execution)",
            5: "MPP (Memory Protection Peripheral Access)",
            6: "MPN (Memory Protection Null Address)",
            7: "GRWP (Global Register Write Protection)",
        },
    ),
    2: (
        "Instruction Errors",
        {
            1: "IOPC (Illegal Opcode)",
            2: "UOPC (Unimplemented Opcode)",
            3: "OPD (Invalid Operand Specification)",
            4: "ALN (Data Address Alignment)",
            5: "MEM (Access to Unimplemented Memory)",
        },
    ),
    3: (
        "Context Management",
        {
            1: "FCD (Free Context List Depletion)",
            2: "CDO (Call Depth Overflow)",
            3: "CDU (Call Depth Underflow)",
            4: "FCU (Free Context List Underflow)",
            5: "CSU (Call Stack Underflow)",
            6: "CTYP (Context Type Error)",
            7: "NEST (Nesting Error)",
        },
    ),
    4: (
        "System Bus and Peripheral Errors",
        {
            1: "PSE (Program Fetch Synchronous Error)",
            2: "DSE (Data Access Synchronous Error)",
            3: "DAE (Data Access Asynchronous Error)",
            4: "CAE (Coprocessor Trap Asynchronous Error)",
            5: "PIE (Program Memory Integrity Error)",
            6: "DIE (Data Memory Integrity Error)",
            7: "TAE (Temporal Asynchronous Error)",
        },
    ),
    5: (
        "Assertion",
        {
            1: "OVF (Arithmetic Overflow)",
            2: "SOVF (Sticky Arithmetic Overflow)",
        },
    ),
    6: (
        "System Call",
        {},
    ),
    7: (
        "Non-Maskable Interrupt (NMI)",
        {
            0: "NMI (Non-Maskable Interrupt)",
        },
    ),
}

TRICORE_IO_MODES: dict[int, str] = {
    0: "User-0",
    1: "User-1",
    2: "Supervisor",
    3: "Reserved",
}

RH850_EXACT_EXCEPTIONS: dict[int, str] = {
    0x0000: "None (No active exception)",
    0x0010: "SYSERR (Instruction Fetch System Error)",
    0x0011: "SYSERR (Operand Access System Error)",
    0x0012: "SYSERR (Context/Bus System Error)",
    0x0060: "RIE (Reserved Instruction Exception)",
    0x0071: "FPE (Floating-Point Exception - Precise)",
    0x0072: "FPI (Floating-Point Exception - Imprecise)",
    0x0075: "FXE (FXU SIMD Exception)",
    0x0080: "UCPOP (Coprocessor Unusable - FPU)",
    0x0081: "UCPOP (Coprocessor Unusable - FXU)",
    0x0082: "UCPOP (Coprocessor Unusable)",
    0x0090: "MIP (Memory Protection - Instruction Fetch)",
    0x0091: "MDP (Memory Protection - Data Access)",
    0x0095: "MIP/MDP (Guest Memory Protection)",
    0x00A0: "PIE (Privilege Instruction Exception)",
    0x00C0: "MAE (Misaligned Access Exception)",
    0x00E0: "FENMI (FE-Level Non-Maskable Interrupt)",
}


@dataclass(frozen=True)
class PcxiInfo:
    """Decoded fields of a TriCore PCXI register."""

    raw: int
    addr: int
    pcxs: int
    pcxo: int
    is_upper: bool
    pie: bool
    pcpn: int
    tc18: bool

    @property
    def kind(self) -> str:
        return "upper" if self.is_upper else "lower"


@dataclass(frozen=True)
class CsaFrame:
    """Decoded 64-byte TriCore Context Save Area (CSA) frame."""

    index: int
    pcxi: PcxiInfo
    words: tuple[int, ...]

    @property
    def addr(self) -> int:
        return self.pcxi.addr

    @property
    def is_upper(self) -> bool:
        return self.pcxi.is_upper

    @property
    def kind(self) -> str:
        return self.pcxi.kind

    @property
    def next_pcxi(self) -> int:
        return self.words[0]

    @property
    def return_addr(self) -> int:
        return self.words[3] if self.is_upper else self.words[1]

    @property
    def psw(self) -> int | None:
        return self.words[1] if self.is_upper else None

    @property
    def sp(self) -> int | None:
        return self.words[2] if self.is_upper else None


def decode_csa_addr(pcxi: int) -> int:
    """Decode a TriCore PCXI value into a 32-bit CSA memory address.

    Matches scripts/hil_common.py:decode_csa_addr:
      addr = (((pcxi >> 16) & 0xF) << 28) | ((pcxi & 0xFFFF) << 6)
    """
    return (((pcxi >> 16) & 0xF) << 28) | ((pcxi & 0xFFFF) << 6)


def decode_pcxi(pcxi: int, *, tc18: bool = False) -> PcxiInfo:
    """Decode TriCore PCXI bitfields for TC1.6.2 (UL=bit 22) or TC1.8 (UL=bit 20)."""
    pcxi &= 0xFFFFFFFF
    pcxo = pcxi & 0xFFFF
    pcxs = (pcxi >> 16) & 0xF
    addr = decode_csa_addr(pcxi)
    if tc18:
        is_upper = bool((pcxi >> 20) & 1)
        pie = bool((pcxi >> 21) & 1)
        pcpn = (pcxi >> 22) & 0xFF
    else:
        is_upper = bool((pcxi >> 22) & 1)
        pie = bool((pcxi >> 23) & 1)
        pcpn = (pcxi >> 24) & 0xFF
    return PcxiInfo(
        raw=pcxi,
        addr=addr,
        pcxs=pcxs,
        pcxo=pcxo,
        is_upper=is_upper,
        pie=pie,
        pcpn=pcpn,
        tc18=tc18,
    )


def walk_csa_chain(
    read_mem_fn: Callable[[int, int], bytes],
    pcxi: int,
    *,
    max_depth: int = 16,
    tc18: bool = False,
) -> list[CsaFrame]:
    """Walk a TriCore PCXI CSA linked list and return decoded 16-word frames."""
    frames: list[CsaFrame] = []
    seen_addrs: set[int] = set()
    cur = pcxi & 0xFFFFFFFF
    for idx in range(max_depth):
        if (cur & 0xFFFFF) == 0:
            break
        info = decode_pcxi(cur, tc18=tc18)
        if info.addr in seen_addrs:
            break
        seen_addrs.add(info.addr)
        raw = bytes(read_mem_fn(info.addr, 64))
        if len(raw) != 64:
            raise ValueError(
                f"expected 64 bytes for CSA frame at 0x{info.addr:08x}, got {len(raw)}"
            )
        words = struct.unpack("<16I", raw)
        frames.append(CsaFrame(index=idx, pcxi=info, words=words))
        cur = words[0]
    return frames


def decode_tricore_trap(trap_class: int, tin: int) -> tuple[str, str]:
    """Decode TriCore Trap Class (0..7) and TIN into human-readable names."""
    entry = TRICORE_TRAP_CLASSES.get(trap_class)
    if entry is None:
        return (f"Unknown Trap Class ({trap_class})", f"TIN {tin}")
    class_name, tin_map = entry
    if trap_class == 6:
        return (class_name, f"SYSCALL (TIN {tin})")
    tin_desc = tin_map.get(tin, f"Unknown TIN ({tin})")
    return (class_name, tin_desc)


def decode_tricore_psw(psw: int) -> dict[str, int | str]:
    """Decode key TriCore PSW bitfields."""
    psw &= 0xFFFFFFFF
    io_val = (psw >> 10) & 0x3
    return {
        "raw": psw,
        "cdc": psw & 0x7F,
        "cde": (psw >> 7) & 1,
        "gw": (psw >> 8) & 1,
        "is": (psw >> 9) & 1,
        "io": io_val,
        "io_name": TRICORE_IO_MODES.get(io_val, "Unknown"),
        "prs": (psw >> 12) & 0x3,
    }


def decode_rh850_exception(code: int) -> str:
    """Decode an RH850 FEIC or EIIC exception cause code."""
    code &= 0xFFFF
    if code in RH850_EXACT_EXCEPTIONS:
        return RH850_EXACT_EXCEPTIONS[code]
    if 0x0010 <= code <= 0x001F:
        return f"SYSERR (System Error, subcode 0x{code & 0xF:x})"
    if 0x0020 <= code <= 0x002F:
        return f"HVTRAP (Hypervisor Trap, vector {code & 0x1F})"
    if 0x0030 <= code <= 0x003F:
        return f"FETRAP (FE-Level Trap, vector {code & 0xF})"
    if 0x0040 <= code <= 0x004F:
        return f"TRAP0 (EI-Level Trap 0, vector {code & 0xF})"
    if 0x0050 <= code <= 0x005F:
        return f"TRAP1 (EI-Level Trap 1, vector {code & 0xF})"
    if 0x00F0 <= code <= 0x00FF:
        return f"FEINT (FE-Level Interrupt, channel {code & 0xF})"
    if 0x1000 <= code <= 0x1FFF:
        return f"EIINT (EI-Level Interrupt, channel {code & 0xFFF})"
    return f"Unknown RH850 Exception (0x{code:04x})"


def decode_rh850_psw(psw: int) -> dict[str, int]:
    """Decode key RH850 PSW flags."""
    psw &= 0xFFFFFFFF
    return {
        "raw": psw,
        "id": (psw >> 5) & 1,
        "ep": (psw >> 6) & 1,
        "np": (psw >> 7) & 1,
        "ebv": (psw >> 15) & 1,
        "um": (psw >> 30) & 1,
    }


def build_watchpoint_command(expr_or_addr: str, mode: str = "write") -> str:
    """Build a GDB hardware watchpoint command for an expression or hex address."""
    target = expr_or_addr.strip()
    if not target:
        raise ValueError("watchpoint expression or address cannot be empty")
    mode_norm = mode.strip().lower()
    if mode_norm in ("write", "w"):
        verb = "watch"
    elif mode_norm in ("read", "r"):
        verb = "rwatch"
    elif mode_norm in ("access", "rw", "a"):
        verb = "awatch"
    else:
        raise ValueError(
            f"unsupported watchpoint mode '{mode}' (expected: write, read, or access)"
        )
    if target.lower().startswith("0x"):
        try:
            int(target, 16)
        except ValueError as exc:
            raise ValueError(f"invalid hex watchpoint address '{target}'") from exc
        return f"{verb} *(unsigned int *){target}"
    return f"{verb} {target}"


def format_csa_report(
    frames: Sequence[CsaFrame],
    pcxi_raw: int,
    *,
    tc18: bool = False,
    resolve_symbol: Callable[[int], str | None] | None = None,
) -> str:
    """Format a human-readable TriCore CSA chain dump."""
    arch_tag = "TC1.8" if tc18 else "TC1.6.2"
    lines = [f"=== TriCore CSA Chain ({arch_tag}, PCXI=0x{pcxi_raw & 0xFFFFFFFF:08x}) ==="]
    if not frames:
        lines.append("  (empty CSA chain)")
        return "\n".join(lines)
    for frame in frames:
        ra = frame.return_addr
        sym = resolve_symbol(ra) if resolve_symbol else None
        sym_suffix = f" <{sym}>" if sym else ""
        if frame.is_upper:
            lines.append(
                f"  [{frame.index:02d}] UPPER @ 0x{frame.addr:08x} "
                f"RA(A11)=0x{ra:08x}{sym_suffix} "
                f"SP(A10)=0x{frame.sp or 0:08x} PSW=0x{frame.psw or 0:08x} "
                f"next=0x{frame.next_pcxi:08x}"
            )
        else:
            lines.append(
                f"  [{frame.index:02d}] LOWER @ 0x{frame.addr:08x} "
                f"RA(A11)=0x{ra:08x}{sym_suffix} "
                f"A2=0x{frame.words[2]:08x} D2=0x{frame.words[6]:08x} "
                f"next=0x{frame.next_pcxi:08x}"
            )
    return "\n".join(lines)


TRICORE_LAST_TRAP_SIZE = 44
RH850_LAST_EXCEPTION_SIZE = 36


def decode_last_trap_record(raw: bytes) -> dict[str, int]:
    """Decode a 44-byte little-endian `_rustauto_last_trap` (`TrapInfo`) record."""
    if len(raw) != TRICORE_LAST_TRAP_SIZE:
        raise ValueError(
            f"expected {TRICORE_LAST_TRAP_SIZE} bytes for TrapInfo, got {len(raw)}"
        )
    fields = struct.unpack("<11I", raw)
    return {
        "trap_class": fields[0],
        "tin": fields[1],
        "return_addr": fields[2],
        "pcxi": fields[3],
        "psw": fields[4],
        "dstr": fields[5],
        "deadd": fields[6],
        "datr": fields[7],
        "pstr": fields[8],
        "piear": fields[9],
        "core_id": fields[10],
    }


def decode_last_exception_record(raw: bytes) -> dict[str, int]:
    """Decode a 36-byte little-endian `_rustauto_last_exception` (`ExceptionInfo`) record."""
    if len(raw) != RH850_LAST_EXCEPTION_SIZE:
        raise ValueError(
            f"expected {RH850_LAST_EXCEPTION_SIZE} bytes for ExceptionInfo, got {len(raw)}"
        )
    fields = struct.unpack("<9I", raw)
    return {
        "vector_slot": fields[0],
        "feic": fields[1],
        "eiic": fields[2],
        "fepc": fields[3],
        "eipc": fields[4],
        "psw": fields[5],
        "mea": fields[6],
        "mei": fields[7],
        "peid": fields[8],
    }


def format_tricore_trap_report(
    trap_class: int,
    tin: int,
    a11: int,
    psw: int,
    pcxi: int | None = None,
    *,
    dstr: int | None = None,
    deadd: int | None = None,
    datr: int | None = None,
    pstr: int | None = None,
    piear: int | None = None,
    core_id: int | None = None,
    resolve_symbol: Callable[[int], str | None] | None = None,
) -> str:
    """Format a human-readable TriCore trap diagnosis report."""
    class_name, tin_desc = decode_tricore_trap(trap_class, tin)
    psw_info = decode_tricore_psw(psw)
    sym = resolve_symbol(a11) if resolve_symbol else None
    sym_suffix = f" <{sym}>" if sym else ""
    lines = [
        "=== TriCore Trap Decoder ===",
        f"  Trap Class : {trap_class} — {class_name}",
        f"  TIN (D15)  : {tin} — {tin_desc}",
        f"  Return A11 : 0x{a11 & 0xFFFFFFFF:08x}{sym_suffix}",
        (
            f"  PSW        : 0x{psw_info['raw']:08x} "
            f"(IO={psw_info['io_name']}, IS={psw_info['is']}, "
            f"PRS={psw_info['prs']}, CDE={psw_info['cde']}, CDC={psw_info['cdc']})"
        ),
    ]
    if pcxi is not None:
        lines.append(
            f"  PCXI       : 0x{pcxi & 0xFFFFFFFF:08x} "
            f"(CSA @ 0x{decode_csa_addr(pcxi):08x})"
        )
    if dstr is not None:
        lines.append(f"  DSTR       : 0x{dstr & 0xFFFFFFFF:08x}")
    if deadd is not None:
        lines.append(f"  DEADD      : 0x{deadd & 0xFFFFFFFF:08x}")
    if datr is not None:
        lines.append(f"  DATR       : 0x{datr & 0xFFFFFFFF:08x}")
    if pstr is not None:
        lines.append(f"  PSTR       : 0x{pstr & 0xFFFFFFFF:08x}")
    if piear is not None:
        lines.append(f"  PIEAR      : 0x{piear & 0xFFFFFFFF:08x}")
    if core_id is not None:
        lines.append(
            f"  CORE_ID    : 0x{core_id & 0xFFFFFFFF:08x} (CPU {core_id & 0x7})"
        )
    return "\n".join(lines)


def format_rh850_exception_report(
    feic: int,
    eiic: int,
    fepc: int,
    eipc: int,
    psw: int | None = None,
    r10: int | None = None,
    *,
    mea: int | None = None,
    mei: int | None = None,
    peid: int | None = None,
    resolve_symbol: Callable[[int], str | None] | None = None,
) -> str:
    """Format a human-readable RH850 exception diagnosis report."""
    feic_desc = decode_rh850_exception(feic)
    eiic_desc = decode_rh850_exception(eiic)
    fepc_sym = resolve_symbol(fepc) if resolve_symbol else None
    eipc_sym = resolve_symbol(eipc) if resolve_symbol else None
    fepc_suffix = f" <{fepc_sym}>" if fepc_sym else ""
    eipc_suffix = f" <{eipc_sym}>" if eipc_sym else ""
    lines = [
        "=== RH850 Exception Decoder ===",
        f"  FEIC : 0x{feic & 0xFFFF:04x} — {feic_desc}",
        f"  FEPC : 0x{fepc & 0xFFFFFFFF:08x}{fepc_suffix}",
        f"  EIIC : 0x{eiic & 0xFFFF:04x} — {eiic_desc}",
        f"  EIPC : 0x{eipc & 0xFFFFFFFF:08x}{eipc_suffix}",
    ]
    if psw is not None:
        psw_info = decode_rh850_psw(psw)
        lines.append(
            f"  PSW  : 0x{psw_info['raw']:08x} "
            f"(UM={psw_info['um']}, EBV={psw_info['ebv']}, "
            f"NP={psw_info['np']}, EP={psw_info['ep']}, ID={psw_info['id']})"
        )
    if r10 is not None:
        lines.append(f"  R10  : 0x{r10 & 0xFFFFFFFF:08x} (default vector slot ID / return reg)")
    if mea is not None:
        lines.append(f"  MEA  : 0x{mea & 0xFFFFFFFF:08x}")
    if mei is not None:
        lines.append(f"  MEI  : 0x{mei & 0xFFFFFFFF:08x}")
    if peid is not None:
        lines.append(f"  PEID : 0x{peid & 0xFFFFFFFF:08x} (PE {peid & 0x7})")
    return "\n".join(lines)


def _gdb_read_u32(reg_name: str, default: int | None = None) -> int | None:
    """Read a 32-bit unsigned register value from GDB."""
    try:
        val = gdb.parse_and_eval(f"${reg_name}")
        return int(val) & 0xFFFFFFFF
    except Exception:
        return default


def _gdb_resolve_symbol(addr: int) -> str | None:
    """Resolve an address to a symbol name via GDB 'info symbol'."""
    if gdb is None:
        return None
    try:
        out = gdb.execute(f"info symbol 0x{addr & 0xFFFFFFFF:08x}", to_string=True).strip()
        if not out or out.startswith("No symbol matches"):
            return None
        return out.splitlines()[0].strip()
    except Exception:
        return None


def _gdb_read_symbol_bytes(symbol: str, size: int) -> bytes | None:
    """Read `size` bytes from an inferior global symbol if present."""
    if gdb is None:
        return None
    try:
        addr = int(gdb.parse_and_eval(f"&{symbol}")) & 0xFFFFFFFF
        return bytes(gdb.selected_inferior().read_memory(addr, size))
    except Exception:
        return None


def _detect_tc18() -> bool:
    """Detect TC1.8 mode from GDB convenience var $rustauto_tc18."""
    val = _gdb_read_u32("rustauto_tc18", default=None)
    if val is not None:
        return bool(val)
    return False


MAX_PRETTY_PRINT_ELEMENTS = 64
MAX_PRETTY_PRINT_STRING_LEN = 256


def resolve_rust_gdb_etc_dir(
    script_path: str | os.PathLike[str] | None = None,
    env: Mapping[str, str] | None = None,
) -> str | None:
    """Locate ``lib/rustlib/etc`` containing upstream Rust ``gdb_lookup.py``."""
    environ = os.environ if env is None else env
    candidates: list[str] = []

    for env_key in ("RUSTAUTO_PREFIX", "RUSTAUTO_TOOLCHAIN_DIR"):
        prefix = environ.get(env_key, "").strip()
        if prefix:
            candidates.append(os.path.join(prefix, "lib", "rustlib", "etc"))

    resolved_script: str | None = None
    if script_path is not None:
        resolved_script = os.fspath(script_path)
    else:
        file_hint = globals().get("__file__")
        if isinstance(file_hint, str) and file_hint:
            resolved_script = file_hint
        else:
            co_file = getattr(resolve_rust_gdb_etc_dir.__code__, "co_filename", "")
            if isinstance(co_file, str) and co_file and not co_file.startswith("<"):
                resolved_script = co_file

    if resolved_script:
        script_dir = os.path.dirname(os.path.abspath(resolved_script))
        # Installed layout: <prefix>/share/rustauto/bsp/common/rustauto_gdb.py
        candidates.append(
            os.path.normpath(
                os.path.join(script_dir, "..", "..", "..", "..", "lib", "rustlib", "etc")
            )
        )
        # Source checkout layout: <repo>/bsp/common/rustauto_gdb.py
        candidates.append(
            os.path.normpath(
                os.path.join(script_dir, "..", "..", "build", "toolchain", "lib", "rustlib", "etc")
            )
        )
        candidates.append(
            os.path.normpath(
                os.path.join(script_dir, "..", "..", "upstream", "rust", "src", "etc")
            )
        )

    for cand in candidates:
        if cand and os.path.isfile(os.path.join(cand, "gdb_lookup.py")):
            return cand
    return None


def format_cxx_vector_summary(
    size: int,
    cap: int,
    data_addr: int,
    max_elements: int = MAX_PRETTY_PRINT_ELEMENTS,
) -> tuple[str, int]:
    """Format a ``std::vector`` summary and return a clamped element count."""
    if size < 0 or cap < 0 or size > cap or (size > 0 and data_addr == 0):
        return (
            f"std::vector (invalid/uninitialized: size={size}, capacity={cap}, "
            f"data=0x{data_addr & 0xFFFFFFFF:x})",
            0,
        )
    return (f"std::vector of length {size}, capacity {cap}", min(size, max(0, max_elements)))


def format_cxx_span_summary(
    length: int,
    ptr_addr: int,
    max_elements: int = MAX_PRETTY_PRINT_ELEMENTS,
) -> tuple[str, int]:
    """Format a ``std::span`` summary and return a clamped element count."""
    if length < 0 or (length > 0 and ptr_addr == 0):
        return (
            f"std::span (invalid/uninitialized: length={length}, "
            f"data=0x{ptr_addr & 0xFFFFFFFF:x})",
            0,
        )
    return (f"std::span of length {length}", min(length, max(0, max_elements)))


def format_cxx_string_preview(
    text: str | None,
    total_len: int,
    data_addr: int,
    max_len: int = MAX_PRETTY_PRINT_STRING_LEN,
    is_corrupt: bool = False,
) -> str:
    """Format a ``std::basic_string`` preview with truncation and corruption guards."""
    if is_corrupt or total_len < 0 or (total_len > 0 and data_addr == 0):
        return (
            f"<uninitialized std::basic_string (size={total_len}, "
            f"data=0x{data_addr & 0xFFFFFFFF:x})>"
        )
    if total_len == 0:
        return ""
    if text is None:
        return (
            f"<unreadable std::basic_string (size={total_len}, "
            f"data=0x{data_addr & 0xFFFFFFFF:x})>"
        )
    limit = max(0, max_len)
    if total_len > limit:
        return f"{text[:limit]}... <{total_len - limit} more chars truncated>"
    return text


def format_cxx_optional_summary(engaged: bool, value_repr: str | None = None) -> str:
    """Format a ``std::optional`` summary."""
    if not engaged:
        return "std::nullopt"
    if value_repr is not None:
        return f"std::optional = {value_repr}"
    return "std::optional (engaged)"


class RustAutoStdVectorPrinter:
    """GDB pretty-printer for RustAuto freestanding ``std::vector<T>``."""

    def __init__(self, val: Any) -> None:
        self.val = val

    def display_hint(self) -> str:
        return "array"

    def _inspect(self) -> tuple[str, int, int, Any]:
        size = int(self.val["size_"])
        cap = int(self.val["cap_"])
        data = self.val["data_"]
        data_addr = int(data)
        summary, safe_count = format_cxx_vector_summary(size, cap, data_addr)
        return summary, size, safe_count, data

    def to_string(self) -> str:
        summary, _, _, _ = self._inspect()
        return summary

    def children(self) -> Iterator[tuple[str, Any]]:
        _, size, safe_count, data = self._inspect()
        for idx in range(safe_count):
            try:
                yield (f"[{idx}]", data[idx])
            except Exception as exc:
                yield (f"[{idx}]", f"<unreadable element: {exc}>")
                return
        if size > safe_count > 0:
            yield ("...", f"<{size - safe_count} more elements truncated>")


class RustAutoStdStringPrinter:
    """GDB pretty-printer for RustAuto freestanding ``std::basic_string<CharT>``."""

    def __init__(self, val: Any) -> None:
        self.val = val

    def display_hint(self) -> str:
        return "string"

    def to_string(self) -> str:
        data = self.val["data_"]
        size = int(self.val["size_"])
        data_addr = int(data)

        is_corrupt = False
        try:
            sso_field = self.val["sso_"]
            sso_addr = getattr(sso_field, "address", None)
            is_sso = sso_addr is not None and int(sso_addr) == data_addr
            if not is_sso:
                cap = int(self.val["cap_"])
                if cap < 0 or size > cap:
                    is_corrupt = True
        except Exception:
            pass

        if is_corrupt or size <= 0 or data_addr == 0:
            return format_cxx_string_preview(
                None, size, data_addr, is_corrupt=is_corrupt
            )

        clamped = min(size, MAX_PRETTY_PRINT_STRING_LEN)
        text: str | None = None
        try:
            text = data.string(length=clamped)
        except Exception:
            text = None
        return format_cxx_string_preview(text, size, data_addr)


class RustAutoStdSpanPrinter:
    """GDB pretty-printer for RustAuto freestanding ``std::span<T, Extent>``."""

    def __init__(self, val: Any) -> None:
        self.val = val

    def display_hint(self) -> str:
        return "array"

    def _inspect(self) -> tuple[str, int, int, Any]:
        length = int(self.val["len_"])
        ptr = self.val["ptr_"]
        ptr_addr = int(ptr)
        summary, safe_count = format_cxx_span_summary(length, ptr_addr)
        return summary, length, safe_count, ptr

    def to_string(self) -> str:
        summary, _, _, _ = self._inspect()
        return summary

    def children(self) -> Iterator[tuple[str, Any]]:
        _, length, safe_count, ptr = self._inspect()
        for idx in range(safe_count):
            try:
                yield (f"[{idx}]", ptr[idx])
            except Exception as exc:
                yield (f"[{idx}]", f"<unreadable element: {exc}>")
                return
        if length > safe_count > 0:
            yield ("...", f"<{length - safe_count} more elements truncated>")


class RustAutoStdOptionalPrinter:
    """GDB pretty-printer for RustAuto freestanding ``std::optional<T>``."""

    def __init__(self, val: Any) -> None:
        self.val = val

    def to_string(self) -> str:
        engaged = bool(self.val["engaged"])
        if not engaged:
            return format_cxx_optional_summary(False)
        try:
            inner_type = self.val.type.template_argument(0)
            inner_val = self.val["storage"].address.cast(inner_type.pointer()).dereference()
            return format_cxx_optional_summary(True, str(inner_val))
        except Exception:
            return format_cxx_optional_summary(True, None)


def build_cxx_pretty_printer(gdb_printing_mod: Any) -> Any:
    """Create the ``rustauto-cxx`` RegexpCollectionPrettyPrinter for C++17 containers."""
    pp = gdb_printing_mod.RegexpCollectionPrettyPrinter("rustauto-cxx")
    pp.add_printer("std::vector", r"^std::(__1::)?vector<.*>$", RustAutoStdVectorPrinter)
    pp.add_printer(
        "std::basic_string",
        r"^std::(__1::)?(basic_string<.*>|string)$",
        RustAutoStdStringPrinter,
    )
    pp.add_printer("std::span", r"^std::(__1::)?span<.*>$", RustAutoStdSpanPrinter)
    pp.add_printer("std::optional", r"^std::(__1::)?optional<.*>$", RustAutoStdOptionalPrinter)
    return pp


def _load_gdb_printing() -> Any | None:
    """Return ``gdb.printing`` if available, otherwise ``None``."""
    if gdb is None:
        return None
    printing = getattr(gdb, "printing", None)
    if printing is not None:
        return printing
    try:
        return importlib.import_module("gdb.printing")
    except Exception:
        return None


def register_pretty_printers(
    script_path: str | os.PathLike[str] | None = None,
    env: Mapping[str, str] | None = None,
) -> list[str]:
    """Register Rust and freestanding C++17 pretty-printers in the active GDB session."""
    if gdb is None:
        return []

    gdb_printing = _load_gdb_printing()
    if gdb_printing is None:
        gdb.write(
            "[rustauto-gdb] WARNING: gdb.printing module unavailable; "
            "skipping Rust and C++17 pretty-printers\n"
        )
        return []

    registered: list[str] = []

    cxx_pp = build_cxx_pretty_printer(gdb_printing)
    gdb_printing.register_pretty_printer(None, cxx_pp, replace=True)
    registered.append("rustauto-cxx")

    etc_dir = resolve_rust_gdb_etc_dir(script_path=script_path, env=env)
    if etc_dir is None:
        gdb.write(
            "[rustauto-gdb] WARNING: Rust GDB pretty-printers "
            "(lib/rustlib/etc/gdb_lookup.py) not found; continuing with "
            "rustauto-cxx and hardware decoders\n"
        )
        return registered

    if etc_dir not in sys.path:
        sys.path.insert(0, etc_dir)
    try:
        gdb_lookup = importlib.import_module("gdb_lookup")
        if hasattr(gdb_lookup, "printer"):
            gdb_printing.register_pretty_printer(None, gdb_lookup.printer, replace=True)
        elif hasattr(gdb_lookup, "register_printers"):
            target = None
            if hasattr(gdb, "current_objfile"):
                target = gdb.current_objfile()
            if target is None and hasattr(gdb, "selected_inferior"):
                try:
                    target = gdb.selected_inferior().progspace
                except Exception:
                    target = None
            if target is None:
                target = gdb
            existing = getattr(target, "pretty_printers", None)
            already = existing is not None and any(
                getattr(p, "name", None) == "rust" for p in existing
            )
            if not already:
                gdb_lookup.register_printers(target)
        registered.insert(0, "rust")
    except Exception as exc:
        gdb.write(
            f"[rustauto-gdb] WARNING: failed to load Rust GDB pretty-printers "
            f"from {etc_dir}: {exc}\n"
        )

    return registered


if gdb is not None:

    class RustAutoCsaCommand(gdb.Command):
        """Walk the TriCore PCXI Context Save Area (CSA) linked list.

        Usage: rustauto-csa [max_depth] [--tc162|--tc18]
        """

        def __init__(self) -> None:
            super().__init__("rustauto-csa", gdb.COMMAND_STACK)

        def invoke(self, arg: str, from_tty: bool) -> None:
            max_depth = 16
            tc18 = _detect_tc18()
            for tok in shlex.split(arg):
                if tok == "--tc18":
                    tc18 = True
                elif tok == "--tc162":
                    tc18 = False
                else:
                    try:
                        max_depth = max(1, int(tok, 0))
                    except ValueError:
                        gdb.write(
                            "Usage: rustauto-csa [max_depth] [--tc162|--tc18]\n"
                        )
                        return

            pcxi = _gdb_read_u32("pcxi")
            if pcxi is None:
                gdb.write("ERROR: could not read TriCore $pcxi register.\n")
                return

            inferior = gdb.selected_inferior()

            def _read_mem(addr: int, size: int) -> bytes:
                return bytes(inferior.read_memory(addr, size))

            try:
                frames = walk_csa_chain(_read_mem, pcxi, max_depth=max_depth, tc18=tc18)
            except Exception as exc:
                gdb.write(f"ERROR: failed to walk CSA chain: {exc}\n")
                return

            report = format_csa_report(
                frames, pcxi, tc18=tc18, resolve_symbol=_gdb_resolve_symbol
            )
            gdb.write(report + "\n")

    class RustAutoTrapCommand(gdb.Command):
        """Decode TriCore Trap Class (0..7), TIN (D15), return address (A11), and PSW.

        Usage: rustauto-trap [trap_class] [tin]
        """

        def __init__(self) -> None:
            super().__init__("rustauto-trap", gdb.COMMAND_STATUS)

        def invoke(self, arg: str, from_tty: bool) -> None:
            tokens = shlex.split(arg)
            if len(tokens) >= 2:
                try:
                    trap_class = int(tokens[0], 0)
                    tin = int(tokens[1], 0)
                except ValueError:
                    gdb.write("Usage: rustauto-trap [trap_class] [tin]\n")
                    return
            else:
                trap_class = _gdb_read_u32("d14")
                tin = _gdb_read_u32("d15")
                if trap_class is None or tin is None:
                    gdb.write("ERROR: could not read TriCore $d14/$d15 registers.\n")
                    return

            dstr: int | None = None
            deadd: int | None = None
            datr: int | None = None
            pstr: int | None = None
            piear: int | None = None
            core_id: int | None = None
            raw_rec = _gdb_read_symbol_bytes("_rustauto_last_trap", TRICORE_LAST_TRAP_SIZE)
            if raw_rec is not None and not tokens:
                rec = decode_last_trap_record(raw_rec)
                if rec["return_addr"] != 0 or rec["pcxi"] != 0:
                    trap_class = rec["trap_class"]
                    tin = rec["tin"]
                    a11 = rec["return_addr"]
                    psw = rec["psw"]
                    pcxi = rec["pcxi"]
                    report = format_tricore_trap_report(
                        trap_class,
                        tin,
                        a11,
                        psw,
                        pcxi,
                        dstr=rec["dstr"],
                        deadd=rec["deadd"],
                        datr=rec["datr"],
                        pstr=rec["pstr"],
                        piear=rec["piear"],
                        core_id=rec["core_id"],
                        resolve_symbol=_gdb_resolve_symbol,
                    )
                    gdb.write(report + "\n")
                    return

            a11 = _gdb_read_u32("a11", default=0) or 0
            psw = _gdb_read_u32("psw", default=0) or 0
            pcxi = _gdb_read_u32("pcxi", default=None)
            report = format_tricore_trap_report(
                trap_class,
                tin,
                a11,
                psw,
                pcxi,
                dstr=dstr,
                deadd=deadd,
                datr=datr,
                pstr=pstr,
                piear=piear,
                core_id=core_id,
                resolve_symbol=_gdb_resolve_symbol,
            )
            gdb.write(report + "\n")

    class RustAutoExcCommand(gdb.Command):
        """Decode RH850 FEIC, EIIC, FEPC, EIPC, and PSW registers.

        Usage: rustauto-exc [feic] [eiic]
        """

        def __init__(self) -> None:
            super().__init__("rustauto-exc", gdb.COMMAND_STATUS)

        def invoke(self, arg: str, from_tty: bool) -> None:
            tokens = shlex.split(arg)
            if len(tokens) >= 2:
                try:
                    feic = int(tokens[0], 0)
                    eiic = int(tokens[1], 0)
                except ValueError:
                    gdb.write("Usage: rustauto-exc [feic] [eiic]\n")
                    return
            else:
                feic = _gdb_read_u32("feic")
                eiic = _gdb_read_u32("eiic")
                if feic is None and eiic is None:
                    gdb.write("ERROR: could not read RH850 $feic/$eiic registers.\n")
                    return
                feic = feic or 0
                eiic = eiic or 0

            mea: int | None = None
            mei: int | None = None
            peid: int | None = None
            raw_rec = _gdb_read_symbol_bytes(
                "_rustauto_last_exception", RH850_LAST_EXCEPTION_SIZE
            ) or _gdb_read_symbol_bytes(
                "__rustauto_last_exception", RH850_LAST_EXCEPTION_SIZE
            )
            if raw_rec is not None and not tokens:
                rec = decode_last_exception_record(raw_rec)
                if rec["vector_slot"] != 0 or rec["feic"] != 0 or rec["eiic"] != 0:
                    report = format_rh850_exception_report(
                        rec["feic"],
                        rec["eiic"],
                        rec["fepc"],
                        rec["eipc"],
                        rec["psw"],
                        rec["vector_slot"],
                        mea=rec["mea"],
                        mei=rec["mei"],
                        peid=rec["peid"],
                        resolve_symbol=_gdb_resolve_symbol,
                    )
                    gdb.write(report + "\n")
                    return

            fepc = _gdb_read_u32("fepc", default=0) or 0
            eipc = _gdb_read_u32("eipc", default=0) or 0
            psw = _gdb_read_u32("psw", default=None)
            r10 = _gdb_read_u32("r10", default=None)
            report = format_rh850_exception_report(
                feic,
                eiic,
                fepc,
                eipc,
                psw,
                r10,
                mea=mea,
                mei=mei,
                peid=peid,
                resolve_symbol=_gdb_resolve_symbol,
            )
            gdb.write(report + "\n")

    class RustAutoWatchCommand(gdb.Command):
        """Set a hardware watchpoint on a symbol, expression, or hex address.

        Usage: rustauto-watch <expr_or_hex_addr> [write|read|access]
        """

        def __init__(self) -> None:
            super().__init__("rustauto-watch", gdb.COMMAND_BREAKPOINTS)

        def invoke(self, arg: str, from_tty: bool) -> None:
            tokens = shlex.split(arg)
            if not tokens or len(tokens) > 2:
                gdb.write(
                    "Usage: rustauto-watch <expr_or_hex_addr> [write|read|access]\n"
                )
                return
            expr = tokens[0]
            mode = tokens[1] if len(tokens) == 2 else "write"
            try:
                cmd = build_watchpoint_command(expr, mode)
            except ValueError as exc:
                gdb.write(f"ERROR: {exc}\n")
                return
            gdb.write(f"[rustauto-watch] {cmd}\n")
            gdb.execute(cmd)

    RustAutoCsaCommand()
    RustAutoTrapCommand()
    RustAutoExcCommand()
    RustAutoWatchCommand()
    _registered_printers = register_pretty_printers()
    _printers_desc = ", ".join(_registered_printers) if _registered_printers else "none"
    gdb.write(
        "[rustauto-gdb] Loaded decoders: rustauto-csa, rustauto-trap, "
        f"rustauto-exc, rustauto-watch; pretty-printers: {_printers_desc}\n"
    )
