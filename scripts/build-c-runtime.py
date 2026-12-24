#!/usr/bin/env python3
"""Build standalone C11/C++17 multilib runtimes and Clang BareMetal multilib.yaml."""

from concurrent.futures import ThreadPoolExecutor
import os
import re
import shutil
import subprocess
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
LLVM_BIN = os.path.join(ROOT, "build", "llvm-rustc", "bin")
CLANG = os.path.join(LLVM_BIN, "clang")
CLANGXX = os.path.join(LLVM_BIN, "clang++")
LLVM_MC = os.path.join(LLVM_BIN, "llvm-mc")
LLVM_AR = os.path.join(LLVM_BIN, "llvm-ar")

BUILTINS_DIR = os.path.join(ROOT, "upstream", "llvm-project", "compiler-rt", "lib", "builtins")
RUNTIME_DIR = os.path.join(ROOT, "runtime", "c")
OUT_ROOT = os.path.join(ROOT, "build", "c-runtime")
CLANG_RT_ROOT = os.path.join(ROOT, "build", "llvm-rustc", "lib", "clang", "22", "lib")
RUNTIMES_ROOT = os.path.join(ROOT, "build", "llvm-rustc", "lib", "clang-runtimes")

MULTILIBS = [
    {
        "dir": "tricore/tc162",
        "triple": "tricore-unknown-none-eabi",
        "cpu": "tc37x",
        "crt0": os.path.join(RUNTIME_DIR, "crt", "tricore_crt0.s"),
        "setjmp": os.path.join(RUNTIME_DIR, "crt", "tricore_setjmp.s"),
        "unwind_asm": os.path.join(RUNTIME_DIR, "crt", "tricore_unwind.s"),
        "ld": os.path.join(RUNTIME_DIR, "ld", "tricore_default.ld"),
        "default_for_triple": True,
    },
    {
        "dir": "tricore/tc18",
        "triple": "tricore-unknown-none-eabi",
        "cpu": "tc49x",
        "crt0": os.path.join(RUNTIME_DIR, "crt", "tricore_crt0.s"),
        "setjmp": os.path.join(RUNTIME_DIR, "crt", "tricore_setjmp.s"),
        "unwind_asm": os.path.join(RUNTIME_DIR, "crt", "tricore_unwind.s"),
        "ld": os.path.join(RUNTIME_DIR, "ld", "tricore_default.ld"),
        "default_for_triple": False,
    },
    {
        "dir": "rh850/g3m",
        "triple": "rh850-unknown-none-eabi",
        "cpu": "rh850g3m",
        "crt0": os.path.join(RUNTIME_DIR, "crt", "rh850_crt0.s"),
        "setjmp": os.path.join(RUNTIME_DIR, "crt", "rh850_setjmp.s"),
        "unwind_asm": os.path.join(RUNTIME_DIR, "crt", "rh850_unwind.s"),
        "ld": os.path.join(RUNTIME_DIR, "ld", "rh850_default.ld"),
        "default_for_triple": False,
    },
    {
        "dir": "rh850/g4mh",
        "triple": "rh850-unknown-none-eabi",
        "cpu": "rh850g4mh",
        "crt0": os.path.join(RUNTIME_DIR, "crt", "rh850_crt0.s"),
        "setjmp": os.path.join(RUNTIME_DIR, "crt", "rh850_setjmp.s"),
        "unwind_asm": os.path.join(RUNTIME_DIR, "crt", "rh850_unwind.s"),
        "ld": os.path.join(RUNTIME_DIR, "ld", "rh850_default.ld"),
        "default_for_triple": True,
    },
    {
        "dir": "rh850/g4mh-fxu",
        "triple": "rh850-unknown-none-eabi",
        "cpu": "rh850g4mh-fxu",
        "crt0": os.path.join(RUNTIME_DIR, "crt", "rh850_crt0.s"),
        "setjmp": os.path.join(RUNTIME_DIR, "crt", "rh850_setjmp.s"),
        "unwind_asm": os.path.join(RUNTIME_DIR, "crt", "rh850_unwind.s"),
        "ld": os.path.join(RUNTIME_DIR, "ld", "rh850_default.ld"),
        "default_for_triple": False,
    },
]

