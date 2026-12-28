#!/usr/bin/env python3
"""End-to-End ISO 26262-6 MC/DC Structural Coverage Verification (C11 & Rust).

Compiles safety_brake_decision (C11 -fcoverage-mcdc) and rust_safety_decision
(Rust Cargo crate via cargo-rustauto-cov using stabilized -C instrument-coverage=mcdc)
for TriCore tc37x, runs them on QEMU tc37x to dump the bare-metal LLVM Raw Profile v10
buffer, merges via `llvm-profdata`, and verifies:
  1. Full 4-vector independence set -> 100.00% MC/DC reported by `llvm-cov`.
  2. Omitted-vector negative check (3 vectors) -> < 100% MC/DC detected!
  3. Also verifies TC1.8 (tc49x) & RH850 (g4mh) instrumented ELFs build and link cleanly
     with libclang_rt.profile.a and zero unstable -Z flags.
  4. With --hil, runs C11 MC/DC live on AURIX TC4D9XP silicon and verifies
     100.00% MC/DC from silicon DSPR0 profile dump.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import socket
import struct
import subprocess
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

import cli_util
import elf32_util
from hil_common import (
    DSPR0_RANGE_VENDOR,
    MAILBOX_ADDR as HIL_MBOX_ADDR,
    WinIdeaSession,
    add_winidea_args,
    parse_elf32,
)

ROOT = Path(__file__).resolve().parent.parent
BUILD_DIR = ROOT / "build" / "mcdc"
TEST_DIR = ROOT / "tests" / "mcdc"
CLANG = ROOT / "build" / "toolchain" / "bin" / "clang"
RUSTC = ROOT / "build" / "toolchain" / "bin" / "rustc"
LLVM_MC = ROOT / "build" / "llvm-rustc" / "bin" / "llvm-mc"
LLD = ROOT / "build" / "llvm-rustc" / "bin" / "lld"
LLVM_NM = ROOT / "build" / "llvm-rustc" / "bin" / "llvm-nm"
LLVM_PROFDATA = ROOT / "build" / "toolchain" / "bin" / "llvm-profdata"
LLVM_COV = ROOT / "build" / "toolchain" / "bin" / "llvm-cov"
QEMU_TRICORE = "qemu-system-tricore"


def run(
    cmd: list[str],
    cwd: Path = ROOT,
    env: dict[str, str] | None = None,
) -> subprocess.CompletedProcess:
    proc = subprocess.run(cmd, cwd=cwd, env=env, text=True, capture_output=True)
    if proc.returncode != 0:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd)}\n"
            f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    return proc


def find_sym(elf: Path, name: str) -> int:
    out = run([str(LLVM_NM), str(elf)]).stdout
    for line in out.splitlines():
        parts = line.strip().split()
        if len(parts) >= 3 and parts[2] == name:
            return int(parts[0], 16)
    raise KeyError(f"Symbol {name} not found in {elf}")


def dump_qemu_profile(elf: Path, out_profraw: Path) -> None:
    halt_addr = find_sym(elf, "_halt")
    buf_addr = find_sym(elf, "g_prof_buf")
    with tempfile.TemporaryDirectory() as td:
        dump_bin = Path(td) / "prof.bin"
        gdb_cmd = [
            "gdb-multiarch", "-batch",
            "-ex", f"target remote | {QEMU_TRICORE} -M tricore_testboard -cpu tc37x -nographic -S -gdb stdio -kernel {elf}",
            "-ex", f"b *0x{halt_addr:08x}",
            "-ex", "continue",
            "-ex", f"dump binary memory {dump_bin} 0x{buf_addr:08x} (0x{buf_addr:08x} + $d2)",
            "-ex", "quit",
        ]
        # Fallback: direct QEMU -d / python GDB-RSP client (works without gdb-multiarch)
        if not Path("/usr/bin/gdb-multiarch").is_file():
            dump_qemu_via_rsp(elf, halt_addr, buf_addr, out_profraw)
            return
        res = subprocess.run(gdb_cmd, text=True, capture_output=True)
        if res.returncode != 0 or not dump_bin.is_file() or dump_bin.stat().st_size == 0:
            dump_qemu_via_rsp(elf, halt_addr, buf_addr, out_profraw)
            return
        out_profraw.write_bytes(dump_bin.read_bytes())


def dump_qemu_via_rsp(elf: Path, halt_addr: int, buf_addr: int, out_profraw: Path) -> None:
    def pkt(payload: str) -> bytes:
        cs = sum(payload.encode()) & 0xFF
        return f"${payload}#{cs:02x}".encode()

    rx_buf = bytearray()

    def recv_pkt(sock: socket.socket) -> str:
        def fill_rx() -> None:
            chunk = sock.recv(16384)
            if not chunk:
                raise RuntimeError("QEMU GDB-RSP EOF")
            rx_buf.extend(chunk)

        while True:
            idx = rx_buf.find(b"$")
            if idx != -1:
                del rx_buf[: idx + 1]
                break
            rx_buf.clear()
            fill_rx()
        while True:
            idx = rx_buf.find(b"#")
            if idx != -1:
                payload = bytes(rx_buf[:idx])
                del rx_buf[: idx + 1]
                break
            fill_rx()
        while len(rx_buf) < 2:
            fill_rx()
        del rx_buf[:2]
        return payload.decode("ascii", errors="ignore")

    port_sock = socket.socket()
    port_sock.bind(("127.0.0.1", 0))
    port = port_sock.getsockname()[1]
    port_sock.close()

    proc = subprocess.Popen(
        [QEMU_TRICORE, "-M", "tricore_testboard", "-cpu", "tc37x", "-nographic",
         "-S", "-gdb", f"tcp:127.0.0.1:{port}", "-kernel", str(elf)],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    try:
        sock = None
        for _ in range(50):
            try:
                sock = socket.create_connection(("127.0.0.1", port), timeout=1.0)
                break
            except OSError:
                time.sleep(0.05)
        assert sock is not None, "Could not connect to QEMU GDB-RSP"
        sock.settimeout(5.0)
        sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        sock.sendall(pkt(f"Z0,{halt_addr:x},2"))
        recv_pkt(sock)
        sock.sendall(pkt("c"))
        recv_pkt(sock)
        # Read D2 (buffer size returned by rust_main)
        sock.sendall(pkt("g"))
        regs_hex = recv_pkt(sock)
        # TriCore GDB register order: d0..d15 (each 8 hex chars LE)
        d2_hex = regs_hex[16:24]
        prof_len = struct.unpack("<I", bytes.fromhex(d2_hex))[0]
        assert 128 <= prof_len <= 65536, f"Unexpected profile buffer size d2={prof_len}"
        data = bytearray()
        off = 0
        max_chunk = 4096
        while off < prof_len:
            chunk = min(max_chunk, prof_len - off)
            sock.sendall(pkt(f"m{buf_addr + off:x},{chunk:x}"))
            resp = recv_pkt(sock)
            if resp.startswith("E"):
                if chunk > 256:
                    max_chunk = max(chunk // 2, 256)
                    continue
                raise AssertionError(f"GDB memory read error: {resp}")
            decoded = bytes.fromhex(resp)
            if not decoded:
                raise RuntimeError(
                    f"GDB memory read returned empty response at 0x{buf_addr + off:08x}"
                )
            remaining = prof_len - off
            take = min(len(decoded), remaining)
            data.extend(decoded[:take])
            off += take
        out_profraw.write_bytes(bytes(data))
        sock.sendall(pkt("k"))
        sock.close()
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=2)
        except Exception:
            proc.kill()


def parse_mcdc_pct(report_out: str) -> float:
    for line in report_out.splitlines():
        if line.startswith("TOTAL"):
            pcts = re.findall(r"(\d+\.\d+)%", line)
            if pcts:
                return float(pcts[-1])
    raise RuntimeError(f"Could not find MC/DC TOTAL percentage in:\n{report_out}")


def build_driver_c(mode: str, is_hil: bool, fn_name: str = "safety_brake_decision") -> str:
    if mode == "full":
        calls = (
            f"  r += {fn_name}(1, 1, 0);\n"
            f"  r += {fn_name}(0, 1, 0);\n"
            f"  r += {fn_name}(1, 0, 1);\n"
            f"  r += {fn_name}(1, 0, 0);\n"
        )
    elif mode == "complement":
        calls = f"  r += {fn_name}(1, 0, 1);\n"
    else:
        calls = (
            f"  r += {fn_name}(1, 1, 0);\n"
            f"  r += {fn_name}(0, 1, 0);\n"
            f"  r += {fn_name}(1, 0, 0);\n"
        )
    mbox = (
        f"  volatile uint32_t *m = (volatile uint32_t *)0x{HIL_MBOX_ADDR:08x}u;\n"
        "  m[0] = 0xC0DE0010u;\n"
        "  m[1] = sz;\n"
        "  m[2] = (uint32_t)r;\n"
        "  m[3] = (rc == 0) ? 1u : 0u;\n"
        if is_hil else ""
    )
    return (
        "#include <stdint.h>\n"
        '#include "rustauto_profile.h"\n'
        f"extern int {fn_name}(int, int, int);\n"
        "char g_prof_buf[2048] __attribute__((aligned(8)));\n"
        "uint32_t rust_main(void) {\n"
        "  __llvm_profile_reset_counters();\n"
        "  int r = 0;\n"
        f"{calls}"
        "  uint32_t sz = (uint32_t)__llvm_profile_get_size_for_buffer();\n"
        "  if (sz > sizeof(g_prof_buf)) return 0u;\n"
        "  int rc = __llvm_profile_write_buffer(g_prof_buf);\n"
        f"{mbox}"
        "  return (rc == 0 && r >= 0) ? sz : 0u;\n"
        "}\n"
    )


def build_c_mcdc_elf(mode: str, is_hil: bool = False) -> tuple[Path, Path]:
    cpu = "tc4dx" if is_hil else "tc37x"
    rt_dir = "tc18" if is_hil else "tc162"
    tag = f"tc4_{mode}" if is_hil else f"tc3_{mode}"
    safety_o = BUILD_DIR / f"mcdc_safety_{cpu}.o"
    drv_c = BUILD_DIR / f"mcdc_drv_{tag}.c"
    drv_o = BUILD_DIR / f"mcdc_drv_{tag}.o"
    start_o = BUILD_DIR / f"start_{cpu}.o"
    elf = BUILD_DIR / f"mcdc_c_{tag}.elf"

    run([
        str(CLANG), "--target=tricore-unknown-none-eabi", f"-mcpu={cpu}",
        "-std=c11", "-O0", "-g", "-ffreestanding", "-fno-builtin",
        "-fprofile-instr-generate", "-fcoverage-mapping", "-fcoverage-mcdc",
        "-c", str(TEST_DIR / "mcdc_safety.c"), "-o", str(safety_o),
    ])
    drv_c.write_text(build_driver_c(mode, is_hil), encoding="utf-8")
    run([
        str(CLANG), "--target=tricore-unknown-none-eabi", f"-mcpu={cpu}",
        "-std=c11", "-O2", "-ffreestanding", "-fno-builtin",
        "-I", str(ROOT / "runtime" / "c" / "include"),
        "-c", str(drv_c), "-o", str(drv_o),
    ])
    mc_inc = ["-I", str(ROOT), "-I", str(ROOT / "bsp" / "common")]
    if is_hil:
        run([
            str(LLVM_MC), "-triple=tricore-unknown-none-eabi", f"-mcpu={cpu}",
            *mc_inc, "-filetype=obj", str(ROOT / "bsp" / "tricore-tc4xx" / "start_ram.s"),
            "-o", str(start_o),
        ])
        ld_script = ROOT / "bsp" / "tricore-tc4xx" / "ram-hil.x"
    else:
        run([
            str(LLVM_MC), "-triple=tricore-unknown-none-eabi", f"-mcpu={cpu}",
            *mc_inc, "-filetype=obj", str(ROOT / "bsp" / "tricore-tc3xx" / "start_qemu.s"),
            "-o", str(start_o),
        ])
        ld_script = ROOT / "runtime" / "c" / "ld" / "tricore_default.ld"

    rt_lib = ROOT / "build" / "toolchain" / "lib" / "clang-runtimes" / "tricore" / rt_dir / "lib"
    run([
        str(LLD), "-flavor", "gnu", "-T", str(ld_script),
        str(start_o), str(drv_o), str(safety_o),
        str(rt_lib / "libclang_rt.profile.a"),
        str(rt_lib / "libc.a"),
        str(rt_lib / "libclang_rt.builtins.a"),
        "-o", str(elf),
    ])
    return elf, safety_o


def verify_mcdc_bitmap_section(elf: Path, label: str) -> int:
    elf_obj = elf32_util.Elf32(elf.read_bytes(), path=str(elf))
    sizes = elf_obj.section_sizes()
    assert "__llvm_prf_bits" in sizes, f"{label}: missing __llvm_prf_bits section in {elf}"
    bits_size = sizes["__llvm_prf_bits"]
    assert bits_size > 0, f"{label}: __llvm_prf_bits section is empty (0 bytes) in {elf}"
    assert "__llvm_covfun" in sizes and sizes["__llvm_covfun"] > 0, (
        f"{label}: missing or empty __llvm_covfun section in {elf}"
    )
    return bits_size


def check_coverage(elf: Path, profraw: Path, label: str, expect_full: bool) -> float:
    profdata = profraw.with_suffix(".profdata")
    run([str(LLVM_PROFDATA), "merge", "-sparse", str(profraw), "-o", str(profdata)])
    rep = run([
        str(LLVM_COV), "report", str(elf),
        f"-instr-profile={profdata}", "--show-mcdc-summary",
    ]).stdout
    pct = parse_mcdc_pct(rep)
    if expect_full:
        assert pct == 100.0, f"{label}: expected 100.0% MC/DC, got {pct}%\n{rep}"
    else:
        assert pct < 100.0, f"{label}: negative check failed (got {pct}% instead of <100%)\n{rep}"
    print(f"[mcdc] {label} PASS (MC/DC = {pct:.2f}%)")
    return pct


def run_hil_mcdc(elf: Path, profraw: Path, workspace: str, winidea: str, host: str, port: int,
                 launch: bool, reboot_flash: bool, timeout_ms: int) -> None:
    elf_info = parse_elf32(
        elf,
        check_ram=True,
        dspr0_range=DSPR0_RANGE_VENDOR,
        symbols=("_halt", "g_prof_buf"),
    )
    halt_addr = elf_info.symbols.get("_halt")
    if halt_addr is None:
        halt_addr = find_sym(elf, "_halt")
    buf_addr = elf_info.symbols.get("g_prof_buf")
    if buf_addr is None:
        buf_addr = find_sym(elf, "g_prof_buf")

    with WinIdeaSession(
        workspace=workspace,
        winidea=winidea,
        host=host,
        port=port,
        launch=launch,
    ) as session:
        session.halt_cpu0(reset=True)
        session.write_segments(elf_info.segments, zero_bss=True)
        session.zero_mailbox(16, addr=HIL_MBOX_ADDR)
        session.set_entry(elf_info.entry)
        session.run_to_halt(
            halt_addr,
            timeout_ms,
            fallback_wait_ms=min(timeout_ms, 500),
            fallback_sleep_s=0.5,
            log_note=False,
        )
        mb_raw = session.read_memory(HIL_MBOX_ADDR, 16)
        magic, sz, _r, ok = struct.unpack("<IIII", mb_raw)
        assert magic == 0xC0DE0010 and ok == 1 and 128 <= sz <= 16384, (
            f"MC/DC HIL mailbox error: magic=0x{magic:08x} sz={sz} ok={ok}"
        )
        pb_raw = session.read_memory(buf_addr, sz)
        profraw.write_bytes(pb_raw)
        if reboot_flash:
            session.reboot_flash()


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    ap.add_argument("--hil", action="store_true", help="Also run C11 MC/DC live on AURIX TC4D9XP silicon")
    add_winidea_args(ap, default_timeout_ms=5000, include_reboot_flash=True)
    args = ap.parse_args(argv)

    cli_util.require_tools(
        [
            cli_util.ToolSpec("clang", os.environ.get("CLANG", str(CLANG)), "Run 'make install-toolchain' first."),
            cli_util.ToolSpec("rustc", os.environ.get("RUSTC", str(RUSTC)), "Run 'make install-toolchain' first."),
            cli_util.ToolSpec("llvm-profdata", str(LLVM_PROFDATA), "Run 'make install-toolchain' first."),
            cli_util.ToolSpec("llvm-cov", str(LLVM_COV), "Run 'make install-toolchain' first."),
            cli_util.ToolSpec("llvm-mc", os.environ.get("LLVM_MC", str(LLVM_MC)), "Run 'make build-llvm' first."),
            cli_util.ToolSpec("lld", os.environ.get("LLD", str(LLD)), "Run 'make build-llvm' first."),
            cli_util.ToolSpec("llvm-nm", os.environ.get("LLVM_NM", str(LLVM_NM)), "Run 'make build-llvm' first."),
            cli_util.ToolSpec("qemu-system-tricore", QEMU_TRICORE, "Install qemu-system-misc."),
        ],
        root=ROOT,
    )

    BUILD_DIR.mkdir(parents=True, exist_ok=True)

    # 1. C11 MC/DC positive (4 vectors -> 100%) and negative (3 vectors -> <100%) on QEMU tc37x
    elf_full, _ = build_c_mcdc_elf("full", is_hil=False)
    prof_full = BUILD_DIR / "c_full.profraw"
    dump_qemu_profile(elf_full, prof_full)
    check_coverage(elf_full, prof_full, "C11 tc37x full vectors (QEMU)", expect_full=True)

    elf_part, _ = build_c_mcdc_elf("partial", is_hil=False)
    prof_part = BUILD_DIR / "c_partial.profraw"
    dump_qemu_profile(elf_part, prof_part)
    check_coverage(elf_part, prof_part, "C11 tc37x missing independence vector (QEMU)", expect_full=False)

    elf_comp, _ = build_c_mcdc_elf("complement", is_hil=False)
    prof_comp = BUILD_DIR / "c_complement.profraw"
    dump_qemu_profile(elf_comp, prof_comp)
    check_coverage(elf_comp, prof_comp, "C11 tc37x complement vector only (QEMU)", expect_full=False)

    # 2. Rust #![no_std] MC/DC coverage via turnkey `cargo-rustauto-cov` (zero -Z flags, zero C driver)
    cov_bin = ROOT / "build" / "toolchain" / "bin" / "cargo-rustauto-cov"
    if not cov_bin.is_file():
        cov_bin = ROOT / "target" / "release" / "cargo-rustauto-cov"
    if not cov_bin.is_file():
        run(["cargo", "build", "--release", "-p", "cargo-rustauto-cov"])
        cov_bin = ROOT / "target" / "release" / "cargo-rustauto-cov"

    # Assemble target startup objects referenced by tests/mcdc/.cargo/config.toml
    mc_inc = ["-I", str(ROOT), "-I", str(ROOT / "bsp" / "common")]
    run([
        str(LLVM_MC), "-triple=tricore-unknown-none-eabi", "-mcpu=tc49x",
        *mc_inc, "-filetype=obj", str(ROOT / "bsp" / "tricore-tc4xx" / "start.s"),
        "-o", str(BUILD_DIR / "start_tc49x.o"),
    ])
    run([
        str(LLVM_MC), "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh",
        *mc_inc, "-filetype=obj", str(ROOT / "bsp" / "rh850-u2x" / "start.s"),
        "-o", str(BUILD_DIR / "start_g4mh.o"),
    ])

    mcdc_manifest = TEST_DIR / "Cargo.toml"
    tc_dir = ROOT / "build" / "toolchain"
    cargo_env = os.environ.copy()
    cargo_env["CARGO_TARGET_DIR"] = str(BUILD_DIR / "cargo_target")

    # 2a. Native LLVM 22 Rust MC/DC positive check (4 vectors) under default --min-mcdc 100.0
    rs_full_json = BUILD_DIR / "rs_full_report.json"
    run(
        [
            str(cov_bin),
            "--manifest-path", str(mcdc_manifest),
            "--target", "tricore-tc162-unknown-none-eabi",
            "--toolchain-dir", str(tc_dir),
            "--out-dir", str(BUILD_DIR / "cargo_rs_full"),
            "--runner", "qemu",
            "--ignore-filename-regex", r"(rustauto-profile|tests/mcdc/src/main\.rs)",
            "--json-out", str(rs_full_json),
        ],
        env=cargo_env,
    )
    rs_full_rep = json.loads(rs_full_json.read_text(encoding="utf-8"))
    assert rs_full_rep["passed"] is True, f"expected 100% Rust MC/DC pass: {rs_full_rep}"
    assert rs_full_rep["coverage"]["mcdc_percent"] == 100.0, f"expected 100.0% Rust MC/DC: {rs_full_rep}"
    assert rs_full_rep["coverage"]["branch_percent"] == 100.0, f"unexpected branch %: {rs_full_rep}"
    tc162_bits = verify_mcdc_bitmap_section(Path(rs_full_rep["elf"]), "Rust tc162")
    print(
        f"[mcdc] Rust tc37x Cargo native MC/DC full vectors (QEMU, default --min-mcdc 100.0) "
        f"PASS (MC/DC = 100.00%, __llvm_prf_bits = {tc162_bits} B)"
    )

    # 2b. Negative missing-independence-vector Cargo MC/DC check (3 vectors) -> must fail (<100%)
    rs_part_json = BUILD_DIR / "rs_partial_report.json"
    neg_proc = subprocess.run(
        [
            str(cov_bin),
            "--manifest-path", str(mcdc_manifest),
            "--target", "tricore-tc162-unknown-none-eabi",
            "--no-default-features",
            "--toolchain-dir", str(tc_dir),
            "--out-dir", str(BUILD_DIR / "cargo_rs_partial"),
            "--runner", "qemu",
            "--ignore-filename-regex", r"(rustauto-profile|tests/mcdc/src/main\.rs)",
            "--json-out", str(rs_part_json),
        ],
        cwd=ROOT, env=cargo_env, text=True, capture_output=True,
    )
    assert neg_proc.returncode == 1, (
        f"Rust negative MC/DC check (3 vectors) should fail with exit 1, got {neg_proc.returncode}\n"
        f"STDOUT:\n{neg_proc.stdout}\nSTDERR:\n{neg_proc.stderr}"
    )
    rs_part_rep = json.loads(rs_part_json.read_text(encoding="utf-8"))
    assert rs_part_rep["passed"] is False, f"unexpected Rust partial verdict: {rs_part_rep}"
    assert rs_part_rep["coverage"]["mcdc_percent"] is not None, f"expected numeric mcdc_percent: {rs_part_rep}"
    assert rs_part_rep["coverage"]["mcdc_percent"] < 100.0, f"expected <100% Rust MC/DC: {rs_part_rep}"
    print(
        f"[mcdc] Rust tc37x Cargo native MC/DC missing vector (QEMU) PASS "
        f"(detected MC/DC = {rs_part_rep['coverage']['mcdc_percent']:.2f}% < 100%)"
    )

    # 2b-comp. Negative complement-only Cargo MC/DC check (1 vector) -> must fail (<100%)
    rs_comp_json = BUILD_DIR / "rs_complement_report.json"
    comp_proc = subprocess.run(
        [
            str(cov_bin),
            "--manifest-path", str(mcdc_manifest),
            "--target", "tricore-tc162-unknown-none-eabi",
            "--no-default-features",
            "--features", "complement-only",
            "--toolchain-dir", str(tc_dir),
            "--out-dir", str(BUILD_DIR / "cargo_rs_complement"),
            "--runner", "qemu",
            "--ignore-filename-regex", r"(rustauto-profile|tests/mcdc/src/main\.rs)",
            "--json-out", str(rs_comp_json),
        ],
        cwd=ROOT, env=cargo_env, text=True, capture_output=True,
    )
    assert comp_proc.returncode == 1, (
        f"Rust negative MC/DC check (complement-only) should fail with exit 1, got {comp_proc.returncode}\n"
        f"STDOUT:\n{comp_proc.stdout}\nSTDERR:\n{comp_proc.stderr}"
    )
    rs_comp_rep = json.loads(rs_comp_json.read_text(encoding="utf-8"))
    assert rs_comp_rep["passed"] is False, f"unexpected Rust complement verdict: {rs_comp_rep}"
    assert rs_comp_rep["coverage"]["mcdc_percent"] is not None, f"expected numeric mcdc_percent: {rs_comp_rep}"
    assert rs_comp_rep["coverage"]["mcdc_percent"] < 100.0, f"expected <100% Rust MC/DC: {rs_comp_rep}"
    print(
        f"[mcdc] Rust tc37x Cargo native MC/DC complement-only (QEMU) PASS "
        f"(detected MC/DC = {rs_comp_rep['coverage']['mcdc_percent']:.2f}% < 100%)"
    )

    # 2c. Multi-target Cargo MC/DC instrumented ELF builds (TC1.8 & RH850 G4MH, zero -Z flags)
    for tgt in ("tricore-tc18-unknown-none-eabi", "rh850-g4mh-unknown-none-eabi"):
        tgt_json = BUILD_DIR / f"rs_{tgt}_report.json"
        run(
            [
                str(cov_bin),
                "--manifest-path", str(mcdc_manifest),
                "--target", tgt,
                "--toolchain-dir", str(tc_dir),
                "--out-dir", str(BUILD_DIR / f"cargo_rs_{tgt}"),
                "--runner", "none",
                "--json-out", str(tgt_json),
            ],
            env=cargo_env,
        )
        tgt_rep = json.loads(tgt_json.read_text(encoding="utf-8"))
        bits_sz = verify_mcdc_bitmap_section(Path(tgt_rep["elf"]), f"Rust {tgt}")
        print(f"[mcdc] Rust {tgt} Cargo MC/DC instrumented ELF build PASS (__llvm_prf_bits = {bits_sz} B)")

    # 2d. Multi-profile merging (repeated --profraw) + ISO 26262-6 --audit-bundle verification
    audit_dir = BUILD_DIR / "audit_bundle_multi"
    if audit_dir.exists():
        shutil.rmtree(audit_dir)
    merged_json = BUILD_DIR / "c_merged_report.json"
    run([
        str(cov_bin),
        "--elf", str(elf_part),
        "--profraw", str(prof_comp),
        "--profraw", str(prof_part),
        "--runner", "none",
        "--toolchain-dir", str(tc_dir),
        "--out-dir", str(BUILD_DIR / "cargo_c_merged"),
        "--audit-bundle", str(audit_dir),
        "--min-mcdc", "100.0",
        "--json-out", str(merged_json),
    ])

    assert (audit_dir / "coverage.profdata").is_file(), "missing merged coverage.profdata in audit bundle"
    html_index = audit_dir / "html" / "index.html"
    assert html_index.is_file(), f"missing HTML report {html_index}"
    html_pages = list((audit_dir / "html").rglob("*.html"))
    html_corpus = "\n".join(p.read_text(encoding="utf-8", errors="ignore") for p in html_pages)
    assert "mcdc_safety.c" in html_corpus and ("MC/DC" in html_corpus or "Condition" in html_corpus), (
        "HTML audit report missing MC/DC truth table content"
    )

    lcov_path = audit_dir / "coverage.info"
    lcov_text = lcov_path.read_text(encoding="utf-8")
    for token in ("SF:", "DA:", "BRDA:", "end_of_record"):
        assert token in lcov_text, f"LCOV export missing '{token}':\n{lcov_text[:500]}"

    llvm_json_path = audit_dir / "coverage.llvm.json"
    llvm_export = json.loads(llvm_json_path.read_text(encoding="utf-8"))
    assert llvm_export.get("type") == "llvm.coverage.json.export", f"unexpected LLVM JSON type: {llvm_export.get('type')}"
    llvm_data = llvm_export["data"][0]
    assert llvm_data.get("functions"), "LLVM JSON export missing per-function data"
    llvm_totals = llvm_data["totals"]
    assert llvm_totals["mcdc"]["percent"] == 100.0, f"expected 100% MC/DC in LLVM JSON, got {llvm_totals['mcdc']}"

    cobertura_path = audit_dir / "cobertura.xml"
    cob_root = ET.fromstring(cobertura_path.read_text(encoding="utf-8"))
    assert cob_root.tag == "coverage", f"unexpected Cobertura root tag: {cob_root.tag}"
    exp_line_rate = (
        llvm_totals["lines"]["covered"] / llvm_totals["lines"]["count"]
        if llvm_totals["lines"]["count"] else 0.0
    )
    exp_branch_rate = (
        llvm_totals["branches"]["covered"] / llvm_totals["branches"]["count"]
        if llvm_totals["branches"]["count"] else 0.0
    )
    assert abs(float(cob_root.attrib["line-rate"]) - exp_line_rate) < 1e-4, (
        f"Cobertura line-rate {cob_root.attrib['line-rate']} != LLVM JSON {exp_line_rate}"
    )
    assert abs(float(cob_root.attrib["branch-rate"]) - exp_branch_rate) < 1e-4, (
        f"Cobertura branch-rate {cob_root.attrib['branch-rate']} != LLVM JSON {exp_branch_rate}"
    )

    manifest = json.loads((audit_dir / "audit-manifest.json").read_text(encoding="utf-8"))
    assert len(manifest["profraw_inputs"]) == 2, f"expected 2 profraw inputs in manifest: {manifest}"
    assert manifest["verdict"]["passed"] is True, f"expected passing verdict in manifest: {manifest}"
    assert manifest["coverage"]["mcdc_percent"] == 100.0, f"unexpected manifest MC/DC: {manifest['coverage']}"
    for art_key in ("html", "lcov", "llvm_json", "cobertura"):
        assert manifest["artifacts"][art_key], f"missing artifact '{art_key}' in audit manifest"
    flat_rep = json.loads(merged_json.read_text(encoding="utf-8"))
    assert flat_rep["passed"] is True and flat_rep["coverage"]["mcdc_percent"] == 100.0
    print("[mcdc] Multi-profile --profraw merge + ISO 26262-6 --audit-bundle (HTML/LCOV/LLVM-JSON/Cobertura) PASS")

    # 2e. Multi-profile merging via --profraw-dir + selective --format lcov --format cobertura
    merge_dir = BUILD_DIR / "profraw_merge_dir"
    if merge_dir.exists():
        shutil.rmtree(merge_dir)
    merge_dir.mkdir(parents=True)
    shutil.copy2(prof_part, merge_dir / "01_partial.profraw")
    shutil.copy2(prof_comp, merge_dir / "02_complement.profraw")
    dir_out = BUILD_DIR / "cargo_dir_formats"
    if dir_out.exists():
        shutil.rmtree(dir_out)
    run([
        str(cov_bin),
        "--elf", str(elf_part),
        "--profraw-dir", str(merge_dir),
        "--runner", "none",
        "--toolchain-dir", str(tc_dir),
        "--out-dir", str(dir_out),
        "--format", "lcov",
        "--format", "cobertura",
        "--min-mcdc", "100.0",
    ])
    assert (dir_out / "coverage.info").is_file() and (dir_out / "coverage.info").stat().st_size > 0
    ET.fromstring((dir_out / "cobertura.xml").read_text(encoding="utf-8"))
    print("[mcdc] Multi-profile --profraw-dir + --format lcov/cobertura PASS")

    # 3. RH850 G4MH C11 instrumented link verification
    rh_safety_o = BUILD_DIR / "mcdc_safety_g4mh.o"
    rh_drv_c = BUILD_DIR / "mcdc_drv_g4mh.c"
    rh_drv_o = BUILD_DIR / "mcdc_drv_g4mh.o"
    rh_start_o = BUILD_DIR / "start_g4mh.o"
    rh_elf = BUILD_DIR / "mcdc_c_g4mh.elf"
    run([
        str(CLANG), "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh",
        "-std=c11", "-O0", "-g", "-ffreestanding", "-fno-builtin",
        "-fprofile-instr-generate", "-fcoverage-mapping", "-fcoverage-mcdc",
        "-c", str(TEST_DIR / "mcdc_safety.c"), "-o", str(rh_safety_o),
    ])
    rh_drv_c.write_text(build_driver_c("full", False), encoding="utf-8")
    run([
        str(CLANG), "--target=rh850-unknown-none-eabi", "-mcpu=rh850g4mh",
        "-std=c11", "-O2", "-ffreestanding", "-fno-builtin",
        "-I", str(ROOT / "runtime" / "c" / "include"),
        "-c", str(rh_drv_c), "-o", str(rh_drv_o),
    ])
    run([
        str(LLVM_MC), "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh",
        *mc_inc, "-filetype=obj", str(ROOT / "bsp" / "rh850-u2x" / "start.s"),
        "-o", str(rh_start_o),
    ])
    rh_rt = ROOT / "build" / "toolchain" / "lib" / "clang-runtimes" / "rh850" / "g4mh" / "lib"
    run([
        str(LLD), "-flavor", "gnu", "-T", str(ROOT / "runtime" / "c" / "ld" / "rh850_default.ld"),
        str(rh_start_o), str(rh_drv_o), str(rh_safety_o),
        str(rh_rt / "libclang_rt.profile.a"),
        str(rh_rt / "libc.a"),
        str(rh_rt / "libclang_rt.builtins.a"),
        "-o", str(rh_elf),
    ])
    print("[mcdc] RH850 G4MH instrumented MC/DC ELF link PASS")

    # 4. Optional live AURIX TC4D9XP silicon MC/DC
    if args.hil:
        hil_elf, _ = build_c_mcdc_elf("full", is_hil=True)
        hil_prof = BUILD_DIR / "c_tc4_hil.profraw"
        run_hil_mcdc(
            hil_elf, hil_prof, args.workspace, args.winidea, args.host, args.port,
            args.launch, args.reboot_flash, args.timeout_ms,
        )
        check_coverage(hil_elf, hil_prof, "C11 TC4D9XP LIVE SILICON full vectors", expect_full=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
