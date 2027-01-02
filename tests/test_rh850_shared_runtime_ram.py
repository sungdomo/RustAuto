#!/usr/bin/env python3
"""Verify RH850 shared C/C++ runtime globals land in Cluster RAM (.shared_bss/.shared_data)."""

from __future__ import annotations

from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
SCRIPTS_DIR = ROOT / "scripts"
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import elf32_util  # noqa: E402

SHT_PROGBITS = 1
SHT_NOBITS = 8

RH850_LINKER_SCRIPTS: tuple[tuple[str, bool], ...] = (
    ("bsp/rh850-u2x/memory.x", False),
    ("runtime/c/ld/rh850_default.ld", False),
    ("bsp/rh850-u2x/ram-hil-u2b.x", True),
    ("bsp/rh850-u2x/ram-hil-u2b-std.x", True),
)

_STUB_RH850_HEADER = """#ifndef _RUSTAUTO_RH850_H
#define _RUSTAUTO_RH850_H
#include <stdint.h>
static inline uint32_t __rh850_disable_and_save(void) { return 0u; }
static inline void __rh850_restore(uint32_t state) { (void)state; }
#endif
"""

_DRIVER_C = """#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#include "rustauto_mutex_abi.h"
#include "rustauto_profile.h"

extern volatile uint32_t _rustauto_rtt_dropped;
extern int *__errno_location(void);
extern int __cxa_guard_acquire(uint64_t *guard);
extern void __cxa_guard_release(uint64_t *guard);
extern int __cxa_atexit(void (*fn)(void *), void *arg, void *dso);
extern void __cxa_finalize(void *dso);
extern void (*_ZSt13set_terminatePFvvE)(void (*)(void));
extern uint64_t __atomic_fetch_add_8(volatile uint64_t *ptr, uint64_t val, int memorder);

static void dummy_atexit(void *arg) { (void)arg; }
static void dummy_terminate(void) {}
uint64_t __udivdi3(uint64_t a, uint64_t b) { return b ? a : 0u; }
int64_t __divdi3(int64_t a, int64_t b) { return b ? a : 0; }
uint64_t __umoddi3(uint64_t a, uint64_t b) { return b ? 0u : a; }
int64_t __moddi3(int64_t a, int64_t b) { return b ? 0 : a; }

void _start(void) __attribute__((section(".text._start")));
void _start(void) {
  void *p = malloc(32u);
  if (p)
    free(p);
  srand(42u);
  volatile int r = rand();
  (void)r;

  putchar('A');
  volatile int ch = getchar();
  (void)ch;
  volatile uint32_t dropped = _rustauto_rtt_dropped;
  (void)dropped;
  volatile int max_up = _SEGGER_RTT.MaxNumUpBuffers;
  (void)max_up;

  _ZSt13set_terminatePFvvE(dummy_terminate);
  uint64_t guard = 0u;
  if (__cxa_guard_acquire(&guard))
    __cxa_guard_release(&guard);
  __cxa_atexit(dummy_atexit, NULL, NULL);
  __cxa_finalize(NULL);

  uint8_t prof_buf[64];
  size_t prof_written = 0u;
  volatile int prof_rc = rustauto_profile_write_buffer(prof_buf, sizeof(prof_buf), &prof_written);
  (void)prof_rc;

  volatile int *errp = __errno_location();
  *errp = 0;

  struct _rustauto_mutex_t m = {0u};
  _rustauto_mutex_lock(&m);
  _rustauto_mutex_unlock(&m);

  volatile uint64_t a64 = 1ULL;
  volatile uint64_t prev64 = __atomic_fetch_add_8(&a64, 2ULL, __ATOMIC_SEQ_CST);
  (void)prev64;
}

int main(void) { return 0; }
"""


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


def _run_checked(cmd: list[str], *, desc: str) -> subprocess.CompletedProcess[str]:
    proc = subprocess.run(
        cmd,
        cwd=ROOT,
        text=True,
        capture_output=True,
        check=False,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"{desc} failed (exit {proc.returncode}):\n"
            f"cmd: {' '.join(cmd)}\n"
            f"stdout:\n{proc.stdout}\n"
            f"stderr:\n{proc.stderr}"
        )
    return proc