MULTILIB_YAML = """MultilibVersion: 1.0

Variants:
- Dir: tricore/tc162
  Flags: [--target=tricore-unknown-none-eabi, -mcpu=tc162]
- Dir: tricore/tc18
  Flags: [--target=tricore-unknown-none-eabi, -mcpu=tc18]
- Dir: rh850/g3m
  Flags: [--target=rh850-unknown-none-eabi, -mcpu=rh850g3m]
- Dir: rh850/g4mh
  Flags: [--target=rh850-unknown-none-eabi, -mcpu=rh850g4mh]
- Dir: rh850/g4mh-fxu
  Flags: [--target=rh850-unknown-none-eabi, -mcpu=rh850g4mh-fxu]

Mappings:
- Match: --target=tricore.*
  Flags: [--target=tricore-unknown-none-eabi]
- Match: --target=rh850.*
  Flags: [--target=rh850-unknown-none-eabi]
- Match: -mcpu=(tc27x|tc37x|tc39x)
  Flags: [-mcpu=tc162]
- Match: -mcpu=(tc49x|tc4dx)
  Flags: [-mcpu=tc18]
- Match: -mcpu=rh850g3kh
  Flags: [-mcpu=rh850g3m]
"""

EXCLUDED_BUILTINS = {
    "apple_versioning.c",
    "os_version_check.c",
    "trampoline_setup.c",
    "divsc3.c",
    "divdc3.c",
    "mulsc3.c",
    "muldc3.c",
    "extendhfsf2.c",
    "extendhfdf2.c",
    "truncdfhf2.c",
    "truncsfhf2.c",
}


def discover_builtin_sources() -> list[str]:
    cmake_txt = open(os.path.join(BUILTINS_DIR, "CMakeLists.txt"), encoding="utf-8").read()
    m = re.search(r"set\(GENERIC_SOURCES\s+(.*?)\)", cmake_txt, re.S)
    if not m:
        raise RuntimeError(
            "Could not parse GENERIC_SOURCES from compiler-rt/lib/builtins/CMakeLists.txt"
        )
    srcs = []
    for tok in m.group(1).split():
        if not tok.endswith(".c"):
            continue
        if tok in EXCLUDED_BUILTINS:
            continue
        if "ti" in tok[:-2] or "tf" in tok[:-2] or "tc" in tok[:-2]:
            continue
        full = os.path.join(BUILTINS_DIR, tok)
        if os.path.exists(full):
            srcs.append(full)
    if not srcs:
        raise RuntimeError("No compiler-rt builtin sources discovered")
    return sorted(srcs)


def compile_one(cmd: list[str], obj_path: str) -> str:
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(
            f"FAILED ({res.returncode}): {' '.join(cmd)}\n"
            f"stdout:\n{res.stdout}\nstderr:\n{res.stderr}"
        )
    return obj_path


def archive(lib_path: str, objs: list[str]) -> None:
    if os.path.exists(lib_path):
        os.unlink(lib_path)
    subprocess.check_call([LLVM_AR, "rcsD", lib_path] + objs)


def copy_headers(dst_include: str) -> None:
    if os.path.exists(dst_include):
        shutil.rmtree(dst_include)
    shutil.copytree(os.path.join(RUNTIME_DIR, "include"), dst_include)


