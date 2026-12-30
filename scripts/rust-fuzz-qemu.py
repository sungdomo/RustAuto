#!/usr/bin/env python3
"""Deterministic UB-free Rust differential fuzzer and external Rustlantis adapter.

Two layers:
  1. Default (`--count N --seed S --opt-levels 0,2,z`): generates deterministic
     UB-free `#![no_std]` Rust programs exercising arithmetic, aggregates/sret,
     enums/niches, `&dyn Trait`, `Drop`, exact dyadic floats, loops, slices,
     closures, `MaybeUninit`, and local volatile ops. Compares host `x86_64`
     oracle output against TriCore `tc37x` QEMU execution (`d2`) across all
     requested optimization levels, plus verifies TC1.8 (`e_flags == 0x80000`)
     and RH850 G4MH (`e_flags == 0x301501`) ELF/DWARF integrity.
  2. External Rustlantis adapter (`--rustlantis-bin <path>`): invokes an
     external Rustlantis `generate` binary (zero crates.io additions to
     RustAuto), hashes host `-O0` stdout via FNV-1a, adapts `fn main()` to
     stream `_rustauto_putc` into an `AtomicU32` FNV-1a hash and exit with
     `std::process::exit(hash as i32)` on `tricore-tc162-unknown-rustauto-eabi`,
     and verifies `d2 == expected` across `--opt-levels` on QEMU `tc37x`.
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, dataclass
import importlib.util
import json
import os
from pathlib import Path
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time

SCRIPT_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPT_DIR.parent

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

from rustauto_tools.toolchain import (  # noqa: E402
    find_host_rustc as _ra_find_host_rustc,
    find_rustc as _ra_find_rustc,
    find_sysroot as _ra_find_sysroot,
    verify_dwarf as _ra_verify_dwarf,
)

if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402
from elf32_util import find_symbol, read_elf32_flags  # noqa: E402

TC162_TARGET = "tricore-tc162-unknown-none-eabi"
TC162_STD_TARGET = "tricore-tc162-unknown-rustauto-eabi"
TC18_TARGET = "tricore-tc18-unknown-none-eabi"
RH850_TARGET = "rh850-g4mh-unknown-none-eabi"

TC18_EFLAGS = 0x80000
RH850_EFLAGS = 0x301501

FNV_OFFSET_BASIS = 0x811C9DC5
FNV_PRIME = 0x01000193

STD_LINK_ARGS = (
    "-C",
    "link-arg=-Tdefault.ld",
    "-C",
    "link-arg=-z",
    "-C",
    "link-arg=dead-reloc-in-nonalloc=.debug_info=0xffffffff",
)

MAIN_FN_RE = re.compile(r"\bfn\s+main\s*\(\s*\)")

PREAMBLE = r"""#![cfg_attr(any(target_arch = "tricore", target_arch = "rh850"), no_std)]
#![cfg_attr(any(target_arch = "tricore", target_arch = "rh850"), no_main)]

use core::cell::Cell;
use core::hint::black_box;
use core::mem::MaybeUninit;
use core::num::NonZeroU32;
use core::ptr::{read_volatile, write_volatile};

#[cfg(any(target_arch = "tricore", target_arch = "rh850"))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    loop {}
}

#[inline(always)]
fn safe_udiv32(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { a / b }
}

#[inline(always)]
fn safe_urem32(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { a % b }
}

#[inline(always)]
fn safe_sdiv32(a: i32, b: i32) -> i32 {
    if b == 0 || (a == i32::MIN && b == -1) {
        a
    } else {
        a / b
    }
}

#[inline(always)]
fn safe_srem32(a: i32, b: i32) -> i32 {
    if b == 0 || (a == i32::MIN && b == -1) {
        0
    } else {
        a % b
    }
}

#[inline(always)]
fn safe_udiv64(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { a / b }
}

#[inline(always)]
fn safe_sdiv64(a: i64, b: i64) -> i64 {
    if b == 0 || (a == i64::MIN && b == -1) {
        a
    } else {
        a / b
    }
}

#[inline(always)]
fn fnv_mix(h: u32, v: u32) -> u32 {
    (h ^ v).wrapping_mul(0x0100_0193)
}

#[inline(always)]
fn fnv_mix64(h: u32, v: u64) -> u32 {
    fnv_mix(fnv_mix(h, v as u32), (v >> 32) as u32)
}

#[inline(always)]
fn fnv_mix128(h: u32, v: u128) -> u32 {
    fnv_mix64(fnv_mix64(h, v as u64), (v >> 64) as u64)
}

#[repr(C)]
#[derive(Copy, Clone)]
struct SmallPair {
    x: i16,
    y: u16,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct Big24 {
    d: [u32; 6],
}

#[derive(Copy, Clone)]
enum TagVal {
    Empty,
    One(u32),
    Pair(i16, u16),
    Wide(u64),
}

trait Accumulator {
    fn step(&self, acc: u32, x: u32) -> u32;
}

struct XorAcc(u32);
struct AddAcc(u32);

impl Accumulator for XorAcc {
    #[inline(never)]
    fn step(&self, acc: u32, x: u32) -> u32 {
        fnv_mix(acc, x ^ self.0)
    }
}

impl Accumulator for AddAcc {
    #[inline(never)]
    fn step(&self, acc: u32, x: u32) -> u32 {
        acc.wrapping_add(x.wrapping_mul(self.0 | 1)).rotate_left(5)
    }
}

struct DropGuard<'a> {
    log: &'a Cell<u32>,
    tag: u32,
}

