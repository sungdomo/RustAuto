"""Centralized ELF32 little-endian parser and strict RAM-only validator."""

from __future__ import annotations

from dataclasses import dataclass
import os
import struct

EM_V800 = 36
EM_TRICORE = 44

ELF32_HEADER_SIZE = 52
PT_LOAD = 1
SHT_SYMTAB = 2


class ElfError(Exception):
    """Structured error raised when ELF parsing or RAM validation fails."""


@dataclass(frozen=True)
class ElfImage:
    """Parsed ELF32 little-endian image validated for strict RAM-only loading."""

    path: str
    e_machine: int
    e_entry: int
    e_flags: int
    segments: tuple[tuple[int, bytes, int], ...]
    symbols: dict[str, int]


def fmt_addr(addr: int | None) -> str:
    """Format an optional 32-bit address safely without risking TypeError."""
    if addr is None:
        return "None"
    return f"0x{addr & 0xFFFFFFFF:08x}"


def in_ram_ranges(addr: int, size: int, ram_ranges: tuple[tuple[int, int], ...]) -> bool:
    """Return True if [addr, addr + size) lies completely within one allowed RAM range."""
    if size < 0:
        return False
    end = addr + size
    return any(addr >= lo and end <= hi for lo, hi in ram_ranges)


def parse_elf(
    path: str,
    expected_machine: int,
    ram_ranges: tuple[tuple[int, int], ...],
    ram_label: str = "RAM",
) -> ElfImage:
    """Parse an ELF32 little-endian executable and enforce strict RAM-only PT_LOAD bounds."""
    if not os.path.isfile(path):
        raise ElfError(f"ELF file not found: {path}")

    try:
        with open(path, "rb") as f:
            data = f.read()
    except OSError as exc:
        raise ElfError(f"Failed to read ELF file {path}: {exc}") from exc

    if len(data) < ELF32_HEADER_SIZE:
        raise ElfError(f"{path} is truncated ({len(data)} bytes; need at least {ELF32_HEADER_SIZE})")

    if data[:4] != b"\x7fELF":
        raise ElfError(f"{path} is not an ELF file (invalid magic)")
    if data[4] != 1 or data[5] != 1:
        raise ElfError(
            f"{path} is not ELF32 little-endian (ei_class={data[4]}, ei_data={data[5]})"
        )

    e_machine = struct.unpack_from("<H", data, 18)[0]
    if e_machine != expected_machine:
        raise ElfError(
            f"{path}: unexpected e_machine={e_machine} (expected {expected_machine})"
        )

    e_entry, e_phoff, e_shoff, e_flags = struct.unpack_from("<IIII", data, 24)
    e_phentsize, e_phnum, e_shentsize, e_shnum, _e_shstrndx = struct.unpack_from(
        "<HHHHH", data, 42
    )

    if e_phnum > 0:
        if e_phentsize < 32 or e_phoff + e_phnum * e_phentsize > len(data):
            raise ElfError(f"{path}: program header table out of bounds")

    segs: list[tuple[int, bytes, int]] = []
    for i in range(e_phnum):
        off = e_phoff + i * e_phentsize
        p_type, p_offset, _p_vaddr, p_paddr, p_filesz, p_memsz, _p_flags, _p_align = (
            struct.unpack_from("<IIIIIIII", data, off)
        )
        if p_type == PT_LOAD:
            if not in_ram_ranges(p_paddr, p_memsz, ram_ranges):
                allowed = ", ".join(f"0x{lo:08x}..0x{hi:08x}" for lo, hi in ram_ranges)
                raise ElfError(
                    f"Refusing non-RAM PT_LOAD segment in {path}: "
                    f"paddr=0x{p_paddr:08x} memsz=0x{p_memsz:x} "
                    f"(allowed {ram_label}: {allowed})"
                )
            if p_offset + p_filesz > len(data):
                raise ElfError(
                    f"{path}: PT_LOAD segment #{i} extends past end of file "
                    f"(offset=0x{p_offset:x}, filesz=0x{p_filesz:x})"
                )
            if p_filesz > 0:
                segs.append((p_paddr, data[p_offset : p_offset + p_filesz], p_memsz))

    if e_shnum > 0:
        if e_shentsize < 40 or e_shoff + e_shnum * e_shentsize > len(data):
            raise ElfError(f"{path}: section header table out of bounds")

    syms: dict[str, int] = {}
    for i in range(e_shnum):
        off = e_shoff + i * e_shentsize
        (
            _sh_name,
            sh_type,
            _sh_flags,
            _sh_addr,
            sh_offset,
            sh_size,
            sh_link,
            _sh_info,
            _sh_addralign,
            sh_entsize,
        ) = struct.unpack_from("<IIIIIIIIII", data, off)
        if sh_type == SHT_SYMTAB and sh_entsize == 16 and sh_link < e_shnum:
            if sh_offset + sh_size > len(data):
                raise ElfError(f"{path}: SHT_SYMTAB section extends past end of file")
            str_hdr_off = e_shoff + sh_link * e_shentsize
            str_tab_off, str_tab_sz = struct.unpack_from("<II", data, str_hdr_off + 16)
            if str_tab_off + str_tab_sz > len(data):
                raise ElfError(f"{path}: symbol string table extends past end of file")
            strtab = data[str_tab_off : str_tab_off + str_tab_sz]
            for pos in range(sh_offset, sh_offset + sh_size, 16):
                st_name, st_value, _st_size, _st_info, _st_other, _st_shndx = (
                    struct.unpack_from("<IIIBBH", data, pos)
                )
                if st_name < len(strtab):
                    end = strtab.find(b"\x00", st_name)
                    if end != -1 and end > st_name:
                        name = strtab[st_name:end].decode("utf-8", errors="ignore")
                        if name:
                            syms[name] = st_value

    return ElfImage(
        path=path,
        e_machine=e_machine,
        e_entry=e_entry,
        e_flags=e_flags,
        segments=tuple(segs),
        symbols=syms,
    )
