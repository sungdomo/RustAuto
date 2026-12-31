#!/usr/bin/env python3
"""Unit tests for scripts/gen-bsp-linker-scripts.py."""

from __future__ import annotations

from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
GEN_SCRIPT = ROOT / "scripts" / "gen-bsp-linker-scripts.py"
SCRIPTS_DIR = str(ROOT / "scripts")
if SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, SCRIPTS_DIR)

import elf32_util  # noqa: E402

GENERATED_SCRIPTS = (
    "bsp/tricore-tc3xx/aurix-tc3xx-illd.ld",
    "bsp/tricore-tc4xx/aurix-tc4dx-illd.ld",
    "bsp/tricore-tc3xx/memory.x",
    "bsp/tricore-tc4xx/memory.x",
    "bsp/rh850-u2x/ram-hil-u2b.x",
    "bsp/rh850-u2x/ram-hil-u2b-std.x",
    "bsp/tricore-tc4xx/ram-hil.x",
    "bsp/tricore-tc4xx/ram-hil-std.x",
    "bsp/tricore-tc3xx/qemu-testboard.x",
    "runtime/c/ld/tricore_default.ld",
    "bsp/rh850-u2x/memory.x",
    "runtime/c/ld/rh850_default.ld",
)


class TestGenBspLinkerScripts(unittest.TestCase):
    def _run_gen(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(GEN_SCRIPT), *args],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=False,
        )

    def test_check_passes_on_clean_repo(self) -> None:
        proc = self._run_gen("--check")
        self.assertEqual(proc.returncode, 0, msg=proc.stderr + proc.stdout)
        self.assertIn("OK: all 12 generated BSP linker scripts match templates.", proc.stdout)

    def test_generated_headers_present(self) -> None:
        for rel in GENERATED_SCRIPTS:
            text = (ROOT / rel).read_text(encoding="utf-8")
            self.assertTrue(
                text.startswith("/* GENERATED FILE -- DO NOT EDIT DIRECTLY."),
                msg=f"{rel}: missing generated-file header comment",
            )
            self.assertIn("Template:   bsp/common/ld/", text, msg=f"{rel}: missing template reference")
            self.assertIn(
                "Regenerate: python3 scripts/gen-bsp-linker-scripts.py",
                text,
                msg=f"{rel}: missing regeneration command",
            )

    def test_check_detects_drift_and_write_mode_restores(self) -> None:
        with tempfile.TemporaryDirectory(prefix="rustauto-gen-ld-test-") as td:
            tmp_root = Path(td)
            shutil.copytree(ROOT / "bsp", tmp_root / "bsp")
            shutil.copytree(ROOT / "runtime" / "c" / "ld", tmp_root / "runtime" / "c" / "ld")

            # Clean copy passes --check
            clean_proc = self._run_gen("--check", "--root", str(tmp_root))
            self.assertEqual(clean_proc.returncode, 0, msg=clean_proc.stderr + clean_proc.stdout)

            # Manual edits in both bsp/ and runtime/c/ld/ trigger nonzero exit with template + regeneration command
            for rel, template_rel, old, new in (
                ("bsp/rh850-u2x/ram-hil-u2b-std.x", "bsp/common/ld/rh850-ram-hil.x.in", "24K", "32K"),
                ("runtime/c/ld/tricore_default.ld", "bsp/common/ld/tricore-qemu.x.in", "16K", "24K"),
                ("runtime/c/ld/rh850_default.ld", "bsp/common/ld/rh850-flash.x.in", "64K", "80K"),
            ):
                target = tmp_root / rel
                orig = target.read_text(encoding="utf-8")
                target.write_text(orig.replace(old, new, 1), encoding="utf-8")

                drift_proc = self._run_gen("--check", "--root", str(tmp_root))
                self.assertNotEqual(drift_proc.returncode, 0)
                self.assertIn(rel, drift_proc.stderr)
                self.assertIn(template_rel, drift_proc.stderr)
                self.assertIn("python3 scripts/gen-bsp-linker-scripts.py", drift_proc.stderr)

                # Write mode regenerates deterministically and restores exact match
                write_proc = self._run_gen("--root", str(tmp_root))
                self.assertEqual(write_proc.returncode, 0, msg=write_proc.stderr + write_proc.stdout)
                self.assertEqual(target.read_text(encoding="utf-8"), orig)

                recheck_proc = self._run_gen("--check", "--root", str(tmp_root))
                self.assertEqual(recheck_proc.returncode, 0, msg=recheck_proc.stderr + recheck_proc.stdout)

    @staticmethod
    def _find_ld_lld() -> Path | None:
        direct = shutil.which("ld.lld")
        if direct:
            return Path(direct)
        rustc = shutil.which("rustc")
        if rustc:
            proc = subprocess.run(
                [rustc, "--print", "sysroot"],
                text=True,
                capture_output=True,
                check=False,
            )
            if proc.returncode == 0:
                sysroot = Path(proc.stdout.strip())
                for candidate in sysroot.glob("lib/rustlib/*/bin/gcc-ld/ld.lld"):
                    if candidate.is_file():
                        return candidate
        return None

    @staticmethod
    def _build_minimal_elf32_relocatable(*, include_hvtab: bool) -> bytes:
        """Build a minimal 32-bit little-endian ELF relocatable object for linker-script probing."""
        sections: list[tuple[str, int, int, bytes, int]] = [
            (".text._start", 1, 0x6, b"\x90" * 32, 4),
            (".traptab_tc0", 1, 0x6, b"\x90" * 256, 256),
            (".inttab_tc0", 1, 0x6, b"\x90" * 256, 8192),
        ]
        if include_hvtab:
            sections.append((".hvtab_tc0", 1, 0x6, b"\x90" * 256, 256))
        sections.append((".text", 1, 0x6, b"\x90" * 16, 4))

        strtab = bytearray(b"\0")

        def add_str(buf: bytearray, text: str) -> int:
            off = len(buf)
            buf.extend(text.encode("ascii") + b"\0")
            return off

        start_name = add_str(strtab, "_start")
        # Section indices: 0=NULL, 1=.text._start, ...
        symtab = bytearray()
        symtab.extend(struct.pack("<IIIBBH", 0, 0, 0, 0, 0, 0))  # STN_UNDEF
        # STB_GLOBAL (1) << 4 | STT_FUNC (2) = 0x12, shndx=1 (.text._start), value=0
        symtab.extend(struct.pack("<IIIBBH", start_name, 0, 32, 0x12, 0, 1))

        shstrtab = bytearray(b"\0")
        ehdr_size = 52
        cur = ehdr_size
        payloads = bytearray()
        sh_entries: list[tuple[int, int, int, int, int, int, int, int, int, int]] = [
            (0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
        ]

        for name, sh_type, sh_flags, data, align in sections:
            name_off = add_str(shstrtab, name)
            off = cur
            payloads.extend(data)
            cur += len(data)
            sh_entries.append((name_off, sh_type, sh_flags, 0, off, len(data), 0, 0, align, 0))

        symtab_idx = len(sh_entries)
        strtab_idx = symtab_idx + 1
        shstrtab_idx = symtab_idx + 2

        symtab_name = add_str(shstrtab, ".symtab")
        strtab_name = add_str(shstrtab, ".strtab")
        shstrtab_name = add_str(shstrtab, ".shstrtab")

        sym_off = cur
        payloads.extend(symtab)
        cur += len(symtab)
        sh_entries.append((symtab_name, 2, 0, 0, sym_off, len(symtab), strtab_idx, 1, 4, 16))

        str_off = cur
        payloads.extend(strtab)
        cur += len(strtab)
        sh_entries.append((strtab_name, 3, 0, 0, str_off, len(strtab), 0, 0, 1, 0))

        shstr_off = cur
        payloads.extend(shstrtab)
        cur += len(shstrtab)
        sh_entries.append((shstrtab_name, 3, 0, 0, shstr_off, len(shstrtab), 0, 0, 1, 0))

        shoff = cur
        shdrs = b"".join(struct.pack("<IIIIIIIIII", *entry) for entry in sh_entries)
        ehdr = struct.pack(
            "<16sHHIIIIIHHHHHH",
            b"\x7fELF\x01\x01\x01" + b"\x00" * 9,
            1,  # ET_REL
            3,  # EM_386 (host-independent 32-bit probe accepted by ld.lld)
            1,
            0,
            0,
            shoff,
            0,
            ehdr_size,
            0,
            0,
            40,
            len(sh_entries),
            shstrtab_idx,
        )
        return ehdr + bytes(payloads) + shdrs

    def test_tricore_flash_scripts_place_start_at_pflash_origin(self) -> None:
        cases = (
            ("bsp/tricore-tc3xx/memory.x", "PFLASH0", False),
            ("bsp/tricore-tc4xx/memory.x", "PFLASH00", True),
        )
        ld_lld = self._find_ld_lld()

        for rel, region, has_hvtab in cases:
            text = (ROOT / rel).read_text(encoding="utf-8")
            start_m = re.search(
                rf"\.text\._start\s+ORIGIN\({region}\)\s*:\s*ALIGN\(4\)\s*\{{[^}}]*KEEP\(\*\(\.text\._start\)\)",
                text,
                re.S,
            )
            self.assertIsNotNone(start_m, msg=f"{rel}: missing .text._start at ORIGIN({region})")
            trap_pos = text.find(".traptab_tc0 : ALIGN(256)")
            int_pos = text.find(".inttab_tc0 : ALIGN(8192)")
            self.assertGreater(trap_pos, start_m.start(), msg=f"{rel}: .traptab_tc0 must follow .text._start")
            self.assertGreater(int_pos, trap_pos, msg=f"{rel}: .inttab_tc0 must follow .traptab_tc0")
            if has_hvtab:
                hv_pos = text.find(".hvtab_tc0 : ALIGN(256)")
                self.assertGreater(hv_pos, int_pos, msg=f"{rel}: .hvtab_tc0 must follow .inttab_tc0")

            if ld_lld is not None:
                with tempfile.TemporaryDirectory(prefix="rustauto-tricore-ld-probe-") as td:
                    td_path = Path(td)
                    obj_path = td_path / "probe.o"
                    elf_path = td_path / "probe.elf"
                    obj_path.write_bytes(self._build_minimal_elf32_relocatable(include_hvtab=has_hvtab))
                    proc = subprocess.run(
                        [str(ld_lld), "-T", str(ROOT / rel), "-o", str(elf_path), str(obj_path)],
                        text=True,
                        capture_output=True,
                        check=False,
                    )
                    self.assertEqual(proc.returncode, 0, msg=f"{rel}: ld.lld failed: {proc.stderr}")
                    elf = elf32_util.parse_elf32_bytes(elf_path.read_bytes(), path=str(elf_path))
                    syms = elf.symbols()
                    self.assertEqual(elf.e_entry, 0x80000000, msg=f"{rel}: e_entry != 0x80000000")
                    self.assertEqual(syms["_start"], 0x80000000, msg=f"{rel}: _start != 0x80000000")
                    self.assertGreater(syms["__TRAPTAB_CPU0"], 0x80000000)
                    self.assertEqual(syms["__TRAPTAB_CPU0"] % 256, 0)
                    self.assertGreater(syms["__INTTAB_CPU0"], syms["__TRAPTAB_CPU0"])
                    self.assertEqual(syms["__INTTAB_CPU0"] % 8192, 0)
                    if has_hvtab:
                        self.assertGreater(syms["__HVTAB_CPU0"], syms["__INTTAB_CPU0"])
                        self.assertEqual(syms["__HVTAB_CPU0"] % 256, 0)


if __name__ == "__main__":
    unittest.main()
