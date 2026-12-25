#!/usr/bin/env python3
"""Real Vendor ABI Interop Test Suite (AURIX GCC 11.3.1 & Renesas CC-RH V2.08.00).

1. TriCore TC1.8 3-way interop (AURIX GCC + RustAuto Clang + RustAuto rustc):
   Links tc_gcc_side.o + tc_clang_side.o + tc_rustauto_side.o via tricore-elf-ld
   into a RAM-only ELF and (with --hil) runs 10 bidirectional ABI tests live on
   physical AURIX TC4D9XP silicon.
2. RH850 G4MH (Renesas CC-RH V2.08.00 vs RustAuto Clang/rustc):
   Compiles rh850_abi_probe.c with both compilers, verifies register-level parity
   on the compatible subset, attempts lld link of CC-RH .obj + RustAuto .o, and
   programmatically asserts the 4 documented CC-RH vs ELF-EABI divergences.
"""

import argparse
import os
import re
import shutil
import socket
import struct
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILD_DIR = ROOT / "build" / "vendor-abi"
TEST_DIR = ROOT / "tests" / "vendor-abi"
MAILBOX_ADDR = 0x70030000
PSPR0_RANGE = (0x70100000, 0x70110000)
DSPR0_RANGE = (0x70020000, 0x70038000)

DEFAULT_AURIX_GCC = "/mnt/data/BSPs/Infineon/aurixgcc_03-2026/bin/tricore-elf-gcc"
DEFAULT_AURIX_LD = "/mnt/data/BSPs/Infineon/aurixgcc_03-2026/bin/tricore-elf-ld"
DEFAULT_CCRH = "/usr/local/Renesas/CC-RH/V2.08.00/bin/ccrh"

TC_TEST_NAMES = (
    "mixed ptr/data + i64 split + d5 backfill + a2 ret",
    "<=8B int struct (Pair) arg & ret",
    "<=8B MixedPI { *const i32, i32 } arg & ret",
    "<=8B TwoPtr { *const i32, *const i32 } arg & ret",
    "16B Big struct sret & indirect arg",
    "i64 even-pair arg & ret (32-bit carry)",
    "f32 + f64 DFPU arg & ret",
    "6-arg stack spill ([sp+0], [sp+4])",
    "stack-only varargs (va_start/va_arg)",
    "3-way chain (rustc -> GCC -> rustc -> Clang -> GCC)",
)
TC_EXPECTED = (20, 74, 28, 71, 80, 1, 1, 91, 150, 198)


def find_tool(override: str | None, default_path: str, name: str) -> str | None:
    if override:
        return override if os.path.isfile(override) and os.access(override, os.X_OK) else None
    if os.path.isfile(default_path) and os.access(default_path, os.X_OK):
        return default_path
    return shutil.which(name)


def run(cmd: list[str], allow_fail: bool = False) -> subprocess.CompletedProcess:
    proc = subprocess.run(cmd, cwd=ROOT, text=True, capture_output=True)
    if proc.returncode != 0 and not allow_fail:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd)}\n"
            f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    return proc


def in_ram(addr: int, size: int) -> bool:
    end = addr + size
    return any(addr >= lo and end <= hi for lo, hi in (PSPR0_RANGE, DSPR0_RANGE))


