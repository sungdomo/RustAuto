#!/usr/bin/env python3
"""Table-driven ISA, codegen, HAL, ABI, branch-relax, and thunk verifier for RH850 & TriCore."""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, SCRIPTS_DIR)

import elf32_util  # noqa: E402


def _run(
    cmd: list[str],
    *,
    stdin: str | None = None,
    capture: bool = False,
    check: bool = True,
) -> subprocess.CompletedProcess[str]:
    env = {
        k: v
        for k, v in os.environ.items()
        if k not in {"MAKEFLAGS", "MFLAGS", "CARGO_MAKEFLAGS"}
    }
    return subprocess.run(
        cmd,
        cwd=ROOT,
        env=env,
        input=stdin,
        text=True,
        capture_output=capture,
        check=check,
    )


def _check_patterns(text: str, patterns: list[str], label: str) -> None:
    missing = [pat for pat in patterns if re.search(pat, text) is None]
    if missing:
        raise RuntimeError(f"MISSING {label} insn(s): {', '.join(missing)}")


def _assert_absent(text: str, pattern: str, label: str) -> None:
    if re.search(pattern, text) is not None:
        raise RuntimeError(f"UNEXPECTED {label} match for /{pattern}/")


def _extract_asm_function(asm_text: str, symbol: str) -> str:
    match = re.search(rf"^{re.escape(symbol)}:\s*$", asm_text, re.MULTILINE)
    if match is None:
        raise RuntimeError(f"Missing assembly symbol '{symbol}'")
    tail = asm_text[match.end() :]
    end = re.search(r"^\.Lfunc_end[0-9]+:|^\s*\.section\b", tail, re.MULTILINE)
    return tail[: end.start()] if end is not None else tail


def _extract_disasm_function(disasm_text: str, symbol: str) -> str:
    match = re.search(rf"^[0-9a-f]+\s+<{re.escape(symbol)}>:\s*$", disasm_text, re.MULTILINE)
    if match is None:
        raise RuntimeError(f"Missing disassembly symbol '{symbol}'")
    tail = disasm_text[match.end() :]
    end = re.search(r"^[0-9a-f]+\s+<[^>]+>:\s*$", tail, re.MULTILINE)
    return tail[: end.start()] if end is not None else tail


def _assert_rustc_fails(
    rustc: str,
    target: str,
    code: str,
    expected_stderr: str,
    label: str,
) -> None:
    sysroot = f"build/sysroot/{target}"
    cmd = [
        rustc,
        "--crate-type=lib",
        "--target",
        target,
        "--edition",
        "2024",
        "--extern",
        f"core={sysroot}/libcore.rlib",
        "--extern",
        f"compiler_builtins={sysroot}/libcompiler_builtins.rlib",
        "-",
        "-o",
        "/dev/null",
    ]
    proc = _run(cmd, stdin=code, capture=True, check=False)
    if proc.returncode == 0:
        raise RuntimeError(f"Expected rustc to reject {label} on {target}")
    if re.search(expected_stderr, proc.stderr) is None:
        raise RuntimeError(
            f"Unexpected rustc diagnostic for {label} on {target} (expected /{expected_stderr}/):\n{proc.stderr}"
        )


def _assert_mc_fails(llvm_mc: str, triple: str, cpu: str, asm: str, extra: list[str] | None = None) -> None:
    cmd = [llvm_mc, f"-triple={triple}", f"-mcpu={cpu}", *(extra or []), "-filetype=obj", "-", "-o", "/dev/null"]
    proc = _run(cmd, stdin=asm, capture=True, check=False)
    if proc.returncode == 0:
        raise RuntimeError(f"Expected llvm-mc to reject ({cpu} {' '.join(extra or [])}): {asm.strip()}")


def _rustc_nostd(
    rustc: str,
    target: str,
    src: str,
    out: str,
    *,
    extra: list[str] | None = None,
    hal: str | None = None,
    link_script: str | None = None,
    start_obj: str | None = None,
    check_empty_stderr: bool = False,
) -> None:
    sysroot = f"build/sysroot/{target}"
    cmd = [
        rustc,
        "--target",
        target,
        "--edition",
        "2024",
        *(extra or []),
        "--extern",
        f"core={sysroot}/libcore.rlib",
        "--extern",
        f"compiler_builtins={sysroot}/libcompiler_builtins.rlib",
    ]
    if hal:
        cmd.extend(["-L", sysroot, "--extern", f"{hal}={sysroot}/lib{hal}.rlib"])
    if link_script:
        cmd.extend(["-C", f"link-arg=-T{link_script}"])
    if start_obj:
        cmd.extend(["-C", f"link-arg={start_obj}"])
    cmd.extend([src, "-o", out])
    proc = _run(cmd, capture=check_empty_stderr)
    if check_empty_stderr and proc.stderr:
        raise RuntimeError(f"Unexpected stderr from {src}:\n{proc.stderr}")


def _objdump(llvm_objdump: str, path: str, extra: list[str] | None = None) -> str:
    return _run([llvm_objdump, "-d", *(extra or []), path], capture=True).stdout


def _readelf(args: list[str]) -> str:
    return _run(["readelf", *args], capture=True).stdout


def _check_eflags(path: str, expected_hex: str) -> None:
    out = _readelf(["-h", path])
    if expected_hex not in out:
        raise RuntimeError(f"Expected e_flags {expected_hex} in {path}")


def _check_dwarf(llvm_dwarfdump: str, path: str) -> None:
    _run([llvm_dwarfdump, "--verify", path])