impl Drop for DropGuard<'_> {
    fn drop(&mut self) {
        self.log.set(fnv_mix(self.log.get(), self.tag));
    }
}

#[inline(never)]
fn make_big24(sp: SmallPair, k: u32) -> Big24 {
    let base = (sp.x as i32 as u32) ^ (sp.y as u32) ^ k;
    let d0 = base.wrapping_add(0x9E37_79B9);
    let d1 = base.rotate_left(7) ^ k;
    let d2 = fnv_mix(d0, d1);
    let d3 = safe_udiv32(d0 ^ d2, (k & 15) + 1);
    let d4 = safe_srem32(base as i32, 97) as u32;
    let d5 = d0 ^ d1 ^ d2 ^ d3 ^ d4;
    Big24 {
        d: [d0, d1, d2, d3, d4, d5],
    }
}

#[inline(never)]
fn eval_tag(t: TagVal, opt: Option<NonZeroU32>) -> u32 {
    let base = match t {
        TagVal::Empty => 0x1357_9BDF,
        TagVal::One(v) => v.rotate_left(3),
        TagVal::Pair(a, b) => (a as i32 as u32) ^ ((b as u32) << 11),
        TagVal::Wide(w) => fnv_mix64(0x2468_ACE0, w),
    };
    let n = opt.map_or(7, NonZeroU32::get);
    fnv_mix(base, n)
}
"""

RUSTLANTIS_CAPTURE_RS = r"""
#[cfg(target_os = "rustauto")]
mod __rustlantis_capture {
    use std::sync::atomic::{AtomicU32, Ordering};

    static HASH: AtomicU32 = AtomicU32::new(0x811C_9DC5);

    #[unsafe(no_mangle)]
    pub extern "C" fn _rustauto_putc(c: i32) -> i32 {
        let b = (c & 0xFF) as u32;
        let cur = HASH.load(Ordering::Relaxed);
        HASH.store((cur ^ b).wrapping_mul(0x0100_0193), Ordering::Relaxed);
        b as i32
    }

    pub fn finish() -> u32 {
        HASH.load(Ordering::Relaxed)
    }
}

