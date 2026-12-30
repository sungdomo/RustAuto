#!/usr/bin/env python3
"""Deterministic UB-free differential C11 fuzzer: host cc vs TriCore QEMU & RH850 ELF."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import importlib.util
import os
from pathlib import Path
import random
import shutil
import subprocess
import sys
import tempfile
import time

import cli_util

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
TOOLCHAIN_BIN = os.path.join(ROOT, "build", "toolchain", "bin")
CLANG = os.path.join(TOOLCHAIN_BIN, "clang")
LLVM_MC = os.path.join(ROOT, "build", "llvm-rustc", "bin", "llvm-mc")
LLD = os.path.join(TOOLCHAIN_BIN, "lld")
if not os.path.exists(LLD):
    LLD = os.path.join(ROOT, "build", "llvm-rustc", "bin", "lld")

# Reuse QEMU execution & ELF helpers from c-differential-qemu.py
_spec = importlib.util.spec_from_file_location(
    "cdiff", os.path.join(ROOT, "scripts", "c-differential-qemu.py")
)
_cdiff = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_cdiff)

PREAMBLE = r"""
#include <stdint.h>

static uint32_t safe_udiv32(uint32_t a, uint32_t b) { return b ? (a / b) : a; }
static uint32_t safe_urem32(uint32_t a, uint32_t b) { return b ? (a % b) : a; }
static int32_t safe_sdiv32(int32_t a, int32_t b) {
  if (b == 0 || (a == (-2147483647 - 1) && b == -1)) return a;
  return a / b;
}
static int32_t safe_srem32(int32_t a, int32_t b) {
  if (b == 0 || (a == (-2147483647 - 1) && b == -1)) return 0;
  return a % b;
}
static uint32_t safe_shl32(uint32_t a, uint32_t s) { return a << (s & 31u); }
static uint32_t safe_shr32(uint32_t a, uint32_t s) { return a >> (s & 31u); }
static uint64_t safe_shl64(uint64_t a, uint32_t s) { return a << (s & 63u); }
static uint64_t safe_shr64(uint64_t a, uint32_t s) { return a >> (s & 63u); }
static uint32_t rotl32(uint32_t a, uint32_t s) {
  uint32_t k = s & 31u;
  return k ? ((a << k) | (a >> (32u - k))) : a;
}
static uint32_t fnv_mix(uint32_t h, uint32_t v) { return (h ^ v) * 16777619u; }
static uint32_t fnv_mix64(uint32_t h, uint64_t v) {
  h = fnv_mix(h, (uint32_t)(v & 0xFFFFFFFFu));
  return fnv_mix(h, (uint32_t)(v >> 32));
}

typedef struct {
  int16_t x;
  uint16_t y;
} SmallPair;

typedef struct {
  uint32_t lo;
  uint32_t hi;
} Pair8;

typedef struct {
  uint32_t d[6];
} Big24;