def build_variant(cfg: dict, builtin_srcs: list[str], workers: int) -> None:
    subdir = cfg["dir"]
    triple = cfg["triple"]
    cpu = cfg["cpu"]
    t0 = time.monotonic()

    work = os.path.join(OUT_ROOT, subdir)
    obj_rt = os.path.join(work, "obj-rt")
    obj_c = os.path.join(work, "obj-c")
    obj_m = os.path.join(work, "obj-m")
    obj_cxx = os.path.join(work, "obj-cxx")
    for d in (work, obj_rt, obj_c, obj_m, obj_cxx):
        os.makedirs(d, exist_ok=True)

    # 1. Assemble crt0.o, setjmp.o, and unwind_asm.o
    crt0_obj = os.path.join(work, "crt0.o")
    setjmp_obj = os.path.join(obj_c, "setjmp.o")
    unwind_asm_obj = os.path.join(obj_cxx, "unwind_asm.o")
    subprocess.check_call(
        [LLVM_MC, f"-triple={triple}", f"-mcpu={cpu}", "-filetype=obj", cfg["crt0"], "-o", crt0_obj]
    )
    subprocess.check_call(
        [
            LLVM_MC,
            f"-triple={triple}",
            f"-mcpu={cpu}",
            "-filetype=obj",
            cfg["setjmp"],
            "-o",
            setjmp_obj,
        ]
    )
    subprocess.check_call(
        [
            LLVM_MC,
            f"-triple={triple}",
            f"-mcpu={cpu}",
            "-filetype=obj",
            cfg["unwind_asm"],
            "-o",
            unwind_asm_obj,
        ]
    )

    common_c_flags = [
        f"--target={triple}",
        f"-mcpu={cpu}",
        "-O2",
        "-ffreestanding",
        "-fno-builtin",
        "-ffunction-sections",
        "-fdata-sections",
        "-nostdlibinc",
        "-I",
        os.path.join(RUNTIME_DIR, "include"),
        "-I",
        os.path.join(RUNTIME_DIR, "src"),
    ]

    # 2. Build compiler-rt builtins (libclang_rt.builtins.a)
    rt_jobs = []
    for src in builtin_srcs:
        obj = os.path.join(obj_rt, os.path.basename(src)[:-2] + ".o")
        cmd = (
            [CLANG]
            + common_c_flags
            + [
                "-DVISIBILITY_HIDDEN",
                "-DCOMPILER_RT_HAS_FLOAT16=0",
                "-I",
                BUILTINS_DIR,
                "-c",
                src,
                "-o",
                obj,
            ]
        )
        rt_jobs.append((cmd, obj))

    # 3. Build embedded libc.a, libm.a, libc++.a
    libc_srcs = ["crt_start.c", "string.c", "stdlib.c", "stdio.c", "ctype.c"]
    c_jobs = []
    for name in libc_srcs:
        src = os.path.join(RUNTIME_DIR, "src", name)
        obj = os.path.join(obj_c, name[:-2] + ".o")
        cmd = [CLANG] + common_c_flags + ["-Wall", "-Werror", "-c", src, "-o", obj]
        c_jobs.append((cmd, obj))

    m_src = os.path.join(RUNTIME_DIR, "src", "math.c")
    m_obj = os.path.join(obj_m, "math.o")
    m_cmd = [CLANG] + common_c_flags + ["-Wall", "-Werror", "-c", m_src, "-o", m_obj]

    prof_src = os.path.join(RUNTIME_DIR, "src", "profile_baremetal.c")
    prof_obj = os.path.join(obj_rt, "profile_baremetal.o")
    prof_cmd = [CLANG] + common_c_flags + ["-Wall", "-Werror", "-c", prof_src, "-o", prof_obj]

    cxx_src = os.path.join(RUNTIME_DIR, "src", "cxxabi.cpp")
    cxx_obj = os.path.join(obj_cxx, "cxxabi.o")
    unwind_src = os.path.join(RUNTIME_DIR, "src", "unwind.cpp")
    unwind_obj = os.path.join(obj_cxx, "unwind.o")
    unwind_core_src = os.path.join(RUNTIME_DIR, "src", "unwind_core.cpp")
    unwind_core_obj = os.path.join(obj_cxx, "unwind_core.o")
    cxx_common_flags = [
        f"--target={triple}",
        f"-mcpu={cpu}",
        "-std=c++17",
        "-O2",
        "-ffreestanding",
        "-fno-builtin",
        "-fno-exceptions",
        "-frtti",
        "-ffunction-sections",
        "-fdata-sections",
        "-nostdlibinc",
        "-I",
        os.path.join(RUNTIME_DIR, "include", "c++", "v1"),
        "-I",
        os.path.join(RUNTIME_DIR, "include"),
        "-I",
        os.path.join(RUNTIME_DIR, "src"),
        "-Wall",
        "-Werror",
    ]
    cxx_cmd = [CLANGXX] + cxx_common_flags + ["-c", cxx_src, "-o", cxx_obj]
    unwind_cmd = [CLANGXX] + cxx_common_flags + ["-c", unwind_src, "-o", unwind_obj]
    unwind_core_cmd = [CLANGXX] + cxx_common_flags + ["-c", unwind_core_src, "-o", unwind_core_obj]

    with ThreadPoolExecutor(max_workers=workers) as pool:
        rt_futs = [pool.submit(compile_one, cmd, obj) for cmd, obj in rt_jobs]
        c_futs = [pool.submit(compile_one, cmd, obj) for cmd, obj in c_jobs]
        m_fut = pool.submit(compile_one, m_cmd, m_obj)
        prof_fut = pool.submit(compile_one, prof_cmd, prof_obj)
        cxx_fut = pool.submit(compile_one, cxx_cmd, cxx_obj)
        unwind_fut = pool.submit(compile_one, unwind_cmd, unwind_obj)
        unwind_core_fut = pool.submit(compile_one, unwind_core_cmd, unwind_core_obj)

        rt_objs = [f.result() for f in rt_futs]
        c_objs = [f.result() for f in c_futs]
        m_objs = [m_fut.result()]
        prof_objs = [prof_fut.result()]
        cxx_res = cxx_fut.result()
        unwind_res = unwind_fut.result()
        unwind_core_res = unwind_core_fut.result()
        unwind_objs = [unwind_core_res, unwind_asm_obj]
        cxx_objs = [cxx_res, unwind_res, unwind_core_res, unwind_asm_obj]

    rt_lib = os.path.join(work, "libclang_rt.builtins.a")
    prof_lib = os.path.join(work, "libclang_rt.profile.a")
    libc_lib = os.path.join(work, "libc.a")
    libm_lib = os.path.join(work, "libm.a")
    libunwind_lib = os.path.join(work, "libunwind.a")
    libcxx_lib = os.path.join(work, "libc++.a")

    archive(rt_lib, rt_objs)
    archive(prof_lib, prof_objs)
    archive(libc_lib, c_objs + [setjmp_obj, crt0_obj])
    archive(libm_lib, m_objs)
    archive(libunwind_lib, unwind_objs)
    archive(libcxx_lib, cxx_objs)

    # 4. Install into multilib sysroot directory
    sysroot_dir = os.path.join(RUNTIMES_ROOT, subdir)
    sysroot_lib = os.path.join(sysroot_dir, "lib")
    sysroot_inc = os.path.join(sysroot_dir, "include")
    os.makedirs(sysroot_lib, exist_ok=True)
    for src_f, dst_name in [
        (rt_lib, "libclang_rt.builtins.a"),
        (prof_lib, "libclang_rt.profile.a"),
        (crt0_obj, "crt0.o"),
        (libc_lib, "libc.a"),
        (libm_lib, "libm.a"),
        (libunwind_lib, "libunwind.a"),
        (libcxx_lib, "libc++.a"),
        (cfg["ld"], "default.ld"),
    ]:
        shutil.copy2(src_f, os.path.join(sysroot_lib, dst_name))
    copy_headers(sysroot_inc)

    dt = time.monotonic() - t0
    print(
        f"[c-runtime] {subdir} ({triple}, -mcpu={cpu}): {len(rt_objs)} compiler-rt builtins + "
        f"crt0 + libc ({len(c_objs)}) + libm + libc++ built in {dt:.1f}s"
    )