def verify_rh850(tools: dict[str, str]) -> None:
    mc, lld, llc = tools["LLVM_MC"], tools["LLD"], tools["LLC"]
    objdump, dwarfdump, rustc = tools["LLVM_OBJDUMP"], tools["LLVM_DWARFDUMP"], tools["RUSTC_STAGE1"]
    (ROOT / "build/codegen").mkdir(parents=True, exist_ok=True)
    (ROOT / "build/rustc").mkdir(parents=True, exist_ok=True)

    _run([mc, "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=obj",
          "tests/codegen/rh850_phase5_isa.s", "-o", "build/codegen/rh850_phase5_isa.o"])
    _run([lld, "-flavor", "gnu", "-e", "rh850_phase5_test",
          "build/codegen/rh850_phase5_isa.o", "-o", "build/codegen/rh850_phase5_isa.elf"])
    dis = _objdump(objdump, "build/codegen/rh850_phase5_isa.elf", ["--mcpu=rh850g4mh"])
    _check_patterns(dis, [
        r"mul\s+r6, r7, r0", r"setf\s+lt, r10", r"syncm", r"jarl\s+\[r6\], r31",
        r"ld\.bu\s+1\[r6\], r8", r"ld\.hu\s+2\[r6\], r9", r"hvtrap\s+1", r"feret",
        r"pushsp\s+r20-r29",
    ], "rh850_phase5_isa")
    _assert_mc_fails(mc, "rh850-unknown-none-eabi", "rh850g4mh", "\thvtrap 1\n", ["-mattr=-hv"])

    _rustc_nostd(rustc, "rh850-g4mh-unknown-none-eabi", "tests/rustc/rh850_phase5_semantics.rs",
                 "build/rustc/rh850_phase5_semantics.s", extra=["--emit=asm", "-O"])
    _rustc_nostd(rustc, "rh850-g4mh-unknown-none-eabi", "tests/rustc/rh850_phase5_semantics.rs",
                 "build/rustc/rh850_phase5_semantics.elf", extra=["-g", "-O"],
                 link_script="bsp/rh850-u2x/memory.x", start_obj="build/bsp/rh850_start.o")
    _check_dwarf(dwarfdump, "build/rustc/rh850_phase5_semantics.elf")
    sem_s = (ROOT / "build/rustc/rh850_phase5_semantics.s").read_text()
    _check_patterns(sem_s, [r"mul .*, r0", r"jarl \[r[0-9]+\], r31", r"cll", r"(cmov |setf )", r"prepare "],
                    "rh850_phase5_semantics.s")
    sec_out = _readelf(["-S", "-W", "build/rustc/rh850_phase5_semantics.elf"])
    if not any("fde0" in ln for ln in sec_out.splitlines() if re.search(r"\.bss|\.stack", ln)):
        raise RuntimeError("Expected .bss/.stack in fde0* range for rh850_phase5_semantics.elf")
    sem_dis = _objdump(objdump, "build/rustc/rh850_phase5_semantics.elf", ["--mcpu=rh850g4mh"])
    _check_patterns(sem_dis, [r"ldsr", r"jarl\s+\[r"], "rh850_phase5_semantics.elf")

    _run([mc, "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=obj",
          "tests/codegen/rh850_phase5c_isa.s", "-o", "build/codegen/rh850_phase5c_isa.o"])
    _run([lld, "-flavor", "gnu", "-e", "rh850_phase5c_test",
          "build/codegen/rh850_phase5c_isa.o", "-o", "build/codegen/rh850_phase5c_isa.elf"])
    dis5c = _objdump(objdump, "build/codegen/rh850_phase5c_isa.elf", ["--mcpu=rh850g4mh"])
    _check_patterns(dis5c, [
        r"cmov\s+z", r"adf\s", r"sbf\s", r"bsw\s", r"sch1l\s", r"sch1r\s", r"rotl\s",
        r"sxb\s", r"sxh\s", r"zxb\s", r"zxh\s", r"bins\s+r6, 4, 8", r"cmp\s+7, r6",
        r"andi\s", r"ori\s", r"xori\s", r"movhi\s", r"movea\s", r"satadd\s", r"satsub\s",
        r"div\s+r6", r"divu\s+r6", r"ld\.dw\s", r"st\.dw\s", r"fmsf\.s", r"minf\.s",
        r"maxf\.s", r"cmovf\.s", r"addf\.d", r"subf\.d", r"mulf\.d", r"divf\.d",
        r"sqrtf\.d", r"absf\.d", r"negf\.d", r"minf\.d", r"maxf\.d", r"cmpf\.d",
        r"cmovf\.d", r"cvtf\.sd", r"cvtf\.ds", r"cvtf\.wd", r"trncf\.dw", r"cvtf\.ld",
        r"trncf\.dl",
    ], "rh850_phase5c_isa")

    _rustc_nostd(rustc, "rh850-g4mh-unknown-none-eabi", "tests/rustc/rh850_phase5c_codegen.rs",
                 "build/rustc/rh850_phase5c_codegen.s", extra=["--emit=asm", "-O"])
    _rustc_nostd(rustc, "rh850-g4mh-unknown-none-eabi", "tests/rustc/rh850_phase5c_codegen.rs",
                 "build/rustc/rh850_phase5c_codegen.elf", extra=["-g", "-O"],
                 link_script="bsp/rh850-u2x/memory.x", start_obj="build/bsp/rh850_start.o")
    _rustc_nostd(rustc, "rh850-g4mh-unknown-none-eabi", "tests/rustc/rh850_phase5c_codegen.rs",
                 "build/rustc/rh850_phase5c_fixeddiv.s",
                 extra=["--emit=asm", "-O", "-C", "target-feature=+fixed-div"])
    _check_dwarf(dwarfdump, "build/rustc/rh850_phase5c_codegen.elf")
    cg5c_s = (ROOT / "build/rustc/rh850_phase5c_codegen.s").read_text()
    _check_patterns(cg5c_s, [
        r"cmov ", r"adf ", r"sbf ", r"mulu ", r"bsw ", r"sch1l ", r"sch1r ", r"rotl ",
        r"sxb ", r"sxh ", r"satadd ", r"satsub ", r"ld\.dw ", r"st\.dw ", r"addf\.d ",
        r"subf\.d ", r"mulf\.d ", r"divf\.d ", r"sqrtf\.d ", r"absf\.d ", r"negf\.d ",
        r"cmpf\.d ", r"cmovf\.d ", r"cmovf\.s ", r"fmsf\.s ", r"cvtf\.sd ", r"cvtf\.wd ",
        r"cvtf\.uwd ", r"trncf\.dw ", r"ldl\.bu ", r"stc\.b ", r"ldl\.hu ", r"stc\.h ",
        r"divq ", r"divqu ",
    ], "rh850_phase5c_codegen.s")
    fxdiv_s = (ROOT / "build/rustc/rh850_phase5c_fixeddiv.s").read_text()
    _check_patterns(fxdiv_s, [r"div\s+r", r"divu\s+r"], "rh850_phase5c_fixeddiv.s")

    _run([mc, "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh-fxu", "-filetype=obj",
          "tests/codegen/rh850_phase5d_fxu_isa.s", "-o", "build/codegen/rh850_phase5d_fxu_isa.o"])
    _run([lld, "-flavor", "gnu", "-e", "rh850_phase5d_ep_test",
          "build/codegen/rh850_phase5d_fxu_isa.o", "-o", "build/codegen/rh850_phase5d_fxu_isa.elf"])
    _assert_mc_fails(mc, "rh850-unknown-none-eabi", "rh850g4mh", "\taddf.s4 wr1, wr2, wr3\n")
    dis5d_elf = _objdump(objdump, "build/codegen/rh850_phase5d_fxu_isa.elf", ["--mcpu=rh850g4mh", "--mattr=+simd"])
    _check_patterns(dis5d_elf, [
        r"sld\.b\s+12\[ep\], r6", r"sld\.bu\s+15\[ep\], r7", r"sld\.h\s+24\[ep\], r8",
        r"sld\.hu\s+30\[ep\], r9", r"sst\.b\s+r6, 13\[ep\]", r"sst\.h\s+r8, 26\[ep\]",
        r"mac\s+r6, r7, r8, r10", r"macu\s+r6, r7, r12, r14", r"callt\s+3", r"ctret",
    ], "rh850_phase5d_fxu_isa.elf")
    rc = elf32_util.main([
        "check-text", "build/codegen/rh850_phase5d_fxu_isa.o", "--width", "16",
        "--expect-prefix", "0x330c,0x386f,0x440c,0x487f,0x338d,0x448d",
        "--contains", "0x07a6,0x0a9d,0x0010", "--contains", "0x07a6,0x0abd,0x0020",
        "--contains", "0x07a1,0x2e1d,0x1003", "--contains", "0x07a1,0x369d,0x10e4",
        "--contains", "0x17e1,0x1da4", "--contains", "0x17e1,0x1cc0",
        "--contains", "0x17e1,0x1d84", "--contains", "0x0fea,0x65a0",
        "--contains", "0x0fe2,0x25a0", "--contains", "0x17f9,0x3da0",
        "--contains", "0x1fff,0x1da0",
    ])
    if rc != 0:
        raise RuntimeError("elf32_util check-text failed for rh850_phase5d_fxu_isa.o")
    dis5d_o = _objdump(objdump, "build/codegen/rh850_phase5d_fxu_isa.o", ["--mattr=+simd"])
    _check_patterns(dis5d_o, [
        r"sld\.b 12\[ep\], r6", r"sld\.bu 15\[ep\], r7", r"sld\.h 24\[ep\], r8",
        r"sld\.hu 30\[ep\], r9", r"sst\.b r6, 13\[ep\]", r"sst\.h r8, 26\[ep\]",
        r"mac r6, r7, r8, r10", r"macu r6, r7, r12, r14", r"callt 3", r"ctret",
        r"ldv\.qw 16\[r6\], wr1", r"stv\.qw wr1, 32\[r6\]", r"addf\.s4 wr1, wr2, wr3",
        r"fmaf\.s4 wr1, wr2, wr3", r"cmpf\.s4 eq, wr1, wr2, wr3", r"cmovf\.w4 wr3, wr1, wr2, wr5",
        r"shflv\.w4 228, wr1, wr2, wr6", r"flpv\.s4 1, wr2, wr7", r"trfsrv\.w4 3, wr3",
        r"cvtf\.ws4 wr1, wr12", r"trncf\.sw4 wr1, wr4",
    ], "rh850_phase5d_fxu_isa.o")
    dis5c_o = _objdump(objdump, "build/codegen/rh850_phase5c_isa.o")
    _check_patterns(dis5c_o, [r"bins r6, 4, 8, r10"], "rh850_phase5c_isa.o")

    _run([llc, "-mtriple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh-fxu", "-O2",
          "tests/codegen/rh850_phase5d_isr_fxu.ll", "-o", "build/codegen/rh850_phase5d_isr_fxu.s"])
    isr_s = (ROOT / "build/codegen/rh850_phase5d_isr_fxu.s").read_text()
    _check_patterns(isr_s, [
        r"eiret", r"feret", r"resbank", r"addf\.s4 ", r"mulf\.s4 ", r"fmaf\.s4 ",
        r"sqrtf\.s4 ", r"absf\.s4 ", r"negf\.s4 ", r"minf\.s4 ", r"maxf\.s4 ", r"shflv\.w4 ",
        r"cvtf\.ws4 ", r"trncf\.sw4 ", r"ldv\.qw ", r"stv\.qw ", r"ldv\.w ", r"stv\.w ",
        r"bins ", r"mac ", r"macu ",
    ], "rh850_phase5d_isr_fxu.s")
    _assert_absent(isr_s, r"dispose .*, \[lp\]", "rh850_phase5d_isr_fxu.s")

    _run([llc, "-mtriple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-O2",
          "tests/codegen/rh850_i64_f64_conv.ll", "-o", "build/codegen/rh850_i64_f64_conv_fpu.s"])
    conv_fpu_s = (ROOT / "build/codegen/rh850_i64_f64_conv_fpu.s").read_text()
    _check_patterns(conv_fpu_s, [
        r"\bcvtf\.ld ", r"\bcvtf\.uld ", r"\btrncf\.dl ", r"\btrncf\.dul ",
        r"__floatdisf", r"__floatundisf", r"__fixsfdi", r"__fixunssfdi",
    ], "rh850_i64_f64_conv_fpu.s")
    _assert_absent(conv_fpu_s, r"__(floatdidf|floatundidf|fixdfdi|fixunsdfdi)\b",
                   "rh850_i64_f64_conv_fpu.s f64 libcall")

    _run([llc, "-mtriple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-mattr=-fpu", "-O2",
          "tests/codegen/rh850_i64_f64_conv.ll", "-o", "build/codegen/rh850_i64_f64_conv_nofpu.s"])
    conv_nofpu_s = (ROOT / "build/codegen/rh850_i64_f64_conv_nofpu.s").read_text()
    _check_patterns(conv_nofpu_s, [
        r"__floatdidf", r"__floatundidf", r"__fixdfdi", r"__fixunsdfdi",
        r"__floatdisf", r"__floatundisf", r"__fixsfdi", r"__fixunssfdi",
    ], "rh850_i64_f64_conv_nofpu.s")
    _assert_absent(conv_nofpu_s, r"\b(cvtf\.u?ld|trncf\.du?l)\b",
                   "rh850_i64_f64_conv_nofpu.s hw fpu conv")

    _rustc_nostd(rustc, "rh850-g4mh-unknown-none-eabi", "tests/rustc/rh850_phase5d_hal_simd.rs",
                 "build/rustc/rh850_phase5d_hal_simd.s",
                 extra=["--emit=asm", "-O", "-C", "target-feature=+simd,+fixed-div"],
                 hal="rustauto_rh850", check_empty_stderr=True)
    _rustc_nostd(rustc, "rh850-g4mh-unknown-none-eabi", "tests/rustc/rh850_phase5d_hal_simd.rs",
                 "build/rustc/rh850_phase5d_hal_simd.elf",
                 extra=["-g", "-O", "-C", "target-feature=+simd,+fixed-div"],
                 hal="rustauto_rh850", link_script="bsp/rh850-u2x/memory.x",
                 start_obj="build/bsp/rh850_start.o")
    _check_dwarf(dwarfdump, "build/rustc/rh850_phase5d_hal_simd.elf")
    hal_dis = _objdump(objdump, "build/rustc/rh850_phase5d_hal_simd.elf", ["--mattr=+simd"])
    _check_patterns(hal_dis, [r"addf\.s4 ", r"macu ", r"callt 3"], "rh850_phase5d_hal_simd.elf")
    hal_s = (ROOT / "build/rustc/rh850_phase5d_hal_simd.s").read_text()
    _check_patterns(hal_s, [
        r"eiret", r"feret", r"resbank", r"bins ", r"div ", r"divu ", r"mac ", r"macu ",
        r"callt ", r"addf\.s4 ", r"mulf\.s4 ", r"cvtf\.ws4 ", r"trncf\.sw4 ", r"stsr ",
        r"ldsr ", r"cache ", r"pref ", r"hvtrap ", r"stm\.gsr ", r"ldm\.gsr ",
        r"nop", r"trap 0", r"rie", r"bsw ", r"bsh ", r"hsw ", r"hsh ",
        r"sch0r ", r"sch1r ", r"sch0l ", r"sch1l ", r"satadd ", r"satsub ",
    ], "rh850_phase5d_hal_simd.s")

    # Native RH850 interrupt ABIs: direct eiret/feret/resbank without jarl trampoline or 18-GPR spill
    for sym, req_pats in [
        ("native_ei_isr", [r"\beiret\b"]),
        ("native_fe_isr", [r"\bferet\b"]),
        ("native_banked_isr", [r"\bresbank\b", r"\beiret\b"]),
    ]:
        fn_s = _extract_asm_function(hal_s, sym)
        _check_patterns(fn_s, req_pats, f"rh850_phase5d_hal_simd.s:{sym}")
        _assert_absent(fn_s, r"\bjarl\b", f"rh850_phase5d_hal_simd.s:{sym} jarl")
        fn_dis = _extract_disasm_function(hal_dis, sym)
        _check_patterns(fn_dis, req_pats, f"rh850_phase5d_hal_simd.elf:{sym}")
        _assert_absent(fn_dis, r"\bjarl\b", f"rh850_phase5d_hal_simd.elf:{sym} jarl")
    ei_s = _extract_asm_function(hal_s, "native_ei_isr")
    _assert_absent(ei_s, r"pushsp\s+r6-r19", "rh850_phase5d_hal_simd.s:native_ei_isr full 18-GPR spill")

    # Negative rustc diagnostics for RH850 interrupt ABIs
    for label, snippet, err_pat in [
        (
            "rh850-interrupt-ei with parameter",
            '#![no_std]\npub unsafe extern "rh850-interrupt-ei" fn bad_arg(_x: u32) {}\n',
            r"may not have parameters|cannot have parameters|interrupt",
        ),
        (
            "rh850-interrupt-ei with return value",
            '#![no_std]\npub unsafe extern "rh850-interrupt-ei" fn bad_ret() -> u32 { 0 }\n',
            r"return type|interrupt",
        ),
        (
            "tricore-interrupt on RH850 target",
            '#![no_std]\npub unsafe extern "tricore-interrupt" fn wrong_arch() {}\n',
            r"not a supported ABI|tricore-interrupt",
        ),
        (
            "direct call to rh850-interrupt-ei",
            '#![no_std]\npub unsafe extern "rh850-interrupt-ei" fn isr() {}\npub unsafe fn caller() { unsafe { isr(); } }\n',
            r"cannot be called|rh850-interrupt-ei",
        ),
    ]:
        _assert_rustc_fails(rustc, "rh850-g4mh-unknown-none-eabi", snippet, err_pat, label)

    _run([llc, "-mtriple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=asm",
          "tests/codegen/rh850_p0_abi.ll", "-o", "build/codegen/rh850_p0_abi_g4mh.s"])
    for cpu, out_o, ef in [
        ("rh850g4mh", "build/codegen/rh850_p0_abi_g4mh.o", "0x301501"),
        ("rh850g3m", "build/codegen/rh850_p0_abi_g3m.o", "0x101501"),
        ("rh850g4mh-fxu", "build/codegen/rh850_p0_abi_fxu.o", "0x301505"),
    ]:
        _run([llc, "-mtriple=rh850-unknown-none-eabi", f"-mcpu={cpu}", "-filetype=obj",
              "tests/codegen/rh850_p0_abi.ll", "-o", out_o])
        _check_eflags(out_o, ef)
    p0_s = (ROOT / "build/codegen/rh850_p0_abi_g4mh.s").read_text()
    _check_patterns(
        p0_s,
        [
            r"ld\.w sda_counter\[gp\], r[0-9]+",
            r"st\.w r[0-9]+, sda_counter\[gp\]",
            r"mov r6, r10",
            r"mov r3, r29",
            r"mov r29, r3",
        ],
        "rh850_p0_abi_g4mh.s",
    )
    if re.search(r"00000[0-9a-f]0[ae]", _readelf(["-r", "build/codegen/rh850_p0_abi_g4mh.o"])) is None:
        raise RuntimeError("Missing RH850 SDA relocation in rh850_p0_abi_g4mh.o")

    _run([llc, "-mtriple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=asm",
          "tests/codegen/rh850_branch_relax.ll", "-o", "build/codegen/rh850_branch_relax.s"])
    _run([llc, "-mtriple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=obj",
          "tests/codegen/rh850_branch_relax.ll", "-o", "build/codegen/rh850_branch_relax.o"])
    br_s = (ROOT / "build/codegen/rh850_branch_relax.s").read_text()
    _check_patterns(br_s, [r"be \.LBB0_1", r"(?:br|jr) \.LBB0_2|mov \.LBB0_2, r1"], "rh850_branch_relax.s")
    br_dis = _objdump(objdump, "build/codegen/rh850_branch_relax.o", ["--mcpu=rh850g4mh"])
    _check_patterns(br_dis, [r"\bbe\s+", r"\bjr\s+"], "rh850_branch_relax.o")

    _run([mc, "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=obj",
          "tests/codegen/rh850_long_thunk.s", "-o", "build/codegen/rh850_long_thunk.o"])
    _run([lld, "-flavor", "gnu", "-Ttests/codegen/rh850_long_thunk.x",
          "build/codegen/rh850_long_thunk.o", "-o", "build/codegen/rh850_long_thunk.elf"])
    if "__RH850Thunk_far_target" not in _readelf(["-s", "-W", "build/codegen/rh850_long_thunk.elf"]):
        raise RuntimeError("Missing __RH850Thunk_far_target")
    thunk_dis = _objdump(objdump, "build/codegen/rh850_long_thunk.elf", ["--mcpu=rh850g4mh"])
    (ROOT / "build/codegen/rh850_long_thunk.dis").write_text(thunk_dis)
    _check_patterns(thunk_dis, [r"mov\s+4194304, r1", r"jmp\s+\[r1\]"], "rh850_long_thunk.elf")

    _run([mc, "-triple=rh850-unknown-none-eabi", "-mcpu=rh850g4mh", "-filetype=obj",
          "-", "-o", "build/codegen/rh850_loop32.o"],
         stdin="\tnop\n\tnop\n1:\n\tnop\n\tloop r8, 1b\n")
    if elf32_util.main(["check-text", "build/codegen/rh850_loop32.o", "--width", "16", "--expect-at", "6:0x06E8,0x0003"]) != 0:
        raise RuntimeError("elf32_util check-text failed for rh850_loop32.o")
    print("RH850 Phase 5a/5b/5c/5d + P0 EABI/SDA/BranchRelax/e_flags/LongThunk verified.")


