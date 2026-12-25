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
import os
import re
import struct
import subprocess
import tempfile
import time
import socket
from pathlib import Path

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
HIL_MBOX_ADDR = 0x70030000


def run(cmd: list[str], cwd: Path = ROOT) -> subprocess.CompletedProcess:
    proc = subprocess.run(cmd, cwd=cwd, text=True, capture_output=True)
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

    def recv_pkt(sock: socket.socket) -> str:
        buf = bytearray()
        while True:
            ch = sock.recv(1)
            if not ch:
                raise RuntimeError("QEMU GDB-RSP EOF")
            if ch == b"$":
                break
        while True:
            ch = sock.recv(1)
            if ch == b"#":
                sock.recv(2)
                return buf.decode("ascii", errors="ignore")
            buf.extend(ch)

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
        while off < prof_len:
            chunk = min(256, prof_len - off)
            sock.sendall(pkt(f"m{buf_addr + off:x},{chunk:x}"))
            resp = recv_pkt(sock)
            assert not resp.startswith("E"), f"GDB memory read error: {resp}"
            data.extend(bytes.fromhex(resp))
            off += chunk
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
    calls = (
        f"  r += {fn_name}(1, 1, 0);\n"
        f"  r += {fn_name}(0, 1, 0);\n"
        f"  r += {fn_name}(1, 0, 1);\n"
        f"  r += {fn_name}(1, 0, 0);\n"
        if mode == "full"
        else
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
    if is_hil:
        run([
            str(LLVM_MC), "-triple=tricore-unknown-none-eabi", f"-mcpu={cpu}",
            "-filetype=obj", str(ROOT / "bsp" / "tricore-tc4xx" / "start_ram.s"),
            "-o", str(start_o),
        ])
        ld_script = ROOT / "bsp" / "tricore-tc4xx" / "ram-hil.x"
    else:
        run([
            str(LLVM_MC), "-triple=tricore-unknown-none-eabi", f"-mcpu={cpu}",
            "-filetype=obj", str(ROOT / "bsp" / "tricore-tc3xx" / "start_qemu.s"),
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
    import isystem.connect as ic

    import importlib.util
    spec = importlib.util.spec_from_file_location("illd", ROOT / "scripts" / "test-illd-interop.py")
    illd = importlib.util.module_from_spec(spec)
    assert spec and spec.loader
    spec.loader.exec_module(illd)

    proc = None
    cmgr = None
    try:
        if not illd.port_open(host, port):
            if not launch:
                raise RuntimeError(f"winIDEA not listening on {host}:{port}")
            env = os.environ.copy()
            env.setdefault("DISPLAY", ":0")
            proc = subprocess.Popen(
                [winidea, illd.to_wine_path(workspace)],
                cwd="/tmp", env=env,
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            )
            for _ in range(60):
                if illd.port_open(host, port):
                    break
                time.sleep(0.5)
        cmgr = ic.ConnectionMgr()
        cmgr.connect(host, port)
        sess = ic.CSessionCtrl(cmgr)
        exec_c = ic.CExecutionController(cmgr)
        data_c = ic.CDataController(cmgr)
        sess.begin_attach()
        exec_c.reset()
        exec_c.waitUntilStopped(5000)
        e_entry, segs = illd.parse_elf32(elf, check_ram=True)
        for paddr, payload, memsz in segs:
            data_c.writeMemory(
                ic.IConnectDebug.fMonitor, 0, paddr, len(payload), 1, ic.VectorBYTE(payload)
            )
            if memsz > len(payload):
                data_c.writeMemory(
                    ic.IConnectDebug.fMonitor, 0, paddr + len(payload),
                    memsz - len(payload), 1, ic.VectorBYTE(bytes(memsz - len(payload))),
                )
        data_c.writeMemory(
            ic.IConnectDebug.fMonitor, 0, HIL_MBOX_ADDR, 16, 1, ic.VectorBYTE(bytes(16))
        )
        data_c.writeRegister(ic.IConnectDebug.fMonitor, "PSW", ic.CValueType(32, 0x00000B80))
        data_c.writeRegister(ic.IConnectDebug.fMonitor, "PC", ic.CValueType(32, e_entry))
        halt_addr = find_sym(elf, "_halt")
        stopped = False
        try:
            exec_c.runUntilAddress(0, halt_addr)
            stopped = exec_c.waitUntilStopped(timeout_ms)
        except Exception:
            pass
        if not stopped:
            exec_c.run()
            stopped = exec_c.waitUntilStopped(min(timeout_ms, 500))
            if not stopped:
                time.sleep(0.5)
                exec_c.stop()
                exec_c.waitUntilStopped(2000)
        mb_raw = bytes(data_c.readMemory(ic.IConnectDebug.fMonitor, 0, HIL_MBOX_ADDR, 16, 1))[:16]
        magic, sz, _r, ok = struct.unpack("<IIII", mb_raw)
        assert magic == 0xC0DE0010 and ok == 1 and 128 <= sz <= 16384, (
            f"MC/DC HIL mailbox error: magic=0x{magic:08x} sz={sz} ok={ok}"
        )
        buf_addr = find_sym(elf, "g_prof_buf")
        pb_raw = bytes(data_c.readMemory(ic.IConnectDebug.fMonitor, 0, buf_addr, sz, 1))[:sz]
        profraw.write_bytes(pb_raw)
        if reboot_flash:
            exec_c.reset()
            exec_c.run()
    finally:
        if cmgr is not None:
            try:
                cmgr.disconnect()
            except Exception:
                pass
        if proc is not None:
            proc.terminate()


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--hil", action="store_true")
    ap.add_argument("--workspace", default=os.path.expanduser("~/Documents/RustAuto.xjrf"))
    ap.add_argument("--winidea", default="/snap/bin/winidea")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=5315)
    ap.add_argument("--launch", action=argparse.BooleanOptionalAction, default=True)
    ap.add_argument("--reboot-flash", action="store_true")
    ap.add_argument("--timeout-ms", type=int, default=5000)
    args = ap.parse_args()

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

    # 2. Rust #![no_std] MC/DC coverage via turnkey `cargo-rustauto-cov` (zero -Z flags, zero C driver)
    cov_bin = ROOT / "build" / "toolchain" / "bin" / "cargo-rustauto-cov"
    if not cov_bin.is_file():
        cov_bin = ROOT / "target" / "release" / "cargo-rustauto-cov"
    if not cov_bin.is_file():
        run(["cargo", "build", "--release", "-p", "cargo-rustauto-cov"])
        cov_bin = ROOT / "target" / "release" / "cargo-rustauto-cov"

    # Assemble target startup objects referenced by tests/mcdc/.cargo/config.toml
    run([
        str(LLVM_MC), "-triple=tricore-unknown-none-eabi", "-mcpu=tc49x",
        "-filetype=obj", str(ROOT / "bsp" / "tricore-tc4xx" / "start.s"),
        "-o", str(BUILD_DIR / "start_tc49x.o"),
    ])
    run([
        str(LLVM_MC), "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh",
        "-filetype=obj", str(ROOT / "bsp" / "rh850-u2x" / "start.s"),
        "-o", str(BUILD_DIR / "start_g4mh.o"),
    ])

    mcdc_manifest = TEST_DIR / "Cargo.toml"
    tc_dir = ROOT / "build" / "toolchain"

    # 2a. Positive 4-vector Cargo MC/DC check on QEMU tc37x -> 100.00% PASS
    rs_full_json = BUILD_DIR / "rs_full_report.json"
    run([
        str(cov_bin),
        "--manifest-path", str(mcdc_manifest),
        "--target", "tricore-tc162-unknown-none-eabi",
        "--toolchain-dir", str(tc_dir),
        "--out-dir", str(BUILD_DIR / "cargo_rs_full"),
        "--runner", "qemu",
        "--ignore-filename-regex", r"(rustauto-profile|tests/mcdc/src/main\.rs)",
        "--min-mcdc", "100.0",
        "--json-out", str(rs_full_json),
    ])
    print("[mcdc] Rust tc37x Cargo MC/DC full vectors (QEMU, -C instrument-coverage=mcdc) PASS (100.00%)")

    # 2b. Negative missing-vector Cargo MC/DC check (3 vectors) -> must fail cleanly (<100%)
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
            "--min-mcdc", "100.0",
            "--json-out", str(rs_part_json),
        ],
        cwd=ROOT, text=True, capture_output=True,
    )
    assert neg_proc.returncode == 1, (
        f"Rust negative MC/DC check should fail with exit 1, got {neg_proc.returncode}\n"
        f"STDOUT:\n{neg_proc.stdout}\nSTDERR:\n{neg_proc.stderr}"
    )
    print("[mcdc] Rust tc37x Cargo MC/DC missing independence vector (QEMU) PASS (detected <100%)")

    # 2c. Multi-target Cargo MC/DC instrumented ELF builds (TC1.8 & RH850 G4MH, zero -Z flags)
    for tgt in ("tricore-tc18-unknown-none-eabi", "rh850-g4mh-unknown-none-eabi"):
        run([
            str(cov_bin),
            "--manifest-path", str(mcdc_manifest),
            "--target", tgt,
            "--toolchain-dir", str(tc_dir),
            "--out-dir", str(BUILD_DIR / f"cargo_rs_{tgt}"),
            "--runner", "none",
        ])
        print(f"[mcdc] Rust {tgt} Cargo MC/DC instrumented ELF build PASS")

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
        "-filetype=obj", str(ROOT / "bsp" / "rh850-u2x" / "start.s"),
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