def parse_elf32(path: Path, check_ram: bool = False):
    data = path.read_bytes()
    if data[:4] != b"\x7fELF" or data[4] != 1 or data[5] != 1:
        raise ValueError(f"{path} is not ELF32 little-endian")
    e_entry, e_phoff, e_shoff = struct.unpack_from("<III", data, 24)
    e_phentsize, e_phnum, e_shentsize, e_shnum, e_shstrndx = struct.unpack_from(
        "<HHHHH", data, 42
    )
    segs = []
    for i in range(e_phnum):
        p_type, p_offset, _va, p_paddr, p_filesz, p_memsz, _fl, _al = struct.unpack_from(
            "<IIIIIIII", data, e_phoff + i * e_phentsize
        )
        if p_type == 1:
            if check_ram and not in_ram(p_paddr, p_memsz):
                raise RuntimeError(
                    f"Non-RAM PT_LOAD in {path}: paddr=0x{p_paddr:08x} memsz=0x{p_memsz:x}"
                )
            if p_filesz > 0:
                segs.append((p_paddr, data[p_offset : p_offset + p_filesz], p_memsz))

    sh_str_off, sh_str_sz = struct.unpack_from(
        "<II", data, e_shoff + e_shstrndx * e_shentsize + 16
    )
    shstrtab = data[sh_str_off : sh_str_off + sh_str_sz]
    syms: dict[str, tuple[int, int]] = {}
    for i in range(e_shnum):
        sh_name, sh_type, _f, _a, sh_off, sh_sz, sh_link, _i, _al, sh_es = struct.unpack_from(
            "<IIIIIIIIII", data, e_shoff + i * e_shentsize
        )
        if sh_type == 2 and sh_es == 16 and sh_link < e_shnum:
            str_off, str_sz = struct.unpack_from("<II", data, e_shoff + sh_link * e_shentsize + 16)
            strtab = data[str_off : str_off + str_sz]
            for pos in range(sh_off, sh_off + sh_sz, 16):
                st_name, st_value, st_size, _inf, _oth, _shn = struct.unpack_from(
                    "<IIIBBH", data, pos
                )
                s_end = strtab.find(b"\x00", st_name)
                if s_end != -1:
                    name = strtab[st_name:s_end].decode("utf-8", errors="ignore")
                    if name:
                        syms[name] = (st_value, st_size)
    return e_entry, segs, syms


def port_open(host: str, port: int) -> bool:
    try:
        with socket.create_connection((host, port), timeout=0.3):
            return True
    except OSError:
        return False


def to_wine_path(path: str) -> str:
    return "Z:" + os.path.abspath(path).replace("/", "\\")


def run_tricore_hil(
    elf_path: Path,
    workspace: str,
    winidea: str,
    host: str,
    port: int,
    launch: bool,
    reboot_flash: bool,
    timeout_ms: int,
) -> tuple[int, int, int, list[int]]:
    import isystem.connect as ic

    proc = None
    cmgr = None
    try:
        if not port_open(host, port):
            if not launch:
                raise RuntimeError(f"winIDEA not listening on {host}:{port}")
            env = os.environ.copy()
            env.setdefault("DISPLAY", ":0")
            proc = subprocess.Popen(
                [winidea, to_wine_path(workspace)],
                cwd="/tmp",
                env=env,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            for _ in range(60):
                if port_open(host, port):
                    break
                time.sleep(0.5)
            else:
                raise RuntimeError(f"Timed out waiting for winIDEA TCP {port}")

        cmgr = ic.ConnectionMgr()
        cmgr.connect(host, port)
        sess = ic.CSessionCtrl(cmgr)
        ec = ic.CExecutionController(cmgr)
        dc = ic.CDataController(cmgr)
        sess.begin_attach()

        entry, segs, syms = parse_elf32(elf_path, check_ram=True)
        halt_addr = syms["_halt"][0]
        ec.reset()
        ec.waitUntilStopped(5000)

        for paddr, blob, _memsz in segs:
            dc.writeMemory(ic.IConnectDebug.fMonitor, 0, paddr, len(blob), 1, ic.VectorBYTE(blob))
        dc.writeMemory(
            ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 64, 1, ic.VectorBYTE(bytes(64))
        )
        dc.writeRegister(ic.IConnectDebug.fMonitor, "PSW", ic.CValueType(32, 0x00000B80))
        dc.writeRegister(ic.IConnectDebug.fMonitor, "PC", ic.CValueType(32, entry))

        ec.runUntilAddress(0, halt_addr)
        stopped = ec.waitUntilStopped(timeout_ms)
        pc_post = dc.readRegister(ic.IConnectDebug.fMonitor, "PC").getLong() & 0xFFFFFFFF
        if not stopped or pc_post != halt_addr:
            raise RuntimeError(
                f"Failed to stop at _halt=0x{halt_addr:08x} (stopped={stopped}, PC=0x{pc_post:08x})"
            )

        raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 64, 1))[:64]
        words = struct.unpack("<16I", raw)
        magic, pass_mask, fail_mask = words[0], words[1], words[2]
        values = list(words[3:13])

        if reboot_flash:
            ec.resetAndRun()
        return magic, pass_mask, fail_mask, values
    finally:
        if cmgr is not None:
            try:
                cmgr.disconnect(0)
            except Exception:
                pass
        if proc is not None:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()


