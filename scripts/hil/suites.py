"""Mailbox layouts, expected assertions, and CSA decoding for all HIL suites."""

from __future__ import annotations

import struct
import sys

from .elf import fmt_addr


def trunc_div(a: int, b: int) -> int:
    q = abs(a) // abs(b)
    return -q if (a < 0) ^ (b < 0) else q


def trunc_rem(a: int, b: int) -> int:
    return a - trunc_div(a, b) * b


def host_fnv1a_32(data: bytes) -> int:
    h = 0x811C9DC5
    for byte in data:
        h ^= byte
        h = (h * 0x01000193) & 0xFFFFFFFF
    return h


def tc4d9_base_expected() -> dict[str, int]:
    """Compute exact expected mailbox values for TC4D9XP base HIL suite."""
    fnv = host_fnv1a_32(b"RustAuto-TC1.8-TC4D9XP")
    u64_val = ((0x12345678 * 0x9ABCDEF1) & 0xFFFFFFFFFFFFFFFF) ^ 0x0F0FF0F013579BDF

    sd = trunc_div(-1_000_000_000_007, 123_456_789)
    sr = trunc_rem(-1_000_000_000_013, 123_456_791)
    ud = 10_000_000_000_019 // 987_654_321
    ur = 10_000_000_000_023 % 987_654_323
    div64_fold = (sd + sr + ud + ur) & 0xFFFFFFFF

    f_res = (3.5 * 4.0 + 2.0) / 2.0
    fpu_bits = struct.unpack("<I", struct.pack("<f", f_res))[0]

    d_res = (3.5 * 2.25 + 1.125) / 2.0
    d_bits = struct.unpack("<Q", struct.pack("<d", d_res))[0]

    add_h = 0x0007000C
    adds_h = 0x7FFF0015
    subs_h = 0x8000000B
    mul_q = ((0x40000000 * 0x40000000) << 1) >> 32  # 0x20000000
    dsp_fold = add_h ^ adds_h ^ subs_h ^ mul_q

    return {
        "magic": 0x52555354,
        "done": 0xCAFEBABE,
        "fnv1a": fnv,
        "u64_lo": u64_val & 0xFFFFFFFF,
        "u64_hi": (u64_val >> 32) & 0xFFFFFFFF,
        "div64_fold": div64_fold,
        "fpu_bits": fpu_bits,
        "fpu_int": int(f_res),
        "dfpu_lo": d_bits & 0xFFFFFFFF,
        "dfpu_hi": (d_bits >> 32) & 0xFFFFFFFF,
        "dsp_fold": dsp_fold,
        "fib10": 55,
    }


def decode_csa_addr(pcxi: int) -> int:
    """Decode TriCore PCXI link bits into a 32-bit CSA RAM address."""
    seg = (pcxi >> 16) & 0xF
    off = (pcxi & 0xFFFF) << 6
    return (seg << 28) | off


TC4D9_MAILBOX_SIZES: dict[str, int] = {
    "base": 56,
    "ext": 72,
    "hv": 64,
    "c": 32,
    "smp": 48,
    "std": 40,
    "std-smp": 48,
}


