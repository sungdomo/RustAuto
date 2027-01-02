#!/usr/bin/env python3
"""Unit tests for scripts/elf32_util.py and refactored script integrations."""

from __future__ import annotations

import importlib.util
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT_DIR = Path(__file__).resolve().parent.parent
SCRIPTS_DIR = ROOT_DIR / "scripts"
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import elf32_util  # noqa: E402


def build_synthetic_elf32(
    *,
    e_type: int = elf32_util.ET_EXEC,
    e_machine: int = elf32_util.EM_TRICORE,
    e_entry: int = 0x70100000,
    e_flags: int = 0x00080000,
    ei_class: int = elf32_util.ELFCLASS32,
    ei_data: int = elf32_util.ELFDATA2LSB,
    magic: bytes = elf32_util.ELF_MAGIC,
    segments: list[tuple[int, int, bytes, int]] | None = None,
    sections: list[tuple[str, int, bytes]] | None = None,
    symbols: list[
        tuple[str, int, int]
        | tuple[str, int, int, int]
        | tuple[str, int, int, int, int]
    ]
    | None = None,
    relocations: list[tuple[str, int, bytes, int]] | None = None,
) -> bytes:
    """Build a minimal valid (or intentionally malformed) ELF32 binary via elf32_util.build_elf32."""
    seg_specs = [
        elf32_util.Elf32SegmentSpec(
            p_type=p_type,
            p_vaddr=p_paddr,
            p_paddr=p_paddr,
            data=payload,
            p_memsz=p_memsz,
            p_flags=elf32_util.PF_R | elf32_util.PF_X,
            p_align=4,
        )
        for p_type, p_paddr, payload, p_memsz in (segments or [])
    ]
    sec_specs = [
        elf32_util.Elf32SectionSpec(name=name, sh_type=sh_type, data=content)
        for name, sh_type, content in (sections or [])
    ]
    sym_specs: list[elf32_util.Elf32SymbolSpec] = []
    for sym_entry in symbols or []:
        if len(sym_entry) == 5:
            sym_name, st_value, st_size, st_info, st_shndx = sym_entry
        elif len(sym_entry) == 4:
            sym_name, st_value, st_size, st_info = sym_entry
            st_shndx = 1
        else:
            sym_name, st_value, st_size = sym_entry
            st_info = 0x12
            st_shndx = 1
        sym_specs.append(
            elf32_util.Elf32SymbolSpec(
                name=sym_name,
                st_value=st_value,
                st_size=st_size,
                st_info=st_info,
                st_shndx=st_shndx,
            )
        )
    rel_specs = [
        elf32_util.Elf32RelocationSectionSpec(
            name=rel_name,
            sh_type=rel_type,
            data=rel_content,
            sh_entsize=rel_entsize,
        )
        for rel_name, rel_type, rel_content, rel_entsize in (relocations or [])
    ]
    return elf32_util.build_elf32(
        e_type=e_type,
        e_machine=e_machine,
        e_entry=e_entry,
        e_flags=e_flags,
        ei_class=ei_class,
        ei_data=ei_data,
        magic=magic,
        segments=seg_specs,
        sections=sec_specs,
        symbols=sym_specs,
        relocations=rel_specs,
    )


