"""Declarative board and suite profiles for TriCore TC4D9XP and RH850/U2B24E HIL."""

from __future__ import annotations

from dataclasses import dataclass
import os

from .elf import EM_TRICORE, EM_V800

TC4D9_MAILBOX_ADDR = 0x70030000
TC4D9_PSPR0_RANGE = (0x70100000, 0x70110000)
TC4D9_DSPR0_UPPER_RANGE = (0x70030000, 0x70038000)
TC4D9_DSPR0_STD_RANGE = (0x70010000, 0x70038000)
TC4D9_CPU0_CSFR_BASE = 0xF8810000

U2B24E_MAILBOX_ADDR = 0xFDE00000
U2B24E_LOCAL_RAM_RANGE = (0xFDE00000, 0xFDE10000)
U2B24E_CLUSTER_RAM_RANGE = (0xFE000000, 0xFE060000)


@dataclass(frozen=True)
class BoardProfile:
    """Hardware target board metadata and default connection settings."""

    name: str
    display_name: str
    e_machine: int
    machine_name: str
    mailbox_addr: int
    default_workspace: str
    default_winidea: str = "/snap/bin/winidea"
    default_host: str = "127.0.0.1"
    default_port: int = 5315


@dataclass(frozen=True)
class SuiteProfile:
    """Declarative HIL suite profile specifying ELF, RAM, symbols, and defaults."""

    target: str
    name: str
    description: str
    default_elf: str
    ram_ranges: tuple[tuple[int, int], ...]
    ram_label: str
    required_symbols: tuple[str, ...]
    optional_symbols: tuple[str, ...] = ()
    default_timeout_ms: int = 5000
    default_reset_halt: bool = False
    mailbox_clear_bytes: int = 64


BOARDS: dict[str, BoardProfile] = {
    "tc4d9": BoardProfile(
        name="tc4d9",
        display_name="Infineon AURIX TC4D9XP (TriCore TC1.8)",
        e_machine=EM_TRICORE,
        machine_name="EM_TRICORE",
        mailbox_addr=TC4D9_MAILBOX_ADDR,
        default_workspace=os.path.expanduser("~/Documents/RustAuto.xjrf"),
    ),
    "u2b24e": BoardProfile(
        name="u2b24e",
        display_name="Renesas RH850/U2B24E (G4MH)",
        e_machine=EM_V800,
        machine_name="EM_V800",
        mailbox_addr=U2B24E_MAILBOX_ADDR,
        default_workspace="",
    ),
}

_TC4D9_BASE_RAM = (TC4D9_PSPR0_RANGE, TC4D9_DSPR0_UPPER_RANGE)
_TC4D9_STD_RAM = (TC4D9_PSPR0_RANGE, TC4D9_DSPR0_STD_RANGE)
_U2B24E_RAM = (U2B24E_LOCAL_RAM_RANGE, U2B24E_CLUSTER_RAM_RANGE)

