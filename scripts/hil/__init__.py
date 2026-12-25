"""Shared Hardware-in-the-Loop (HIL) runner package for RustAuto."""

from .elf import EM_TRICORE, EM_V800, ElfError, ElfImage, fmt_addr, in_ram_ranges, parse_elf
from .profiles import BOARDS, SUITES, BoardProfile, SuiteProfile, get_board_profile, get_suite_profile

__all__ = [
    "BOARDS",
    "BoardProfile",
    "EM_TRICORE",
    "EM_V800",
    "ElfError",
    "ElfImage",
    "SUITES",
    "SuiteProfile",
    "fmt_addr",
    "get_board_profile",
    "get_suite_profile",
    "in_ram_ranges",
    "parse_elf",
]