class TestElf32Util(unittest.TestCase):
    def test_valid_header_and_metadata(self) -> None:
        raw = build_synthetic_elf32(
            e_machine=elf32_util.EM_V800,
            e_entry=0xFE000100,
            e_flags=0x00301501,
        )
        elf = elf32_util.parse_elf32_bytes(raw, expected_machine=elf32_util.EM_V800)
        self.assertEqual(elf.e_machine, elf32_util.EM_V800)
        self.assertEqual(elf.e_entry, 0xFE000100)
        self.assertEqual(elf.e_flags, 0x00301501)
        self.assertEqual(elf.program_headers(), [])
        self.assertEqual(elf.section_headers(), [])

    def test_invalid_headers_rejected(self) -> None:
        with self.assertRaises(ValueError):
            elf32_util.parse_elf32_bytes(b"short")
        with self.assertRaises(ValueError):
            elf32_util.parse_elf32_bytes(build_synthetic_elf32(magic=b"NOPE"))
        with self.assertRaises(ValueError):
            elf32_util.parse_elf32_bytes(build_synthetic_elf32(ei_class=2))  # ELF64
        with self.assertRaises(ValueError):
            elf32_util.parse_elf32_bytes(build_synthetic_elf32(ei_data=2))  # big-endian
        with self.assertRaises(ValueError):
            elf32_util.parse_elf32_bytes(
                build_synthetic_elf32(e_machine=elf32_util.EM_TRICORE),
                expected_machine=elf32_util.EM_V800,
            )

    def test_ram_profiles_accept_and_reject_boundaries(self) -> None:
        # TC4D9 upper DSPR0 vs std DSPR0 vs vendor DSPR0
        self.assertTrue(elf32_util.in_ram(0x70100000, 0x10000, "tc4d9"))
        self.assertFalse(elf32_util.in_ram(0x70100000, 0x10001, "tc4d9"))
        self.assertTrue(elf32_util.in_ram(0x70030000, 0x8000, "tc4d9"))
        self.assertFalse(elf32_util.in_ram(0x70020000, 0x1000, "tc4d9"))
        self.assertTrue(elf32_util.in_ram(0x70020000, 0x1000, "tc4d9-vendor"))
        self.assertFalse(elf32_util.in_ram(0x70010000, 0x1000, "tc4d9-vendor"))
        self.assertTrue(elf32_util.in_ram(0x70010000, 0x28000, "tc4d9-std"))
        self.assertFalse(elf32_util.in_ram(0x80000000, 0x100, "tc4d9-std"))

        # RH850/U2B24E: u2b24e allows up to 0xFE060000, u2b24e-c allows up to 0xFE040000
        self.assertTrue(elf32_util.in_ram(0xFDE00000, 0x10000, "u2b24e"))
        self.assertTrue(elf32_util.in_ram(0xFE040000, 0x20000, "u2b24e"))
        self.assertFalse(elf32_util.in_ram(0xFE040000, 0x100, "u2b24e-c"))
        self.assertTrue(elf32_util.in_ram(0xFE000000, 0x40000, "u2b24e-c"))
        self.assertFalse(elf32_util.in_ram(0x70100000, -1, "tc4d9"))

        with self.assertRaises(ValueError):
            elf32_util.in_ram(0x70100000, 4, "unknown-profile")

    def test_load_segments_ram_enforcement(self) -> None:
        raw_ok = build_synthetic_elf32(
            segments=[
                (elf32_util.PT_LOAD, 0x70100000, b"\x01\x02\x03\x04", 4),
                (elf32_util.PT_LOAD, 0x70030000, b"", 0x100),  # BSS-only segment in RAM
                (4, 0x80000000, b"\xaa\xbb", 2),  # PT_NOTE outside RAM (ignored)
            ]
        )
        elf_ok = elf32_util.parse_elf32_bytes(raw_ok)
        segs = elf_ok.load_segments("tc4d9")
        self.assertEqual(segs, [(0x70100000, b"\x01\x02\x03\x04", 4)])

        # Out-of-range PFLASH PT_LOAD must raise RuntimeError
        raw_pflash = build_synthetic_elf32(
            segments=[(elf32_util.PT_LOAD, 0x80000000, b"\x00\x00\x00\x00", 4)]
        )
        elf_pflash = elf32_util.parse_elf32_bytes(raw_pflash)
        with self.assertRaises(RuntimeError):
            elf_pflash.load_segments("tc4d9")

        # Even a zero-filesz BSS PT_LOAD outside RAM must be rejected
        raw_bad_bss = build_synthetic_elf32(
            segments=[(elf32_util.PT_LOAD, 0x70010000, b"", 0x200)]
        )
        elf_bad_bss = elf32_util.parse_elf32_bytes(raw_bad_bss)
        with self.assertRaises(RuntimeError):
            elf_bad_bss.load_segments("tc4d9")
        # But accepted under tc4d9-std
        self.assertEqual(elf_bad_bss.load_segments("tc4d9-std"), [])

    def test_sections_and_symbols(self) -> None:
        text_bytes = struct.pack("<4I", 0x0300000D, 0x0340000D, 0x03C0040D, 0x0380040D)
        ro_bytes = b"RustAuto\x00"
        raw = build_synthetic_elf32(
            sections=[
                (".text", 1, text_bytes),
                (".rodata", 1, ro_bytes),
            ],
            symbols=[
                ("_start", 0x70100000, 16),
                ("_halt", 0x70100010, 4),
                ("_RNvC4demo3fib", 0x70100020, 64),
            ],
        )
        elf = elf32_util.parse_elf32_bytes(raw)
        self.assertEqual(elf.section_bytes(".text"), text_bytes)
        with self.assertRaises(KeyError):
            elf.section_bytes(".nonexistent")
        sizes = elf.section_sizes()
        self.assertEqual(sizes[".text"], len(text_bytes))
        self.assertEqual(sizes[".rodata"], len(ro_bytes))

        self.assertEqual(
            elf.symbols(),
            {"_start": 0x70100000, "_halt": 0x70100010, "_RNvC4demo3fib": 0x70100020},
        )
        self.assertEqual(elf.symbols(("_start", "_halt")), {"_start": 0x70100000, "_halt": 0x70100010})
        self.assertEqual(
            elf.symbols(predicate=lambda n: "fib" in n),
            {"_RNvC4demo3fib": 0x70100020},
        )
        self.assertEqual(
            elf.symbols_with_size(("_start",)),
            {"_start": (0x70100000, 16)},
        )
        self.assertEqual(elf.find_symbol("_halt"), 0x70100010)
        with self.assertRaises(RuntimeError):
            elf.find_symbol("missing_symbol")

    def test_read_elf32_section_headers_only_and_validation(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            td_path = Path(td)
            # Large payloads should not be read by read_elf32_section_headers
            payload = b"\x55" * (256 * 1024)
            raw = build_synthetic_elf32(
                e_machine=elf32_util.EM_TRICORE,
                sections=[
                    (".text.big", 1, payload),
                    (".rodata.msg", 1, b"hello\x00"),
                    (".debug_info", 1, payload),
                ],
            )
            elf_p = td_path / "big.o"
            elf_p.write_bytes(raw)

            expected = elf32_util.parse_elf32(elf_p).section_headers()
            bytes_read = 0
            real_path_open = Path.open

            class _CountingReader:
                def __init__(self, f) -> None:
                    self._f = f

                def read(self, size: int = -1) -> bytes:
                    nonlocal bytes_read
                    data = self._f.read(size)
                    bytes_read += len(data)
                    return data

                def seek(self, offset: int, whence: int = 0) -> int:
                    return self._f.seek(offset, whence)

                def tell(self) -> int:
                    return self._f.tell()

                def __enter__(self):
                    self._f.__enter__()
                    return self

                def __exit__(self, *args):
                    return self._f.__exit__(*args)

            def _tracked_open(path_self: Path, mode: str = "r", *args, **kwargs):
                f = real_path_open(path_self, mode, *args, **kwargs)
                if path_self == elf_p and "b" in mode:
                    return _CountingReader(f)
                return f

            Path.open = _tracked_open  # type: ignore[method-assign]
            try:
                actual = elf32_util.read_elf32_section_headers(
                    elf_p, expected_machine=elf32_util.EM_TRICORE
                )
            finally:
                Path.open = real_path_open  # type: ignore[method-assign]

            self.assertEqual(actual, expected)
            self.assertLess(bytes_read, 4096)
            self.assertGreater(len(raw), 512 * 1024)

            # e_shnum == 0 returns []
            empty_p = td_path / "empty.o"
            empty_p.write_bytes(build_synthetic_elf32())
            self.assertEqual(elf32_util.read_elf32_section_headers(empty_p), [])

            # Missing/out-of-range .shstrtab yields empty section names safely
            no_shstr = bytearray(raw)
            struct.pack_into("<H", no_shstr, 50, 0)  # e_shstrndx = 0
            no_shstr_p = td_path / "no_shstr.o"
            no_shstr_p.write_bytes(bytes(no_shstr))
            self.assertEqual(
                elf32_util.read_elf32_section_headers(no_shstr_p),
                elf32_util.parse_elf32(no_shstr_p).section_headers(),
            )
            self.assertTrue(
                all(sh.name == "" for sh in elf32_util.read_elf32_section_headers(no_shstr_p))
            )

            # Validation errors match Elf32.__init__ and Elf32.section_headers
            short_p = td_path / "short.o"
            short_p.write_bytes(b"short")
            with self.assertRaises(ValueError):
                elf32_util.read_elf32_section_headers(short_p)

            bad_magic_p = td_path / "bad_magic.o"
            bad_magic_p.write_bytes(build_synthetic_elf32(magic=b"NOPE"))
            with self.assertRaises(ValueError):
                elf32_util.read_elf32_section_headers(bad_magic_p)

            elf64_p = td_path / "elf64.o"
            elf64_p.write_bytes(build_synthetic_elf32(ei_class=2))
            with self.assertRaises(ValueError):
                elf32_util.read_elf32_section_headers(elf64_p)

            be_p = td_path / "be.o"
            be_p.write_bytes(build_synthetic_elf32(ei_data=2))
            with self.assertRaises(ValueError):
                elf32_util.read_elf32_section_headers(be_p)

            with self.assertRaises(ValueError):
                elf32_util.read_elf32_section_headers(
                    elf_p, expected_machine=elf32_util.EM_V800
                )

            bad_shent_raw = bytearray(raw)
            struct.pack_into("<H", bad_shent_raw, 46, 20)  # e_shentsize < 40
            bad_shent_p = td_path / "bad_shent.o"
            bad_shent_p.write_bytes(bytes(bad_shent_raw))
            with self.assertRaisesRegex(ValueError, "invalid e_shentsize=20"):
                elf32_util.read_elf32_section_headers(bad_shent_p)

            trunc_shdr_p = td_path / "trunc_shdr.o"
            trunc_shdr_p.write_bytes(raw[:-10])
            with self.assertRaisesRegex(ValueError, "truncated section header table at index 4"):
                elf32_util.read_elf32_section_headers(trunc_shdr_p)

    def test_cli_check_ram(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            ok_path = Path(td) / "ok.elf"
            bad_path = Path(td) / "bad.elf"
            ok_path.write_bytes(
                build_synthetic_elf32(
                    segments=[(elf32_util.PT_LOAD, 0xFE000000, b"\x00" * 16, 16)]
                )
            )
            bad_path.write_bytes(
                build_synthetic_elf32(
                    segments=[(elf32_util.PT_LOAD, 0xFE040000, b"\x00" * 16, 16)]
                )
            )

            self.assertEqual(
                elf32_util.main(["check-ram", str(ok_path), "--profile", "u2b24e-c"]),
                0,
            )
            self.assertEqual(
                elf32_util.main(["check-ram", str(bad_path), "--profile", "u2b24e-c"]),
                1,
            )
            self.assertEqual(
                elf32_util.main(["check-ram", str(bad_path), "--profile", "u2b24e"]),
                0,
            )
            self.assertEqual(
                elf32_util.main(
                    ["check-ram", str(bad_path), "--range", "0xFE040000:0xFE050000"]
                ),
                0,
            )

    def test_cli_check_text_all_makefile_modes(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            # 16-bit halfwords: prefix + pair + triple (like Makefile L573)
            hw_path = Path(td) / "fxu.o"
            hw_bytes = struct.pack(
                "<11H",
                0x330C, 0x386F, 0x440C, 0x487F, 0x338D, 0x448D,
                0x07A6, 0x0A9D, 0x0010,
                0x17E1, 0x1DA4,
            )
            hw_path.write_bytes(build_synthetic_elf32(sections=[(".text", 1, hw_bytes)]))
            self.assertEqual(
                elf32_util.main(
                    [
                        "check-text",
                        str(hw_path),
                        "--width",
                        "16",
                        "--expect-prefix",
                        "0x330c,0x386f,0x440c,0x487f,0x338d,0x448d",
                        "--contains",
                        "0x07a6,0x0a9d,0x0010",
                        "--contains",
                        "0x17e1,0x1da4",
                    ]
                ),
                0,
            )
            self.assertEqual(
                elf32_util.main(
                    [
                        "check-text",
                        str(hw_path),
                        "--width",
                        "16",
                        "--contains",
                        "0xdead,0xbeef",
                    ]
                ),
                1,
            )

            # 16-bit halfwords at offset 6 (like Makefile L616)
            loop_path = Path(td) / "loop.o"
            loop_bytes = struct.pack("<5H", 0, 0, 0, 0x06E8, 0x0003)
            loop_path.write_bytes(build_synthetic_elf32(sections=[(".text", 1, loop_bytes)]))
            self.assertEqual(
                elf32_util.main(
                    ["check-text", str(loop_path), "--width", "16", "--expect-at", "6:0x06E8,0x0003"]
                ),
                0,
            )
            self.assertEqual(
                elf32_util.main(
                    ["check-text", str(loop_path), "--width", "16", "--expect-at", "6:0x06E8,0x0004"]
                ),
                1,
            )

            # 32-bit words with stride 2 (unaligned 2-byte boundary, like Makefile L624)
            tc_path = Path(td) / "tc18.o"
            tc_bytes = (
                struct.pack("<4I", 0x0300000D, 0x0340000D, 0x03C0040D, 0x0380040D)
                + struct.pack("<H", 0x0000)  # 16-bit density instruction shifts alignment by 2
                + struct.pack("<I", 0x2202644B)
            )
            tc_path.write_bytes(build_synthetic_elf32(sections=[(".text", 1, tc_bytes)]))
            self.assertEqual(
                elf32_util.main(
                    [
                        "check-text",
                        str(tc_path),
                        "--width",
                        "32",
                        "--stride",
                        "2",
                        "--expect-prefix",
                        "0x0300000D,0x0340000D,0x03C0040D,0x0380040D",
                        "--contains",
                        "div64=0x2202644B",
                    ]
                ),
                0,
            )
            # Without stride=2 (default stride=4), unaligned word is not matched
            self.assertEqual(
                elf32_util.main(
                    [
                        "check-text",
                        str(tc_path),
                        "--width",
                        "32",
                        "--contains",
                        "div64=0x2202644B",
                    ]
                ),
                1,
            )

    def test_cross_script_importlib_and_dry_run_hil(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            # 1. Test hil-u2b24e.py --backend dry-run via subprocess (valid RAM & rejected non-RAM)
            rh_elf = Path(td) / "u2b.elf"
            rh_elf.write_bytes(
                build_synthetic_elf32(
                    e_machine=elf32_util.EM_V800,
                    e_entry=0xFE000000,
                    e_flags=0x00301501,
                    segments=[(elf32_util.PT_LOAD, 0xFE000000, b"\x00" * 32, 32)],
                    symbols=[
                        ("_start", 0xFE000000, 8),
                        ("rust_main", 0xFE000008, 8),
                        ("_halt", 0xFE000010, 4),
                        ("HIL_MAILBOX", 0xFDE00000, 44),
                    ],
                )
            )
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "hil-u2b24e.py"),
                    "--elf",
                    str(rh_elf),
                    "--mode",
                    "base",
                    "--backend",
                    "dry-run",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr + proc.stdout)

            rh_bad = Path(td) / "u2b_bad.elf"
            rh_bad.write_bytes(
                build_synthetic_elf32(
                    e_machine=elf32_util.EM_V800,
                    e_entry=0x00000000,
                    e_flags=0x00301501,
                    segments=[(elf32_util.PT_LOAD, 0x00000000, b"\x00" * 16, 16)],
                    symbols=[("_start", 0, 4), ("rust_main", 4, 4), ("_halt", 8, 4)],
                )
            )
            proc_bad = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "hil-u2b24e.py"),
                    "--elf",
                    str(rh_bad),
                    "--mode",
                    "base",
                    "--backend",
                    "dry-run",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(proc_bad.returncode, 0)

            # 2. Test loading refactored scripts via importlib
            tc_elf = Path(td) / "tc.elf"
            tc_elf.write_bytes(
                build_synthetic_elf32(
                    e_machine=elf32_util.EM_TRICORE,
                    e_entry=0x70100000,
                    e_flags=0x00080000,
                    segments=[(elf32_util.PT_LOAD, 0x70100000, b"\x01\x02\x03\x04", 4)],
                    sections=[(".text", 1, b"\x01\x02\x03\x04")],
                    symbols=[
                        ("_start", 0x70100000, 4),
                        ("_halt", 0x70100004, 2),
                        ("rust_main", 0x70100008, 8),
                        ("_RNvC4demo3fib", 0x70100010, 16),
                        ("__TRAP_TABLE", 0x70100100, 0),
                        ("__HV_TRAP_TABLE", 0x70100200, 0),
                        ("__DATA_BEGIN", 0x70030000, 0),
                    ],
                )
            )

            def load_script(filename: str):
                spec = importlib.util.spec_from_file_location(
                    filename.replace("-", "_").replace(".py", ""),
                    SCRIPTS_DIR / filename,
                )
                assert spec and spec.loader
                mod = importlib.util.module_from_spec(spec)
                spec.loader.exec_module(mod)
                return mod

            mod_cd = load_script("c-differential-qemu.py")
            self.assertEqual(mod_cd.find_symbol(str(tc_elf), "_halt"), 0x70100004)
            self.assertEqual(mod_cd.read_elf32_flags(str(tc_elf)), 0x00080000)

            mod_illd = load_script("test-illd-interop.py")
            info = mod_illd.parse_elf32(
                tc_elf, check_ram=True, dspr0_range=mod_illd.DSPR0_RANGE_VENDOR
            )
            self.assertEqual(info.entry, 0x70100000)
            self.assertEqual(info.segments, [(0x70100000, b"\x01\x02\x03\x04", 4)])

            mod_abi = load_script("test-vendor-abi.py")
            info = mod_abi.parse_elf32(
                tc_elf, check_ram=True, dspr0_range=mod_abi.DSPR0_RANGE_VENDOR
            )
            self.assertEqual(info.entry, 0x70100000)
            self.assertEqual(info.symbols["_start"], 0x70100000)
            self.assertEqual(info.symbol_sizes["_start"], 4)

            mod_bench = load_script("bench-vendor.py")
            info = mod_bench.parse_elf32(
                tc_elf,
                check_ram=False,
                dspr0_range=mod_bench.DSPR0_RANGE_VENDOR,
                include_sections=True,
            )
            self.assertEqual(info.entry, 0x70100000)
            self.assertEqual(info.section_sizes[".text"], 4)

            for fname, expected_sym in (
                ("hil-tc4d9.py", "_halt"),
                ("hil-tc4d9-c.py", "_halt"),
                ("hil-tc4d9-dwarf.py", "_RNvC4demo3fib"),
                ("hil-tc4d9-ext.py", "__TRAP_TABLE"),
                ("hil-tc4d9-hv.py", "__HV_TRAP_TABLE"),
                ("hil-tc4d9-smp.py", "_halt"),
                ("hil-tc4d9-std.py", "_halt"),
                ("hil-tc4d9-std-smp.py", "__DATA_BEGIN"),
            ):
                mod = load_script(fname)
                info = mod.parse_elf32(str(tc_elf))
                self.assertEqual(info.entry, 0x70100000, msg=fname)
                self.assertIn(expected_sym, info.symbols, msg=fname)

    def test_check_size_subcommand(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            small = Path(tmp) / "small.elf"
            large = Path(tmp) / "large.elf"
            small.write_bytes(
                build_synthetic_elf32(
                    sections=[(".text", 1, b"\x00" * 16), (".text.foo", 1, b"\x00" * 8)]
                )
            )
            large.write_bytes(
                build_synthetic_elf32(
                    sections=[(".text", 1, b"\x00" * 32), (".text.foo", 1, b"\x00" * 16)]
                )
            )
            self.assertEqual(elf32_util.text_size(small), 24)
            self.assertEqual(elf32_util.text_size(large), 48)
            self.assertEqual(
                elf32_util.main(
                    ["check-size", str(small), str(large), "--max-small", "24", "--label", "t"]
                ),
                0,
            )
            self.assertEqual(
                elf32_util.main(["check-size", str(large), str(small), "--label", "bad"]),
                1,
            )
            self.assertEqual(
                elf32_util.main(
                    ["check-size", str(small), str(large), "--max-small", "20", "--label", "over"]
                ),
                1,
            )
            self.assertEqual(
                elf32_util.main(
                    ["check-size", "--report", f"tc37x:{small}:{large}", "--label", "cm"]
                ),
                0,
            )
            self.assertEqual(
                elf32_util.main(
                    [
                        "check-size",
                        str(large),
                        str(small),
                        "--max-delta",
                        "24",
                        "--max-small",
                        "48",
                        "--label",
                        "delta-ok",
                    ]
                ),
                0,
            )
            self.assertEqual(
                elf32_util.main(
                    [
                        "check-size",
                        str(large),
                        str(small),
                        "--max-delta",
                        "23",
                        "--label",
                        "delta-fail",
                    ]
                ),
                1,
            )
            self.assertEqual(
                elf32_util.main(
                    [
                        "check-size",
                        str(small),
                        str(large),
                        "--max-delta",
                        "-1",
                        "--label",
                        "neg-delta",
                    ]
                ),
                1,
            )

    def test_load_segments_rejects_filesz_exceeding_memsz_and_truncated_payload(self) -> None:
        # TC4D9 DSPR0 upper limit bypass: p_paddr=0x70037FF0, p_memsz=4, p_filesz=0x100
        # extends 240 bytes past 0x70038000 while p_memsz alone fits in RAM.
        raw_bypass = build_synthetic_elf32(
            segments=[(elf32_util.PT_LOAD, 0x70037FF0, b"\xaa" * 0x100, 4)]
        )
        elf_bypass = elf32_util.parse_elf32_bytes(raw_bypass)
        with self.assertRaises(ValueError):
            elf_bypass.load_segments("tc4d9")
        with self.assertRaises(ValueError):
            elf_bypass.load_segments(None)

        # Truncated PT_LOAD payload where p_offset + p_filesz > len(data)
        raw_valid = build_synthetic_elf32(
            segments=[(elf32_util.PT_LOAD, 0x70100000, b"\x55" * 0x40, 0x40)]
        )
        raw_truncated = raw_valid[:-8]
        elf_truncated = elf32_util.parse_elf32_bytes(raw_truncated)
        with self.assertRaises(ValueError):
            elf_truncated.load_segments("tc4d9")
        with self.assertRaises(ValueError):
            elf_truncated.load_segments(None)

        # Non-PT_LOAD (PT_NOTE) with p_filesz > p_memsz outside RAM must still be ignored
        raw_note = build_synthetic_elf32(
            segments=[
                (elf32_util.PT_LOAD, 0x70100000, b"\x01\x02\x03\x04", 4),
                (4, 0x80000000, b"\xff" * 16, 4),
            ]
        )
        elf_note = elf32_util.parse_elf32_bytes(raw_note)
        self.assertEqual(
            elf_note.load_segments("tc4d9"),
            [(0x70100000, b"\x01\x02\x03\x04", 4)],
        )

    def test_cli_check_ram_rejects_filesz_and_truncated_payload(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            bypass_path = Path(td) / "bypass_tc4d9.elf"
            bypass_path.write_bytes(
                build_synthetic_elf32(
                    segments=[(elf32_util.PT_LOAD, 0x70037FF0, b"\xaa" * 0x100, 4)]
                )
            )
            self.assertEqual(
                elf32_util.main(["check-ram", str(bypass_path), "--profile", "tc4d9"]),
                1,
            )

            valid_raw = build_synthetic_elf32(
                segments=[(elf32_util.PT_LOAD, 0x70100000, b"\x55" * 0x40, 0x40)]
            )
            truncated_path = Path(td) / "truncated_tc4d9.elf"
            truncated_path.write_bytes(valid_raw[:-8])
            self.assertEqual(
                elf32_util.main(["check-ram", str(truncated_path), "--profile", "tc4d9"]),
                1,
            )

            # Valid ELF with both initialized segment and zero-filesz BSS segment
            valid_bss_path = Path(td) / "valid_bss_tc4d9.elf"
            valid_bss_path.write_bytes(
                build_synthetic_elf32(
                    segments=[
                        (elf32_util.PT_LOAD, 0x70100000, b"\x01\x02\x03\x04", 4),
                        (elf32_util.PT_LOAD, 0x70030000, b"", 0x200),
                    ]
                )
            )
            self.assertEqual(
                elf32_util.main(["check-ram", str(valid_bss_path), "--profile", "tc4d9"]),
                0,
            )

    def test_hil_common_parse_elf32_and_write_segments_bounds(self) -> None:
        import hil_common

        with tempfile.TemporaryDirectory() as td:
            bypass_path = Path(td) / "bypass_tc4d9.elf"
            bypass_path.write_bytes(
                build_synthetic_elf32(
                    segments=[(elf32_util.PT_LOAD, 0x70037FF0, b"\xaa" * 0x100, 4)]
                )
            )
            with self.assertRaises(ValueError):
                hil_common.parse_elf32(bypass_path, check_ram=True)
            with self.assertRaises(ValueError):
                hil_common.parse_elf32(bypass_path, check_ram=False)

            valid_raw = build_synthetic_elf32(
                segments=[(elf32_util.PT_LOAD, 0x70100000, b"\x55" * 0x40, 0x40)]
            )
            truncated_path = Path(td) / "truncated_tc4d9.elf"
            truncated_path.write_bytes(valid_raw[:-8])
            with self.assertRaises(ValueError):
                hil_common.parse_elf32(truncated_path, check_ram=True)
            with self.assertRaises(ValueError):
                hil_common.parse_elf32(truncated_path, check_ram=False)

            valid_path = Path(td) / "valid_tc4d9.elf"
            valid_path.write_bytes(valid_raw)
            info = hil_common.parse_elf32(valid_path, check_ram=True)
            self.assertEqual(info.segments, [(0x70100000, b"\x55" * 0x40, 0x40)])

        # WinIdeaSession.write_segments must reject len(blob) > memsz before any write_memory call
        from unittest.mock import patch

        writes: list[tuple[int, bytes]] = []
        session = hil_common.WinIdeaSession(workspace="dummy.xjrf", launch=False)
        with patch.object(
            session, "write_memory", side_effect=lambda addr, data: writes.append((addr, data))
        ):
            with self.assertRaises(ValueError):
                session.write_segments(
                    [
                        (0x70100000, b"\x01\x02\x03\x04", 4),
                        (0x70037FF0, b"\xaa" * 0x100, 4),
                    ]
                )
            self.assertEqual(writes, [])

            with self.assertRaises(ValueError):
                session.write_segments([(0x70100000, b"", -1)])
            self.assertEqual(writes, [])

            session.write_segments(
                [
                    (0x70100000, b"\x01\x02\x03\x04", 8),
                    (0x70030000, b"\x05\x06", 2),
                ],
                zero_bss=True,
            )
        self.assertEqual(
            writes,
            [
                (0x70100000, b"\x01\x02\x03\x04"),
                (0x70100004, b"\x00\x00\x00\x00"),
                (0x70030000, b"\x05\x06"),
            ],
        )

    def test_hil_u2b24e_dry_run_rejects_filesz_exceeding_memsz(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            rh_bypass = Path(td) / "u2b_bypass.elf"
            rh_bypass.write_bytes(
                build_synthetic_elf32(
                    e_machine=elf32_util.EM_V800,
                    e_entry=0xFE000000,
                    e_flags=0x00301501,
                    segments=[(elf32_util.PT_LOAD, 0xFE05FFF0, b"\xaa" * 0x100, 4)],
                    symbols=[
                        ("_start", 0xFE000000, 8),
                        ("rust_main", 0xFE000008, 8),
                        ("_halt", 0xFE000010, 4),
                        ("HIL_MAILBOX", 0xFDE00000, 44),
                    ],
                )
            )
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "hil-u2b24e.py"),
                    "--elf",
                    str(rh_bypass),
                    "--mode",
                    "base",
                    "--backend",
                    "dry-run",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(proc.returncode, 0)

    def test_relocation_symbols_rel_rela_unnamed_and_out_of_range(self) -> None:
        # Positional indices in .symtab:
        # 0: STN_UNDEF (""), 1: "", 2: "__STACK_BEGIN", 3: "", 4: "__copy_table", 5: "_SMALL_DATA_"
        symbols = [
            ("", 0, 0),
            ("__STACK_BEGIN", 0x70006000, 0),
            ("", 0, 0),
            ("__copy_table", 0x80000140, 0),
            ("_SMALL_DATA_", 0x70000000, 0),
        ]
        rel_entries = b"".join(
            [
                struct.pack("<II", 0x00, (0 << 8) | 1),   # STN_UNDEF -> ignored
                struct.pack("<II", 0x04, (1 << 8) | 1),   # unnamed entry -> ignored
                struct.pack("<II", 0x08, (2 << 8) | 1),   # __STACK_BEGIN
                struct.pack("<II", 0x0C, (99 << 8) | 1),  # out-of-range -> ignored
            ]
        )
        rela_entries = b"".join(
            [
                struct.pack("<IIi", 0x10, (3 << 8) | 2, 0),    # unnamed entry -> ignored
                struct.pack("<IIi", 0x14, (4 << 8) | 2, 4),    # __copy_table
                struct.pack("<IIi", 0x18, (5 << 8) | 2, -4),   # _SMALL_DATA_
                struct.pack("<IIi", 0x1C, (42 << 8) | 2, 0),   # out-of-range -> ignored
            ]
        )
        raw = build_synthetic_elf32(
            symbols=symbols,
            relocations=[
                (".rel.text", elf32_util.SHT_REL, rel_entries, elf32_util.ELF32_REL_SIZE),
                (".rela.text", elf32_util.SHT_RELA, rela_entries, 12),
            ],
        )
        elf = elf32_util.parse_elf32_bytes(raw)
        self.assertEqual(
            elf.relocation_symbols(),
            {"__STACK_BEGIN", "__copy_table", "_SMALL_DATA_"},
        )
        self.assertEqual(
            elf.symbols(),
            {
                "__STACK_BEGIN": 0x70006000,
                "__copy_table": 0x80000140,
                "_SMALL_DATA_": 0x70000000,
            },
        )

    def test_relocation_symbols_truncated_and_malformed_tables(self) -> None:
        # 1. Relocation section with trailing partial entry (12 bytes for entsize=8)
        rel_partial = struct.pack("<II", 0x0, (1 << 8) | 1) + b"\xaa\xbb\xcc\xdd"
        raw_partial = build_synthetic_elf32(
            symbols=[("alpha", 0x1000, 4)],
            relocations=[(".rel.text", elf32_util.SHT_REL, rel_partial, 8)],
        )
        self.assertEqual(
            elf32_util.parse_elf32_bytes(raw_partial).relocation_symbols(),
            {"alpha"},
        )

        # 2. Relocation section whose sh_offset + sh_size extends beyond EOF
        raw_eof = bytearray(
            build_synthetic_elf32(
                symbols=[("beta", 0x2000, 4)],
                relocations=[
                    (
                        ".rela.text",
                        elf32_util.SHT_RELA,
                        struct.pack("<IIi", 0x0, (1 << 8) | 1, 0),
                        12,
                    )
                ],
            )
        )
        elf_eof = elf32_util.parse_elf32_bytes(bytes(raw_eof))
        shdrs = elf_eof.section_headers()
        rela_idx = next(i for i, s in enumerate(shdrs) if s.name == ".rela.text")
        shdr_off = elf_eof.e_shoff + rela_idx * elf_eof.e_shentsize
        # Inflate sh_size far past end of file
        struct.pack_into("<I", raw_eof, shdr_off + 20, 0x10000)
        self.assertEqual(
            elf32_util.parse_elf32_bytes(bytes(raw_eof)).relocation_symbols(),
            {"beta"},
        )

        # 3. Truncated symtab whose sh_size extends past EOF
        raw_trunc_sym = bytearray(
            build_synthetic_elf32(
                symbols=[("gamma", 0x3000, 4)],
                relocations=[
                    (
                        ".rel.text",
                        elf32_util.SHT_REL,
                        struct.pack("<II", 0x0, (1 << 8) | 1)
                        + struct.pack("<II", 0x4, (5 << 8) | 1),
                        8,
                    )
                ],
            )
        )
        elf_ts = elf32_util.parse_elf32_bytes(bytes(raw_trunc_sym))
        sym_idx = next(i for i, s in enumerate(elf_ts.section_headers()) if s.name == ".symtab")
        sym_shdr_off = elf_ts.e_shoff + sym_idx * elf_ts.e_shentsize
        struct.pack_into("<I", raw_trunc_sym, sym_shdr_off + 20, 0x10000)
        self.assertEqual(
            elf32_util.parse_elf32_bytes(bytes(raw_trunc_sym)).relocation_symbols(),
            {"gamma"},
        )

        # 4. Invalid sh_entsize (< ELF32_REL_SIZE) and invalid sh_link skipped safely
        raw_bad_entsize = build_synthetic_elf32(
            symbols=[("delta", 0x4000, 4)],
            relocations=[(".rel.text", elf32_util.SHT_REL, b"\x00" * 8, 4)],
        )
        self.assertEqual(
            elf32_util.parse_elf32_bytes(raw_bad_entsize).relocation_symbols(),
            set(),
        )

        raw_bad_link = bytearray(
            build_synthetic_elf32(
                symbols=[("delta", 0x4000, 4)],
                relocations=[
                    (".rel.text", elf32_util.SHT_REL, struct.pack("<II", 0, 1 << 8), 8)
                ],
            )
        )
        elf_bl = elf32_util.parse_elf32_bytes(bytes(raw_bad_link))
        rel_idx = next(i for i, s in enumerate(elf_bl.section_headers()) if s.name == ".rel.text")
        rel_shdr_off = elf_bl.e_shoff + rel_idx * elf_bl.e_shentsize
        struct.pack_into("<I", raw_bad_link, rel_shdr_off + 24, 999)  # sh_link out of range
        self.assertEqual(
            elf32_util.parse_elf32_bytes(bytes(raw_bad_link)).relocation_symbols(),
            set(),
        )

    def test_verify_tricore_flash_elf_migration(self) -> None:
        spec = importlib.util.spec_from_file_location(
            "verify_tricore_flash_elf",
            SCRIPTS_DIR / "verify-tricore-flash-elf.py",
        )
        assert spec and spec.loader
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)

        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            elf_bytes, dis_text = mod._build_synthetic_elf()
            elf_p = td / "flash.elf"
            dis_p = td / "flash.dis"
            elf_p.write_bytes(elf_bytes)
            dis_p.write_text(dis_text, encoding="utf-8")

            # Invalid ELF input must raise AssertionError (boundary conversion from ValueError)
            bad_p = td / "bad.elf"
            bad_p.write_bytes(b"not-an-elf")
            with self.assertRaises(AssertionError):
                mod.verify_flash_elf(bad_p, dis_p)

            # Startup object with all REQUIRED_START_RELOCS via SHT_RELA passes CLI and API
            req_syms = [(name, 0, 0) for name in mod.REQUIRED_START_RELOCS]
            rela_all = b"".join(
                struct.pack("<IIi", i * 4, ((i + 1) << 8) | 1, 0)
                for i in range(len(req_syms))
            )
            obj_ok = td / "start_ok.o"
            obj_ok.write_bytes(
                build_synthetic_elf32(
                    e_type=1,
                    symbols=req_syms,
                    relocations=[(".rela.text", elf32_util.SHT_RELA, rela_all, 12)],
                )
            )
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "verify-tricore-flash-elf.py"),
                    "--elf",
                    str(elf_p),
                    "--dis",
                    str(dis_p),
                    "--obj",
                    str(obj_ok),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr + proc.stdout)
            self.assertIn(f"[verify-tricore-flash-elf] PASS: {elf_p}", proc.stdout)

            # Startup object missing one relocation must fail with AssertionError
            rela_missing = b"".join(
                struct.pack("<IIi", i * 4, ((i + 1) << 8) | 1, 0)
                for i in range(len(req_syms) - 1)
            )
            obj_bad = td / "start_missing.o"
            obj_bad.write_bytes(
                build_synthetic_elf32(
                    e_type=1,
                    symbols=req_syms,
                    relocations=[(".rela.text", elf32_util.SHT_RELA, rela_missing, 12)],
                )
            )
            with self.assertRaises(AssertionError):
                mod.verify_flash_elf(elf_p, dis_p, obj_bad)

    def test_verify_tricore_flash_elf_optimize_and_cli_errors(self) -> None:
        script = SCRIPTS_DIR / "verify-tricore-flash-elf.py"
        spec = importlib.util.spec_from_file_location("verify_tricore_flash_elf_opt", script)
        assert spec and spec.loader
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)

        # 1. Self-test must pass under python -O (asserts stripped)
        proc_opt = subprocess.run(
            [sys.executable, "-O", str(script), "--self-test"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc_opt.returncode, 0, msg=proc_opt.stderr + proc_opt.stdout)
        self.assertIn("verify-tricore-flash-elf.py --self-test PASS", proc_opt.stdout)

        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            elf_bytes, dis_text = mod._build_synthetic_elf()
            elf_p = td / "good.elf"
            dis_p = td / "good.dis"
            elf_p.write_bytes(elf_bytes)
            dis_p.write_text(dis_text, encoding="utf-8")

            # 2. Truncated .copy_sec / .clear_sec raise VerificationError, not struct.error
            for sec_name, bad_size, expected_msg in (
                (".copy_sec", 10, "multiple of 12"),
                (".clear_sec", 6, "multiple of 8"),
            ):
                raw = bytearray(elf_bytes)
                parsed = elf32_util.parse_elf32_bytes(bytes(raw))
                sec_idx = next(i for i, s in enumerate(parsed.section_headers()) if s.name == sec_name)
                shdr_off = parsed.e_shoff + sec_idx * parsed.e_shentsize
                struct.pack_into("<I", raw, shdr_off + 20, bad_size)  # sh_size
                trunc_p = td / f"trunc_{sec_name.lstrip('.')}.elf"
                trunc_p.write_bytes(bytes(raw))
                with self.assertRaises(mod.VerificationError) as ctx:
                    mod.verify_flash_elf(trunc_p, dis_p, require_bmhd=True)
                self.assertIsInstance(ctx.exception, AssertionError)
                self.assertIn(expected_msg, str(ctx.exception))

            # 3. CLI failures report ERROR: on stderr with exit code 1 and no Traceback
            bad_elf_bytes, bad_dis_text = mod._build_synthetic_elf(corrupt="bad_bmhd_crc")
            corrupt_elf_p = td / "corrupt.elf"
            corrupt_dis_p = td / "corrupt.dis"
            corrupt_elf_p.write_bytes(bad_elf_bytes)
            corrupt_dis_p.write_text(bad_dis_text, encoding="utf-8")

            bad_json_p = td / "bad_manifest.json"
            bad_json_p.write_text("{malformed json", encoding="utf-8")
            array_json_p = td / "array_manifest.json"
            array_json_p.write_text("[]", encoding="utf-8")
            scalar_json_p = td / "scalar_manifest.json"
            scalar_json_p.write_text("42", encoding="utf-8")

            for manifest_p, expected_type in (
                (array_json_p, "list"),
                (scalar_json_p, "int"),
            ):
                with self.assertRaises(mod.VerificationError) as ctx:
                    mod.verify_flash_elf(elf_p, dis_p, crc_manifest=manifest_p)
                self.assertIn(expected_type, str(ctx.exception))

            cli_failure_cases = [
                (
                    "corrupt ELF under -O",
                    [
                        sys.executable,
                        "-O",
                        str(script),
                        "--elf",
                        str(corrupt_elf_p),
                        "--dis",
                        str(corrupt_dis_p),
                        "--require-bmhd",
                    ],
                ),
                (
                    "missing file path",
                    [
                        sys.executable,
                        str(script),
                        "--elf",
                        str(td / "does_not_exist.elf"),
                        "--dis",
                        str(dis_p),
                    ],
                ),
                (
                    "malformed JSON crc-manifest",
                    [
                        sys.executable,
                        str(script),
                        "--elf",
                        str(elf_p),
                        "--dis",
                        str(dis_p),
                        "--crc-manifest",
                        str(bad_json_p),
                    ],
                ),
                (
                    "array JSON crc-manifest",
                    [
                        sys.executable,
                        str(script),
                        "--elf",
                        str(elf_p),
                        "--dis",
                        str(dis_p),
                        "--crc-manifest",
                        str(array_json_p),
                    ],
                ),
                (
                    "scalar JSON crc-manifest",
                    [
                        sys.executable,
                        str(script),
                        "--elf",
                        str(elf_p),
                        "--dis",
                        str(dis_p),
                        "--crc-manifest",
                        str(scalar_json_p),
                    ],
                ),
            ]
            for label, cmd in cli_failure_cases:
                with self.subTest(case=label):
                    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
                    self.assertEqual(proc.returncode, 1, msg=proc.stderr + proc.stdout)
                    self.assertIn("ERROR:", proc.stderr)
                    self.assertNotIn("Traceback", proc.stderr)
                    self.assertNotIn("Traceback", proc.stdout)

    def test_symbol_bindings_constants_and_filters(self) -> None:
        self.assertEqual(elf32_util.STB_LOCAL, 0)
        self.assertEqual(elf32_util.STB_GLOBAL, 1)
        self.assertEqual(elf32_util.STB_WEAK, 2)

        raw = build_synthetic_elf32(
            symbols=[
                ("local_obj", 0x1000, 4, (elf32_util.STB_LOCAL << 4) | 1),
                ("global_fn", 0x2000, 16, (elf32_util.STB_GLOBAL << 4) | 2),
                ("_weak_handler", 0x3000, 8, (elf32_util.STB_WEAK << 4) | 0),
                ("_weak_other", 0x3008, 8, (elf32_util.STB_WEAK << 4) | 2),
            ]
        )
        elf = elf32_util.parse_elf32_bytes(raw)

        self.assertEqual(
            elf.symbol_bindings(),
            {
                "local_obj": elf32_util.STB_LOCAL,
                "global_fn": elf32_util.STB_GLOBAL,
                "_weak_handler": elf32_util.STB_WEAK,
                "_weak_other": elf32_util.STB_WEAK,
            },
        )
        self.assertEqual(
            elf.symbol_bindings(["local_obj", "_weak_handler", "missing"]),
            {
                "local_obj": elf32_util.STB_LOCAL,
                "_weak_handler": elf32_util.STB_WEAK,
            },
        )
        self.assertEqual(
            elf.symbol_bindings(predicate=lambda n: n.startswith("_weak_")),
            {
                "_weak_handler": elf32_util.STB_WEAK,
                "_weak_other": elf32_util.STB_WEAK,
            },
        )
        self.assertEqual(
            elf.symbol_bindings(
                ["_weak_handler", "global_fn"],
                predicate=lambda n: n.startswith("_"),
            ),
            {"_weak_handler": elf32_util.STB_WEAK},
        )

        # ELF without SHT_SYMTAB returns empty dict
        elf_empty = elf32_util.parse_elf32_bytes(build_synthetic_elf32())
        self.assertEqual(elf_empty.symbol_bindings(), {})

    def test_startup_parity_migration(self) -> None:
        spec = importlib.util.spec_from_file_location(
            "test_startup_parity",
            SCRIPTS_DIR / "test-startup-parity.py",
        )
        assert spec and spec.loader
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)

        for removed_attr in (
            "PT_LOAD",
            "SHT_SYMTAB",
            "SHT_REL",
            "SHT_RELA",
            "STB_WEAK",
            "_cstr",
            "parse_elf32",
            "_in_any_range",
        ):
            self.assertFalse(
                hasattr(mod, removed_attr),
                f"Expected {removed_attr} to be removed from test-startup-parity.py",
            )

        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)

            # Invalid ELF magic must raise AssertionError (boundary conversion from ValueError)
            bad_p = td / "bad.elf"
            bad_p.write_bytes(b"not-an-elf")
            with self.assertRaises(AssertionError):
                mod._parse_elf32_checked(bad_p)

            # Truncated section header table must also raise AssertionError
            valid_raw = build_synthetic_elf32(
                sections=[(".text", 1, b"\x00\x00\x00\x00")],
            )
            trunc_p = td / "trunc.elf"
            trunc_p.write_bytes(valid_raw[:-8])
            with self.assertRaises(AssertionError):
                mod._parse_elf32_checked(trunc_p)

            # Clear and copy table extractors work on Elf32 instances
            clear_blob = struct.pack("<IIII", 0x70000000, 16, 0xFFFFFFFF, 0xFFFFFFFF)
            copy_blob = struct.pack(
                "<IIIIII", 0x80001000, 0x70000100, 32, 0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF
            )
            tables_p = td / "tables.elf"
            tables_p.write_bytes(
                build_synthetic_elf32(
                    sections=[
                        (".clear_sec", 1, clear_blob),
                        (".copy_sec", 1, copy_blob),
                    ],
                )
            )
            parsed = mod._parse_elf32_checked(tables_p)
            self.assertIsInstance(parsed, elf32_util.Elf32)
            self.assertEqual(mod._extract_clear_table(parsed), {0x70000000: 16})
            self.assertEqual(mod._extract_copy_table(parsed), {0x70000100: (0x80001000, 32)})

            # Missing terminator raises AssertionError
            bad_clear_p = td / "bad_clear.elf"
            bad_clear_p.write_bytes(
                build_synthetic_elf32(
                    sections=[(".clear_sec", 1, struct.pack("<II", 0x70000000, 16))],
                )
            )
            with self.assertRaises(AssertionError):
                mod._extract_clear_table(mod._parse_elf32_checked(bad_clear_p))

        proc = subprocess.run(
            [sys.executable, str(SCRIPTS_DIR / "test-startup-parity.py"), "--static-only"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, msg=proc.stderr + proc.stdout)
        self.assertIn("[startup-parity] Static contract checks + mutation self-tests PASS", proc.stdout)


class TestElf32CrcPatching(unittest.TestCase):
    def test_crc_standard_check_vectors(self) -> None:
        vec = b"123456789"
        expected = {
            "crc32": (0xCBF43926, 4),
            "crc32_ieee": (0xCBF43926, 4),
            "crc32c": (0xE3069283, 4),
            "crc16": (0x29B1, 2),
            "crc16_ccitt": (0x29B1, 2),
            "crc16_xmodem": (0x31C3, 2),
            "crc16_modbus": (0x4B37, 2),
        }
        for alg, exp in expected.items():
            with self.subTest(algorithm=alg):
                self.assertEqual(elf32_util.compute_crc(alg, vec), exp)

        with self.assertRaises(ValueError):
            elf32_util.compute_crc("unknown_crc_alg", vec)

    def test_patch_crc_inplace_output_verify_and_exclude_self(self) -> None:
        import json

        base = 0x80000000
        # Payload: 16 bytes of data, 4-byte CRC32 slot at +16, 4-byte CRC16+inv slot at +20
        payload = b"123456789" + b"\xaa" * 7 + b"\x00" * 8
        raw_elf = build_synthetic_elf32(
            e_entry=base,
            segments=[(elf32_util.PT_LOAD, base, payload, len(payload))],
            symbols=[
                ("__RANGE_START", base, 0),
                ("__RANGE_END", base + 9, 0),
                ("__CRC32_SLOT", base + 16, 4),
                ("__CRC16_INV_SLOT", base + 20, 4),
            ],
        )

        manifest = {
            "version": 1,
            "source": "unit.lsl",
            "checksums": [
                {
                    "name": "crc32_sym_range",
                    "symbol": "__CRC32_SLOT",
                    "algorithm": "crc32",
                    "start": "__RANGE_START",
                    "end": "__RANGE_END",
                    "fill": 0xFF,
                    "byteorder": "little",
                    "invert": False,
                    "exclude_self": True,
                },
                {
                    "name": "crc16_self_inside",
                    "symbol": "__CRC16_INV_SLOT",
                    "algorithm": "crc16_ccitt",
                    "start": f"0x{base:08X}",
                    "end": f"0x{base + 24:08X}",
                    "fill": 0xFF,
                    "byteorder": "little",
                    "invert": True,
                    "exclude_self": True,
                },
            ],
        }

        # Unpatched ELF fails --verify
        with self.assertRaises(ValueError):
            elf32_util.patch_elf32_crcs(raw_elf, manifest, verify_only=True)

        patched, results = elf32_util.patch_elf32_crcs(raw_elf, manifest)
        self.assertEqual(len(results), 2)
        self.assertEqual(results[0]["crc"], 0xCBF43926)
        self.assertEqual(results[1]["inverted_crc"], (~int(results[1]["crc"])) & 0xFFFF)  # type: ignore[arg-type]

        # Patched ELF passes --verify
        _, verify_res = elf32_util.patch_elf32_crcs(patched, manifest, verify_only=True)
        self.assertEqual(verify_res[0]["crc"], 0xCBF43926)

        # CLI test: -o output, in-place, and --verify
        with tempfile.TemporaryDirectory() as td:
            td_p = Path(td)
            elf_in = td_p / "in.elf"
            elf_out = td_p / "out.elf"
            man_p = td_p / "in.crc.json"
            elf_in.write_bytes(raw_elf)
            man_p.write_text(json.dumps(manifest), encoding="utf-8")

            # -o writes patched ELF without altering input
            proc_out = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "elf32_util.py"),
                    "patch-crc",
                    str(elf_in),
                    "--manifest",
                    str(man_p),
                    "-o",
                    str(elf_out),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc_out.returncode, 0, msg=proc_out.stderr)
            self.assertEqual(elf_in.read_bytes(), raw_elf)
            self.assertEqual(elf_out.read_bytes(), patched)

            # --verify on output passes, on untouched input fails
            proc_v_ok = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "elf32_util.py"),
                    "patch-crc",
                    str(elf_out),
                    "--manifest",
                    str(man_p),
                    "--verify",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc_v_ok.returncode, 0, msg=proc_v_ok.stderr)

            proc_v_fail = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "elf32_util.py"),
                    "patch-crc",
                    str(elf_in),
                    "--manifest",
                    str(man_p),
                    "--verify",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(proc_v_fail.returncode, 0)

            # In-place patch updates elf_in directly
            proc_inplace = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "elf32_util.py"),
                    "patch-crc",
                    str(elf_in),
                    "--manifest",
                    str(man_p),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc_inplace.returncode, 0, msg=proc_inplace.stderr)
            self.assertEqual(elf_in.read_bytes(), patched)

    def test_read_paddr_range_bounds_and_edge_cases(self) -> None:
        top_base = 0xFFFF_FFF0
        top_payload = b"\x11\x22\x33\x44"
        raw_elf = build_synthetic_elf32(
            e_entry=top_base,
            segments=[(elf32_util.PT_LOAD, top_base, top_payload, len(top_payload))],
        )
        elf = elf32_util.parse_elf32_bytes(raw_elf)

        # Empty 0-byte range is valid (including at the 32-bit ceiling).
        self.assertEqual(elf.read_paddr_range(0x8000_0000, 0x8000_0000), b"")
        self.assertEqual(elf.read_paddr_range(0x1_0000_0000, 0x1_0000_0000), b"")

        # Exact 32-bit upper boundary (end == 0x1_0000_0000) succeeds when within max_length.
        data = elf.read_paddr_range(top_base, 0x1_0000_0000, fill=0xAA)
        self.assertEqual(len(data), 16)
        self.assertEqual(data[:4], top_payload)
        self.assertEqual(data[4:], b"\xaa" * 12)

        # Wide 4 GiB span fails fast with ValueError without allocating gigabytes of RAM.
        with self.assertRaisesRegex(ValueError, "exceeds maximum allowed span"):
            elf.read_paddr_range(0x0000_0000, 0xFFFF_FFFF)

        # Exceeding 32-bit address space is rejected even for small spans.
        with self.assertRaisesRegex(ValueError, "32-bit address space"):
            elf.read_paddr_range(0xFFFF_FFF0, 0x1_0000_0001)

        # Default and custom max_length bounds are enforced.
        with self.assertRaisesRegex(ValueError, "exceeds maximum allowed span"):
            elf.read_paddr_range(0x8000_0000, 0x8000_0000 + elf32_util.MAX_PADDR_RANGE_BYTES + 1)
        with self.assertRaisesRegex(ValueError, "exceeds maximum allowed span"):
            elf.read_paddr_range(0x8000_0000, 0x8000_0000 + 17, max_length=16)
        self.assertEqual(len(elf.read_paddr_range(top_base, top_base + 16, max_length=16)), 16)

        # Negative and non-integer / boolean inputs raise ValueError.
        for bad_args in (
            (-1, 0),
            (0x8000_0010, 0x8000_0000),
            (True, 4),
            (0, False),
            (0.0, 4),
        ):
            with self.subTest(bad_args=bad_args):
                with self.assertRaises(ValueError):
                    elf.read_paddr_range(*bad_args)  # type: ignore[arg-type]

        for bad_max in (-1, True, 16.5, "16"):
            with self.subTest(bad_max=bad_max):
                with self.assertRaises(ValueError):
                    elf.read_paddr_range(top_base, top_base + 4, max_length=bad_max)  # type: ignore[arg-type]

        for bad_fill in (-1, 256, True, "0xff"):
            with self.subTest(bad_fill=bad_fill):
                with self.assertRaises(ValueError):
                    elf.read_paddr_range(top_base, top_base + 4, fill=bad_fill)  # type: ignore[arg-type]

    def test_patch_crc_rejects_oversized_and_invalid_ranges(self) -> None:
        import json

        base = 0x8000_0000
        payload = b"123456789" + b"\x00" * 7
        raw_elf = build_synthetic_elf32(
            e_entry=base,
            segments=[(elf32_util.PT_LOAD, base, payload, len(payload))],
            symbols=[
                ("__RANGE_START", 0x0000_0000, 0),
                ("__RANGE_END", 0xFFFF_FFFF, 0),
                ("__CRC32_SLOT", base + 12, 4),
            ],
        )

        def make_manifest(start: object, end: object, fill: object = 0xFF) -> dict[str, object]:
            return {
                "version": 1,
                "checksums": [
                    {
                        "name": "bad_range",
                        "symbol": "__CRC32_SLOT",
                        "algorithm": "crc32",
                        "start": start,
                        "end": end,
                        "fill": fill,
                    }
                ],
            }

        # Wide symbol range (0x00000000..0xFFFFFFFF) fails cleanly with ValueError.
        with self.assertRaisesRegex(ValueError, "exceeds maximum allowed span"):
            elf32_util.patch_elf32_crcs(
                raw_elf,
                make_manifest("__RANGE_START", "__RANGE_END"),
                verify_only=True,
            )

        # Oversized literal manifest span fails cleanly with ValueError.
        with self.assertRaisesRegex(ValueError, "exceeds maximum allowed span"):
            elf32_util.patch_elf32_crcs(
                raw_elf,
                make_manifest(base, base + elf32_util.MAX_PADDR_RANGE_BYTES + 1),
            )

        # Values above 0x1_0000_0000 fail cleanly with ValueError.
        with self.assertRaisesRegex(ValueError, "32-bit address space"):
            elf32_util.patch_elf32_crcs(
                raw_elf,
                make_manifest(0xFFFF_FF00, 0x1_0000_0001),
            )

        # Negative and non-integer manifest inputs fail cleanly with ValueError.
        for bad_start, bad_end, bad_fill in (
            (-16, base, 0xFF),
            ("-0x10", base, 0xFF),
            (True, base + 4, 0xFF),
            (base, False, 0xFF),
            (None, base + 4, 0xFF),
            (1.5, base + 4, 0xFF),
            (base, base + 4, True),
            (base, base + 4, None),
        ):
            with self.subTest(start=bad_start, end=bad_end, fill=bad_fill):
                with self.assertRaises(ValueError):
                    elf32_util.patch_elf32_crcs(
                        raw_elf,
                        make_manifest(bad_start, bad_end, bad_fill),
                    )

        # Explicit opt-in max_range_bytes controls allowed span size.
        small_manifest = make_manifest(base, base + 9)
        with self.assertRaisesRegex(ValueError, "exceeds maximum allowed span"):
            elf32_util.patch_elf32_crcs(raw_elf, small_manifest, max_range_bytes=8)
        patched, results = elf32_util.patch_elf32_crcs(raw_elf, small_manifest, max_range_bytes=9)
        self.assertEqual(results[0]["crc"], 0xCBF43926)

        # CLI patch-crc rejects wide symbol range with ERROR: and exit code 1 (no MemoryError).
        with tempfile.TemporaryDirectory() as td:
            td_p = Path(td)
            elf_p = td_p / "tiny_wide.elf"
            man_wide = td_p / "manifest_wide.json"
            man_small = td_p / "manifest_small.json"
            elf_p.write_bytes(raw_elf)
            man_wide.write_text(
                json.dumps(make_manifest("__RANGE_START", "__RANGE_END")),
                encoding="utf-8",
            )
            man_small.write_text(json.dumps(small_manifest), encoding="utf-8")

            proc_wide = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "elf32_util.py"),
                    "patch-crc",
                    str(elf_p),
                    "--manifest",
                    str(man_wide),
                    "--verify",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc_wide.returncode, 1)
            self.assertIn("ERROR:", proc_wide.stderr)
            self.assertNotIn("MemoryError", proc_wide.stderr)
            self.assertNotIn("Traceback", proc_wide.stderr)

            # CLI --max-range-bytes enforces explicit custom limits.
            proc_tight = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "elf32_util.py"),
                    "patch-crc",
                    str(elf_p),
                    "--manifest",
                    str(man_small),
                    "--max-range-bytes",
                    "8",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc_tight.returncode, 1)
            self.assertIn("ERROR:", proc_tight.stderr)

            proc_ok = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS_DIR / "elf32_util.py"),
                    "patch-crc",
                    str(elf_p),
                    "--manifest",
                    str(man_small),
                    "--max-range-bytes",
                    "9",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc_ok.returncode, 0, msg=proc_ok.stderr)
            self.assertEqual(elf_p.read_bytes(), patched)

    def test_crc_parity_with_bit_by_bit_reference(self) -> None:
        import random
        import zlib

        def ref_crc32c(data: bytes) -> int:
            crc = 0xFFFFFFFF
            for b in data:
                crc ^= b
                for _ in range(8):
                    crc = (crc >> 1) ^ 0x82F63B78 if (crc & 1) else (crc >> 1)
            return (~crc) & 0xFFFFFFFF

        def ref_crc16_msb(data: bytes, *, poly: int, init: int) -> int:
            crc = init & 0xFFFF
            for b in data:
                crc ^= b << 8
                for _ in range(8):
                    if crc & 0x8000:
                        crc = ((crc << 1) ^ poly) & 0xFFFF
                    else:
                        crc = (crc << 1) & 0xFFFF
            return crc

        def ref_crc16_lsb(data: bytes, *, poly: int, init: int) -> int:
            crc = init & 0xFFFF
            for b in data:
                crc ^= b
                for _ in range(8):
                    crc = (crc >> 1) ^ poly if (crc & 1) else (crc >> 1)
            return crc & 0xFFFF

        rng = random.Random(0x5EED1234)
        payloads = [
            b"",
            b"\x00",
            b"\xff",
            b"123456789",
            rng.randbytes(4096),
            rng.randbytes(16384),
        ]
        expected_fns = {
            "crc32": (4, lambda d: zlib.crc32(d) & 0xFFFFFFFF),
            "crc32_ieee": (4, lambda d: zlib.crc32(d) & 0xFFFFFFFF),
            "crc-32": (4, lambda d: zlib.crc32(d) & 0xFFFFFFFF),
            "ieee802.3": (4, lambda d: zlib.crc32(d) & 0xFFFFFFFF),
            "crc32c": (4, ref_crc32c),
            "crc32_castagnoli": (4, ref_crc32c),
            "crc16": (2, lambda d: ref_crc16_msb(d, poly=0x1021, init=0xFFFF)),
            "crc16_ccitt": (2, lambda d: ref_crc16_msb(d, poly=0x1021, init=0xFFFF)),
            "crc16_ccitt_false": (2, lambda d: ref_crc16_msb(d, poly=0x1021, init=0xFFFF)),
            "crc-16-ccitt": (2, lambda d: ref_crc16_msb(d, poly=0x1021, init=0xFFFF)),
            "crc16_xmodem": (2, lambda d: ref_crc16_msb(d, poly=0x1021, init=0x0000)),
            "crc16_modbus": (2, lambda d: ref_crc16_lsb(d, poly=0xA001, init=0xFFFF)),
            "crc16_ibm": (2, lambda d: ref_crc16_lsb(d, poly=0xA001, init=0xFFFF)),
        }
        self.assertEqual(set(expected_fns), set(elf32_util.CRC_ALGORITHMS))

        for payload in payloads:
            for alg, (width, ref_fn) in expected_fns.items():
                with self.subTest(algorithm=alg, length=len(payload)):
                    self.assertEqual(
                        elf32_util.compute_crc(alg, payload),
                        (ref_fn(payload), width),
                    )
            # Non-default polynomials use fallback / dynamic LUT paths cleanly
            self.assertEqual(
                elf32_util._crc16_msb(payload[:256], poly=0x8005, init=0xFFFF),
                ref_crc16_msb(payload[:256], poly=0x8005, init=0xFFFF),
            )
            self.assertEqual(
                elf32_util._crc16_lsb(payload[:256], poly=0x8408, init=0xFFFF),
                ref_crc16_lsb(payload[:256], poly=0x8408, init=0xFFFF),
            )

    def test_patch_crc_chained_entries_observe_earlier_patches(self) -> None:
        base = 0x80000000
        # 32 bytes data + 4B inner CRC32C + 2B outer CRC16-CCITT + 2B final CRC16-Modbus
        data_part = bytes(range(32))
        payload = data_part + b"\x00" * 8
        raw_elf = build_synthetic_elf32(
            e_entry=base,
            segments=[(elf32_util.PT_LOAD, base, payload, len(payload))],
            symbols=[
                ("__DATA_START", base, 0),
                ("__DATA_END", base + 32, 0),
                ("__CRC_INNER", base + 32, 4),
                ("__CRC_OUTER", base + 36, 2),
                ("__CRC_FINAL", base + 38, 2),
                ("__ALL_END", base + 40, 0),
            ],
        )
        manifest = {
            "version": 1,
            "checksums": [
                {
                    "name": "inner_crc32c",
                    "symbol": "__CRC_INNER",
                    "algorithm": "crc32c",
                    "start": "__DATA_START",
                    "end": "__DATA_END",
                    "exclude_self": True,
                },
                {
                    "name": "outer_crc16_ccitt",
                    "symbol": "__CRC_OUTER",
                    "algorithm": "crc16_ccitt",
                    "start": "__DATA_START",
                    "end": base + 38,
                    "exclude_self": True,
                },
                {
                    "name": "final_crc16_modbus",
                    "symbol": "__CRC_FINAL",
                    "algorithm": "crc16_modbus",
                    "start": "__DATA_START",
                    "end": "__ALL_END",
                    "exclude_self": True,
                },
            ],
        }

        patched, results = elf32_util.patch_elf32_crcs(raw_elf, manifest)
        self.assertEqual(len(results), 3)

        expected_inner, _ = elf32_util.compute_crc("crc32c", data_part)
        inner_bytes = expected_inner.to_bytes(4, "little")
        expected_outer, _ = elf32_util.compute_crc("crc16_ccitt", data_part + inner_bytes)
        stale_outer, _ = elf32_util.compute_crc("crc16_ccitt", data_part + b"\x00" * 4)
        self.assertNotEqual(expected_outer, stale_outer)

        outer_bytes = expected_outer.to_bytes(2, "little")
        expected_final, _ = elf32_util.compute_crc(
            "crc16_modbus", data_part + inner_bytes + outer_bytes
        )

        self.assertEqual(results[0]["crc"], expected_inner)
        self.assertEqual(results[1]["crc"], expected_outer)
        self.assertEqual(results[2]["crc"], expected_final)

        # Verification mode succeeds on patched ELF
        _, verified = elf32_util.patch_elf32_crcs(patched, manifest, verify_only=True)
        self.assertEqual([r["crc"] for r in verified], [expected_inner, expected_outer, expected_final])

        # Corrupting the first patched slot causes verification to fail
        corrupted = bytearray(patched)
        inner_off = int(results[0]["file_offset"])  # type: ignore[arg-type]
        corrupted[inner_off] ^= 0xFF
        with self.assertRaises(ValueError):
            elf32_util.patch_elf32_crcs(bytes(corrupted), manifest, verify_only=True)

    def test_patch_crc_empty_manifest_duplicate_symbols_and_errors(self) -> None:
        # Empty checksums list returns early without parsing ELF bytes
        raw_non_elf = b"not-an-elf-binary"
        out_bytes, out_res = elf32_util.patch_elf32_crcs(raw_non_elf, {"checksums": []})
        self.assertEqual(out_bytes, raw_non_elf)
        self.assertEqual(out_res, [])

        # Duplicate symbol names preserve first-match semantics of find_symbol
        base = 0x80000000
        payload = b"123456789" + b"\x00" * 15
        raw_elf = build_synthetic_elf32(
            e_entry=base,
            segments=[(elf32_util.PT_LOAD, base, payload, len(payload))],
            symbols=[
                ("__DUP_SLOT", base + 12, 4),
                ("__DUP_SLOT", base + 16, 4),
                ("__OUT_OF_RANGE", base + 0x1000, 4),
            ],
        )
        dup_manifest = {
            "checksums": [
                {
                    "name": "dup_test",
                    "symbol": "__DUP_SLOT",
                    "algorithm": "crc32",
                    "start": base,
                    "end": base + 9,
                }
            ]
        }
        patched, res = elf32_util.patch_elf32_crcs(raw_elf, dup_manifest)
        self.assertEqual(res[0]["address"], base + 12)
        elf32_util.patch_elf32_crcs(patched, dup_manifest, verify_only=True)

        # Missing symbol raises RuntimeError
        missing_sym_manifest = {
            "checksums": [
                {
                    "name": "missing_sym",
                    "symbol": "__DOES_NOT_EXIST",
                    "algorithm": "crc32",
                    "start": base,
                    "end": base + 9,
                }
            ]
        }
        with self.assertRaises(RuntimeError):
            elf32_util.patch_elf32_crcs(raw_elf, missing_sym_manifest)

        # Unmapped symbol address raises ValueError
        unmapped_manifest = {
            "checksums": [
                {
                    "name": "unmapped_sym",
                    "symbol": "__OUT_OF_RANGE",
                    "algorithm": "crc32",
                    "start": base,
                    "end": base + 9,
                }
            ]
        }
        with self.assertRaises(ValueError):
            elf32_util.patch_elf32_crcs(raw_elf, unmapped_manifest)

    def test_patch_crc_hoisted_parsing_and_speedup_regression(self) -> None:
        import random
        import time
        from unittest import mock

        # 1. Verify CRC speedup vs bit-by-bit reference on a 32 KiB payload
        data = random.Random(0xC0FFEE).randbytes(32768)

        def slow_crc32c(buf: bytes) -> int:
            crc = 0xFFFFFFFF
            for b in buf:
                crc ^= b
                for _ in range(8):
                    crc = (crc >> 1) ^ 0x82F63B78 if (crc & 1) else (crc >> 1)
            return (~crc) & 0xFFFFFFFF

        def slow_crc16_ccitt(buf: bytes) -> int:
            crc = 0xFFFF
            for b in buf:
                crc ^= b << 8
                for _ in range(8):
                    crc = ((crc << 1) ^ 0x1021) & 0xFFFF if (crc & 0x8000) else ((crc << 1) & 0xFFFF)
            return crc

        t0 = time.perf_counter()
        ref_32c = slow_crc32c(data)
        slow_32c_s = time.perf_counter() - t0

        t0 = time.perf_counter()
        fast_32c, _ = elf32_util.compute_crc("crc32c", data)
        fast_32c_s = time.perf_counter() - t0
        self.assertEqual(fast_32c, ref_32c)
        self.assertGreater(
            slow_32c_s / max(fast_32c_s, 1e-9),
            3.0,
            msg=f"Expected >=3x CRC-32C speedup (slow={slow_32c_s:.4f}s, fast={fast_32c_s:.4f}s)",
        )

        t0 = time.perf_counter()
        ref_16 = slow_crc16_ccitt(data)
        slow_16_s = time.perf_counter() - t0

        t0 = time.perf_counter()
        fast_16, _ = elf32_util.compute_crc("crc16_ccitt", data)
        fast_16_s = time.perf_counter() - t0
        self.assertEqual(fast_16, ref_16)
        self.assertGreater(
            slow_16_s / max(fast_16_s, 1e-9),
            20.0,
            msg=f"Expected >=20x CRC-16-CCITT speedup (slow={slow_16_s:.4f}s, fast={fast_16_s:.4f}s)",
        )

        # 2. Verify Elf32 is parsed once across multi-entry manifest and achieves hoisting speedup
        base = 0x80000000
        num_entries = 16
        payload = bytearray(256 * 1024)
        payload[:4096] = data[:4096]
        symbols: list[tuple[str, int, int]] = [
            (f"__PAD_SYM_{i:04d}", base + i * 4, 4) for i in range(512)
        ]
        entries: list[dict[str, object]] = []
        algs = ("crc32c", "crc16_ccitt", "crc16_xmodem", "crc16_modbus")
        for i in range(num_entries):
            slot_addr = base + 0x2000 + i * 8
            start_sym = f"__R_START_{i}"
            end_sym = f"__R_END_{i}"
            slot_sym = f"__SLOT_{i}"
            symbols.extend(
                [
                    (start_sym, base + i * 64, 0),
                    (end_sym, base + (i + 1) * 64, 0),
                    (slot_sym, slot_addr, 4),
                ]
            )
            entries.append(
                {
                    "name": f"entry_{i}",
                    "symbol": slot_sym,
                    "algorithm": algs[i % len(algs)],
                    "start": start_sym,
                    "end": end_sym,
                }
            )
        raw_elf = build_synthetic_elf32(
            e_entry=base,
            segments=[(elf32_util.PT_LOAD, base, bytes(payload), len(payload))],
            symbols=symbols,
        )
        manifest = {"version": 1, "checksums": entries}

        with mock.patch.object(elf32_util, "Elf32", wraps=elf32_util.Elf32) as elf_cls:
            patched_batched, res_batched = elf32_util.patch_elf32_crcs(raw_elf, manifest)
            self.assertEqual(elf_cls.call_count, 1)
        self.assertEqual(len(res_batched), num_entries)

        # Compare batched multi-entry call vs per-entry re-parsing
        t0 = time.perf_counter()
        patched_batched, _ = elf32_util.patch_elf32_crcs(raw_elf, manifest)
        batched_s = time.perf_counter() - t0

        t0 = time.perf_counter()
        cur = raw_elf
        for e in entries:
            cur, _ = elf32_util.patch_elf32_crcs(cur, {"version": 1, "checksums": [e]})
        per_entry_s = time.perf_counter() - t0

        self.assertEqual(patched_batched, cur)
        self.assertGreater(
            per_entry_s / max(batched_s, 1e-9),
            3.0,
            msg=f"Expected >=3x hoisted parsing speedup (per_entry={per_entry_s:.4f}s, batched={batched_s:.4f}s)",
        )