typedef struct {
  uint32_t a : 5;
  uint32_t b : 11;
  uint32_t c : 16;
} BitPack;
"""


def gen_u32_expr(rng: random.Random, vars_u32: list[str], depth: int = 0) -> str:
    if depth >= 2 or rng.random() < 0.35:
        if rng.random() < 0.65 and vars_u32:
            return rng.choice(vars_u32)
        return f"0x{rng.getrandbits(32):08x}u"
    lhs = gen_u32_expr(rng, vars_u32, depth + 1)
    rhs = gen_u32_expr(rng, vars_u32, depth + 1)
    op = rng.choice(["+", "-", "*", "^", "|", "&", "shl", "shr", "rotl", "udiv", "urem", "sdiv", "srem"])
    if op in ("+", "-", "*", "^", "|", "&"):
        return f"({lhs} {op} {rhs})"
    if op == "shl":
        return f"safe_shl32({lhs}, {rhs})"
    if op == "shr":
        return f"safe_shr32({lhs}, {rhs})"
    if op == "rotl":
        return f"rotl32({lhs}, {rhs})"
    if op == "udiv":
        return f"safe_udiv32({lhs}, {rhs})"
    if op == "urem":
        return f"safe_urem32({lhs}, {rhs})"
    if op == "sdiv":
        return f"(uint32_t)safe_sdiv32((int32_t)({lhs}), (int32_t)({rhs}))"
    return f"(uint32_t)safe_srem32((int32_t)({lhs}), (int32_t)({rhs}))"


def gen_program(seed: int) -> str:
    rng = random.Random(seed)
    lines = [PREAMBLE.strip(), ""]

    num_helpers = rng.randint(3, 5)
    g_arr_len = rng.randint(4, 10)
    g_vals = [f"0x{rng.getrandbits(32):08x}u" for _ in range(g_arr_len)]
    lines.append(f"static uint32_t g_tbl[{g_arr_len}] = {{{', '.join(g_vals)}}};")
    lines.append(f"static volatile uint32_t g_vol = 0x{rng.getrandbits(32):08x}u;")
    lines.append("")

    # Helper computing Big24 (24B sret)
    lines.extend([
        "static Big24 make_big24(SmallPair sp, Pair8 p, uint32_t k) {",
        "  Big24 out;",
        "  uint32_t base = (uint32_t)(int32_t)sp.x ^ (uint32_t)sp.y ^ k;",
        "  out.d[0] = p.lo + base;",
        "  out.d[1] = p.hi ^ rotl32(base, 5u);",
        "  out.d[2] = fnv_mix(p.lo, p.hi);",
        "  out.d[3] = safe_udiv32(out.d[0] ^ out.d[2], (k & 15u) + 1u);",
        "  out.d[4] = (uint32_t)safe_srem32((int32_t)base, 97);",
        "  out.d[5] = out.d[0] ^ out.d[1] ^ out.d[2] ^ out.d[3] ^ out.d[4];",
        "  return out;",
        "}",
        "",
    ])

    helper_names = []
    for hi in range(num_helpers):
        fname = f"fn_{hi}"
        helper_names.append(fname)
        lines.append(f"static uint32_t {fname}(uint32_t a, uint32_t b, uint64_t c) {{")
        lines.append(f"  uint32_t h = 0x{rng.getrandbits(32):08x}u;")
        lines.append(f"  uint32_t u0 = a ^ 0x{rng.getrandbits(16):04x}u;")
        lines.append(f"  uint32_t u1 = b + 0x{rng.getrandbits(16):04x}u;")
        lines.append("  uint32_t u2 = (uint32_t)(c & 0xFFFFFFFFu);")
        lines.append("  uint32_t u3 = (uint32_t)(c >> 32);")
        arr_n = rng.randint(4, 8)
        init_arr = [f"0x{rng.getrandbits(16):04x}u" for _ in range(arr_n)]
        lines.append(f"  uint32_t arr[{arr_n}] = {{{', '.join(init_arr)}}};")
        lines.append("  (void)arr;")
        vars_u32 = ["h", "u0", "u1", "u2", "u3"]

        # Bitfield manipulation
        lines.append(
            "  BitPack bp = {u0 & 31u, u1 & 2047u, u2 & 65535u};"
        )
        lines.append("  u0 = (u0 + bp.b) ^ ((uint32_t)bp.a << 3) ^ (uint32_t)bp.c;")

        # Exact dyadic float/double math (guaranteed bit-identical IEEE-754 across targets)
        f_a = rng.randint(-128, 128)
        f_b = rng.randint(-128, 128)
        lines.append(f"  float fa = (float)({f_a}) + (float)(int32_t)(u0 & 63u) * 0.5f;")
        lines.append(f"  float fb = (float)({f_b}) + (float)(int32_t)(u1 & 31u) * 0.25f;")
        lines.append("  float fc = fa * 2.0f + fb - 0.5f;")
        lines.append("  double da = (double)fa * 1.5 + (double)(int32_t)(u2 & 127u) * 0.25;")
        lines.append("  h = fnv_mix(h, (uint32_t)(int32_t)fc);")
        lines.append("  h = fnv_mix(h, (uint32_t)(int32_t)da);")

        # Randomized statements: branches, loops, switch, 64-bit, array writes
        n_stmts = rng.randint(4, 7)
        for _ in range(n_stmts):
            kind = rng.choice(["assign", "if", "switch", "loop", "i64", "arr"])
            if kind == "assign":
                dst = rng.choice(["h", "u0", "u1", "u2", "u3"])
                lines.append(f"  {dst} = {gen_u32_expr(rng, vars_u32)};")
            elif kind == "if":
                cond_op = rng.choice(["<", ">", "==", "!=", "<=", ">="])
                cl = rng.choice(vars_u32)
                cr = rng.choice([v for v in vars_u32 if v != cl])
                lines.append(f"  if ({cl} {cond_op} {cr}) {{")
                lines.append(f"    u0 = {gen_u32_expr(rng, vars_u32)};")
                lines.append("  } else {")
                lines.append(f"    u1 = {gen_u32_expr(rng, vars_u32)};")
                lines.append("  }")
            elif kind == "switch":
                sel = rng.choice(vars_u32)
                n_cases = rng.randint(3, 6)
                stride = rng.choice([1, 7])
                lines.append(f"  switch ({sel} % {n_cases * stride}u) {{")
                for ci in range(n_cases):
                    lines.append(f"    case {ci * stride}u: h = fnv_mix(h, u{ci % 4} + {ci}u); break;")
                lines.append(f"    default: h = rotl32(h, {rng.randint(1, 30)}u); break;")
                lines.append("  }")
            elif kind == "loop":
                iters = rng.randint(2, 16)
                lines.append(f"  for (uint32_t i = 0; i < {iters}u; ++i) {{")
                lines.append(f"    uint32_t idx = (i + u0) % {arr_n}u;")
                lines.append("    arr[idx] = fnv_mix(arr[idx], u1 + i);")
                lines.append("    h = fnv_mix(h, arr[idx]);")
                lines.append("  }")
            elif kind == "i64":
                lines.append("  c = safe_shl64(c ^ (uint64_t)u0, u1) + ((uint64_t)u2 * (uint64_t)u3);")
                lines.append("  c = safe_shr64(c, u0) ^ (uint64_t)h;")
                lines.append("  h = fnv_mix64(h, c);")
            else:
                lines.append(f"  g_vol = arr[u0 % {arr_n}u] ^ g_tbl[u1 % {g_arr_len}u];")
                lines.append("  h = fnv_mix(h, g_vol);")

        # Shallow call chain to an earlier helper
        if hi > 0 and rng.random() < 0.7:
            callee = rng.choice(helper_names[:hi])
            lines.append(f"  h = fnv_mix(h, {callee}(u0, u1, c ^ (uint64_t)u2));")

        lines.append("  return fnv_mix(fnv_mix(h, u0 ^ u1), u2 ^ u3);")
        lines.append("}")
        lines.append("")

    # fuzz_entry
    lines.extend([
        "uint32_t fuzz_entry(void) {",
        "  (void)g_tbl; (void)g_vol;",
        f"  uint32_t h = 0x{rng.getrandbits(32):08x}u;",
        f"  SmallPair sp = {{(int16_t){rng.randint(-30000, 30000)}, (uint16_t){rng.randint(0, 65000)}u}};",
        f"  Pair8 p = {{0x{rng.getrandbits(32):08x}u, 0x{rng.getrandbits(32):08x}u}};",
        f"  Big24 b = make_big24(sp, p, 0x{rng.getrandbits(32):08x}u);",
        "  for (int i = 0; i < 6; ++i) h = fnv_mix(h, b.d[i]);",
    ])
    for _hi, fname in enumerate(helper_names):
        s_a = rng.getrandbits(32)
        s_b = rng.getrandbits(32)
        s_c = rng.getrandbits(64)
        lines.append(f"  h = fnv_mix(h, {fname}(h ^ 0x{s_a:08x}u, 0x{s_b:08x}u, 0x{s_c:016x}ULL));")
    lines.extend([
        "  return h;",
        "}",
        "",
    ])
    return "\n".join(lines)


def run_one(
    idx: int,
    seed: int,
    td: str,
    tc_start: str,
    rh_start: str,
    tc_lds: str,
    rh_lds: str,
    tc_rt: str,
    tc_libc: str,
    rh_rt: str,
    rh_libc: str,
    host_drv: str,
    tgt_drv: str,
    fail_dir: str | None,
    host_cc: str = "cc",
    clang_bin: str = CLANG,
    lld_bin: str = LLD,
) -> tuple[int, int, str]:
    src_path = os.path.join(td, f"fuzz_{idx:04d}.c")
    code = gen_program(seed)
    with open(src_path, "w", encoding="utf-8") as f:
        f.write(code)

    def save_failure(reason: str) -> None:
        if fail_dir:
            os.makedirs(fail_dir, exist_ok=True)
            dst = os.path.join(fail_dir, f"fuzz_{idx:04d}_seed{seed}.c")
            shutil.copy2(src_path, dst)
            with open(dst + ".err", "w", encoding="utf-8") as ef:
                ef.write(reason + "\n")

    try:
        # 1. Host reference (full 32-bit CRC printed in hex)
        host_bin = os.path.join(td, f"fuzz_{idx:04d}.host")
        subprocess.check_call(
            [host_cc, "-std=c11", "-O2", "-Wall", "-Werror", "-Wno-unused-function", "-Wno-self-assign", src_path, host_drv, "-o", host_bin],
            stderr=subprocess.PIPE,
        )
        expected = int(subprocess.check_output([host_bin], text=True).strip(), 16)

        # 2. TriCore tc37x -O2 and -Oz on live QEMU (full 32-bit d2 comparison)
        for opt in ("-O2", "-Oz"):
            tc_obj = os.path.join(td, f"fuzz_{idx:04d}.tc.{opt[1:]}.o")
            tc_elf = os.path.join(td, f"fuzz_{idx:04d}.tc.{opt[1:]}.elf")
            subprocess.check_call(
                [clang_bin, "--target=tricore-unknown-none-eabi", "-mcpu=tc37x", "-std=c11",
                 "-ffreestanding", "-fno-builtin", opt, "-c", src_path, "-o", tc_obj],
                stderr=subprocess.PIPE,
            )
            subprocess.check_call(
                [lld_bin, "-flavor", "gnu", "--gc-sections", "-T", tc_lds,
                 tc_start, tc_obj, tgt_drv, tc_libc, tc_rt, "-o", tc_elf],
                stderr=subprocess.PIPE,
            )
            halt_pc = _cdiff.find_symbol(tc_elf, "_halt")
            got = _cdiff.run_qemu_tricore(tc_elf, halt_pc)
            if got != expected:
                msg = (
                    f"MISMATCH idx={idx} seed={seed} tc37x {opt}: "
                    f"got=0x{got:08x} != host=0x{expected:08x}"
                )
                save_failure(msg)
                return idx, seed, msg

        # 3. RH850 g4mh -O2 ELF + e_flags check
        rh_obj = os.path.join(td, f"fuzz_{idx:04d}.rh.o")
        rh_elf = os.path.join(td, f"fuzz_{idx:04d}.rh.elf")
        subprocess.check_call(
            [clang_bin, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-std=c11",
             "-ffreestanding", "-fno-builtin", "-O2", "-c", src_path, "-o", rh_obj],
            stderr=subprocess.PIPE,
        )
        subprocess.check_call(
            [lld_bin, "-flavor", "gnu", "--gc-sections", "-T", rh_lds,
             rh_start, rh_obj, os.path.join(td, "rh_drv.o"), rh_libc, rh_rt, "-o", rh_elf],
            stderr=subprocess.PIPE,
        )
        rh_flags = _cdiff.read_elf32_flags(rh_elf)
        if rh_flags != 0x301501:
            msg = f"RH850 e_flags mismatch idx={idx} seed={seed}: 0x{rh_flags:x} != 0x301501"
            save_failure(msg)
            return idx, seed, msg
        qemu_rh = _cdiff.find_qemu_rh850()
        if qemu_rh is not None:
            rh_halt = _cdiff.find_symbol(rh_elf, "_halt")
            rh_got = _cdiff.run_qemu_rh850(rh_elf, rh_halt, qemu_bin=qemu_rh)
            if rh_got != expected:
                msg = (
                    f"MISMATCH idx={idx} seed={seed} rh850-u2b -O2: "
                    f"got=0x{rh_got:08x} != host=0x{expected:08x}"
                )
                save_failure(msg)
                return idx, seed, msg

        return idx, seed, ""
    except Exception as exc:
        msg = f"FAIL idx={idx} seed={seed}: {exc}"
        save_failure(msg)
        return idx, seed, msg


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Randomized UB-free C11 differential fuzzer")
    parser.add_argument("--count", type=int, default=100, help="Number of programs to generate")
    parser.add_argument("--seed", type=int, default=20261223, help="Base PRNG seed")
    parser.add_argument("--workers", type=int, default=min(16, os.cpu_count() or 4))
    parser.add_argument(
        "--keep-fail-dir",
        default=os.path.join(ROOT, "build", "c-fuzz", "failures"),
        help="Directory to save failing reproducers",
    )
    args = parser.parse_args(argv)

    clang_bin = os.environ.get("CLANG", CLANG)
    lld_bin = os.environ.get("LLD", LLD)
    llvm_mc_bin = os.environ.get("LLVM_MC", LLVM_MC)
    host_cc = os.environ.get("HOST_CC", "cc")
    cli_util.require_tools(
        [
            cli_util.ToolSpec("clang", clang_bin, "Run 'make install-toolchain' first."),
            cli_util.ToolSpec("lld", lld_bin, "Run 'make install-toolchain' or 'make build-llvm' first."),
            cli_util.ToolSpec("llvm-mc", llvm_mc_bin, "Run 'make build-llvm' first."),
            cli_util.ToolSpec("qemu-system-tricore", "qemu-system-tricore", "Install qemu-system-misc."),
            cli_util.ToolSpec("cc", host_cc, "Install a host C compiler or set HOST_CC."),
        ],
        root=Path(ROOT),
    )

    t0 = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="rustauto-cfuzz-") as td:
        tc_start = os.path.join(td, "tc_start.o")
        rh_start = os.path.join(td, "rh_start.o")
        mc_inc = ["-I", ROOT, "-I", os.path.join(ROOT, "bsp", "common")]
        subprocess.check_call(
            [llvm_mc_bin, "-triple=tricore-unknown-none-eabi", "-mcpu=tc37x", *mc_inc, "-filetype=obj",
             os.path.join(ROOT, "bsp/tricore-tc3xx/start_qemu.s"), "-o", tc_start]
        )
        subprocess.check_call(
            [llvm_mc_bin, "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", *mc_inc, "-filetype=obj",
             os.path.join(ROOT, "bsp/rh850-u2x/start.s"), "-o", rh_start]
        )

        host_drv = os.path.join(td, "host_drv.c")
        with open(host_drv, "w", encoding="utf-8") as f:
            f.write(
                '#include <stdint.h>\n#include <stdio.h>\n'
                'extern uint32_t fuzz_entry(void);\n'
                'int main(void){ printf("%08x\\n", fuzz_entry()); return 0; }\n'
            )

        tgt_drv_src = os.path.join(td, "tgt_drv.c")
        with open(tgt_drv_src, "w", encoding="utf-8") as f:
            f.write(
                '#include <stdint.h>\n'
                'extern uint32_t fuzz_entry(void);\n'
                'uint32_t rust_main(void){ return fuzz_entry(); }\n'
            )
        tc_drv = os.path.join(td, "tc_drv.o")
        rh_drv = os.path.join(td, "rh_drv.o")
        subprocess.check_call(
            [clang_bin, "--target=tricore-unknown-none-eabi", "-mcpu=tc37x", "-ffreestanding",
             "-O2", "-c", tgt_drv_src, "-o", tc_drv]
        )
        subprocess.check_call(
            [clang_bin, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-ffreestanding",
             "-O2", "-c", tgt_drv_src, "-o", rh_drv]
        )

        tc_lds = os.path.join(ROOT, "bsp/tricore-tc3xx/qemu-testboard.x")
        rh_lds = os.path.join(ROOT, "bsp/rh850-u2x/memory.x")
        tc_rt = os.path.join(
            ROOT, "build/toolchain/lib/clang-runtimes/tricore/tc162/lib/libclang_rt.builtins.a"
        )
        tc_libc = os.path.join(
            ROOT, "build/toolchain/lib/clang-runtimes/tricore/tc162/lib/libc.a"
        )
        rh_rt = os.path.join(
            ROOT, "build/toolchain/lib/clang-runtimes/rh850/g4mh/lib/libclang_rt.builtins.a"
        )
        rh_libc = os.path.join(
            ROOT, "build/toolchain/lib/clang-runtimes/rh850/g4mh/lib/libc.a"
        )

        failures = []
        with ThreadPoolExecutor(max_workers=args.workers) as pool:
            futs = [
                pool.submit(
                    run_one,
                    i,
                    args.seed + i * 7919,
                    td,
                    tc_start,
                    rh_start,
                    tc_lds,
                    rh_lds,
                    tc_rt,
                    tc_libc,
                    rh_rt,
                    rh_libc,
                    host_drv,
                    tc_drv,
                    args.keep_fail_dir,
                    host_cc,
                    clang_bin,
                    lld_bin,
                )
                for i in range(args.count)
            ]
            for fut in futs:
                idx, seed, err = fut.result()
                if err:
                    failures.append((idx, seed, err))

        dt = time.monotonic() - t0
        if failures:
            for _idx, _seed, err in sorted(failures)[:10]:
                print(f"[FAIL] {err}", file=sys.stderr)
            print(
                f"C differential fuzzer FAILED: {len(failures)}/{args.count} failed "
                f"(seed={args.seed}, {dt:.1f}s); reproducers saved under {args.keep_fail_dir}",
                file=sys.stderr,
            )
            raise SystemExit(1)
        print(
            f"C differential fuzzer PASSED: {args.count}/{args.count} programs x (-O2, -Oz) "
            f"bit-exact on QEMU tc37x + RH850 ELF (seed={args.seed}, {dt:.1f}s)."
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
