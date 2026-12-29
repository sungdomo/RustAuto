#!/usr/bin/env python3
"""Verify Renesas RH850/U2x flash ELF layout, Option Bytes (OPBT0..OPBT7), Dual-Map bank alignment, and .ram_code."""

from __future__ import annotations

import argparse
import struct
import sys
import tempfile
from pathlib import Path

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

import elf32_util  # noqa: E402

EM_V850 = 87
SHF_ALLOC = 0x2

RH850_OPBT_ORIGIN = 0xFF320080
RH850_OPBT_SIZE = 32
OPBT0_OCD_ENABLE_BIT = 1 << 31
OPBT3_SINGLE_MAP_BIT = 1 << 0
OPBT3_BANK_A_ACTIVE_BIT = 1 << 1

CFLASH_BASE = 0x00000000
CFLASH_SINGLE_LIMIT = 0x00600000
CFLASH_BANK_A_LIMIT = 0x00300000
CFLASH_BANK_B_BASE = 0x00300000
CFLASH_BANK_B_LIMIT = 0x00600000

DFLASH_BASE = 0xFF200000
DFLASH_LIMIT = 0xFF230000

LOCAL_RAM_BASE = 0xFDE00000
LOCAL_RAM_LIMIT = 0xFDE10000


def _parse_elf32_checked(data: bytes, *, path: Path | None = None) -> elf32_util.Elf32:
    try:
        elf = elf32_util.parse_elf32_bytes(data, path=str(path) if path is not None else None)
        elf.program_headers()
        elf.section_headers()
        return elf
    except ValueError as exc:
        raise AssertionError(str(exc)) from exc


def _is_nontrivial_security_id(words: tuple[int, int, int, int]) -> bool:
    return any(w != 0 for w in words) and any(w != 0xFFFFFFFF for w in words)


def verify_opbt_section(
    elf: elf32_util.Elf32,
    opbt_sec: elf32_util.SectionHeader,
    *,
    allow_ocd_locked: bool = False,
) -> tuple[int, ...]:
    """Verify .opbt placement at 0xFF32_0080, 32-byte size, non-zero words, and OCD safety."""
    assert opbt_sec.sh_addr == RH850_OPBT_ORIGIN, (
        f".opbt must be placed at 0x{RH850_OPBT_ORIGIN:08x}, got 0x{opbt_sec.sh_addr:08x}"
    )
    blob = elf.section_bytes(opbt_sec.name)
    assert len(blob) == RH850_OPBT_SIZE, (
        f".opbt must be exactly {RH850_OPBT_SIZE} bytes, got {len(blob)}"
    )
    words = struct.unpack("<8I", blob)
    assert words[0] != 0, ".opbt OPBT0 must be non-zero"
    assert any(w != 0 for w in words), ".opbt must not be all-zero"

    ocd_enabled = (words[0] & OPBT0_OCD_ENABLE_BIT) != 0
    if not ocd_enabled:
        assert allow_ocd_locked, (
            ".opbt locks On-Chip Debug (OPBT0[31]=0); pass --allow-ocd-locked for production images"
        )
        sec_id = (words[4], words[5], words[6], words[7])
        assert _is_nontrivial_security_id(sec_id), (
            ".opbt locks OCD with a trivial (all-0 or all-FF) Security ID in OPBT4..OPBT7"
        )
    return words