class TestRh850SharedRuntimeRam(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.clang = shutil.which("clang")
        cls.clangxx = shutil.which("clang++")
        cls.ld_lld = _find_ld_lld()

    def _compile_runtime_objects(
        self,
        out_dir: Path,
        *,
        define_rh850: bool,
    ) -> list[Path]:
        assert self.clang is not None and self.clangxx is not None
        stub_inc = out_dir / "stub_inc"
        stub_inc.mkdir(parents=True, exist_ok=True)
        (stub_inc / "rustauto_rh850.h").write_text(_STUB_RH850_HEADER, encoding="utf-8")

        common_c_flags = [
            "--target=i686-unknown-none-elf",
            "-O2",
            "-ffreestanding",
            "-fno-builtin",
            "-nostdlibinc",
            "-Wall",
            "-Werror",
        ]
        inc_flags = [
            "-I",
            str(ROOT / "runtime/c/include"),
            "-I",
            str(ROOT / "runtime/c/src"),
        ]
        rh850_flags = ["-D__RH850__", "-I", str(stub_inc)] if define_rh850 else []

        c_sources = (
            ("stdlib.o", "runtime/c/src/stdlib.c", True),
            ("stdio.o", "runtime/c/src/stdio.c", True),
            ("decimal_float.o", "runtime/c/src/decimal_float.c", False),
            ("profile_baremetal.o", "runtime/c/src/profile_baremetal.c", True),
            ("atomic64.o", "runtime/c/src/atomic64.c", True),
            ("string.o", "runtime/c/src/string.c", False),
            ("twoway.o", "runtime/c/src/twoway.c", False),
            ("ctype.o", "runtime/c/src/ctype.c", False),
            # crt_start.c contains RH850 inline asm in _Exit(); its g_errno is
            # intentionally unannotated (LOCAL_RAM on RH850).
            ("crt_start.o", "runtime/c/src/crt_start.c", False),
        )
        objs: list[Path] = []
        for obj_name, src_rel, apply_rh850 in c_sources:
            obj_path = out_dir / obj_name
            extra = rh850_flags if apply_rh850 else []
            _run_checked(
                [
                    self.clang,
                    *common_c_flags,
                    *extra,
                    *inc_flags,
                    "-c",
                    str(ROOT / src_rel),
                    "-o",
                    str(obj_path),
                ],
                desc=f"compile {src_rel}",
            )
            objs.append(obj_path)

        cxx_sources = (
            ("cxxabi.o", "runtime/c/src/cxxabi.cpp"),
            ("mutex.o", "runtime/c/src/mutex.cpp"),
        )
        for obj_name, src_rel in cxx_sources:
            obj_path = out_dir / obj_name
            _run_checked(
                [
                    self.clangxx,
                    "--target=i686-unknown-none-elf",
                    "-std=c++17",
                    "-O2",
                    "-ffreestanding",
                    "-fno-builtin",
                    "-fno-exceptions",
                    "-frtti",
                    "-nostdlibinc",
                    "-Wall",
                    "-Werror",
                    *rh850_flags,
                    "-I",
                    str(ROOT / "runtime/c/include/c++/v1"),
                    *inc_flags,
                    "-c",
                    str(ROOT / src_rel),
                    "-o",
                    str(obj_path),
                ],
                desc=f"compile {src_rel}",
            )
            objs.append(obj_path)

        driver_c = out_dir / "driver.c"
        driver_c.write_text(_DRIVER_C, encoding="utf-8")
        driver_o = out_dir / "driver.o"
        _run_checked(
            [
                self.clang,
                *common_c_flags,
                *inc_flags,
                "-c",
                str(driver_c),
                "-o",
                str(driver_o),
            ],
            desc="compile driver.c",
        )
        objs.append(driver_o)
        return objs

    def test_rh850_shared_runtime_globals_in_cluster_ram_across_all_linker_scripts(self) -> None:
        if self.clang is None or self.clangxx is None or self.ld_lld is None:
            self.skipTest("clang, clang++, and ld.lld are required for ELF placement verification")

        with tempfile.TemporaryDirectory(prefix="rustauto-rh850-shared-ram-") as td:
            td_path = Path(td)
            objs = self._compile_runtime_objects(td_path / "obj", define_rh850=True)

            for ld_rel, is_ram_hil in RH850_LINKER_SCRIPTS:
                elf_path = td_path / f"{Path(ld_rel).stem}.elf"
                link_proc = _run_checked(
                    [
                        str(self.ld_lld),
                        "-T",
                        str(ROOT / ld_rel),
                        "-o",
                        str(elf_path),
                        *[str(o) for o in objs],
                    ],
                    desc=f"link with {ld_rel}",
                )
                self.assertEqual(
                    link_proc.stderr.strip(),
                    "",
                    msg=f"{ld_rel}: unexpected linker warnings:\n{link_proc.stderr}",
                )

                elf = elf32_util.parse_elf32(elf_path)
                secs = {sh.name: sh for sh in elf.section_headers()}

                self.assertIn(".shared_bss", secs, msg=f"{ld_rel}: missing .shared_bss section")
                self.assertIn(".shared_data", secs, msg=f"{ld_rel}: missing .shared_data section")
                self.assertEqual(
                    secs[".shared_bss"].sh_type,
                    SHT_NOBITS,
                    msg=f"{ld_rel}: .shared_bss must be SHT_NOBITS",
                )
                self.assertEqual(
                    secs[".shared_data"].sh_type,
                    SHT_PROGBITS,
                    msg=f"{ld_rel}: .shared_data must be SHT_PROGBITS",
                )

                cram_range = (
                    elf32_util.U2B24E_CLUSTER_RAM_C_RANGE
                    if is_ram_hil
                    else elf32_util.U2B24E_CLUSTER_RAM_RANGE
                )
                matched = elf32_util.verify_rh850_shared_runtime_elf(
                    elf,
                    require_all=True,
                    cluster_ram_range=cram_range,
                )
                self.assertEqual(
                    len(matched),
                    len(elf32_util.RH850_SHARED_BSS_SYMBOLS)
                    + len(elf32_util.RH850_SHARED_DATA_SYMBOLS),
                    msg=f"{ld_rel}: expected all {len(elf32_util.RH850_SHARED_BSS_SYMBOLS) + len(elf32_util.RH850_SHARED_DATA_SYMBOLS)} shared runtime symbols",
                )

                # Core-local arrays must remain in LOCAL_RAM (.bss).
                local_syms: dict[str, tuple[int, str]] = {}
                for name, addr, _sz, _bind, sec in elf.symbol_entries():
                    if name == "g_errno":
                        local_syms["g_errno"] = (addr, sec)
                    elif name in ("g_irq_nest", "_ZL10g_irq_nest"):
                        local_syms["g_irq_nest"] = (addr, sec)
                for core_local in ("g_errno", "g_irq_nest"):
                    self.assertIn(core_local, local_syms, msg=f"{ld_rel}: missing {core_local}")
                    addr, sec = local_syms[core_local]
                    self.assertEqual(sec, ".bss", msg=f"{ld_rel}: {core_local} must stay in .bss")
                    self.assertTrue(
                        elf32_util.U2B24E_LOCAL_RAM_RANGE[0]
                        <= addr
                        < elf32_util.U2B24E_LOCAL_RAM_RANGE[1],
                        msg=f"{ld_rel}: {core_local} @ 0x{addr:08x} must stay in LOCAL_RAM",
                    )

                if is_ram_hil:
                    # Verify RAM-HIL ELF has strictly RAM-only PT_LOAD segments.
                    segs = elf.load_segments(ram_ranges="u2b24e-c")
                    self.assertTrue(segs, msg=f"{ld_rel}: expected non-empty PT_LOAD segments")

    def test_non_rh850_build_emits_no_shared_sections(self) -> None:
        if self.clang is None or self.clangxx is None:
            self.skipTest("clang and clang++ are required")

        with tempfile.TemporaryDirectory(prefix="rustauto-non-rh850-sections-") as td:
            objs = self._compile_runtime_objects(Path(td) / "obj", define_rh850=False)
            for obj in objs:
                elf = elf32_util.parse_elf32(obj)
                sec_names = {sh.name for sh in elf.section_headers()}
                self.assertNotIn(
                    ".shared_bss",
                    sec_names,
                    msg=f"{obj.name}: non-RH850 build must not emit .shared_bss",
                )
                self.assertNotIn(
                    ".shared_data",
                    sec_names,
                    msg=f"{obj.name}: non-RH850 build must not emit .shared_data",
                )

    def test_verifier_rejects_shared_symbol_in_local_ram(self) -> None:
        if self.clang is None or self.clangxx is None or self.ld_lld is None:
            self.skipTest("clang, clang++, and ld.lld are required")

        with tempfile.TemporaryDirectory(prefix="rustauto-rh850-neg-") as td:
            td_path = Path(td)
            # Compile WITHOUT -D__RH850__ so shared runtime symbols land in default .bss/.data
            # (which rh850_default.ld maps to PE-private LOCAL_RAM 0xFDE00000).
            objs = self._compile_runtime_objects(td_path / "obj", define_rh850=False)
            elf_path = td_path / "bad.elf"
            _run_checked(
                [
                    str(self.ld_lld),
                    "-T",
                    str(ROOT / "runtime/c/ld/rh850_default.ld"),
                    "-o",
                    str(elf_path),
                    *[str(o) for o in objs],
                ],
                desc="link negative probe",
            )
            elf = elf32_util.parse_elf32(elf_path)
            with self.assertRaises(ValueError) as ctx:
                elf32_util.verify_rh850_shared_runtime_elf(elf, require_all=True)
            msg = str(ctx.exception)
            self.assertIn("LOCAL_RAM", msg)
            self.assertIn("g_heap_lock", msg)
            self.assertIn("_SEGGER_RTT", msg)


if __name__ == "__main__":
    unittest.main()