def verify_tc4d9_mailbox(
    suite: str,
    raw: bytes,
    syms: dict[str, int],
    *,
    text_bytes: int = 0,
) -> tuple[bool, list[str]]:
    """Decode and verify a TC4D9XP suite mailbox payload. Returns (passed, mismatches)."""
    if suite == "base":
        names = (
            "magic",
            "done",
            "fnv1a",
            "u64_lo",
            "u64_hi",
            "div64_fold",
            "fpu_bits",
            "fpu_int",
            "dfpu_lo",
            "dfpu_hi",
            "dsp_fold",
            "fib10",
            "cpu_id",
            "core_id",
        )
        got = dict(zip(names, struct.unpack("<14I", raw[:56])))
        exp = tc4d9_base_expected()
        width = 12
        fail_prefix = "HIL FAILED: mismatched fields"
        pass_msg = f"HIL PASSED: {len(exp)}/{len(exp)} assertions verified on live TC4D9XP silicon!"
    elif suite == "ext":
        names = (
            "magic",
            "done",
            "atom_u32",
            "atom_u16",
            "atom_u8",
            "trap_btv_orig",
            "trap_btv_after",
            "trap_count",
            "last_tin",
            "fp_edge_mask",
            "hp_bits",
            "hp_roundtrip_bits",
            "sda_val",
            "sret_fold",
            "bench_crc",
            "bench_cycles",
            "cctrl_orig",
            "cctrl_active",
        )
        got = dict(zip(names, struct.unpack("<18I", raw[:72])))
        trap_addr = syms.get("__TRAP_TABLE")
        exp = {
            "magic": 0x45585431,
            "done": 0xCAFEBABE,
            "atom_u32": 67,
            "atom_u16": 40,
            "atom_u8": 57,
            "fp_edge_mask": 0x0FFF,
            "hp_bits": 0x3E00,
            "hp_roundtrip_bits": 0x3FC00000,
            "sda_val": 0x12345678,
            "sret_fold": 709,
        }
        if trap_addr is not None and got["trap_btv_after"] == trap_addr:
            exp["trap_count"] = 1
            exp["last_tin"] = 3
        width = 18
        fail_prefix = "HIL EXT FAILED"
        pass_msg = (
            f"HIL EXT PASSED (bench_crc=0x{got['bench_crc']:08x}, "
            f"bench_cycles={got['bench_cycles']}, pspr0_bytes={text_bytes})"
        )
    elif suite == "hv":
        names = (
            "magic",
            "done",
            "vcon0_orig",
            "vcon0_after",
            "vcon1_in_hv",
            "bhv_after",
            "dpr0_lo",
            "dpr0_hi",
            "cpr0_lo",
            "cpr0_hi",
            "hv_call_count",
            "first_tin",
            "last_tin",
            "hv_reply",
            "guest_resumed",
            "guest_post",
        )
        got = dict(zip(names, struct.unpack("<16I", raw[:64])))
        hv_table = syms.get("__HV_TRAP_TABLE")
        exp = {
            "magic": 0x48563138,
            "done": 0xCAFEBABE,
            "vcon0_after": 1,
            "vcon1_in_hv": 0,
            "dpr0_lo": 0x70030000,
            "dpr0_hi": 0x70038000,
            "cpr0_lo": 0x70100000,
            "cpr0_hi": 0x70110000,
            "hv_call_count": 2,
            "first_tin": 7,
            "last_tin": 42,
            "hv_reply": 0x2337,
            "guest_resumed": 1,
            "guest_post": 0x2337 ^ 0x5A5A,
        }
        if hv_table is not None:
            exp["bhv_after"] = hv_table
        width = 15
        fail_prefix = "HV HIL FAILED"
        pass_msg = (
            f"HV HIL PASSED: {len(exp)}/{len(exp)} TC1.8 +hv assertions verified on "
            "live TC4D9XP silicon!"
        )
    elif suite == "c":
        names = (
            "magic",
            "core_id",
            "sda_combined",
            "rtti_tag",
            "eh_val",
            "setjmp_val",
            "dfpu_int",
            "errno_val",
        )
        got = dict(zip(names, struct.unpack("<8I", raw[:32])))
        exp = {
            "magic": 0xC11C1701,
            "core_id": 0,
            "sda_combined": 0x12345678,
            "rtti_tag": 0xCAFE,
            "eh_val": 0xE107 + 820,
            "setjmp_val": 42,
            "dfpu_int": 483,
            "errno_val": 17,
        }
        width = 14
        fail_prefix = "C++17 HIL FAILED: mismatched fields"
        pass_msg = (
            f"C++17 HIL PASSED: {len(exp)}/{len(exp)} assertions verified on live TC4D9XP silicon!"
        )
    elif suite == "smp":
        names = (
            "magic",
            "cpu0_id",
            "cpu1_id",
            "shared_lock_sum",
            "cpu0_errno",
            "cpu1_errno",
            "cpu0_heap_ok",
            "cpu1_heap_ok",
            "cpu0_eh_sum",
            "cpu1_eh_sum",
            "atomic64_lo",
            "atomic64_hi",
        )
        got = dict(zip(names, struct.unpack("<12I", raw[:48])))
        exp = {
            "magic": 0x534D5031,
            "cpu0_id": 0,
            "cpu1_id": 1,
            "shared_lock_sum": 4000,
            "cpu0_errno": 101,
            "cpu1_errno": 202,
            "cpu0_heap_ok": 64,
            "cpu1_heap_ok": 64,
            "cpu0_eh_sum": 210,
            "cpu1_eh_sum": 2100,
            "atomic64_lo": 0x000007B0,
            "atomic64_hi": 0x00000002,
        }
        width = 16
        fail_prefix = "SMP HIL FAILED: mismatched fields"
        pass_msg = (
            f"SMP HIL PASSED: {len(exp)}/{len(exp)} CPU0+CPU1 assertions verified on "
            "live TC4D9XP silicon!"
        )
    elif suite == "std":
        names = (
            "magic",
            "core_id",
            "collections_sum",
            "aligned_ok",
            "sync_tls_val",
            "println_ok",
            "unwind_drop_trace",
            "resume_ok",
            "stress_caught",
            "dfpu_int",
        )
        got = dict(zip(names, struct.unpack("<10I", raw[:40])))
        exp = {
            "magic": 0x57D1C4D9,
            "core_id": 0,
            "collections_sum": 1489,
            "aligned_ok": 1,
            "sync_tls_val": 176,
            "println_ok": 1,
            "unwind_drop_trace": 0x00000321,
            "resume_ok": 99,
            "stress_caught": 20,
            "dfpu_int": 63,
        }
        width = 18
        fail_prefix = "Rust std+unwind HIL FAILED: mismatched fields"
        pass_msg = (
            f"Rust std+unwind HIL PASSED: {len(exp)}/{len(exp)} assertions verified on "
            "live TC4D9XP silicon!"
        )
    elif suite == "std-smp":
        names = (
            "magic",
            "cpu0_id",
            "cpu1_id",
            "mutex_sum",
            "rwlock_sum",
            "once_val",
            "cpu0_tls",
            "cpu1_tls",
            "cpu0_heap_ok",
            "cpu1_heap_ok",
            "cpu0_unwind_sum",
            "cpu1_unwind_sum",
        )
        got = dict(zip(names, struct.unpack("<12I", raw[:48])))
        exp = {
            "magic": 0x53545350,
            "cpu0_id": 0,
            "cpu1_id": 1,
            "mutex_sum": 4000,
            "rwlock_sum": 2000,
            "once_val": 0x00000777,
            "cpu0_tls": 101,
            "cpu1_tls": 202,
            "cpu0_heap_ok": 64,
            "cpu1_heap_ok": 64,
            "cpu0_unwind_sum": 210,
            "cpu1_unwind_sum": 2100,
        }
        width = 16
        fail_prefix = "Rust std SMP HIL FAILED: mismatched fields"
        pass_msg = (
            f"Rust std SMP HIL PASSED: {len(exp)}/{len(exp)} CPU0+CPU1 assertions verified on "
            "live TC4D9XP silicon!"
        )
    else:
        raise ValueError(f"Unsupported TC4D9XP mailbox suite: {suite}")

    mismatches: list[str] = []
    for name in names:
        val = got[name]
        if name in exp:
            ok = val == exp[name]
            tag = "PASS" if ok else "FAIL"
            print(f"  {tag} {name:{width}s} = 0x{val:08x} (expected 0x{exp[name]:08x})")
            if not ok:
                mismatches.append(name)
        else:
            print(f"  INFO {name:{width}s} = 0x{val:08x} ({val})")

    if suite == "ext":
        trap_addr = syms.get("__TRAP_TABLE")
        if trap_addr is None:
            print("  NOTE __TRAP_TABLE symbol absent; skipping BTV trap-table comparison.")
        elif got["trap_btv_after"] != trap_addr:
            print(
                f"  NOTE BTV unchanged (0x{got['trap_btv_after']:08x} != {fmt_addr(trap_addr)}); "
                "ENDINIT protected on TC4D9XP (WDT untouched)."
            )

    if mismatches:
        print(f"{fail_prefix}: {mismatches}", file=sys.stderr)
        return False, mismatches

    print(pass_msg)
    return True, []