def verify_rh850_flash_elf(
    elf_path: Path,
    *,
    require_opbt: bool = False,
    allow_ocd_locked: bool = False,
    dual_map: bool = False,
) -> None:
    elf = _parse_elf32_checked(elf_path.read_bytes(), path=elf_path)
    assert elf.e_machine == EM_V850, (
        f"Expected RH850/V850 ELF (e_machine={EM_V850}), got {elf.e_machine}"
    )
    shdrs = elf.section_headers()
    secs = {sh.name: sh for sh in shdrs if sh.name}
    phdrs = elf.program_headers()

    opbt_words: tuple[int, ...] | None = None
    if ".opbt" in secs and secs[".opbt"].sh_size > 0:
        opbt_words = verify_opbt_section(elf, secs[".opbt"], allow_ocd_locked=allow_ocd_locked)
    elif require_opbt:
        raise AssertionError("Missing required non-empty .opbt section at 0xFF32_0080")

    is_dual_map = dual_map or (
        opbt_words is not None and (opbt_words[3] & OPBT3_SINGLE_MAP_BIT) == 0
    )

    # Verify .vectortable 512-byte alignment in Code Flash Bank A / CFLASH.
    if ".vectortable" in secs and secs[".vectortable"].sh_size > 0:
        vt = secs[".vectortable"]
        assert vt.sh_addr % 512 == 0, f".vectortable must be 512-byte aligned: 0x{vt.sh_addr:08x}"
        assert CFLASH_BASE <= vt.sh_addr < CFLASH_BANK_A_LIMIT, (
            f".vectortable out of Code Flash Bank A: 0x{vt.sh_addr:08x}"
        )

    # Verify Code Flash sections respect bank boundaries (no crossing Bank A -> Bank B in Dual-Map).
    for sh in shdrs:
        if not sh.name or not (sh.sh_flags & SHF_ALLOC) or sh.sh_size == 0:
            continue
        start = sh.sh_addr
        end = start + sh.sh_size
        if CFLASH_BASE <= start < CFLASH_SINGLE_LIMIT:
            if is_dual_map:
                in_a = CFLASH_BASE <= start and end <= CFLASH_BANK_A_LIMIT
                in_b = CFLASH_BANK_B_BASE <= start and end <= CFLASH_BANK_B_LIMIT
                assert in_a or in_b, (
                    f"Dual-Map section {sh.name} (0x{start:08x}..0x{end:08x}) "
                    f"crosses Bank A/B boundary (0x{CFLASH_BANK_A_LIMIT:08x})"
                )
            else:
                assert end <= CFLASH_SINGLE_LIMIT, (
                    f"Single-Map section {sh.name} (0x{start:08x}..0x{end:08x}) exceeds CFLASH"
                )

    if ".cflash_bank_b" in secs and secs[".cflash_bank_b"].sh_size > 0:
        bsec = secs[".cflash_bank_b"]
        assert CFLASH_BANK_B_BASE <= bsec.sh_addr and bsec.sh_addr + bsec.sh_size <= CFLASH_BANK_B_LIMIT, (
            f".cflash_bank_b (0x{bsec.sh_addr:08x}, size 0x{bsec.sh_size:x}) out of Bank B range"
        )

    if ".dflash" in secs and secs[".dflash"].sh_size > 0:
        dsec = secs[".dflash"]
        assert DFLASH_BASE <= dsec.sh_addr and dsec.sh_addr + dsec.sh_size <= DFLASH_LIMIT, (
            f".dflash (0x{dsec.sh_addr:08x}, size 0x{dsec.sh_size:x}) out of DFLASH range"
        )

    if ".ram_code" in secs and secs[".ram_code"].sh_size > 0:
        rsec = secs[".ram_code"]
        assert LOCAL_RAM_BASE <= rsec.sh_addr and rsec.sh_addr + rsec.sh_size <= LOCAL_RAM_LIMIT, (
            f".ram_code VMA (0x{rsec.sh_addr:08x}) must reside in LOCAL_RAM "
            f"(0x{LOCAL_RAM_BASE:08x}..0x{LOCAL_RAM_LIMIT:08x})"
        )
        assert rsec.sh_addr % 4 == 0 and rsec.sh_size % 4 == 0, (
            f".ram_code must be 4-byte aligned: addr=0x{rsec.sh_addr:08x} size={rsec.sh_size}"
        )
        # Verify LMA is in Code Flash (covered by a PT_LOAD segment).
        found_lma = None
        for ph in phdrs:
            if ph.p_type != elf32_util.PT_LOAD:
                continue
            if ph.p_vaddr <= rsec.sh_addr and rsec.sh_addr + rsec.sh_size <= ph.p_vaddr + ph.p_filesz:
                found_lma = ph.p_paddr + (rsec.sh_addr - ph.p_vaddr)
                break
        assert found_lma is not None and CFLASH_BASE <= found_lma < CFLASH_SINGLE_LIMIT, (
            f".ram_code LMA must reside in Code Flash, got {found_lma}"
        )