def main() -> None:
    # Remove stale pre-multilib flat triple directories and fallback builtins that shadow multilibs
    for stale in ("tricore-unknown-none-eabi", "rh850-unknown-none-eabi"):
        for base in (RUNTIMES_ROOT, CLANG_RT_ROOT):
            stale_path = os.path.join(base, stale)
            if os.path.isdir(stale_path):
                shutil.rmtree(stale_path)

    os.makedirs(RUNTIMES_ROOT, exist_ok=True)
    builtin_srcs = discover_builtin_sources()
    workers = min(16, os.cpu_count() or 4)
    for cfg in MULTILIBS:
        build_variant(cfg, builtin_srcs, workers)

    yaml_path = os.path.join(RUNTIMES_ROOT, "multilib.yaml")
    with open(yaml_path, "w", encoding="utf-8") as f:
        f.write(MULTILIB_YAML)

    # Ensure build/llvm-rustc/bin/ld.lld exists for in-tree driver invocations
    ld_lld = os.path.join(LLVM_BIN, "ld.lld")
    if not os.path.lexists(ld_lld) and os.path.exists(os.path.join(LLVM_BIN, "lld")):
        os.symlink("lld", ld_lld)

    print(
        f"[c-runtime] Installed {len(MULTILIBS)} multilib variants + multilib.yaml "
        f"into {RUNTIMES_ROOT}"
    )


if __name__ == "__main__":
    main()