fn main() {
    __rustlantis_main();
    #[cfg(target_os = "rustauto")]
    {
        let _ = std::io::Write::flush(&mut std::io::stdout());
        std::process::exit(__rustlantis_capture::finish() as i32);
    }
}
"""


@dataclass
class FuzzFailure:
    idx: int
    seed: int
    mode: str
    target: str
    opt_level: str
    detail: str


def fnv1a_32_bytes(data: bytes) -> int:
    """Compute unsigned 32-bit FNV-1a checksum over raw bytes."""
    h = FNV_OFFSET_BASIS
    for b in data:
        h = ((h ^ b) * FNV_PRIME) & 0xFFFFFFFF
    return h


def adapt_rustlantis_source(src: str) -> str:
    """Rewrite `fn main()` and attach streaming `_rustauto_putc` FNV-1a exit hook."""
    rewritten, count = MAIN_FN_RE.subn("fn __rustlantis_main()", src, count=1)
    if count != 1:
        raise ValueError("Rustlantis source is missing `fn main()`")
    return rewritten + "\n" + RUSTLANTIS_CAPTURE_RS.lstrip("\n")


def _gen_u32_expr(rng: random.Random, vars_u32: list[str], depth: int = 0) -> str:
    if depth >= 2 or rng.random() < 0.35:
        if rng.random() < 0.65 and vars_u32:
            return rng.choice(vars_u32)
        return f"0x{rng.getrandbits(32):08x}u32"
    lhs = _gen_u32_expr(rng, vars_u32, depth + 1)
    rhs = _gen_u32_expr(rng, vars_u32, depth + 1)
    op = rng.choice(
        ["add", "sub", "mul", "xor", "or", "and", "shl", "shr", "rotl", "udiv", "urem", "sdiv", "srem"]
    )
    if op == "add":
        return f"({lhs}).wrapping_add({rhs})"
    if op == "sub":
        return f"({lhs}).wrapping_sub({rhs})"
    if op == "mul":
        return f"({lhs}).wrapping_mul({rhs})"
    if op == "xor":
        return f"(({lhs}) ^ ({rhs}))"
    if op == "or":
        return f"(({lhs}) | ({rhs}))"
    if op == "and":
        return f"(({lhs}) & ({rhs}))"
    if op == "shl":
        return f"({lhs}).wrapping_shl({rhs})"
    if op == "shr":
        return f"({lhs}).wrapping_shr({rhs})"
    if op == "rotl":
        return f"({lhs}).rotate_left(({rhs}) & 31)"
    if op == "udiv":
        return f"safe_udiv32({lhs}, {rhs})"
    if op == "urem":
        return f"safe_urem32({lhs}, {rhs})"
    if op == "sdiv":
        return f"(safe_sdiv32(({lhs}) as i32, ({rhs}) as i32) as u32)"
    return f"(safe_srem32(({lhs}) as i32, ({rhs}) as i32) as u32)"


def gen_rust_program(seed: int) -> str:
    """Generate a deterministic, UB-free dual-mode `#![no_std]` / host Rust program."""
    rng = random.Random(seed)
    lines = [PREAMBLE.strip(), ""]

    num_helpers = rng.randint(2, 4)
    helper_names: list[str] = []
    for hi in range(num_helpers):
        fname = f"fuzz_fn_{hi}"
        helper_names.append(fname)
        lines.append("#[inline(never)]")
        lines.append(f"fn {fname}(a: u32, b: u32, c: u64, log: &Cell<u32>) -> u32 {{")
        lines.append(f"    let _g = DropGuard {{ log, tag: 0x{rng.getrandbits(16):04x}u32 }};")
        lines.append(f"    let mut h: u32 = 0x{rng.getrandbits(32):08x}u32;")
        lines.append(f"    let mut u0: u32 = black_box(a ^ 0x{rng.getrandbits(16):04x}u32);")
        lines.append(f"    let mut u1: u32 = black_box(b.wrapping_add(0x{rng.getrandbits(16):04x}u32));")
        lines.append("    let mut u2: u32 = c as u32;")
        lines.append("    let mut u3: u32 = (c >> 32) as u32;")
        arr_n = rng.randint(4, 8)
        init_arr = [f"0x{rng.getrandbits(16):04x}u32" for _ in range(arr_n)]
        lines.append(f"    let mut arr: [u32; {arr_n}] = [{', '.join(init_arr)}];")
        vars_u32 = ["h", "u0", "u1", "u2", "u3"]

        # Exact dyadic f32 / f64 math (multiples of 0.25 / 0.5; avoids FTZ subnormals).
        fa_base = rng.randint(-128, 128)
        fb_base = rng.randint(-128, 128)
        lines.append(
            f"    let fa: f32 = ({fa_base}.0f32) + ((u0 & 63) as i32 as f32) * 0.5f32;"
        )
        lines.append(
            f"    let fb: f32 = ({fb_base}.0f32) + ((u1 & 31) as i32 as f32) * 0.25f32;"
        )
        lines.append("    let fc: f32 = fa * 2.0f32 + fb - 0.5f32;")
        lines.append(
            "    let da: f64 = (fa as f64) * 1.5f64 + ((u2 & 127) as i32 as f64) * 0.25f64;"
        )
        lines.append("    h = fnv_mix(h, fc as i32 as u32);")
        lines.append("    h = fnv_mix(h, da as i32 as u32);")

        n_stmts = rng.randint(4, 6)
        for _ in range(n_stmts):
            kind = rng.choice(["assign", "if", "match", "loop", "i64", "i128", "slice", "closure"])
            if kind == "assign":
                dst = rng.choice(vars_u32)
                lines.append(f"    {dst} = {_gen_u32_expr(rng, vars_u32)};")
            elif kind == "if":
                op = rng.choice(["<", ">", "==", "!=", "<=", ">="])
                cl = rng.choice(vars_u32)
                cr = rng.choice([v for v in vars_u32 if v != cl])
                lines.append(f"    if {cl} {op} {cr} {{")
                lines.append(f"        let _ig = DropGuard {{ log, tag: 0x{rng.getrandbits(16):04x}u32 }};")
                lines.append(f"        u0 = {_gen_u32_expr(rng, vars_u32)};")
                lines.append("    } else {")
                lines.append(f"        u1 = {_gen_u32_expr(rng, vars_u32)};")
                lines.append("    }")
            elif kind == "match":
                sel = rng.choice(vars_u32)
                lines.append(f"    match {sel} % 5 {{")
                lines.append("        0 => h = fnv_mix(h, u0),")
                lines.append("        1 => h = fnv_mix(h, u1.wrapping_add(3)),")
                lines.append("        2 => h = fnv_mix(h, u2 ^ u3),")
                lines.append(
                    f"        _ => h = h.rotate_left({rng.randint(1, 30)}).wrapping_add(u3),"
                )
                lines.append("    }")
            elif kind == "loop":
                iters = rng.randint(3, 12)
                brk = rng.randint(2, iters)
                lines.append(f"    for i in 0u32..{iters}u32 {{")
                lines.append("        if (i & 3) == 2 { continue; }")
                lines.append(f"        let idx = ((i.wrapping_add(u0)) as usize) % {arr_n};")
                lines.append("        arr[idx] = fnv_mix(arr[idx], u1.wrapping_add(i));")
                lines.append("        h = fnv_mix(h, arr[idx]);")
                lines.append(f"        if i == {brk} && (u2 & 7) == 0 {{ break; }}")
                lines.append("    }")
            elif kind == "i64":
                lines.append(
                    "    let s64 = safe_sdiv64((c as i64) ^ (u0 as i64), ((u1 & 31) as i64) + 1);"
                )
                lines.append(
                    "    let u64v = safe_udiv64(c.wrapping_add(u2 as u64), ((u3 & 15) as u64) + 1);"
                )
                lines.append("    h = fnv_mix64(h, (s64 as u64) ^ u64v);")
            elif kind == "i128":
                lines.append(
                    "    let w128: u128 = ((c as u128) << 32) | ((u0 as u128) * (u1 as u128 + 1));"
                )
                lines.append(
                    "    let r128: u128 = w128.wrapping_mul(((u2 | 1) as u128) + 0x10001u128);"
                )
                lines.append("    h = fnv_mix128(h, r128);")
            elif kind == "slice":
                lines.append("    for w in arr.windows(2) {")
                lines.append("        h = fnv_mix(h, w[0].wrapping_add(w[1]));")
                lines.append("    }")
                lines.append("    for ch in arr.chunks(2) {")
                lines.append("        h = fnv_mix(h, ch[0] ^ (ch.len() as u32));")
                lines.append("    }")
            else:
                bias = rng.getrandbits(16)
                lines.append(f"    let mut acc_c = 0x{bias:04x}u32;")
                lines.append("    let mut fold_fn = |x: u32| {")
                lines.append("        acc_c = fnv_mix(acc_c, x.wrapping_add(u0));")
                lines.append("        acc_c")
                lines.append("    };")
                lines.append("    for &item in &arr {")
                lines.append("        h = fnv_mix(h, fold_fn(item));")
                lines.append("    }")

        if hi > 0 and rng.random() < 0.75:
            callee = rng.choice(helper_names[:hi])
            lines.append(f"    h = fnv_mix(h, {callee}(u0, u1, c ^ (u2 as u64), log));")

        lines.append("    fnv_mix(fnv_mix(h, u0 ^ u1), u2 ^ u3)")
        lines.append("}")
        lines.append("")

    # MaybeUninit + volatile local + &dyn Trait + Big24 + TagVal + Drop log.
    sp_x = rng.randint(-30000, 30000)
    sp_y = rng.randint(0, 65000)
    k_big = rng.getrandbits(32)
    xa = rng.getrandbits(32)
    aa = rng.getrandbits(32)
    init_h = rng.getrandbits(32)
    tag_seed = rng.getrandbits(32)
    nz_seed = rng.randint(1, 0xFFFF)

    lines.extend(
        [
            "#[unsafe(no_mangle)]",
            "pub extern \"C\" fn rust_main() -> u32 {",
            "    let log = Cell::new(0x811C_9DC5u32);",
            f"    let mut h: u32 = 0x{init_h:08x}u32;",
            f"    let sp = SmallPair {{ x: {sp_x}, y: {sp_y} }};",
            f"    let big = make_big24(black_box(sp), black_box(0x{k_big:08x}u32));",
            "    for v in big.d {",
            "        h = fnv_mix(h, v);",
            "    }",
            "    let mut slot = MaybeUninit::<[u32; 4]>::uninit();",
            "    let p = slot.as_mut_ptr() as *mut u32;",
            "    // SAFETY: p points to valid writable storage for 4 u32 elements in slot.",
            "    unsafe {",
            f"        write_volatile(p.add(0), h ^ 0x{rng.getrandbits(32):08x}u32);",
            f"        write_volatile(p.add(1), big.d[1].wrapping_add(0x{rng.getrandbits(16):04x}u32));",
            "        write_volatile(p.add(2), big.d[2] ^ big.d[3]);",
            "        write_volatile(p.add(3), read_volatile(p.add(0)) ^ read_volatile(p.add(1)));",
            "    }",
            "    // SAFETY: all 4 elements of slot were initialized via write_volatile above.",
            "    let init_vals = unsafe { slot.assume_init() };",
            "    for v in init_vals {",
            "        h = fnv_mix(h, v);",
            "    }",
            "    let t_choice = match h & 3 {",
            "        0 => TagVal::Empty,",
            f"        1 => TagVal::One(0x{tag_seed:08x}u32),",
            f"        2 => TagVal::Pair({sp_x}, {sp_y}),",
            f"        _ => TagVal::Wide(0x{rng.getrandbits(64):016x}u64),",
            "    };",
            f"    h = fnv_mix(h, eval_tag(t_choice, NonZeroU32::new({nz_seed})));",
            f"    let a_obj = XorAcc(0x{xa:08x}u32);",
            f"    let b_obj = AddAcc(0x{aa:08x}u32);",
            "    let traits: [&dyn Accumulator; 2] = [&a_obj, &b_obj];",
            "    for (i, t) in traits.iter().enumerate() {",
            "        h = t.step(h, (i as u32).wrapping_add(init_vals[i & 3]));",
            "    }",
            "    {",
            "        let _outer = DropGuard { log: &log, tag: 0xDEAD_BEEFu32 };",
        ]
    )
    for fname in helper_names:
        sa = rng.getrandbits(32)
        sb = rng.getrandbits(32)
        sc = rng.getrandbits(64)
        lines.append(
            f"        h = fnv_mix(h, {fname}(h ^ 0x{sa:08x}u32, 0x{sb:08x}u32, 0x{sc:016x}u64, &log));"
        )
    lines.extend(
        [
            "    }",
            "    fnv_mix(h, log.get())",
            "}",
            "",
            '#[cfg(not(any(target_arch = "tricore", target_arch = "rh850")))]',
            "fn main() {",
            '    println!("{:08x}", rust_main());',
            "}",
            "",
        ]
    )
    return "\n".join(lines)


def _load_cdiff():
    path = ROOT_DIR / "scripts" / "c-differential-qemu.py"
    spec = importlib.util.spec_from_file_location("c_differential_qemu_rfuzz", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Failed to load {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _find_rustc() -> Path:
    return _ra_find_rustc(ROOT_DIR)

def _find_host_rustc() -> str:
    return _ra_find_host_rustc()

def _find_sysroot(target: str) -> Path:
    return _ra_find_sysroot(ROOT_DIR, target)

def _save_failure(fail_dir: Path | None, name: str, src_path: Path, detail: str) -> None:
    if fail_dir is None:
        return
    fail_dir.mkdir(parents=True, exist_ok=True)
    dst = fail_dir / f"{name}.rs"
    shutil.copy2(src_path, dst)
    (fail_dir / f"{name}.err.txt").write_text(detail + "\n", encoding="utf-8")


def _verify_dwarf(dwarfdump: str, elf_path: Path) -> str | None:
    return _ra_verify_dwarf(dwarfdump, elf_path)

def _run_one_nostd(
    idx: int,
    seed: int,
    opt_levels: list[str],
    rustc_target: Path,
    host_rustc: str,
    dwarfdump: str,
    sysroots: dict[str, Path],
    tc_start: Path,
    tc18_start: Path,
    rh_start: Path,
    fail_dir: Path | None,
    cdiff,
) -> list[FuzzFailure]:
    failures: list[FuzzFailure] = []
    tc162_lds = ROOT_DIR / "bsp" / "tricore-tc3xx" / "qemu-testboard.x"
    tc18_lds = ROOT_DIR / "bsp" / "tricore-tc4xx" / "ram-hil.x"
    rh_lds = ROOT_DIR / "bsp" / "rh850-u2x" / "memory.x"

    with tempfile.TemporaryDirectory(prefix=f"rustauto-rfuzz-{idx:04d}-") as td:
        work = Path(td)
        src_path = work / f"rfuzz_{idx:04d}.rs"
        src_path.write_text(gen_rust_program(seed), encoding="utf-8")

        # 1. Host x86_64 oracle.
        host_bin = work / "host_oracle"
        comp = subprocess.run(
            [host_rustc, "--edition=2024", "-O", "-A", "warnings", str(src_path), "-o", str(host_bin)],
            cwd=work,
            text=True,
            capture_output=True,
            check=False,
        )
        if comp.returncode != 0:
            detail = f"host compile failed: {comp.stderr.strip()[:600]}"
            _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_host", src_path, detail)
            return [FuzzFailure(idx, seed, "nostd", "host-x86_64", "O2", detail)]

        run = subprocess.run([str(host_bin)], text=True, capture_output=True, check=False, timeout=10)
        if run.returncode != 0:
            detail = f"host run failed rc={run.returncode}: {run.stderr.strip()[:400]}"
            _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_host", src_path, detail)
            return [FuzzFailure(idx, seed, "nostd", "host-x86_64", "O2", detail)]
        expected = int(run.stdout.strip(), 16)

        def nostd_cmd(target: str, opt: str, lds: Path, start: Path, out: Path) -> list[str]:
            sr = sysroots[target]
            return [
                str(rustc_target),
                "--target",
                target,
                "--edition=2024",
                "-g",
                "-C",
                f"opt-level={opt}",
                "-A",
                "warnings",
                "-L",
                str(sr),
                "--extern",
                f"core={sr / 'libcore.rlib'}",
                "--extern",
                f"compiler_builtins={sr / 'libcompiler_builtins.rlib'}",
                "-C",
                f"link-arg=-T{lds}",
                "-C",
                f"link-arg={start}",
                str(src_path),
                "-o",
                str(out),
            ]

        # 2. TriCore tc37x QEMU across opt levels + DWARF verification.
        for opt in opt_levels:
            sub = work / f"tc162_O{opt}"
            sub.mkdir()
            elf = sub / f"rfuzz_{idx:04d}.elf"
            proc = subprocess.run(
                nostd_cmd(TC162_TARGET, opt, tc162_lds, tc_start, elf),
                cwd=sub,
                text=True,
                capture_output=True,
                check=False,
            )
            if proc.returncode != 0:
                detail = f"tc162 -O{opt} compile failed: {proc.stderr.strip()[:600]}"
                _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_tc162_O{opt}", src_path, detail)
                failures.append(FuzzFailure(idx, seed, "nostd", TC162_TARGET, f"O{opt}", detail))
                continue

            dwarf_err = _verify_dwarf(dwarfdump, elf)
            if dwarf_err:
                _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_tc162_O{opt}", src_path, dwarf_err)
                failures.append(FuzzFailure(idx, seed, "nostd", TC162_TARGET, f"O{opt}", dwarf_err))
                continue

            try:
                halt_pc = find_symbol(str(elf), "_halt")
                got = cdiff.run_qemu_tricore(str(elf), halt_pc)
            except Exception as exc:
                detail = f"tc162 -O{opt} qemu error: {exc}"
                _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_tc162_O{opt}", src_path, detail)
                failures.append(FuzzFailure(idx, seed, "nostd", TC162_TARGET, f"O{opt}", detail))
                continue

            if got != expected:
                detail = f"MISMATCH tc37x -O{opt}: got=0x{got:08x} != host=0x{expected:08x}"
                _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_tc162_O{opt}", src_path, detail)
                failures.append(FuzzFailure(idx, seed, "nostd", TC162_TARGET, f"O{opt}", detail))

        # 3. TriCore TC1.8 (-O2) ELF e_flags + DWARF.
        sub18 = work / "tc18_O2"
        sub18.mkdir()
        elf18 = sub18 / f"rfuzz_{idx:04d}_tc18.elf"
        proc18 = subprocess.run(
            nostd_cmd(TC18_TARGET, "2", tc18_lds, tc18_start, elf18),
            cwd=sub18,
            text=True,
            capture_output=True,
            check=False,
        )
        if proc18.returncode != 0:
            detail = f"tc18 -O2 compile failed: {proc18.stderr.strip()[:600]}"
            _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_tc18_O2", src_path, detail)
            failures.append(FuzzFailure(idx, seed, "nostd", TC18_TARGET, "O2", detail))
        else:
            ef18 = read_elf32_flags(str(elf18))
            if ef18 != TC18_EFLAGS:
                detail = f"tc18 e_flags=0x{ef18:x} != 0x{TC18_EFLAGS:x}"
                _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_tc18_O2", src_path, detail)
                failures.append(FuzzFailure(idx, seed, "nostd", TC18_TARGET, "O2", detail))
            else:
                dwarf_err = _verify_dwarf(dwarfdump, elf18)
                if dwarf_err:
                    _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_tc18_O2", src_path, dwarf_err)
                    failures.append(FuzzFailure(idx, seed, "nostd", TC18_TARGET, "O2", dwarf_err))

        # 4. RH850 G4MH (-O2) ELF e_flags + DWARF.
        subrh = work / "rh850_O2"
        subrh.mkdir()
        elfrh = subrh / f"rfuzz_{idx:04d}_rh850.elf"
        procrh = subprocess.run(
            nostd_cmd(RH850_TARGET, "2", rh_lds, rh_start, elfrh),
            cwd=subrh,
            text=True,
            capture_output=True,
            check=False,
        )
        if procrh.returncode != 0:
            detail = f"rh850 -O2 compile failed: {procrh.stderr.strip()[:600]}"
            _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_rh850_O2", src_path, detail)
            failures.append(FuzzFailure(idx, seed, "nostd", RH850_TARGET, "O2", detail))
        else:
            efrh = read_elf32_flags(str(elfrh))
            if efrh != RH850_EFLAGS:
                detail = f"rh850 e_flags=0x{efrh:x} != 0x{RH850_EFLAGS:x}"
                _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_rh850_O2", src_path, detail)
                failures.append(FuzzFailure(idx, seed, "nostd", RH850_TARGET, "O2", detail))
            else:
                dwarf_err = _verify_dwarf(dwarfdump, elfrh)
                if dwarf_err:
                    _save_failure(fail_dir, f"rfuzz_{idx:04d}_seed{seed}_rh850_O2", src_path, dwarf_err)
                    failures.append(FuzzFailure(idx, seed, "nostd", RH850_TARGET, "O2", dwarf_err))
                else:
                    qemu_rh = cdiff.find_qemu_rh850()
                    if qemu_rh is not None:
                        try:
                            rh_halt = find_symbol(str(elfrh), "_halt")
                            got_rh = cdiff.run_qemu_rh850(str(elfrh), rh_halt, qemu_bin=qemu_rh)
                        except Exception as exc:
                            detail = f"rh850 -O2 qemu error: {exc}"
                            _save_failure(
                                fail_dir, f"rfuzz_{idx:04d}_seed{seed}_rh850_O2", src_path, detail
                            )
                            failures.append(
                                FuzzFailure(idx, seed, "nostd", RH850_TARGET, "O2", detail)
                            )
                        else:
                            if got_rh != expected:
                                detail = (
                                    f"MISMATCH rh850-u2b -O2: got=0x{got_rh:08x} != "
                                    f"host=0x{expected:08x}"
                                )
                                _save_failure(
                                    fail_dir,
                                    f"rfuzz_{idx:04d}_seed{seed}_rh850_O2",
                                    src_path,
                                    detail,
                                )
                                failures.append(
                                    FuzzFailure(idx, seed, "nostd", RH850_TARGET, "O2", detail)
                                )

    return failures


def _invoke_rustlantis(rustlantis_bin: Path, seed: int) -> str:
    """Invoke external Rustlantis generator with `<seed>` (fallback `--seed <seed>`)."""
    for cmd in ([str(rustlantis_bin), str(seed)], [str(rustlantis_bin), "--seed", str(seed)]):
        proc = subprocess.run(cmd, text=True, capture_output=True, check=False, timeout=30)
        if proc.returncode == 0 and proc.stdout.strip():
            return proc.stdout
    raise RuntimeError(f"Rustlantis generator failed for seed={seed} using {rustlantis_bin}")


def _run_one_rustlantis(
    idx: int,
    seed: int,
    rustlantis_bin: Path,
    opt_levels: list[str],
    rustc_target: Path,
    host_rustc: str,
    fail_dir: Path | None,
    cdiff,
) -> list[FuzzFailure]:
    failures: list[FuzzFailure] = []
    env = os.environ.copy()
    env["RUSTC_BOOTSTRAP"] = "1"

    with tempfile.TemporaryDirectory(prefix=f"rustauto-rustlantis-{idx:04d}-") as td:
        work = Path(td)
        raw_path = work / f"rustlantis_{idx:04d}.rs"
        adapted_path = work / f"rustlantis_{idx:04d}_adapted.rs"

        try:
            raw_src = _invoke_rustlantis(rustlantis_bin, seed)
            raw_path.write_text(raw_src, encoding="utf-8")
            adapted_src = adapt_rustlantis_source(raw_src)
            adapted_path.write_text(adapted_src, encoding="utf-8")
        except Exception as exc:
            detail = f"rustlantis generate/adapt failed: {exc}"
            if raw_path.exists():
                _save_failure(fail_dir, f"rustlantis_{idx:04d}_seed{seed}", raw_path, detail)
            return [FuzzFailure(idx, seed, "rustlantis", TC162_STD_TARGET, "gen", detail)]

        # Host oracle: compile unmodified source at -C opt-level=0 and hash stdout bytes.
        host_bin = work / "host_rustlantis"
        comp = subprocess.run(
            [
                host_rustc,
                "--edition=2024",
                "-C",
                "opt-level=0",
                "-A",
                "warnings",
                str(raw_path),
                "-o",
                str(host_bin),
            ],
            cwd=work,
            env=env,
            text=True,
            capture_output=True,
            check=False,
        )
        if comp.returncode != 0:
            detail = f"host rustlantis compile failed: {comp.stderr.strip()[:600]}"
            _save_failure(fail_dir, f"rustlantis_{idx:04d}_seed{seed}_host", raw_path, detail)
            return [FuzzFailure(idx, seed, "rustlantis", "host-x86_64", "O0", detail)]

        run = subprocess.run([str(host_bin)], capture_output=True, check=False, timeout=15)
        if run.returncode != 0:
            detail = f"host rustlantis run failed rc={run.returncode}"
            _save_failure(fail_dir, f"rustlantis_{idx:04d}_seed{seed}_host", raw_path, detail)
            return [FuzzFailure(idx, seed, "rustlantis", "host-x86_64", "O0", detail)]
        expected = fnv1a_32_bytes(run.stdout)

        for opt in opt_levels:
            sub = work / f"tc162_std_O{opt}"
            sub.mkdir()
            elf = sub / f"rustlantis_{idx:04d}.elf"
            cmd = [
                str(rustc_target),
                "--target",
                TC162_STD_TARGET,
                "--edition=2024",
                "-C",
                "panic=abort",
                "-C",
                f"opt-level={opt}",
                "-A",
                "warnings",
                *STD_LINK_ARGS,
                str(adapted_path),
                "-o",
                str(elf),
            ]
            proc = subprocess.run(cmd, cwd=sub, env=env, text=True, capture_output=True, check=False)
            if proc.returncode != 0:
                detail = f"rustlantis tc162-std -O{opt} compile failed: {proc.stderr.strip()[:600]}"
                _save_failure(
                    fail_dir,
                    f"rustlantis_{idx:04d}_seed{seed}_O{opt}",
                    adapted_path,
                    detail,
                )
                failures.append(FuzzFailure(idx, seed, "rustlantis", TC162_STD_TARGET, f"O{opt}", detail))
                continue

            try:
                halt_pc = find_symbol(str(elf), "_halt")
                got = cdiff.run_qemu_tricore(str(elf), halt_pc)
            except Exception as exc:
                detail = f"rustlantis tc162-std -O{opt} qemu error: {exc}"
                _save_failure(
                    fail_dir,
                    f"rustlantis_{idx:04d}_seed{seed}_O{opt}",
                    adapted_path,
                    detail,
                )
                failures.append(FuzzFailure(idx, seed, "rustlantis", TC162_STD_TARGET, f"O{opt}", detail))
                continue

            if got != expected:
                detail = (
                    f"MISMATCH rustlantis tc37x -O{opt}: "
                    f"got=0x{got:08x} != host_stdout_fnv=0x{expected:08x}"
                )
                _save_failure(
                    fail_dir,
                    f"rustlantis_{idx:04d}_seed{seed}_O{opt}",
                    adapted_path,
                    detail,
                )
                failures.append(FuzzFailure(idx, seed, "rustlantis", TC162_STD_TARGET, f"O{opt}", detail))

    return failures


def _run_self_test() -> int:
    # 1. Determinism and variety of gen_rust_program.
    p1 = gen_rust_program(101)
    p1_dup = gen_rust_program(101)
    p2 = gen_rust_program(202)
    assert p1 == p1_dup, "gen_rust_program must be deterministic"
    assert p1 != p2, "gen_rust_program must vary across seeds"

    required_tokens = [
        "safe_udiv32",
        "safe_urem32",
        "safe_sdiv32",
        "safe_srem32",
        "safe_udiv64",
        "safe_sdiv64",
        "fnv_mix",
        "fnv_mix64",
        "fnv_mix128",
        "struct Big24",
        "enum TagVal",
        "NonZeroU32",
        "&dyn Accumulator",
        "impl Drop for DropGuard",
        "MaybeUninit",
        "read_volatile",
        "write_volatile",
        "windows(2)",
        "chunks(2)",
        "f32",
        "f64",
    ]
    for tok in required_tokens:
        assert tok in p1, f"Generated program missing required construct: {tok}"
    assert "static mut" not in p1, "Generated program must not use static mut"

    # 2. FNV-1a vector check on b"hello\n".
    sample_bytes = b"hello\n"
    want_hello = 0x811C9DC5
    for b in sample_bytes:
        want_hello = ((want_hello ^ b) * 0x01000193) & 0xFFFFFFFF
    got_hello = fnv1a_32_bytes(sample_bytes)
    assert got_hello == want_hello == 0xF8934173, (
        f"Unexpected FNV-1a for hello+LF: 0x{got_hello:08x} (want 0xf8934173)"
    )

    # 3. adapt_rustlantis_source rewrite and missing-main rejection.
    sample = 'fn main() {\n    println!("hello");\n}\n'
    adapted = adapt_rustlantis_source(sample)
    assert "fn __rustlantis_main()" in adapted
    assert "_rustauto_putc" in adapted
    assert "std::process::exit(__rustlantis_capture::finish() as i32)" in adapted
    try:
        adapt_rustlantis_source("fn not_main() {}\n")
    except ValueError:
        pass
    else:
        raise AssertionError("adapt_rustlantis_source must reject source without fn main()")

    # 4. Missing --rustlantis-bin exits non-zero cleanly.
    rc = main(["--rustlantis-bin", "/nonexistent/rustlantis-generate", "--count", "1"])
    assert rc != 0, "Missing --rustlantis-bin must fail cleanly"

    print("[rust-fuzz-selftest] PASS")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Deterministic UB-free Rust differential fuzzer & Rustlantis adapter"
    )
    parser.add_argument("--count", type=int, default=30, help="Number of programs to generate")
    parser.add_argument("--seed", type=int, default=20261230, help="Base PRNG seed")
    parser.add_argument(
        "--opt-levels",
        default="0,2,z",
        help="Comma-separated optimization levels for TriCore QEMU (default: 0,2,z)",
    )
    parser.add_argument("--workers", type=int, default=min(8, os.cpu_count() or 4))
    parser.add_argument(
        "--keep-fail-dir",
        default=str(ROOT_DIR / "build" / "rust-fuzz" / "failures"),
        help="Directory to save failing reproducers",
    )
    parser.add_argument(
        "--json",
        dest="json_out",
        default=None,
        help="Optional path to write JSON validation report",
    )
    parser.add_argument(
        "--rustlantis-bin",
        default=None,
        help="Optional external Rustlantis generator binary (runs std QEMU adapter mode)",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run offline generator and adapter self-tests without invoking QEMU",
    )
    args = parser.parse_args(argv)

    if args.self_test:
        return _run_self_test()

    opt_levels = [o.strip() for o in args.opt_levels.split(",") if o.strip()]
    if not opt_levels:
        print("ERROR: --opt-levels must contain at least one level", file=sys.stderr)
        return 2
    if args.count < 1:
        print("ERROR: --count must be >= 1", file=sys.stderr)
        return 2

    rustlantis_bin: Path | None = None
    if args.rustlantis_bin is not None:
        rustlantis_bin = Path(args.rustlantis_bin)
        if not (rustlantis_bin.is_file() and os.access(rustlantis_bin, os.X_OK)):
            print(
                f"ERROR: --rustlantis-bin not found or not executable: {rustlantis_bin}",
                file=sys.stderr,
            )
            return 2

    rustc_target = _find_rustc()
    host_rustc = _find_host_rustc()
    dwarfdump = cli_util.resolve_dwarfdump()
    cli_util.require_tools(
        [
            cli_util.ToolSpec("rustc", str(rustc_target), "Run 'make install-toolchain' first."),
            cli_util.ToolSpec("host-rustc", host_rustc, "Install host rustc."),
            cli_util.ToolSpec("qemu-system-tricore", "qemu-system-tricore", "Install qemu-system-misc."),
            cli_util.ToolSpec("llvm-dwarfdump", dwarfdump, "Install llvm-dwarfdump-22."),
        ],
        root=ROOT_DIR,
    )

    fail_dir = Path(args.keep_fail_dir) if args.keep_fail_dir else None
    cdiff = _load_cdiff()
    mode = "rustlantis" if rustlantis_bin is not None else "nostd"
    t0 = time.monotonic()
    failures: list[FuzzFailure] = []

    if rustlantis_bin is not None:
        with ThreadPoolExecutor(max_workers=max(1, args.workers)) as pool:
            futs = [
                pool.submit(
                    _run_one_rustlantis,
                    i,
                    args.seed + i * 7919,
                    rustlantis_bin,
                    opt_levels,
                    rustc_target,
                    host_rustc,
                    fail_dir,
                    cdiff,
                )
                for i in range(args.count)
            ]
            for fut in futs:
                failures.extend(fut.result())
    else:
        sysroots = {
            TC162_TARGET: _find_sysroot(TC162_TARGET),
            TC18_TARGET: _find_sysroot(TC18_TARGET),
            RH850_TARGET: _find_sysroot(RH850_TARGET),
        }
        tc_start = ROOT_DIR / "build" / "bsp" / "tricore_start_qemu.o"
        tc18_start = ROOT_DIR / "build" / "bsp" / "tricore_tc4xx_start_ram.o"
        rh_start = ROOT_DIR / "build" / "bsp" / "rh850_start.o"
        for obj in (tc_start, tc18_start, rh_start):
            if not obj.is_file():
                print(
                    f"ERROR: missing BSP startup object {obj}; run make build/bsp/... first.",
                    file=sys.stderr,
                )
                return 2

        with ThreadPoolExecutor(max_workers=max(1, args.workers)) as pool:
            futs = [
                pool.submit(
                    _run_one_nostd,
                    i,
                    args.seed + i * 7919,
                    opt_levels,
                    rustc_target,
                    host_rustc,
                    dwarfdump,
                    sysroots,
                    tc_start,
                    tc18_start,
                    rh_start,
                    fail_dir,
                    cdiff,
                )
                for i in range(args.count)
            ]
            for fut in futs:
                failures.extend(fut.result())

    dt = time.monotonic() - t0
    verdict = "PASS" if not failures else "FAIL"
    report = {
        "schema_version": "1.0",
        "mode": mode,
        "seed": args.seed,
        "count": args.count,
        "opt_levels": opt_levels,
        "verdict": verdict,
        "duration_s": round(dt, 2),
        "failed_checks": len(failures),
        "failures": [asdict(f) for f in failures],
    }
    if args.json_out:
        out_path = Path(args.json_out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    if failures:
        for f in sorted(failures, key=lambda x: (x.idx, x.target, x.opt_level))[:10]:
            print(
                f"[FAIL] idx={f.idx} seed={f.seed} {f.target} {f.opt_level}: {f.detail}",
                file=sys.stderr,
            )
        print(
            f"Rust differential fuzzer ({mode}) FAILED: {len(failures)} failing check(s) across "
            f"{args.count} programs (seed={args.seed}, {dt:.1f}s); reproducers under {fail_dir}",
            file=sys.stderr,
        )
        return 1

    opts_str = ", ".join(f"-O{o}" for o in opt_levels)
    if mode == "rustlantis":
        print(
            f"Rustlantis differential adapter PASSED: {args.count}/{args.count} programs x "
            f"({opts_str}) bit-exact on QEMU tc37x std (seed={args.seed}, {dt:.1f}s)."
        )
    else:
        print(
            f"Rust differential fuzzer PASSED: {args.count}/{args.count} programs x ({opts_str}) "
            f"bit-exact on QEMU tc37x + TC1.8/RH850 ELF+DWARF (seed={args.seed}, {dt:.1f}s)."
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