def _build_synthetic_rh850_elf(corrupt: str | None = None, *, dual_map: bool = True) -> bytes:
    opbt = [0xFFFFFFFF] * 8
    if dual_map:
        opbt[3] &= ~OPBT3_SINGLE_MAP_BIT
    if corrupt == "ocd_locked_trivial":
        opbt[0] &= ~OPBT0_OCD_ENABLE_BIT
    elif corrupt == "ocd_locked_prod":
        opbt[0] &= ~OPBT0_OCD_ENABLE_BIT
        opbt[4:8] = [0x11223344, 0x55667788, 0x99AABBCC, 0xDDEEFF01]
    elif corrupt == "zero_opbt":
        opbt = [0] * 8
    opbt_bytes = struct.pack("<8I", *opbt)

    opbt_addr = 0xFF320000 if corrupt == "bad_opbt_addr" else RH850_OPBT_ORIGIN
    text_addr = 0x002FFFF0 if corrupt == "bank_boundary_cross" else 0x00000400
    text_bytes = b"\x00" * 32
    ram_code_vma = 0x00001000 if corrupt == "ram_code_in_flash" else LOCAL_RAM_BASE
    ram_code_lma = 0x00000800
    ram_code_bytes = b"\x00" * 16
    dflash_addr = 0xFF100000 if corrupt == "bad_dflash_addr" else DFLASH_BASE
    dflash_bytes = b"\xAA" * 16

    ehdr_size = 52
    phdr_size = 32
    phnum = 4
    cur = ehdr_size + phnum * phdr_size
    payloads = bytearray()

    def push(blob: bytes) -> tuple[int, int]:
        nonlocal cur
        off = cur
        cur += len(blob)
        payloads.extend(blob)
        return off, len(blob)

    opbt_off, opbt_sz = push(opbt_bytes)
    text_off, text_sz = push(text_bytes)
    ram_off, ram_sz = push(ram_code_bytes)
    dflash_off, dflash_sz = push(dflash_bytes)

    sec_defs = [
        ("", 0, 0, 0, 0, 0, 0, 0, 0, 0),
        (".opbt", 1, SHF_ALLOC, opbt_addr, opbt_off, opbt_sz, 0, 0, 4, 0),
        (".text", 1, 6, text_addr, text_off, text_sz, 0, 0, 4, 0),
        (".ram_code", 1, 6, ram_code_vma, ram_off, ram_sz, 0, 0, 4, 0),
        (".dflash", 1, SHF_ALLOC, dflash_addr, dflash_off, dflash_sz, 0, 0, 4, 0),
        (".shstrtab", 3, 0, 0, 0, 0, 0, 0, 1, 0),
    ]

    shstrtab = bytearray(b"\0")
    sh_name_offs = []
    for sd in sec_defs:
        if sd[0]:
            sh_name_offs.append(len(shstrtab))
            shstrtab.extend(sd[0].encode() + b"\0")
        else:
            sh_name_offs.append(0)
    shstr_off, shstr_sz = push(bytes(shstrtab))
    sec_defs[-1] = (".shstrtab", 3, 0, 0, shstr_off, shstr_sz, 0, 0, 1, 0)

    shoff = cur
    shdrs = b"".join(
        struct.pack(
            "<IIIIIIIIII",
            sh_name_offs[i],
            sd[1],
            sd[2],
            sd[3],
            sd[4],
            sd[5],
            sd[6],
            sd[7],
            sd[8],
            sd[9],
        )
        for i, sd in enumerate(sec_defs)
    )
    phdrs = b"".join(
        [
            struct.pack("<IIIIIIII", elf32_util.PT_LOAD, opbt_off, opbt_addr, opbt_addr, opbt_sz, opbt_sz, 4, 4),
            struct.pack("<IIIIIIII", elf32_util.PT_LOAD, text_off, text_addr, text_addr, text_sz, text_sz, 5, 4),
            struct.pack("<IIIIIIII", elf32_util.PT_LOAD, ram_off, ram_code_vma, ram_code_lma, ram_sz, ram_sz, 7, 4),
            struct.pack("<IIIIIIII", elf32_util.PT_LOAD, dflash_off, dflash_addr, dflash_addr, dflash_sz, dflash_sz, 4, 4),
        ]
    )
    ehdr = struct.pack(
        "<16sHHIIIIIHHHHHH",
        b"\x7fELF\x01\x01\x01" + b"\x00" * 9,
        2,
        EM_V850,
        1,
        text_addr,
        ehdr_size,
        shoff,
        0,
        ehdr_size,
        phdr_size,
        phnum,
        40,
        len(sec_defs),
        len(sec_defs) - 1,
    )
    return ehdr + phdrs + bytes(payloads) + shdrs