def verify_tricore(tools: dict[str, str]) -> None:
    mc, lld, llc = tools["LLVM_MC"], tools["LLD"], tools["LLC"]
    objdump, dwarfdump, rustc = tools["LLVM_OBJDUMP"], tools["LLVM_DWARFDUMP"], tools["RUSTC_STAGE1"]
    (ROOT / "build/codegen").mkdir(parents=True, exist_ok=True)
    (ROOT / "build/rustc").mkdir(parents=True, exist_ok=True)

    _run([mc, "-triple=tricore-unknown-none-eabi", "-mcpu=tc49x", "-filetype=obj",
          "tests/codegen/tricore_phase6_tc18_isa.s", "-o", "build/codegen/tricore_phase6_tc18_isa.o"])
    _run([lld, "-flavor", "gnu", "-e", "tricore_phase6_tc18_test",
          "build/codegen/tricore_phase6_tc18_isa.o", "-o", "build/codegen/tricore_phase6_tc18_isa.elf"])
    if elf32_util.main([
        "check-text", "build/codegen/tricore_phase6_tc18_isa.o", "--width", "32", "--stride", "2",
        "--expect-prefix", "0x0300000D,0x0340000D,0x03C0040D,0x0380040D",
        "--contains", "enable=0x0300000D", "--contains", "disable=0x0340000D",
        "--contains", "disable_d4=0x03C0040D", "--contains", "restore_d4=0x0380040D",
        "--contains", "lsync=0x0880000D", "--contains", "div64=0x2202644B",
        "--contains", "add.f_1H=0x2421056B", "--contains", "add.df_2H=0x2422066B",
        "--contains", "hvcall_5=0x004050AD", "--contains", "rfh=0x05C0000D",
    ]) != 0:
        raise RuntimeError("elf32_util check-text failed for tricore_phase6_tc18_isa.o")
    dis18 = _objdump(objdump, "build/codegen/tricore_phase6_tc18_isa.o")
    (ROOT / "build/codegen/tricore_phase6_tc18_isa.dis").write_text(dis18)
    _check_patterns(dis18, [
        r"enable", r"disable", r"disable d4", r"restore d4", r"mfcr d4", r"mtcr", r"svlcx",
        r"rslcx", r"lsync", r"addx d2, d4, d5", r"addc d3, d6, d7", r"subx d2, d4, d5",
        r"subc d3, d6, d7", r"adds d2", r"adds\.u d2", r"subs d2", r"subs\.u d2", r"min d2",
        r"max d2", r"abs d2, d4", r"cadd d2", r"seln d2", r"mul e2, d4, d5", r"mul\.u e2, d4, d5",
        r"madd e2, e4, d6, d7", r"div64 e2, e4, e6", r"div64\.u e2, e4, e6", r"rem64 e2, e4, e6",
        r"rem64\.u e2, e4, e6", r"clz d2, d4", r"clo d2, d4", r"cls d2, d4", r"popcnt\.w d2, d4",
        r"shuffle d2, d4, 27", r"dextr d2, d4, d5, 8", r"extr d2, d4, 0, 8", r"extr\.u d2, d4, 4, 12",
        r"insert d2, d4, d5, 8, 8", r"ld\.d e2, \[a4\]0", r"st\.d \[a4\]8, e2",
        r"ldmst \[a4\]0, e2", r"swapmsk\.w \[a4\]0, e2", r"movh\.a a2", r"add\.a a2, a4, a5",
        r"sub\.a a2, a4, a5", r"addsc\.a a2, a4, d4, 2", r"eq\.a d2, a4, a5", r"ne\.a d2, a4, a5",
        r"lt\.a d2, a4, a5", r"ge\.a d2, a4, a5", r"cachea\.i \[a4\]0", r"cachei\.wi \[a4\]0",
        r"add\.f d2, d4, d5", r"msub\.f d2, d4, d5, d6", r"abs\.f d2, d4", r"neg\.f d2, d4",
        r"ftohp d2, d4", r"hptof d2, d4", r"add\.df e2, e4, e6", r"sub\.df e2, e4, e6",
        r"mul\.df e2, e4, e6", r"div\.df e2, e4, e6", r"madd\.df e2, e4, e6, e8",
        r"msub\.df e2, e4, e6, e8", r"cmp\.df d2, e4, e6", r"dftoiz d2, e4", r"itodf e2, d4",
        r"dftof d2, e4", r"ftodf e2, d4", r"hvcall 5", r"mfdcr e2", r"mtdcr",
        r"cachea\.wi\.vm \[a4\]0", r"add\.h d2, d4, d5", r"sub\.h d2, d4, d5",
        r"adds\.h d2, d4, d5", r"subs\.h d2, d4, d5", r"mul\.q d2, d4, d5, 1",
        r"madd\.q d2, d4, d5, d6, 1", r"msub\.q d2, d4, d5, d6, 1", r"ftoq31 d2, d4, d5",
        r"ftoq31z d2, d4, d5", r"q31tof d2, d4, d5", r"not d2", r"rsub d2", r"sh d2, 2",
        r"cmov d2, d15, d4", r"cmovn d2, d15, d5", r"mov\.a a5, 3", r"sub\.a a10, 16",
        r"loop a5,", r"loopu ", r"rfh", r"rfm",
    ], "tricore_phase6_tc18_isa.dis")

    for cpu, asm, out_o, prefix in [
        ("tc37x", "\tadd.f d2, d4, d5\n", "build/codegen/tricore_tc162_addf.o", "0x2420056B"),
        ("tc49x", "\tdiv e2, d4, d5\n\tdiv.u e2, d4, d5\n", "build/codegen/tricore_tc18_div32.o", "0x2201544B,0x2211544B"),
        (
            "tc49x",
            "\taddsc.a a2, a4, d5, 2\n\tsh d2, d4, 5\n\tsh d2, d4, -18\n\tsha d2, d4, -18\n"
            "\tand d2, d4, 7\n\tor d2, d4, 15\n\txor d2, d4, 31\n\tjeq d4, 0, target\n"
            "\tjne d4, 5, target\n\tjlt d4, -3, target\n\tjge d4, 4, target\n"
            "\tjlt.u d4, 7, target\n\tjge.u d4, 8, target\ntarget:\n",
            "build/codegen/tricore_imm_alu_brc.o",
            "0x26024501,0x2000548F,0x201EE48F,0x203EE48F,0x2100748F,0x2140F48F,0x2181F48F,"
            "0x000C04DF,0x800A54DF,0x0008D4BF,0x000644FF,0x800474BF,0x800284FF",
        ),
    ]:
        _run([mc, "-triple=tricore-unknown-none-eabi", f"-mcpu={cpu}", "-filetype=obj", "-", "-o", out_o], stdin=asm)
        if elf32_util.main(["check-text", out_o, "--width", "32", "--expect-prefix", prefix]) != 0:
            raise RuntimeError(f"elf32_util check-text failed for {out_o}")

    for cpu, extra, bad_asm in [
        ("tc49x", None, "\tsh d2, d4, 256\n"),
        ("tc49x", None, "\tand d2, d4, 512\n"),
        ("tc49x", None, "\tjeq d4, 8, target\ntarget:\n"),
        ("tc49x", None, "\tjlt.u d4, -1, target\ntarget:\n"),
        ("tc49x", ["-mattr=-hv"], "\thvcall 1\n"),
        ("tc49x", ["-mattr=-hv"], "\trfh\n"),
        ("tc49x", ["-mattr=-hv"], "\tmfdcr e2, 0xB000\n"),
        ("tc37x", None, "\tadd.df e2, e4, e6\n"),
        ("tc37x", None, "\tlsync\n"),
        ("tc37x", None, "\tdiv64 e2, e4, e6\n"),
    ]:
        _assert_mc_fails(mc, "tricore-unknown-none-eabi", cpu, bad_asm, extra)

    _run([mc, "-triple=tricore-unknown-none-eabi", "-mcpu=tc49x", "-filetype=obj", "-", "-o", "build/codegen/tricore_tc16_density.o"],
         stdin="\t.short 0x5444, 0x5464, 0x0658, 0x0678, 0xc8da, 0x053c, 0x5bfc\n")
    dens = _objdump(objdump, "build/codegen/tricore_tc16_density.o", ["--mcpu=tc49x"])
    (ROOT / "build/codegen/tricore_tc16_density.dis").write_text(dens)
    _check_patterns(dens, [
        r"ld\.w d4, \[a5\+\]", r"st\.w \[a5\+\], d4", r"ld\.w d15, \[a10\]24",
        r"st\.w \[a10\]24, d15", r"mov d15, 200", r"j 10", r"loop a5, -10",
    ], "tricore_tc16_density.dis")
    _check_patterns(_objdump(objdump, "build/codegen/tricore_tc162_addf.o"), [r"add\.f d2, d4, d5"], "tricore_tc162_addf.o")

    _run([llc, "-mtriple=tricore-unknown-none-eabi", "-mcpu=tc49x", "-O2",
          "tests/codegen/tricore_phase6_isr_dfpu.ll", "-o", "build/codegen/tricore_phase6_isr_dfpu.s"])
    isr_s = (ROOT / "build/codegen/tricore_phase6_isr_dfpu.s").read_text()
    _check_patterns(isr_s, [
        r"svlcx", r"rslcx", r"rfe", r"rfh", r"add\.df ", r"sub\.df ", r"mul\.df ", r"div\.df ",
        r"madd\.df ", r"abs\.df ", r"neg\.df ", r"min\.df ", r"max\.df ", r"cmp\.df ", r"dftoiz ",
        r"itodf ", r"dftof ", r"ftodf ", r"ld\.d ", r"st\.d ", r"abs\.f ", r"neg\.f ", r"min\.f ",
        r"max\.f ", r"msub\.f ", r"min ", r"max ", r"abs ", r"adds ", r"adds\.u ", r"clz ",
        r"popcnt\.w ", r"shuffle ", r"dextr ", r"madd ", r"div64 ", r"div64\.u ", r"rem64 ",
        r"rem64\.u ", r"msub\.u ", r"ftohp ", r"hptof ",
    ], "tricore_phase6_isr_dfpu.s")

    _run([llc, "-mtriple=tricore-unknown-none-eabi", "-mcpu=tc49x", "-O2",
          "tests/codegen/tricore_i64_f64_conv.ll", "-o", "build/codegen/tricore_i64_f64_conv_dfpu.s"])
    conv_dfpu_s = (ROOT / "build/codegen/tricore_i64_f64_conv_dfpu.s").read_text()
    _check_patterns(conv_dfpu_s, [
        r"\bltodf ", r"\bultodf ", r"\bdftolz ", r"\bdftoulz ",
        r"__floatdisf", r"__floatundisf", r"__fixsfdi", r"__fixunssfdi",
    ], "tricore_i64_f64_conv_dfpu.s")
    _assert_absent(conv_dfpu_s, r"__(floatdidf|floatundidf|fixdfdi|fixunsdfdi)\b",
                   "tricore_i64_f64_conv_dfpu.s f64 libcall")

    _run([llc, "-mtriple=tricore-unknown-none-eabi", "-mcpu=tc49x", "-mattr=-dfpu", "-O2",
          "tests/codegen/tricore_i64_f64_conv.ll", "-o", "build/codegen/tricore_i64_f64_conv_nodfpu.s"])
    conv_nodfpu_s = (ROOT / "build/codegen/tricore_i64_f64_conv_nodfpu.s").read_text()
    _check_patterns(conv_nodfpu_s, [
        r"__floatdidf", r"__floatundidf", r"__fixdfdi", r"__fixunsdfdi",
        r"__floatdisf", r"__floatundisf", r"__fixsfdi", r"__fixunssfdi",
    ], "tricore_i64_f64_conv_nodfpu.s")
    _assert_absent(conv_nodfpu_s, r"\b(u?ltodf|dftou?lz)\b",
                   "tricore_i64_f64_conv_nodfpu.s hw dfpu conv")

    _rustc_nostd(rustc, "tricore-tc18-unknown-none-eabi", "tests/rustc/tricore_phase6_tc18_hal_dfpu.rs",
                 "build/rustc/tricore_phase6_tc18_hal_dfpu.s", extra=["--emit=asm", "-O"],
                 hal="rustauto_tricore", check_empty_stderr=True)
    _rustc_nostd(rustc, "tricore-tc18-unknown-none-eabi", "tests/rustc/tricore_phase6_tc18_hal_dfpu.rs",
                 "build/rustc/tricore_phase6_tc18_hal_dfpu.elf", extra=["-g", "-O"],
                 hal="rustauto_tricore", link_script="bsp/tricore-tc4xx/memory.x",
                 start_obj="build/bsp/tricore_tc4xx_start.o")
    _check_dwarf(dwarfdump, "build/rustc/tricore_phase6_tc18_hal_dfpu.elf")
    tc18_dis = _objdump(objdump, "build/rustc/tricore_phase6_tc18_hal_dfpu.elf")
    (ROOT / "build/rustc/tricore_phase6_tc18_hal_dfpu.dis").write_text(tc18_dis)
    _check_patterns(tc18_dis, [
        r"enable", r"disable", r"lsync", r"hvcall 7", r"mfdcr", r"mtdcr", r"cachea\.wi\.vm",
        r"nop", r"swap\.w ", r"cmpswap\.w ", r"swapmsk\.w ", r"ldmst ", r"imask ", r"st\.t ",
        r"bisr ", r"svlcx", r"rslcx", r"rfe", r"rfh", r"add\.df ", r"sub\.df ", r"mul\.df ",
        r"div\.df ", r"madd\.df ", r"dftoiz ", r"abs\.f ", r"div64 ", r"div64\.u ", r"rem64 ",
        r"rem64\.u ", r"add\.h ", r"sub\.h ", r"adds\.h ", r"subs\.h ", r"mul\.q ", r"madd\.q ",
        r"msub\.q ", r"ftoq31z ", r"q31tof ",
    ], "tc18 elf")

    # Native TriCore interrupt ABIs: direct svlcx/rslcx + rfe/rfh with no nested call trampoline
    tc18_s = (ROOT / "build/rustc/tricore_phase6_tc18_hal_dfpu.s").read_text()
    for sym, ret_pat in [
        ("native_timer_isr", r"\brfe\b"),
        ("native_trap_isr", r"\brfe\b"),
        ("native_hv_isr", r"\brfh\b"),
    ]:
        fn_s = _extract_asm_function(tc18_s, sym)
        _check_patterns(fn_s, [r"\bsvlcx\b", r"\brslcx\b", ret_pat], f"tricore_phase6_tc18_hal_dfpu.s:{sym}")
        _assert_absent(fn_s, r"\bcall[ai]?\b", f"tricore_phase6_tc18_hal_dfpu.s:{sym} nested call")
        fn_dis = _extract_disasm_function(tc18_dis, sym)
        _check_patterns(fn_dis, [r"\bsvlcx\b", r"\brslcx\b", ret_pat], f"tricore_phase6_tc18_hal_dfpu.elf:{sym}")
        _assert_absent(fn_dis, r"\bcall[ai]?\b", f"tricore_phase6_tc18_hal_dfpu.elf:{sym} nested call")

    # Negative rustc diagnostics for TriCore interrupt ABIs
    for label, snippet, err_pat in [
        (
            "tricore-interrupt with parameter",
            '#![no_std]\npub unsafe extern "tricore-interrupt" fn bad_arg(_x: u32) {}\n',
            r"may not have parameters|cannot have parameters|interrupt",
        ),
        (
            "tricore-interrupt with return value",
            '#![no_std]\npub unsafe extern "tricore-interrupt" fn bad_ret() -> u32 { 0 }\n',
            r"return type|interrupt",
        ),
        (
            "rh850-interrupt-ei on TriCore target",
            '#![no_std]\npub unsafe extern "rh850-interrupt-ei" fn wrong_arch() {}\n',
            r"not a supported ABI|rh850-interrupt-ei",
        ),
        (
            "direct call to tricore-interrupt",
            '#![no_std]\npub unsafe extern "tricore-interrupt" fn isr() {}\npub unsafe fn caller() { unsafe { isr(); } }\n',
            r"cannot be called|tricore-interrupt",
        ),
    ]:
        _assert_rustc_fails(rustc, "tricore-tc18-unknown-none-eabi", snippet, err_pat, label)
    _assert_absent(_readelf(["-s", "build/rustc/tricore_phase6_tc18_hal_dfpu.elf"]),
                   r" __(div|udiv|mod|umod)di3$", "tc18 libcall")
    _run(["python3", "scripts/verify-tricore-flash-elf.py",
          "--elf", "build/rustc/tricore_phase6_tc18_hal_dfpu.elf",
          "--dis", "build/rustc/tricore_phase6_tc18_hal_dfpu.dis",
          "--obj", "build/bsp/tricore_tc4xx_start.o"])

    _rustc_nostd(rustc, "tricore-tc162-unknown-none-eabi", "tests/rustc/tricore_tc3xx_flash.rs",
                 "build/rustc/tricore_tc3xx_flash.elf", extra=["-g", "-O"],
                 link_script="bsp/tricore-tc3xx/memory.x", start_obj="build/bsp/tricore_tc3xx_start.o")
    _check_dwarf(dwarfdump, "build/rustc/tricore_tc3xx_flash.elf")
    tc3_dis = _objdump(objdump, "build/rustc/tricore_tc3xx_flash.elf", ["--mcpu=tc37x"])
    (ROOT / "build/rustc/tricore_tc3xx_flash.dis").write_text(tc3_dis)
    _run(["python3", "scripts/verify-tricore-flash-elf.py",
          "--elf", "build/rustc/tricore_tc3xx_flash.elf",
          "--dis", "build/rustc/tricore_tc3xx_flash.dis",
          "--obj", "build/bsp/tricore_tc3xx_start.o"])

    _rustc_nostd(rustc, "tricore-tc162-unknown-none-eabi", "tests/rustc/tricore_phase6_tc162_qemu.rs",
                 "build/rustc/tricore_phase6_tc162_qemu.elf", extra=["-g", "-O"],
                 hal="rustauto_tricore", link_script="bsp/tricore-tc3xx/qemu-testboard.x",
                 start_obj="build/bsp/tricore_start_qemu.o")
    _check_dwarf(dwarfdump, "build/rustc/tricore_phase6_tc162_qemu.elf")
    qemu_dis = _objdump(objdump, "build/rustc/tricore_phase6_tc162_qemu.elf", ["--mcpu=tc37x"])
    (ROOT / "build/rustc/tricore_phase6_tc162_qemu.dis").write_text(qemu_dis)
    _check_patterns(qemu_dis, [r"disable", r"mov\.a a0,", r"mov\.a a1,", r"mov\.a a8,", r"mov\.a a9,", r"mov\.a a10,"],
                    "start_qemu")

    _run([llc, "-mtriple=tricore-unknown-none-eabi", "-mcpu=tc37x", "-filetype=asm",
          "tests/codegen/tricore_p0_abi.ll", "-o", "build/codegen/tricore_p0_abi_tc37.s"])
    for cpu, out_o, ef in [
        ("tc37x", "build/codegen/tricore_p0_abi_tc37.o", "0x100000"),
        ("tc49x", "build/codegen/tricore_p0_abi_tc49.o", "0x80000"),
    ]:
        _run([llc, "-mtriple=tricore-unknown-none-eabi", f"-mcpu={cpu}", "-filetype=obj",
              "tests/codegen/tricore_p0_abi.ll", "-o", out_o])
        _check_eflags(out_o, ef)
    p0_s = (ROOT / "build/codegen/tricore_p0_abi_tc37.s").read_text()
    _check_patterns(
        p0_s,
        [
            r"ld\.w d[0-9]+, \[a0\]sda_counter",
            r"st\.w \[a0\]sda_counter, d[0-9]+",
            r"mov\.aa a2, a4",
            r"mov\.aa a14, a10",
            r"lea a2, \[a10\]4",
        ],
        "tricore_p0_abi_tc37.s",
    )
    _assert_absent(p0_s, r"mov\.aa a10, a14", "tricore_p0_abi_tc37.s")
    if "00000405" not in _readelf(["-r", "build/codegen/tricore_p0_abi_tc37.o"]):
        raise RuntimeError("Missing TriCore SDA relocation 00000405")

    _run([llc, "-mtriple=tricore-unknown-none-eabi", "-mcpu=tc37x", "-filetype=asm",
          "tests/codegen/tricore_branch_relax.ll", "-o", "build/codegen/tricore_branch_relax.s"])
    _run([llc, "-mtriple=tricore-unknown-none-eabi", "-mcpu=tc37x", "-filetype=obj",
          "tests/codegen/tricore_branch_relax.ll", "-o", "build/codegen/tricore_branch_relax.o"])
    br_s = (ROOT / "build/codegen/tricore_branch_relax.s").read_text()
    _check_patterns(br_s, [r"jeq d4, d5, \.LBB0_1", r"j \.LBB0_2"], "tricore_branch_relax.s")

    _run([mc, "-triple=tricore-unknown-none-eabi", "-mcpu=tc37x", "-filetype=obj",
          "tests/codegen/tricore_long_thunk.s", "-o", "build/codegen/tricore_long_thunk.o"])
    _run([lld, "-flavor", "gnu", "-Ttests/codegen/tricore_long_thunk.x",
          "build/codegen/tricore_long_thunk.o", "-o", "build/codegen/tricore_long_thunk.elf"])
    if "__TriCoreThunk_far_target" not in _readelf(["-s", "-W", "build/codegen/tricore_long_thunk.elf"]):
        raise RuntimeError("Missing __TriCoreThunk_far_target")
    thunk_dis = _objdump(objdump, "build/codegen/tricore_long_thunk.elf", ["--mcpu=tc37x"])
    _check_patterns(thunk_dis, [r"movh\.a a3", r"ji a3"], "tricore_long_thunk.elf")
    print("TriCore Phase 6 (TC1.8 1H/2H FPU, +hv, disassembler, core/DSP/bit ISA, ISR ABI, P0 EABI/SDA/relax/thunks, HAL, TC4Dx BSP) verified.")