class TestCheckSymbol(unittest.TestCase):
    def test_rh850_atomic64_locks_in_cluster_ram_passes(self) -> None:
        raw = build_synthetic_elf32(
            e_machine=elf32_util.EM_V800,
            e_entry=0x00000000,
            sections=[
                (".bss", 8, b""),
                (".shared_bss", 8, b""),
            ],
            symbols=[
                ("_ZN17rustauto_atomic645LOCKS17h0123456789abcdefE", 0xFE000000, 64, 0x01, 2),
            ],
        )
        with tempfile.TemporaryDirectory(prefix="rustauto-check-sym-") as td:
            elf_path = Path(td) / "rh850_ok.elf"
            elf_path.write_bytes(raw)
            rc = elf32_util.main(
                [
                    "check-symbol",
                    str(elf_path),
                    "--pattern",
                    r"rustauto_atomic64.*LOCKS",
                    "--min",
                    "0xFE000000",
                    "--range",
                    "0xFE000000:0xFE060000",
                    "--section",
                    ".shared_bss",
                    "--machine",
                    str(elf32_util.EM_V800),
                ]
            )
            self.assertEqual(rc, 0)

    def test_rh850_atomic64_locks_in_local_ram_fails(self) -> None:
        raw = build_synthetic_elf32(
            e_machine=elf32_util.EM_V800,
            e_entry=0x00000000,
            sections=[
                (".bss", 8, b""),
                (".shared_bss", 8, b""),
            ],
            symbols=[
                ("_ZN17rustauto_atomic645LOCKS17h0123456789abcdefE", 0xFDE00100, 64, 0x01, 1),
            ],
        )
        with tempfile.TemporaryDirectory(prefix="rustauto-check-sym-") as td:
            elf_path = Path(td) / "rh850_bad.elf"
            elf_path.write_bytes(raw)
            rc_range = elf32_util.main(
                [
                    "check-symbol",
                    str(elf_path),
                    "--pattern",
                    r"rustauto_atomic64.*LOCKS",
                    "--min",
                    "0xFE000000",
                ]
            )
            self.assertNotEqual(rc_range, 0)
            rc_sec = elf32_util.main(
                [
                    "check-symbol",
                    str(elf_path),
                    "--pattern",
                    r"rustauto_atomic64.*LOCKS",
                    "--section",
                    ".shared_bss",
                ]
            )
            self.assertNotEqual(rc_sec, 0)

    def test_missing_symbol_fails(self) -> None:
        raw = build_synthetic_elf32(
            e_machine=elf32_util.EM_V800,
            e_entry=0x00000000,
            sections=[(".shared_bss", 8, b"")],
            symbols=[("other_sym", 0xFE000000, 4, 0x11, 1)],
        )
        with tempfile.TemporaryDirectory(prefix="rustauto-check-sym-") as td:
            elf_path = Path(td) / "rh850_missing.elf"
            elf_path.write_bytes(raw)
            rc = elf32_util.main(
                [
                    "check-symbol",
                    str(elf_path),
                    "--pattern",
                    r"rustauto_atomic64.*LOCKS",
                    "--min",
                    "0xFE000000",
                ]
            )
            self.assertNotEqual(rc, 0)


