#!/usr/bin/env python3
"""Apples-to-apples Vendor Baseline Benchmark Suite (TriCore TC1.8 & RH850 G4MH).

Compares:
  - TriCore TC1.8 (live AURIX TC4D9XP silicon, CCNT/ICNT/IPC + .text bytes):
      Infineon AURIX GCC (-O2, -Os) vs RustAuto Clang (-O2, -Oz) vs RustAuto rustc (-O2, -Oz)
  - RH850 G4MH (host object .text/.rodata + per-function bytes):
      Renesas CC-RH (-Odefault, -Ospeed, -Osize) vs RustAuto Clang (-O2, -Oz) vs RustAuto rustc (-O2, -Oz)
"""

import argparse
import os
import shutil
import socket
import struct
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILD_DIR = ROOT / "build" / "bench-vendor"
MAILBOX_ADDR = 0x70030000
PSPR0_RANGE = (0x70100000, 0x70110000)
DSPR0_RANGE = (0x70020000, 0x70038000)

KERNELS = ("bench_coremark", "bench_crc32", "bench_fir", "bench_dfpu")
DEFAULT_AURIX_GCC = "/mnt/data/BSPs/Infineon/aurixgcc_03-2026/bin/tricore-elf-gcc"
DEFAULT_CCRH = "/usr/local/Renesas/CC-RH/V2.08.00/bin/ccrh"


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


def parse_elf32(path: Path):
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
            if not in_ram(p_paddr, p_memsz):
                raise RuntimeError(
                    f"Non-RAM PT_LOAD in {path}: paddr=0x{p_paddr:08x} memsz=0x{p_memsz:x}"
                )
            if p_filesz > 0:
                segs.append((p_paddr, data[p_offset : p_offset + p_filesz], p_memsz))

    sh_str_off, sh_str_sz = struct.unpack_from(
        "<II", data, e_shoff + e_shstrndx * e_shentsize + 16
    )
    shstrtab = data[sh_str_off : sh_str_off + sh_str_sz]
    sec_sizes: dict[str, int] = {}
    syms: dict[str, tuple[int, int]] = {}

    for i in range(e_shnum):
        sh_name, sh_type, _f, _a, sh_off, sh_sz, sh_link, _i, _al, sh_es = struct.unpack_from(
            "<IIIIIIIIII", data, e_shoff + i * e_shentsize
        )
        end = shstrtab.find(b"\x00", sh_name)
        sname = shstrtab[sh_name:end].decode("utf-8", errors="ignore") if end != -1 else ""
        sec_sizes[sname] = sec_sizes.get(sname, 0) + sh_sz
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
    return e_entry, segs, syms, sec_sizes


def obj_text_and_funcs(path: Path) -> tuple[int, int, dict[str, int]]:
    _entry, _segs, syms, secs = parse_elf32(path)
    text_sz = sum(sz for name, sz in secs.items() if name == ".text" or name.startswith(".text."))
    ro_sz = sum(
        sz for name, sz in secs.items() if name == ".rodata" or name.startswith(".rodata.")
    )
    funcs = {k: syms.get(k, (0, 0))[1] for k in KERNELS}
    # CC-RH emits leading underscore on C symbols (_bench_coremark) in some ABIs.
    for k in KERNELS:
        if funcs[k] == 0 and f"_{k}" in syms:
            funcs[k] = syms[f"_{k}"][1]
    if text_sz == 0:
        text_sz = sum(funcs.values())
    return text_sz, ro_sz, funcs


def port_open(host: str, port: int) -> bool:
    try:
        with socket.create_connection((host, port), timeout=0.3):
            return True
    except OSError:
        return False


def to_wine_path(path: str) -> str:
    return "Z:" + os.path.abspath(path).replace("/", "\\")