def main(argv: list[str] | None = None) -> int:
    import cli_util

    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog=(
            "Environment variables: LLVM_MC, LLD, LLC, LLVM_OBJDUMP, "
            "LLVM_DWARFDUMP, RUSTC_STAGE1."
        ),
    )
    parser.add_argument("--arch", choices=("rh850", "tricore"), required=True)
    args = parser.parse_args(argv)
    tools = {
        "LLVM_MC": os.environ.get("LLVM_MC", "build/llvm-rustc/bin/llvm-mc"),
        "LLD": os.environ.get("LLD", "build/llvm-rustc/bin/lld"),
        "LLC": os.environ.get("LLC", "build/llvm-rustc/bin/llc"),
        "LLVM_OBJDUMP": os.environ.get("LLVM_OBJDUMP", "build/llvm-rustc/bin/llvm-objdump"),
        "LLVM_DWARFDUMP": cli_util.resolve_dwarfdump(),
        "RUSTC_STAGE1": os.environ.get(
            "RUSTC_STAGE1",
            "upstream/rust/build/x86_64-unknown-linux-gnu/stage1/bin/rustc",
        ),
    }
    cli_util.require_tools(
        [
            cli_util.ToolSpec("llvm-mc", tools["LLVM_MC"], "Run 'make build-llvm' (or set LLVM_MC)."),
            cli_util.ToolSpec("lld", tools["LLD"], "Run 'make build-llvm' (or set LLD)."),
            cli_util.ToolSpec("llc", tools["LLC"], "Run 'make build-llvm' (or set LLC)."),
            cli_util.ToolSpec("llvm-objdump", tools["LLVM_OBJDUMP"], "Run 'make build-llvm' (or set LLVM_OBJDUMP)."),
            cli_util.ToolSpec("llvm-dwarfdump", tools["LLVM_DWARFDUMP"], "Install LLVM 22 tools or set LLVM_DWARFDUMP."),
            cli_util.ToolSpec("rustc (stage1)", tools["RUSTC_STAGE1"], "Run 'make build-rustc' or 'make bootstrap-compiler' (or set RUSTC_STAGE1)."),
            cli_util.ToolSpec("readelf", "readelf", "Install binutils (readelf)."),
        ],
        root=ROOT,
    )
    if args.arch == "rh850":
        verify_rh850(tools)
    else:
        verify_tricore(tools)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