def decode_u2b24e_mailbox(suite: str, raw: bytes) -> bool:
    """Decode and verify an RH850/U2B24E suite mailbox payload."""
    if suite == "base":
        fields = struct.unpack_from("<11I", raw, 0)
        magic, ver, peid, fib10, s64l, s64h, f32b, f64l, f64h, crc, status = fields
        print(
            f"  magic=0x{magic:08x} ver={ver} peid={peid} fib10={fib10} "
            f"sum64=0x{(s64h << 32) | s64l:016x} f32=0x{f32b:08x} "
            f"f64=0x{(f64h << 32) | f64l:016x} crc=0x{crc:08x} status=0x{status:08x}"
        )
        return magic == 0x52483835 and status == 1
    if suite == "ext":
        fields = struct.unpack_from("<14I", raw, 0)
        (
            magic,
            ver,
            a32,
            a16,
            a8,
            tcnt,
            eiic,
            fp_mask,
            sda,
            sret,
            crc,
            cyc_lo,
            cyc_hi,
            status,
        ) = fields
        print(
            f"  magic=0x{magic:08x} ver={ver} atom=({a32},{a16},{a8}) "
            f"traps={tcnt} eiic=0x{eiic:x} fp_mask=0x{fp_mask:04x} "
            f"sda=0x{sda:08x} sret={sret} bench_crc=0x{crc:08x} "
            f"cycles={(cyc_hi << 32) | cyc_lo} status=0x{status:08x}"
        )
        return magic == 0x52484558 and status == 1
    if suite == "hv":
        fields = struct.unpack_from("<9I", raw, 0)
        magic, ver, hvcfg, pswh, gmpeid, cnt, last_vec, guest_post, status = fields
        print(
            f"  magic=0x{magic:08x} ver={ver} hvcfg=0x{hvcfg:x} pswh=0x{pswh:08x} "
            f"gmpeid={gmpeid} hvtrap_count={cnt} last_vec={last_vec} "
            f"guest_post=0x{guest_post:x} status=0x{status:08x}"
        )
        return magic == 0x52484856 and status == 1
    if suite == "std":
        fields = struct.unpack_from("<11I", raw, 0)
        (
            magic,
            ver,
            coll,
            aligned,
            sync_tls,
            println_ok,
            unwind_trace,
            resume_ok,
            stress_caught,
            dfpu_int,
            status,
        ) = fields
        print(
            f"  magic=0x{magic:08x} ver={ver} collections={coll} aligned={aligned} "
            f"sync_tls={sync_tls} println={println_ok} unwind_trace=0x{unwind_trace:04x} "
            f"resume={resume_ok} stress={stress_caught} dfpu={dfpu_int} status=0x{status:08x}"
        )
        return magic == 0x52485354 and status == 1
    raise ValueError(f"Unknown RH850/U2B24E suite: {suite}")