def run_tricore_hil(
    elfs: list[tuple[str, Path]],
    workspace: str,
    winidea: str,
    host: str,
    port: int,
    launch: bool,
    reboot_flash: bool,
    timeout_ms: int,
) -> dict[str, dict[str, int]]:
    import isystem.connect as ic

    proc = None
    cmgr = None
    results: dict[str, dict[str, int]] = {}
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

        fields = (
            "magic",
            "coremark_crc",
            "coremark_ccnt",
            "coremark_icnt",
            "crc32_crc",
            "crc32_ccnt",
            "crc32_icnt",
            "fir_crc",
            "fir_ccnt",
            "fir_icnt",
            "dfpu_crc",
            "dfpu_ccnt",
            "dfpu_icnt",
            "cctrl_active",
            "reserved0",
            "reserved1",
        )

        for label, elf_path in elfs:
            entry, segs, syms, _secs = parse_elf32(elf_path)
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
                    f"{label}: failed to stop at _halt=0x{halt_addr:08x} "
                    f"(stopped={stopped}, PC=0x{pc_post:08x})"
                )

            raw = bytes(dc.readMemory(ic.IConnectDebug.fMonitor, 0, MAILBOX_ADDR, 64, 1))[:64]
            got = dict(zip(fields, struct.unpack("<16I", raw)))
            if got["magic"] != 0xBE4C04D9:
                raise RuntimeError(f"{label}: bad mailbox magic 0x{got['magic']:08x}")
            results[label] = got
            total_cc = (
                got["coremark_ccnt"] + got["crc32_ccnt"] + got["fir_ccnt"] + got["dfpu_ccnt"]
            )
            print(
                f"  [TC4D9XP PASS] {label:22s} total={total_cc:>8d} cyc "
                f"(coremark={got['coremark_ccnt']}, crc32={got['crc32_ccnt']}, "
                f"fir={got['fir_ccnt']}, dfpu={got['dfpu_ccnt']})"
            )

        if reboot_flash:
            ec.resetAndRun()
        return results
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


def fmt_delta(val: int, ref: int | None) -> str:
    if ref is None or ref == 0:
        return "baseline"
    pct = (val - ref) * 100.0 / ref
    return f"{pct:+.1f}%"