def run_self_test() -> None:
    with tempfile.TemporaryDirectory(prefix="rustauto-rh850-elf-test-") as td:
        elf_p = Path(td) / "test.elf"

        # Valid Single-Map and Dual-Map ELFs
        for dual_map in (False, True):
            elf_p.write_bytes(_build_synthetic_rh850_elf(dual_map=dual_map))
            verify_rh850_flash_elf(elf_p, require_opbt=True, dual_map=dual_map)

        # Production OCD-locked ELF passes only with --allow-ocd-locked
        elf_p.write_bytes(_build_synthetic_rh850_elf(corrupt="ocd_locked_prod", dual_map=True))
        verify_rh850_flash_elf(elf_p, require_opbt=True, allow_ocd_locked=True)
        try:
            verify_rh850_flash_elf(elf_p, require_opbt=True, allow_ocd_locked=False)
        except AssertionError:
            pass
        else:
            raise AssertionError("Failed to reject OCD-locked ELF without --allow-ocd-locked")

        # Negative corruption modes
        for mode in (
            "zero_opbt",
            "bad_opbt_addr",
            "ocd_locked_trivial",
            "bank_boundary_cross",
            "ram_code_in_flash",
            "bad_dflash_addr",
        ):
            elf_p.write_bytes(_build_synthetic_rh850_elf(corrupt=mode, dual_map=True))
            try:
                verify_rh850_flash_elf(elf_p, require_opbt=True, allow_ocd_locked=True)
            except AssertionError:
                pass
            else:
                raise AssertionError(f"Self-test failed to reject RH850 corruption mode: {mode}")

    print("verify-rh850-flash-elf.py --self-test PASS")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--elf", type=Path, help="Path to linked RH850/U2x ELF executable")
    parser.add_argument("--require-opbt", action="store_true", help="Require a valid .opbt section")
    parser.add_argument(
        "--allow-ocd-locked",
        action="store_true",
        help="Permit OCD-locked production .opbt when paired with a non-trivial Security ID",
    )
    parser.add_argument("--dual-map", action="store_true", help="Enforce Dual-Map Bank A/B boundaries")
    parser.add_argument("--self-test", action="store_true", help="Run built-in verification self-test")
    args = parser.parse_args()

    if args.self_test:
        run_self_test()
        return 0
    if not args.elf:
        parser.error("--elf is required unless --self-test is set")
    verify_rh850_flash_elf(
        args.elf,
        require_opbt=args.require_opbt,
        allow_ocd_locked=args.allow_ocd_locked,
        dual_map=args.dual_map,
    )
    print(f"verify-rh850-flash-elf.py PASS: {args.elf}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