class TestBuildElf32(unittest.TestCase):
    def test_exec_distinct_vma_lma_segment_backed_and_nobits(self) -> None:
        raw = elf32_util.build_elf32(
            e_type=elf32_util.ET_EXEC,
            e_machine=elf32_util.EM_TRICORE,
            e_entry=0x80000000,
            e_flags=0x00080000,
            segments=(
                elf32_util.Elf32SegmentSpec(
                    p_vaddr=0x70000000,
                    p_paddr=0x80002000,
                    data=b"\x11\x22\x33\x44\x55\x66\x77\x88",
                    p_memsz=16,
                    p_flags=elf32_util.PF_R | elf32_util.PF_W,
                    p_align=8,
                ),
            ),
            sections=(
                elf32_util.Elf32SectionSpec(
                    name=".sdata",
                    sh_flags=elf32_util.SHF_ALLOC | elf32_util.SHF_WRITE,
                    sh_addr=0x70000000,
                    sh_size=4,
                    sh_addralign=4,
                    segment_index=0,
                    segment_offset=0,
                ),
                elf32_util.Elf32SectionSpec(
                    name=".data",
                    sh_flags=elf32_util.SHF_ALLOC | elf32_util.SHF_WRITE,
                    sh_addr=0x70000004,
                    sh_size=4,
                    sh_addralign=4,
                    segment_index=0,
                    segment_offset=4,
                ),
                elf32_util.Elf32SectionSpec(
                    name=".bss",
                    sh_type=elf32_util.SHT_NOBITS,
                    sh_flags=elf32_util.SHF_ALLOC | elf32_util.SHF_WRITE,
                    sh_addr=0x70000008,
                    sh_size=64,
                    sh_addralign=16,
                ),
            ),
        )
        elf = elf32_util.parse_elf32_bytes(raw, expected_machine=elf32_util.EM_TRICORE)
        self.assertEqual(elf.e_type, elf32_util.ET_EXEC)
        self.assertEqual(elf.e_entry, 0x80000000)
        self.assertEqual(elf.e_flags, 0x00080000)

        phdrs = elf.program_headers()
        self.assertEqual(len(phdrs), 1)
        ph = phdrs[0]
        self.assertEqual(ph.p_vaddr, 0x70000000)
        self.assertEqual(ph.p_paddr, 0x80002000)
        self.assertEqual(ph.p_filesz, 8)
        self.assertEqual(ph.p_memsz, 16)
        self.assertEqual(ph.p_flags, elf32_util.PF_R | elf32_util.PF_W)
        self.assertEqual(ph.p_align, 8)

        secs = {s.name: s for s in elf.section_headers() if s.name}
        self.assertEqual(secs[".sdata"].sh_offset, ph.p_offset)
        self.assertEqual(secs[".data"].sh_offset, ph.p_offset + 4)
        self.assertEqual(elf.section_bytes(".sdata"), b"\x11\x22\x33\x44")
        self.assertEqual(elf.section_bytes(".data"), b"\x55\x66\x77\x88")
        self.assertEqual(secs[".bss"].sh_type, elf32_util.SHT_NOBITS)
        self.assertEqual(secs[".bss"].sh_offset, 0)
        self.assertEqual(secs[".bss"].sh_size, 64)
        self.assertEqual(secs[".bss"].sh_addralign, 16)

    def test_relocatable_symbols_and_relocations(self) -> None:
        rel_entry = struct.pack("<II", 0x4, (2 << 8) | 1)
        rela_entry = struct.pack("<IIi", 0x8, (2 << 8) | 2, -4)
        raw = elf32_util.build_elf32(
            e_type=elf32_util.ET_REL,
            e_machine=elf32_util.EM_V800,
            sections=(
                elf32_util.Elf32SectionSpec(
                    name=".text",
                    data=b"\x00" * 16,
                    sh_flags=elf32_util.SHF_ALLOC | elf32_util.SHF_EXECINSTR,
                    sh_addralign=4,
                ),
            ),
            symbols=(
                elf32_util.Elf32SymbolSpec(
                    name="local_helper",
                    st_value=0,
                    st_size=4,
                    st_info=(elf32_util.STB_LOCAL << 4) | 2,
                    st_shndx=1,
                ),
                elf32_util.Elf32SymbolSpec(
                    name="global_entry",
                    st_value=4,
                    st_size=12,
                    st_info=(elf32_util.STB_GLOBAL << 4) | 2,
                    st_shndx=1,
                ),
            ),
            relocations=(
                elf32_util.Elf32RelocationSectionSpec(
                    name=".rel.text",
                    sh_type=elf32_util.SHT_REL,
                    data=rel_entry,
                    sh_entsize=elf32_util.ELF32_REL_SIZE,
                    sh_info=1,
                ),
                elf32_util.Elf32RelocationSectionSpec(
                    name=".rela.text",
                    sh_type=elf32_util.SHT_RELA,
                    data=rela_entry,
                    sh_entsize=12,
                    sh_info=1,
                ),
            ),
        )
        elf = elf32_util.parse_elf32_bytes(raw, expected_machine=elf32_util.EM_V800)
        self.assertEqual(elf.e_type, elf32_util.ET_REL)
        self.assertEqual(elf.program_headers(), [])
        self.assertEqual(elf.symbols(), {"local_helper": 0, "global_entry": 4})

        shdrs = elf.section_headers()
        by_name = {s.name: idx for idx, s in enumerate(shdrs) if s.name}
        symtab = shdrs[by_name[".symtab"]]
        self.assertEqual(symtab.sh_link, by_name[".strtab"])
        self.assertEqual(symtab.sh_info, 2)  # STN_UNDEF (0) + local_helper (1)
        self.assertEqual(shdrs[by_name[".rel.text"]].sh_link, by_name[".symtab"])
        self.assertEqual(shdrs[by_name[".rela.text"]].sh_link, by_name[".symtab"])
        self.assertEqual(elf.section_bytes(".rel.text"), rel_entry)
        self.assertEqual(elf.section_bytes(".rela.text"), rela_entry)

    def test_malformed_header_and_invalid_segment_index(self) -> None:
        bad_magic = elf32_util.build_elf32(magic=b"NOPE")
        with self.assertRaises(ValueError):
            elf32_util.parse_elf32_bytes(bad_magic)

        bad_class = elf32_util.build_elf32(ei_class=2)
        with self.assertRaises(ValueError):
            elf32_util.parse_elf32_bytes(bad_class)

        bad_data = elf32_util.build_elf32(ei_data=2)
        with self.assertRaises(ValueError):
            elf32_util.parse_elf32_bytes(bad_data)

        with self.assertRaises(ValueError):
            elf32_util.build_elf32(
                sections=(elf32_util.Elf32SectionSpec(name=".text", segment_index=0),)
            )

        with self.assertRaises(ValueError):
            elf32_util.build_elf32(
                segments=(elf32_util.Elf32SegmentSpec(p_vaddr=0x1000, data=b"\x00" * 4),),
                sections=(
                    elf32_util.Elf32SectionSpec(name=".text", segment_index=0, segment_offset=-1),
                ),
            )


if __name__ == "__main__":
    unittest.main()