def extract_asm_fn(asm: str, name: str) -> str:
    m = re.search(rf"^{re.escape(name)}:\s*(.*?)(?=^[A-Za-z_][\w.]*:|\Z)", asm, re.M | re.S)
    return m.group(1) if m else ""


def main() -> int:
    ap = argparse.ArgumentParser(description="Real Vendor ABI Interop Test Suite")
    ap.add_argument("--hil", action="store_true", help="Run TriCore ELF live on TC4D9XP")
    ap.add_argument("--workspace", default=os.path.expanduser("~/Documents/RustAuto.xjrf"))
    ap.add_argument("--winidea", default="/snap/bin/winidea")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=5315)
    ap.add_argument("--launch", action=argparse.BooleanOptionalAction, default=True)
    ap.add_argument("--reboot-flash", action="store_true")
    ap.add_argument("--timeout-ms", type=int, default=10000)
    ap.add_argument("--out", default=str(ROOT / "qualification" / "ABI_INTEROP.md"))
    args = ap.parse_args()

    BUILD_DIR.mkdir(parents=True, exist_ok=True)

    clang = str(ROOT / "build" / "toolchain" / "bin" / "clang")
    rustc = str(ROOT / "build" / "toolchain" / "bin" / "rustc")
    lld = str(ROOT / "build" / "llvm-rustc" / "bin" / "lld")
    llvm_mc = str(ROOT / "build" / "llvm-rustc" / "bin" / "llvm-mc")
    aurix_gcc = find_tool(None, DEFAULT_AURIX_GCC, "tricore-elf-gcc")
    aurix_ld = find_tool(None, DEFAULT_AURIX_LD, "tricore-elf-ld")
    ccrh = find_tool(None, DEFAULT_CCRH, "ccrh")

    if not aurix_gcc or not aurix_ld or not ccrh:
        raise RuntimeError(
            f"Missing vendor tools: aurix_gcc={aurix_gcc}, aurix_ld={aurix_ld}, ccrh={ccrh}"
        )

    gcc_ver = run([aurix_gcc, "--version"]).stdout.splitlines()[0]
    ccrh_p = run([ccrh, "-v"], allow_fail=True)
    ccrh_ver = (ccrh_p.stdout + "\n" + ccrh_p.stderr).strip().splitlines()[0].strip()

    # ------------------------------------------------------------------
    # 1. TriCore TC1.8 3-way interop ELF
    # ------------------------------------------------------------------
    tc_start_o = BUILD_DIR / "tc_start_ram.o"
    tc_gcc_o = BUILD_DIR / "tc_gcc_side.o"
    tc_clang_o = BUILD_DIR / "tc_clang_side.o"
    tc_rustc_o = BUILD_DIR / "tc_rustauto_side.o"
    tc_elf = BUILD_DIR / "tc4d9_vendor_abi.elf"

    run([llvm_mc, "-triple=tricore-unknown-none-eabi", "-mcpu=tc4dx", "-filetype=obj",
         str(ROOT / "bsp" / "tricore-tc4xx" / "start_ram.s"), "-o", str(tc_start_o)])
    run([aurix_gcc, "-mcpu=tc4DAx", "-std=c11", "-O2", "-ffreestanding", "-fno-builtin",
         "-c", str(TEST_DIR / "tc_gcc_side.c"), "-o", str(tc_gcc_o)])
    run([clang, "--target=tricore-unknown-none-eabi", "-mcpu=tc49x", "-std=c11", "-O2",
         "-ffreestanding", "-fno-builtin",
         "-c", str(TEST_DIR / "tc_clang_side.c"), "-o", str(tc_clang_o)])
    run([rustc, "--target", "tricore-tc18-unknown-none-eabi", "--edition", "2024",
         "-C", "opt-level=2", "-C", "panic=abort", "--emit=obj",
         str(TEST_DIR / "tc_rustauto_side.rs"), "-o", str(tc_rustc_o)])
    run([aurix_ld, "--mcpu=tc18", "-T", str(ROOT / "bsp" / "tricore-tc4xx" / "ram-hil.x"),
         str(tc_start_o), str(tc_rustc_o), str(tc_clang_o), str(tc_gcc_o), "-o", str(tc_elf)])
    parse_elf32(tc_elf, check_ram=True)
    print(f"[TC1.8 ELF OK] Linked 3-way ELF {tc_elf} (strict RAM-only PT_LOAD)")

    tc_results = None
    if args.hil:
        print("Running TriCore TC1.8 3-way vendor ABI interop live on AURIX TC4D9XP...")
        magic, pass_mask, fail_mask, values = run_tricore_hil(
            tc_elf, args.workspace, args.winidea, args.host, args.port,
            args.launch, args.reboot_flash, args.timeout_ms,
        )
        tc_results = (magic, pass_mask, fail_mask, values)
        for i, name in enumerate(TC_TEST_NAMES):
            ok = bool((pass_mask >> i) & 1) and not bool((fail_mask >> i) & 1)
            print(f"  [{'PASS' if ok else 'FAIL'}] {i}: {name} (got={values[i]}, exp={TC_EXPECTED[i]})")
        if magic != 0xAB104D90 or pass_mask != 0x3FF or fail_mask != 0:
            raise RuntimeError(
                f"TC4D9XP ABI interop FAILED: magic=0x{magic:08x} "
                f"pass=0x{pass_mask:03x} fail=0x{fail_mask:03x}"
            )
        print("TC4D9XP 3-way vendor ABI interop: 10/10 PASS!")

    # ------------------------------------------------------------------
    # 2. RH850 G4MH CC-RH vs RustAuto ABI verification + lld link check
    # ------------------------------------------------------------------
    ccrh_inc = str(Path(ccrh).resolve().parent.parent / "inc")
    rh_ccrh_asm_path = BUILD_DIR / "rh850_ccrh_probe.asm"
    rh_ccrh_obj = BUILD_DIR / "rh850_ccrh_probe.obj"
    rh_clang_asm_path = BUILD_DIR / "rh850_clang_probe.s"
    rh_clang_ccrh_asm_path = BUILD_DIR / "rh850_clang_ccrh_probe.s"
    rh_rustc_obj = BUILD_DIR / "rh850_rustauto_ccrh.o"
    rh_interop_elf = BUILD_DIR / "rh850_ccrh_interop.elf"

    run([ccrh, "-Xcpu=g4mh", "-Xdbl_size=8", "-lang=c99", "-Ospeed", "-S",
         f"-I{ccrh_inc}", f"-o{rh_ccrh_asm_path}", str(TEST_DIR / "rh850_abi_probe.c")])
    run([ccrh, "-Xcpu=g4mh", "-Xdbl_size=8", "-lang=c99", "-Ospeed", "-c",
         f"-I{ccrh_inc}", f"-o{rh_ccrh_obj}", str(TEST_DIR / "rh850_abi_probe.c")])
    run([clang, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-std=c11", "-O2",
         "-ffreestanding", "-fno-builtin", "-S",
         str(TEST_DIR / "rh850_abi_probe.c"), "-o", str(rh_clang_asm_path)])
    run([clang, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-mabi=ccrh",
         "-std=c11", "-O2", "-ffreestanding", "-fno-builtin", "-S",
         str(TEST_DIR / "rh850_abi_probe.c"), "-o", str(rh_clang_ccrh_asm_path)])
    run([rustc, "--target", "rh850-g4mh-unknown-none-eabi", "--edition", "2024",
         "-C", "opt-level=2", "-C", "panic=abort", "--emit=obj",
         str(TEST_DIR / "rh850_rustauto_ccrh.rs"), "-o", str(rh_rustc_obj)])

    ccrh_asm = rh_ccrh_asm_path.read_text()
    clang_asm = rh_clang_asm_path.read_text()
    clang_ccrh_asm = rh_clang_ccrh_asm_path.read_text()

    compat_checks = [
        ("r6..r9 scalar args -> r10 ret",
         "r6" in extract_asm_fn(ccrh_asm, "_rh_scalars")
         and "r9" in extract_asm_fn(ccrh_asm, "_rh_scalars")
         and "r10" in extract_asm_fn(ccrh_asm, "_rh_scalars")
         and "r6" in extract_asm_fn(clang_asm, "rh_scalars")
         and "r9" in extract_asm_fn(clang_asm, "rh_scalars")
         and "r10" in extract_asm_fn(clang_asm, "rh_scalars")),
        ("6-arg stack spill ([r3+0], [r3+4])",
         "0x00000000[r3]" in extract_asm_fn(ccrh_asm, "_rh_many_args")
         and "0x00000004[r3]" in extract_asm_fn(ccrh_asm, "_rh_many_args")
         and "0[r3]" in extract_asm_fn(clang_asm, "rh_many_args")
         and "4[r3]" in extract_asm_fn(clang_asm, "rh_many_args")),
        ("f32 addf.s r7, r6, r10",
         "addf.s r7, r6, r10" in extract_asm_fn(ccrh_asm, "_rh_add_f32")
         and "addf.s r7, r6, r10" in extract_asm_fn(clang_asm, "rh_add_f32")),
        ("f64 even-aligned addf.d r8, r6, r10",
         "addf.d r8, r6, r10" in extract_asm_fn(ccrh_asm, "_rh_add_f64")
         and "addf.d r8, r6, r10" in extract_asm_fn(clang_asm, "rh_add_f64")),
        ("<=8B Pair struct arg (r6, r7 -> r10)",
         "r6" in extract_asm_fn(ccrh_asm, "_rh_sum_pair")
         and "r7" in extract_asm_fn(ccrh_asm, "_rh_sum_pair")
         and "r6" in extract_asm_fn(clang_asm, "rh_sum_pair")
         and "r7" in extract_asm_fn(clang_asm, "rh_sum_pair")),
        ("<=8B MixedPI arg (0[r6] + r7 -> r10)",
         "0x00000000[r6]" in extract_asm_fn(ccrh_asm, "_rh_eval_mixed")
         and "0[r6]" in extract_asm_fn(clang_asm, "rh_eval_mixed")),
    ]
    for label, ok in compat_checks:
        print(f"  [{'PASS' if ok else 'FAIL'}] RH850 compat: {label}")
        if not ok:
            raise RuntimeError(f"RH850 compat check failed: {label}")

    ccrh_parity_checks = [
        ("Leading '_' symbol prefix",
         ".public _rh_scalars" in ccrh_asm and "_rh_scalars:" in clang_ccrh_asm),
        ("Unaligned r7:r8 64-bit arg after 32-bit arg",
         "add r7, r10" in extract_asm_fn(ccrh_asm, "_rh_delta_i32_i64")
         and "r8" in extract_asm_fn(ccrh_asm, "_rh_delta_i32_i64")
         and "r7" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_i32_i64")
         and "r8" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_i32_i64")
         and "r9" not in extract_asm_fn(clang_ccrh_asm, "_rh_delta_i32_i64")),
        ("Hidden sret ptr in r6 for <=8B struct return",
         "[r6]" in extract_asm_fn(ccrh_asm, "_rh_delta_make_pair")
         and "[r6]" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_make_pair")),
        ("Varargs register save area (r7..r9 pushed)",
         "st.w r7" in extract_asm_fn(ccrh_asm, "_rh_delta_vararg_sum")
         and "st23.dw r8" in extract_asm_fn(ccrh_asm, "_rh_delta_vararg_sum")
         and "st.w r7" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_vararg_sum")
         and "st.w r8" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_vararg_sum")
         and "st.w r9" in extract_asm_fn(clang_ccrh_asm, "_rh_delta_vararg_sum")),
    ]
    for label, ok in ccrh_parity_checks:
        print(f"  [{'PASS' if ok else 'FAIL'}] RH850 -mabi=ccrh parity: {label}")
        if not ok:
            raise RuntimeError(f"RH850 -mabi=ccrh parity check failed: {label}")

    delta_checks = [
        ("Leading '_' symbol prefix", ".public _rh_scalars" in ccrh_asm and "rh_scalars:" in clang_asm),
        ("Unaligned r7:r8 64-bit arg after 32-bit arg (ELF skips r7 -> r8:r9)",
         "add r7, r10" in extract_asm_fn(ccrh_asm, "_rh_delta_i32_i64")
         and "r8" in extract_asm_fn(ccrh_asm, "_rh_delta_i32_i64")
         and "add r6, r8" in extract_asm_fn(clang_asm, "rh_delta_i32_i64")
         and "r9" in extract_asm_fn(clang_asm, "rh_delta_i32_i64")),
        ("Hidden sret ptr in r6 for <=8B struct return (ELF returns in r10:r11)",
         "[r6]" in extract_asm_fn(ccrh_asm, "_rh_delta_make_pair")
         and "r10" in extract_asm_fn(clang_asm, "rh_delta_make_pair")
         and "r11" in extract_asm_fn(clang_asm, "rh_delta_make_pair")),
        ("Varargs register save area (r7..r9 pushed; ELF is stack-only)",
         "st.w r7" in extract_asm_fn(ccrh_asm, "_rh_delta_vararg_sum")
         and "st23.dw r8" in extract_asm_fn(ccrh_asm, "_rh_delta_vararg_sum")
         and "add -4, r3" in extract_asm_fn(clang_asm, "rh_delta_vararg_sum")
         and "st23.dw r8" not in extract_asm_fn(clang_asm, "rh_delta_vararg_sum")
         and "st.w r8" not in extract_asm_fn(clang_asm, "rh_delta_vararg_sum")
         and "st.w r9" not in extract_asm_fn(clang_asm, "rh_delta_vararg_sum")),
    ]
    for label, ok in delta_checks:
        print(f"  [{'PASS' if ok else 'FAIL'}] RH850 ELF-EABI backward-compat delta: {label}")
        if not ok:
            raise RuntimeError(f"RH850 ELF-EABI delta assertion failed: {label}")

    lld_proc = run(
        [lld, "-flavor", "gnu", "-e", "rust_main",
         str(rh_rustc_obj), str(rh_ccrh_obj), "-o", str(rh_interop_elf)],
        allow_fail=True,
    )
    lld_ok = lld_proc.returncode == 0
    print(
        f"  [{'PASS' if lld_ok else 'FAIL'}] lld link CC-RH .obj + RustAuto .o: "
        + ("OK" if lld_ok else lld_proc.stderr.strip().splitlines()[0])
    )
    if not lld_ok:
        raise RuntimeError(f"lld failed to link CC-RH .obj: {lld_proc.stderr.strip()}")

    # ------------------------------------------------------------------
    # Emit qualification/ABI_INTEROP.md
    # ------------------------------------------------------------------
    lines = [
        "# RustAuto Real Vendor ABI Interop Report (`TCL_PLAN.md` §2)",
        "",
        "Generated by `scripts/test-vendor-abi.py`.",
        "",
        "## Toolchains",
        "",
        f"- **Infineon AURIX GCC**: `{gcc_ver}` (`-mcpu=tc4DAx -std=c11 -O2 -ffreestanding -fno-builtin`)",
        f"- **Renesas CC-RH**: `{ccrh_ver}` (`-Xcpu=g4mh -Xdbl_size=8 -lang=c99 -Ospeed`)",
        "- **RustAuto Clang**: LLVM `22.1.8` (`-mcpu=tc49x` / `-mcpu=rh850g4mh -O2`)",
        "- **RustAuto rustc**: `rustc 1.100.1` (`tricore-tc18-unknown-none-eabi` / `rh850-g4mh-unknown-none-eabi`)",
        "",
        "## 1. TriCore TC1.8 — 3-Way Interop (AURIX GCC + RustAuto Clang + RustAuto rustc)",
        "",
        "Linked directly via `tricore-elf-ld --mcpu=tc18` into `build/vendor-abi/tc4d9_vendor_abi.elf` (RAM-only `PT_LOAD`).",
        "",
    ]
    if tc_results is not None:
        magic, pass_mask, fail_mask, values = tc_results
        lines += [
            f"Live **AURIX TC4D9XP** silicon verdict (`iC7mini-198684` + `winIDEA`): "
            f"**10/10 PASS** (`magic=0x{magic:08x}`, `pass_mask=0x{pass_mask:03x}`, `fail_mask=0x{fail_mask:03x}`).",
            "",
            "| # | ABI Case | Got | Expected | Verdict |",
            "| :---: | :--- | :---: | :---: | :---: |",
        ]
        for i, name in enumerate(TC_TEST_NAMES):
            lines.append(f"| {i} | {name} | `{values[i]}` | `{TC_EXPECTED[i]}` | **PASS** |")
        lines.append("")
    else:
        lines.append("Linked and RAM-checked on host (pass `--hil` or run `make test-vendor-abi-hil` for live TC4D9XP execution).")
        lines.append("")

    lines += [
        "## 2. RH850 G4MH — Renesas CC-RH V2.08.00 vs RustAuto (`-mabi=ccrh` & ELF-EABI)",
        "",
        f"- **`lld` direct link (`rh850_rustauto_ccrh.o` + `rh850_ccrh_probe.obj`)**: "
        + ("**PASS** (`rh850_ccrh_interop.elf`)" if lld_ok else f"Rejected (`{lld_proc.stderr.strip().splitlines()[0]}`)"),
        "",
        "### Compatible Subset (Verified Identical Register/Stack Lowering)",
        "",
        "| ABI Case | CC-RH V2.08.00 & RustAuto | Status |",
        "| :--- | :--- | :---: |",
    ]
    for label, ok in compat_checks:
        lines.append(f"| {label} | Identical | **{'PASS' if ok else 'FAIL'}** |")

    lines += [
        "",
        "### Opt-In CC-RH ABI Mode Parity (`-mabi=ccrh` / `rh850-*-unknown-none-ccrh`)",
        "",
        "| ABI Rule | CC-RH V2.08.00 | RustAuto (`-mabi=ccrh`) | RustAuto ELF-EABI (default) | Status |",
        "| :--- | :--- | :--- | :--- | :---: |",
        "| Leading symbol prefix | `_sym` | `_sym` | `sym` | **PASS** |",
        "| 64-bit arg after 32-bit arg | Unaligned `r7:r8` | Unaligned `r7:r8` | Even-aligned `r8:r9` (`r7` skipped) | **PASS** |",
        "| `<= 8B` struct return | Hidden `sret` ptr in `r6` | Hidden `sret` ptr in `r6` | Direct in `r10:r11` | **PASS** |",
        "| Variadic functions | Callee pushes `r7..r9` save area | Callee pushes `r7..r9` save area | Stack-only varargs | **PASS** |",
        "",
        "See `qualification/SAFETY_MANUAL.md` for selecting `-mabi=ccrh` / `rh850-*-unknown-none-ccrh` when linking directly with Renesas CC-RH objects.",
        "",
    ]
    Path(args.out).write_text("\n".join(lines))
    print(f"Wrote ABI interop report to {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