SUITES: dict[str, dict[str, SuiteProfile]] = {
    "tc4d9": {
        "base": SuiteProfile(
            target="tc4d9",
            name="base",
            description="Base TC1.8 RAM-only HIL (FNV1a, 64-bit math, FPU/DFPU, DSP, fib10)",
            default_elf="build/rustc/tricore_tc4d9_hil.elf",
            ram_ranges=_TC4D9_BASE_RAM,
            ram_label="PSPR0/upper DSPR0",
            required_symbols=("_start", "_halt"),
            default_timeout_ms=3000,
            default_reset_halt=False,
            mailbox_clear_bytes=64,
        ),
        "ext": SuiteProfile(
            target="tc4d9",
            name="ext",
            description="Extended TC1.8 RAM-only HIL (atomics, BTV trap, FP16, SDA, sret)",
            default_elf="build/rustc/tricore_tc4d9_hil_ext_O2.elf",
            ram_ranges=_TC4D9_BASE_RAM,
            ram_label="PSPR0/upper DSPR0",
            required_symbols=("_start", "_halt", "__TRAP_TABLE"),
            default_timeout_ms=5000,
            default_reset_halt=False,
            mailbox_clear_bytes=128,
        ),
        "hv": SuiteProfile(
            target="tc4d9",
            name="hv",
            description="TC1.8 virtualization (+hv) RAM-only HIL (VCON, BHV, MPU, hvcall)",
            default_elf="build/rustc/tricore_tc4d9_hil_hv.elf",
            ram_ranges=_TC4D9_BASE_RAM,
            ram_label="PSPR0/upper DSPR0",
            required_symbols=("_start", "_halt", "__HV_TRAP_TABLE"),
            default_timeout_ms=5000,
            default_reset_halt=True,
            mailbox_clear_bytes=128,
        ),
        "dwarf": SuiteProfile(
            target="tc4d9",
            name="dwarf",
            description="winIDEA DWARF symbols-only loading and CSA call-stack unwinding",
            default_elf="build/rustc/tricore_tc4d9_hil.elf",
            ram_ranges=_TC4D9_BASE_RAM,
            ram_label="PSPR0/upper DSPR0",
            required_symbols=("_start", "_halt", "rust_main"),
            default_timeout_ms=3000,
            default_reset_halt=False,
            mailbox_clear_bytes=128,
        ),
        "c": SuiteProfile(
            target="tc4d9",
            name="c",
            description="Standalone C++17 RAM-only HIL (DFPU, RTTI, EH, setjmp, SDA, errno)",
            default_elf="build/clang-hil/tc4d9_hil_c.elf",
            ram_ranges=_TC4D9_BASE_RAM,
            ram_label="PSPR0/upper DSPR0",
            required_symbols=("_start", "_halt"),
            default_timeout_ms=5000,
            default_reset_halt=False,
            mailbox_clear_bytes=64,
        ),
        "smp": SuiteProfile(
            target="tc4d9",
            name="smp",
            description="Dual-core CPU0+CPU1 C++17 SMP RAM-only HIL",
            default_elf="build/clang-hil/tc4d9_hil_smp.elf",
            ram_ranges=_TC4D9_BASE_RAM,
            ram_label="PSPR0/upper DSPR0",
            required_symbols=("_start", "_halt"),
            default_timeout_ms=8000,
            default_reset_halt=False,
            mailbox_clear_bytes=64,
        ),
        "std": SuiteProfile(
            target="tc4d9",
            name="std",
            description="Rust std + panic=unwind RAM-only HIL",
            default_elf="build/rustc-std/tc4d9_hil_std.elf",
            ram_ranges=_TC4D9_STD_RAM,
            ram_label="PSPR0/DSPR0 (std)",
            required_symbols=("_start", "_halt"),
            default_timeout_ms=8000,
            default_reset_halt=False,
            mailbox_clear_bytes=64,
        ),
        "std-smp": SuiteProfile(
            target="tc4d9",
            name="std-smp",
            description="Dual-core CPU0+CPU1 Rust std + panic=unwind SMP RAM-only HIL",
            default_elf="build/rustc-std/tc4d9_hil_std_smp.elf",
            ram_ranges=_TC4D9_STD_RAM,
            ram_label="PSPR0/DSPR0 (std-smp)",
            required_symbols=("_start", "_halt"),
            optional_symbols=("__DATA_BEGIN", "__TRAP_TABLE"),
            default_timeout_ms=10000,
            default_reset_halt=False,
            mailbox_clear_bytes=64,
        ),
    },
    "u2b24e": {
        "base": SuiteProfile(
            target="u2b24e",
            name="base",
            description="Base RH850/U2B24E (G4MH) RAM-only HIL",
            default_elf="build/rustc/rh850_u2b24e_hil.elf",
            ram_ranges=_U2B24E_RAM,
            ram_label="LOCAL_RAM/CLUSTER_RAM",
            required_symbols=("_start", "_halt", "rust_main", "HIL_MAILBOX"),
            default_timeout_ms=5000,
            default_reset_halt=True,
            mailbox_clear_bytes=64,
        ),
        "ext": SuiteProfile(
            target="u2b24e",
            name="ext",
            description="Extended RH850/U2B24E RAM-only HIL",
            default_elf="build/rustc/rh850_u2b24e_hil_ext_O2.elf",
            ram_ranges=_U2B24E_RAM,
            ram_label="LOCAL_RAM/CLUSTER_RAM",
            required_symbols=("_start", "_halt", "rust_main", "HIL_MAILBOX"),
            default_timeout_ms=5000,
            default_reset_halt=True,
            mailbox_clear_bytes=64,
        ),
        "hv": SuiteProfile(
            target="u2b24e",
            name="hv",
            description="RH850/U2B24E virtualization (+hv) RAM-only HIL",
            default_elf="build/rustc/rh850_u2b24e_hil_hv.elf",
            ram_ranges=_U2B24E_RAM,
            ram_label="LOCAL_RAM/CLUSTER_RAM",
            required_symbols=("_start", "_halt", "rust_main", "HIL_MAILBOX"),
            default_timeout_ms=5000,
            default_reset_halt=True,
            mailbox_clear_bytes=64,
        ),
        "std": SuiteProfile(
            target="u2b24e",
            name="std",
            description="RH850/U2B24E Rust std + panic=unwind RAM-only HIL",
            default_elf="build/rustc-std/rh850_u2b24e_hil_std.elf",
            ram_ranges=_U2B24E_RAM,
            ram_label="LOCAL_RAM/CLUSTER_RAM",
            required_symbols=("_start", "_halt", "rust_main", "HIL_MAILBOX"),
            default_timeout_ms=5000,
            default_reset_halt=True,
            mailbox_clear_bytes=64,
        ),
    },
}


def get_board_profile(target: str) -> BoardProfile:
    """Return the BoardProfile for target, or raise KeyError."""
    if target not in BOARDS:
        valid = ", ".join(sorted(BOARDS))
        raise KeyError(f"Unknown target {target!r} (valid targets: {valid})")
    return BOARDS[target]


def get_suite_profile(target: str, suite: str) -> SuiteProfile:
    """Return the SuiteProfile for (target, suite), or raise KeyError."""
    if target not in SUITES:
        valid = ", ".join(sorted(SUITES))
        raise KeyError(f"Unknown target {target!r} (valid targets: {valid})")
    target_suites = SUITES[target]
    if suite not in target_suites:
        valid = ", ".join(target_suites)
        raise KeyError(f"Unknown suite {suite!r} for target {target!r} (valid suites: {valid})")
    return target_suites[suite]