def main() -> int:
    ap = argparse.ArgumentParser(description="Vendor baseline benchmark comparison")
    ap.add_argument("--aurix-gcc", default=None)
    ap.add_argument("--ccrh", default=None)
    ap.add_argument("--skip-hil", action="store_true")
    ap.add_argument("--workspace", default=os.path.expanduser("~/Documents/RustAuto.xjrf"))
    ap.add_argument("--winidea", default="/snap/bin/winidea")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=5315)
    ap.add_argument("--launch", action=argparse.BooleanOptionalAction, default=True)
    ap.add_argument("--reboot-flash", action="store_true")
    ap.add_argument("--timeout-ms", type=int, default=10000)
    ap.add_argument("--out", default=str(ROOT / "qualification" / "BENCHMARKS.md"))
    args = ap.parse_args()

    BUILD_DIR.mkdir(parents=True, exist_ok=True)

    clang = str(ROOT / "build" / "toolchain" / "bin" / "clang")
    rustc = str(ROOT / "build" / "toolchain" / "bin" / "rustc")
    lld = str(ROOT / "build" / "llvm-rustc" / "bin" / "lld")
    llvm_mc = str(ROOT / "build" / "llvm-rustc" / "bin" / "llvm-mc")
    aurix_gcc = find_tool(args.aurix_gcc, DEFAULT_AURIX_GCC, "tricore-elf-gcc")
    ccrh = find_tool(args.ccrh, DEFAULT_CCRH, "ccrh")

    print(f"RustAuto clang : {clang}")
    print(f"RustAuto rustc : {rustc}")
    print(f"AURIX GCC      : {aurix_gcc or 'NOT FOUND (skipping)'}")
    print(f"Renesas CC-RH  : {ccrh or 'NOT FOUND (skipping)'}")

    bench_c = str(ROOT / "benchmarks" / "vendor_bench.c")
    bench_rs = str(ROOT / "benchmarks" / "vendor_bench.rs")
    bench_h_dir = str(ROOT / "benchmarks")
    tc_harness_c = str(ROOT / "benchmarks" / "tc4d9_bench_harness.c")
    tc_start_s = str(ROOT / "bsp" / "tricore-tc4xx" / "start_ram.s")
    tc_ld = str(ROOT / "bsp" / "tricore-tc4xx" / "ram-hil.x")

    # ------------------------------------------------------------------
    # Build TriCore TC1.8 benchmark ELFs sharing identical harness/startup
    # ------------------------------------------------------------------
    tc_start_o = BUILD_DIR / "tc_start_ram.o"
    tc_harness_o = BUILD_DIR / "tc_harness.o"
    run([llvm_mc, "-triple=tricore-unknown-none-eabi", "-mcpu=tc4dx", "-filetype=obj", tc_start_s, "-o", str(tc_start_o)])
    run([clang, "--target=tricore-unknown-none-eabi", "-mcpu=tc49x", "-std=c11", "-O2", "-ffreestanding", "-I", bench_h_dir, "-c", tc_harness_c, "-o", str(tc_harness_o)])

    tricore_ld = find_tool(
        None,
        "/mnt/data/BSPs/Infineon/aurixgcc_03-2026/bin/tricore-elf-ld",
        "tricore-elf-ld",
    )
    tc_specs: list[tuple[str, Path, list[str], bool]] = []
    if aurix_gcc:
        for opt in ("-O2", "-Os"):
            obj = BUILD_DIR / f"tc_aurix_gcc_{opt[1:]}.o"
            tc_specs.append(
                (
                    f"AURIX GCC {opt}",
                    obj,
                    [aurix_gcc, "-mcpu=tc4DAx", "-std=c11", opt, "-ffreestanding", "-fno-builtin", "-I", bench_h_dir, "-c", bench_c, "-o", str(obj)],
                    True,
                )
            )
    for opt in ("-O2", "-Oz"):
        obj = BUILD_DIR / f"tc_rustauto_clang_{opt[1:]}.o"
        tc_specs.append(
            (
                f"RustAuto Clang {opt}",
                obj,
                [clang, "--target=tricore-unknown-none-eabi", "-mcpu=tc49x", "-std=c11", opt, "-ffreestanding", "-fno-builtin", "-I", bench_h_dir, "-c", bench_c, "-o", str(obj)],
                False,
            )
        )
    for opt, rflag in (("-O2", "2"), ("-Oz", "z")):
        obj = BUILD_DIR / f"tc_rustauto_rustc_{opt[1:]}.o"
        tc_specs.append(
            (
                f"RustAuto rustc {opt}",
                obj,
                [rustc, "--target", "tricore-tc18-unknown-none-eabi", "--edition", "2024", "-C", f"opt-level={rflag}", "-C", "panic=abort", "--emit=obj", bench_rs, "-o", str(obj)],
                False,
            )
        )

    tc_elfs: list[tuple[str, Path]] = []
    tc_obj_sizes: dict[str, tuple[int, int, dict[str, int]]] = {}
    for label, obj, cmd, use_gcc_ld in tc_specs:
        run(cmd)
        tc_obj_sizes[label] = obj_text_and_funcs(obj)
        elf = obj.with_suffix(".elf")
        if use_gcc_ld and tricore_ld:
            run([tricore_ld, "--mcpu=tc18", "-T", tc_ld, str(tc_start_o), str(tc_harness_o), str(obj), "-o", str(elf)])
        else:
            run([lld, "-flavor", "gnu", "-T", tc_ld, str(tc_start_o), str(tc_harness_o), str(obj), "-o", str(elf)])
        parse_elf32(elf)  # enforces strict RAM-only PT_LOAD
        tc_elfs.append((label, elf))
        txt, ro, _funcs = tc_obj_sizes[label]
        print(f"  [TC1.8 ELF OK] {label:22s} .text={txt:5d} B  .rodata={ro:4d} B")

    tc_hil: dict[str, dict[str, int]] = {}
    if not args.skip_hil:
        print("Running TriCore TC1.8 benchmarks live on AURIX TC4D9XP silicon...")
        tc_hil = run_tricore_hil(
            tc_elfs,
            args.workspace,
            args.winidea,
            args.host,
            args.port,
            args.launch,
            args.reboot_flash,
            args.timeout_ms,
        )
        # Verify bit-exact checksum parity across all compilers & languages.
        ref_label = tc_elfs[0][0]
        ref_crcs = {k: tc_hil[ref_label][f"{k.removeprefix('bench_')}_crc"] for k in KERNELS}
        print(f"Reference checksums ({ref_label}): " + ", ".join(f"{k}=0x{v:08x}" for k, v in ref_crcs.items()))
        for label, got in tc_hil.items():
            for k in KERNELS:
                key = f"{k.removeprefix('bench_')}_crc"
                if got[key] != ref_crcs[k]:
                    raise RuntimeError(
                        f"CHECKSUM MISMATCH on {label} {k}: got=0x{got[key]:08x} != ref=0x{ref_crcs[k]:08x}"
                    )
        print("ALL TriCore TC1.8 benchmark checksums match bit-for-bit across all builds!")

    # ------------------------------------------------------------------
    # Build RH850 G4MH benchmark objects (host size & per-function)
    # ------------------------------------------------------------------
    rh_specs: list[tuple[str, Path, list[str]]] = []
    if ccrh:
        ccrh_inc = str(Path(ccrh).resolve().parent.parent / "inc")
        for opt in ("-Odefault", "-Ospeed", "-Osize"):
            obj = BUILD_DIR / f"rh_ccrh_{opt[1:]}.obj"
            rh_specs.append(
                (
                    f"Renesas CC-RH {opt}",
                    obj,
                    [ccrh, "-Xcpu=g4mh", "-Xdbl_size=8", "-lang=c99", "-c", opt, f"-I{ccrh_inc}", f"-I{bench_h_dir}", f"-o{obj}", bench_c],
                )
            )
    for opt in ("-O2", "-Oz"):
        obj = BUILD_DIR / f"rh_rustauto_clang_{opt[1:]}.o"
        rh_specs.append(
            (
                f"RustAuto Clang {opt}",
                obj,
                [clang, "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-std=c11", opt, "-ffreestanding", "-fno-builtin", "-I", bench_h_dir, "-c", bench_c, "-o", str(obj)],
            )
        )
    for opt, rflag in (("-O2", "2"), ("-Oz", "z")):
        obj = BUILD_DIR / f"rh_rustauto_rustc_{opt[1:]}.o"
        rh_specs.append(
            (
                f"RustAuto rustc {opt}",
                obj,
                [rustc, "--target", "rh850-g4mh-unknown-none-eabi", "--edition", "2024", "-C", f"opt-level={rflag}", "-C", "panic=abort", "--emit=obj", bench_rs, "-o", str(obj)],
            )
        )

    rh_obj_sizes: dict[str, tuple[int, int, dict[str, int]]] = {}
    for label, obj, cmd in rh_specs:
        run(cmd)
        rh_obj_sizes[label] = obj_text_and_funcs(obj)
        txt, ro, funcs = rh_obj_sizes[label]
        print(f"  [G4MH OBJ OK]  {label:22s} .text={txt:5d} B  .rodata={ro:4d} B  funcs={funcs}")

    # ------------------------------------------------------------------
    # Emit Markdown report
    # ------------------------------------------------------------------
    gcc_ver = (
        run([aurix_gcc, "--version"]).stdout.splitlines()[0] if aurix_gcc else "not installed"
    )
    if ccrh:
        ccrh_p = run([ccrh, "-v"], allow_fail=True)
        ccrh_lines = (ccrh_p.stdout + "\n" + ccrh_p.stderr).strip().splitlines()
        ccrh_ver = ccrh_lines[0].strip() if ccrh_lines else "CC-RH"
    else:
        ccrh_ver = "not installed"

    lines = [
        "# RustAuto Vendor Baseline Benchmarks (`KB-003`)",
        "",
        "Apples-to-apples code-size and live-silicon cycle/IPC comparison generated by",
        "`scripts/bench-vendor.py` using identical freestanding C11 (`benchmarks/vendor_bench.c`)",
        "and 1:1 `#![no_std]` Rust (`benchmarks/vendor_bench.rs`) kernels.",
        "",
        "## Toolchains Compared",
        "",
        f"- **Infineon AURIX GCC**: `{gcc_ver}` (`-mcpu=tc4DAx -std=c11 -ffreestanding -fno-builtin`)",
        f"- **Renesas CC-RH**: `{ccrh_ver}` (`-Xcpu=g4mh -Xdbl_size=8`)",
        "- **RustAuto Clang**: LLVM `22.1.8` (`-mcpu=tc49x` / `-mcpu=rh850g4mh`, `-std=c11 -ffreestanding -fno-builtin`)",
        "- **RustAuto rustc**: `rustc 1.100.1` + LLVM `22.1.8` (`tricore-tc18-unknown-none-eabi` / `rh850-g4mh-unknown-none-eabi`)",
        "",
        "## 1. TriCore TC1.8 (Live AURIX TC4D9XP Silicon, RAM-Only `PSPR0`/`DSPR0`)",
        "",
    ]

    if tc_hil:
        tc_ref_cyc = None
        tc_ref_txt = None
        for label, _ in tc_elfs:
            if label == "AURIX GCC -O2":
                g = tc_hil[label]
                tc_ref_cyc = (
                    g["coremark_ccnt"] + g["crc32_ccnt"] + g["fir_ccnt"] + g["dfpu_ccnt"]
                )
                tc_ref_txt = tc_obj_sizes[label][0]
                break

        lines += [
            "All 6 builds share the exact same `start_ram.s`, `tc4d9_bench_harness.c`, and",
            "`ram-hil.x` layout, executed live via `iC7mini-198684` + `winIDEA` with hardware",
            "`CCTRL.CE=1` `CCNT` (`0xFC04`) / `ICNT` (`0xFC08`) counters. All 4 kernel checksums",
            "matched bit-for-bit across every build.",
            "",
            "| Compiler / Flags | `.text` (B) | vs GCC `-O2` | CoreMark (cyc) | CRC32 (cyc) | FIR (cyc) | DFPU (cyc) | Total (cyc) | vs GCC `-O2` | IPC |",
            "| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |",
        ]
        for label, _ in tc_elfs:
            txt, _ro, _f = tc_obj_sizes[label]
            g = tc_hil[label]
            tot_c = g["coremark_ccnt"] + g["crc32_ccnt"] + g["fir_ccnt"] + g["dfpu_ccnt"]
            tot_i = g["coremark_icnt"] + g["crc32_icnt"] + g["fir_icnt"] + g["dfpu_icnt"]
            ipc = tot_i / tot_c if tot_c else 0.0
            lines.append(
                f"| **{label}** | `{txt}` | {fmt_delta(txt, tc_ref_txt)} | "
                f"`{g['coremark_ccnt']:,}` | `{g['crc32_ccnt']:,}` | `{g['fir_ccnt']:,}` | "
                f"`{g['dfpu_ccnt']:,}` | **`{tot_c:,}`** | {fmt_delta(tot_c, tc_ref_cyc)} | "
                f"`{ipc:.2f}` |"
            )

        ref_label = tc_elfs[0][0]
        rg = tc_hil[ref_label]
        lines += [
            "",
            f"Verified checksums (all 6 builds identical): "
            f"`coremark=0x{rg['coremark_crc']:08x}`, `crc32=0x{rg['crc32_crc']:08x}`, "
            f"`fir=0x{rg['fir_crc']:08x}`, `dfpu=0x{rg['dfpu_crc']:08x}`.",
            "",
        ]
    else:
        lines += [
            "| Compiler / Flags | `.text` (B) | `.rodata` (B) | `coremark` (B) | `crc32` (B) | `fir` (B) | `dfpu` (B) |",
            "| :--- | :---: | :---: | :---: | :---: | :---: | :---: |",
        ]
        for label, _ in tc_elfs:
            txt, ro, funcs = tc_obj_sizes[label]
            lines.append(
                f"| **{label}** | `{txt}` | `{ro}` | `{funcs['bench_coremark']}` | "
                f"`{funcs['bench_crc32']}` | `{funcs['bench_fir']}` | `{funcs['bench_dfpu']}` |"
            )
        lines.append("")

    lines += [
        "## 2. RH850 G4MH (Object Code Size — Hardware Execution Awaits Debug Probe)",
        "",
        "| Compiler / Flags | `.text` (B) | vs CC-RH `-Ospeed` | `.rodata` (B) | `coremark` (B) | `crc32` (B) | `fir` (B) | `dfpu` (B) |",
        "| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |",
    ]
    rh_ref_txt = rh_obj_sizes["Renesas CC-RH -Ospeed"][0] if "Renesas CC-RH -Ospeed" in rh_obj_sizes else None
    for label, _obj, _cmd in rh_specs:
        txt, ro, funcs = rh_obj_sizes[label]
        lines.append(
            f"| **{label}** | `{txt}` | {fmt_delta(txt, rh_ref_txt)} | `{ro}` | "
            f"`{funcs['bench_coremark']}` | `{funcs['bench_crc32']}` | "
            f"`{funcs['bench_fir']}` | `{funcs['bench_dfpu']}` |"
        )

    lines += [
        "",
        "## Notes",
        "",
        "- Both AURIX GCC and RustAuto Clang compile `benchmarks/vendor_bench.c` with",
        "  `-ffreestanding -fno-builtin` so neither substitutes library calls.",
        "- Live RH850/U2B24E cycle counts (`TSCOUNTL`/`TSCOUNTH`) remain pending an RH850",
        "  debug probe (`KB-001`, `KB-003`).",
        "- Reproduce: `make bench-vendor-hil` (live TC4D9XP) or `make bench-vendor` (host size-only).",
        "",
    ]

    report = "\n".join(lines)
    Path(args.out).write_text(report)
    print("\n" + report)
    print(f"Wrote benchmark report to {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
