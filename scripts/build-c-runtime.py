#!/usr/bin/env python3
"""Build standalone C11/C++17 multilib runtimes and Clang BareMetal multilib.yaml."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
import re
import shutil
import subprocess
import threading
import time

SCRIPT_PATH = os.path.abspath(__file__)
ROOT = os.path.abspath(os.path.join(os.path.dirname(SCRIPT_PATH), ".."))
LLVM_BIN = os.path.join(ROOT, "build", "llvm-rustc", "bin")
CLANG = os.path.join(LLVM_BIN, "clang")
CLANGXX = os.path.join(LLVM_BIN, "clang++")
LLVM_MC = os.path.join(LLVM_BIN, "llvm-mc")
LLVM_AR = os.path.join(LLVM_BIN, "llvm-ar")

BUILTINS_DIR = os.path.join(ROOT, "upstream", "llvm-project", "compiler-rt", "lib", "builtins")
RUNTIME_DIR = os.path.join(ROOT, "runtime", "c")
BSP_COMMON_DIR = os.path.join(ROOT, "bsp", "common")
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
    {
        "dir": "rh850/g3m-ccrh",
        "triple": "rh850-unknown-none-ccrh",
        "cpu": "rh850g3m",
        "abi": "ccrh",
        "crt0": os.path.join(RUNTIME_DIR, "crt", "rh850_crt0.s"),
        "setjmp": os.path.join(RUNTIME_DIR, "crt", "rh850_setjmp.s"),
        "unwind_asm": os.path.join(RUNTIME_DIR, "crt", "rh850_unwind.s"),
        "ld": os.path.join(RUNTIME_DIR, "ld", "rh850_default.ld"),
        "default_for_triple": False,
    },
    {
        "dir": "rh850/g4mh-ccrh",
        "triple": "rh850-unknown-none-ccrh",
        "cpu": "rh850g4mh",
        "abi": "ccrh",
        "crt0": os.path.join(RUNTIME_DIR, "crt", "rh850_crt0.s"),
        "setjmp": os.path.join(RUNTIME_DIR, "crt", "rh850_setjmp.s"),
        "unwind_asm": os.path.join(RUNTIME_DIR, "crt", "rh850_unwind.s"),
        "ld": os.path.join(RUNTIME_DIR, "ld", "rh850_default.ld"),
        "default_for_triple": True,
    },
    {
        "dir": "rh850/g4mh-fxu-ccrh",
        "triple": "rh850-unknown-none-ccrh",
        "cpu": "rh850g4mh-fxu",
        "abi": "ccrh",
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
  Flags: [--target=rh850-unknown-none-eabi, -mcpu=rh850g3m, -mabi=eabi]
- Dir: rh850/g4mh
  Flags: [--target=rh850-unknown-none-eabi, -mcpu=rh850g4mh, -mabi=eabi]
- Dir: rh850/g4mh-fxu
  Flags: [--target=rh850-unknown-none-eabi, -mcpu=rh850g4mh-fxu, -mabi=eabi]
- Dir: rh850/g3m-ccrh
  Flags: [--target=rh850-unknown-none-ccrh, -mcpu=rh850g3m, -mabi=ccrh]
- Dir: rh850/g4mh-ccrh
  Flags: [--target=rh850-unknown-none-ccrh, -mcpu=rh850g4mh, -mabi=ccrh]
- Dir: rh850/g4mh-fxu-ccrh
  Flags: [--target=rh850-unknown-none-ccrh, -mcpu=rh850g4mh-fxu, -mabi=ccrh]

Mappings:
- Match: --target=tricore.*
  Flags: [--target=tricore-unknown-none-eabi]
- Match: --target=rh850.*
  Flags: [--target=rh850-unknown-none-eabi]
- Match: --target=rh850.*-ccrh
  Flags: [--target=rh850-unknown-none-ccrh]
- Match: -mabi=ccrh
  Flags: [--target=rh850-unknown-none-ccrh]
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


def mtime_ns(path: str) -> int:
    return os.stat(path).st_mtime_ns


def max_tree_mtime_ns(root_dir: str, *, exclude_subdir: str | None = None, suffix: str | None = None) -> int:
    latest = 0
    if not os.path.isdir(root_dir):
        return latest
    for dirpath, dirnames, filenames in os.walk(root_dir):
        if exclude_subdir is not None and dirpath == root_dir and exclude_subdir in dirnames:
            dirnames.remove(exclude_subdir)
        for name in filenames:
            if suffix is not None and not name.endswith(suffix):
                continue
            mt = os.stat(os.path.join(dirpath, name)).st_mtime_ns
            if mt > latest:
                latest = mt
    return latest


def is_fresh(
    target: str,
    max_dep_mtime_ns: int,
    force: bool = False,
    *,
    recorded_digest: str | None = None,
    current_digest: str | None = None,
) -> bool:
    if force:
        return False
    try:
        st = os.stat(target)
    except OSError:
        return False
    if st.st_size <= 0:
        return False
    if st.st_mtime_ns >= max_dep_mtime_ns:
        return True
    return (
        recorded_digest is not None
        and current_digest is not None
        and recorded_digest == current_digest
    )


def _sha256_file_uncached(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while True:
            chunk = f.read(1 << 20)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def _sha256_file(path: str, cache: dict[str, str]) -> str:
    real = os.path.realpath(path)
    digest = cache.get(real)
    if digest is not None:
        return digest
    digest = _sha256_file_uncached(real)
    cache[real] = digest
    return digest


def _prefetch_sha256(paths: list[str], cache: dict[str, str], workers: int) -> None:
    unique_real: list[str] = []
    seen: set[str] = set()
    for path in paths:
        real = os.path.realpath(path)
        if real not in cache and real not in seen and os.path.isfile(real):
            seen.add(real)
            unique_real.append(real)
    if not unique_real:
        return
    if workers <= 1 or len(unique_real) == 1:
        for real in unique_real:
            cache[real] = _sha256_file_uncached(real)
        return
    with ThreadPoolExecutor(max_workers=min(workers, len(unique_real))) as pool:
        futs = [(real, pool.submit(_sha256_file_uncached, real)) for real in unique_real]
        for real, fut in futs:
            cache[real] = fut.result()


def _collect_tree_files(
    root_dir: str,
    *,
    exclude_subdir: str | None = None,
    suffix: str | None = None,
) -> list[str]:
    if not os.path.isdir(root_dir):
        return []
    paths: list[str] = []
    for dirpath, dirnames, filenames in os.walk(root_dir):
        dirnames.sort()
        if exclude_subdir is not None and dirpath == root_dir and exclude_subdir in dirnames:
            dirnames.remove(exclude_subdir)
        for name in sorted(filenames):
            if suffix is not None and not name.endswith(suffix):
                continue
            paths.append(os.path.join(dirpath, name))
    return paths


def _tree_digest(
    root_dir: str,
    cache: dict[str, str],
    *,
    exclude_subdir: str | None = None,
    suffix: str | None = None,
) -> str:
    h = hashlib.sha256()
    paths = _collect_tree_files(root_dir, exclude_subdir=exclude_subdir, suffix=suffix)
    for full in paths:
        rel = os.path.relpath(full, root_dir)
        h.update(rel.encode("utf-8"))
        h.update(b"\0")
        h.update(_sha256_file(full, cache).encode("ascii"))
        h.update(b"\n")
    return h.hexdigest()


def _combine_digest(parts: list[str]) -> str:
    h = hashlib.sha256()
    for part in parts:
        h.update(part.encode("utf-8"))
        h.update(b"\0")
    return h.hexdigest()


def load_digest_manifest(path: str) -> dict[str, str]:
    try:
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
        if isinstance(data, dict):
            return {str(k): str(v) for k, v in data.items()}
    except (OSError, ValueError):
        pass
    return {}


def save_digest_manifest(path: str, digests: dict[str, str]) -> None:
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp_path = atomic_temp_path(path)
    try:
        with open(tmp_path, "w", encoding="utf-8") as f:
            json.dump(digests, f, indent=2, sort_keys=True)
            f.write("\n")
        os.replace(tmp_path, path)
    except BaseException:
        if os.path.lexists(tmp_path):
            try:
                os.unlink(tmp_path)
            except OSError:
                pass
        raise


def atomic_temp_path(target: str) -> str:
    parent = os.path.dirname(target)
    base, ext = os.path.splitext(os.path.basename(target))
    return os.path.join(parent, f".{base}.tmp.{os.getpid()}.{threading.get_ident()}{ext}")


def discover_builtin_sources() -> list[str]:
    with open(os.path.join(BUILTINS_DIR, "CMakeLists.txt"), encoding="utf-8") as fh:
        cmake_txt = fh.read()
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


def run_atomic_tool(cmd_prefix: list[str], out_path: str) -> str:
    """Run a compiler/assembler command writing to a temp path, then atomically replace out_path."""
    tmp_path = atomic_temp_path(out_path)
    cmd = cmd_prefix + ["-o", tmp_path]
    try:
        res = subprocess.run(cmd, capture_output=True, text=True)
        if res.returncode != 0:
            raise RuntimeError(
                f"FAILED ({res.returncode}): {' '.join(cmd)}\n"
                f"stdout:\n{res.stdout}\nstderr:\n{res.stderr}"
            )
        if not os.path.exists(tmp_path) or os.path.getsize(tmp_path) == 0:
            raise RuntimeError(f"Tool produced missing or empty output: {' '.join(cmd)}")
        os.replace(tmp_path, out_path)
        return out_path
    except BaseException:
        if os.path.lexists(tmp_path):
            try:
                os.unlink(tmp_path)
            except OSError:
                pass
        raise


def archive_atomic(lib_path: str, objs: list[str]) -> str:
    """Create a static archive atomically via a temp file + os.replace."""
    tmp_path = atomic_temp_path(lib_path)
    cmd = [LLVM_AR, "rcsD", tmp_path] + objs
    try:
        res = subprocess.run(cmd, capture_output=True, text=True)
        if res.returncode != 0:
            raise RuntimeError(
                f"FAILED ({res.returncode}): {' '.join(cmd)}\n"
                f"stdout:\n{res.stdout}\nstderr:\n{res.stderr}"
            )
        if not os.path.exists(tmp_path) or os.path.getsize(tmp_path) == 0:
            raise RuntimeError(f"llvm-ar produced missing or empty archive: {' '.join(cmd)}")
        os.replace(tmp_path, lib_path)
        return lib_path
    except BaseException:
        if os.path.lexists(tmp_path):
            try:
                os.unlink(tmp_path)
            except OSError:
                pass
        raise


def copy_file_if_newer(src: str, dst: str, force: bool = False) -> bool:
    src_st = os.stat(src)
    if not force:
        try:
            dst_st = os.stat(dst)
            if dst_st.st_mtime_ns >= src_st.st_mtime_ns and dst_st.st_size == src_st.st_size:
                return False
        except OSError:
            pass
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    tmp_path = atomic_temp_path(dst)
    try:
        shutil.copy2(src, tmp_path)
        os.replace(tmp_path, dst)
        return True
    except BaseException:
        if os.path.lexists(tmp_path):
            try:
                os.unlink(tmp_path)
            except OSError:
                pass
        raise


def sync_headers(dst_include: str, force: bool = False) -> int:
    src_include = os.path.join(RUNTIME_DIR, "include")
    src_files: dict[str, str] = {}
    src_dirs: set[str] = {""}
    for dirpath, _dirnames, filenames in os.walk(src_include):
        rel_dir = os.path.relpath(dirpath, src_include)
        if rel_dir == ".":
            rel_dir = ""
        src_dirs.add(rel_dir)
        for name in filenames:
            rel_file = os.path.join(rel_dir, name) if rel_dir else name
            src_files[rel_file] = os.path.join(dirpath, name)

    if os.path.isdir(dst_include):
        for dirpath, _dirnames, filenames in os.walk(dst_include, topdown=False):
            rel_dir = os.path.relpath(dirpath, dst_include)
            if rel_dir == ".":
                rel_dir = ""
            for name in filenames:
                rel_file = os.path.join(rel_dir, name) if rel_dir else name
                if rel_file not in src_files:
                    os.unlink(os.path.join(dirpath, name))
            if rel_dir and rel_dir not in src_dirs:
                try:
                    os.rmdir(dirpath)
                except OSError:
                    pass
    else:
        os.makedirs(dst_include, exist_ok=True)

    copied = 0
    for rel_file, src_path in src_files.items():
        dst_path = os.path.join(dst_include, rel_file)
        if copy_file_if_newer(src_path, dst_path, force=force):
            copied += 1
    return copied


def write_text_if_changed(path: str, content: str, force: bool = False) -> bool:
    if not force and os.path.exists(path):
        try:
            with open(path, "r", encoding="utf-8") as f:
                if f.read() == content:
                    return False
        except OSError:
            pass
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp_path = atomic_temp_path(path)
    try:
        with open(tmp_path, "w", encoding="utf-8") as f:
            f.write(content)
        os.replace(tmp_path, path)
        return True
    except BaseException:
        if os.path.lexists(tmp_path):
            try:
                os.unlink(tmp_path)
            except OSError:
                pass
        raise


def prepare_variant(
    cfg: dict,
    builtin_srcs: list[str],
    dep_mtimes: dict[str, int],
) -> dict:
    subdir = cfg["dir"]
    triple = cfg["triple"]
    cpu = cfg["cpu"]

    work = os.path.join(OUT_ROOT, subdir)
    obj_rt = os.path.join(work, "obj-rt")
    obj_c = os.path.join(work, "obj-c")
    obj_m = os.path.join(work, "obj-m")
    obj_cxx = os.path.join(work, "obj-cxx")
    for d in (work, obj_rt, obj_c, obj_m, obj_cxx):
        os.makedirs(d, exist_ok=True)

    script_mt = dep_mtimes["script"]
    mc_base_mt = max(script_mt, dep_mtimes["llvm_mc"])
    crt0_base_mt = max(mc_base_mt, dep_mtimes["bsp_common"])
    clang_c_base_mt = max(script_mt, dep_mtimes["clang"], dep_mtimes["c_headers"], dep_mtimes["src_headers"])
    clang_rt_base_mt = max(script_mt, dep_mtimes["clang"], dep_mtimes["c_headers"], dep_mtimes["builtin_headers"])
    clangxx_base_mt = max(script_mt, dep_mtimes["clangxx"], dep_mtimes["all_headers"], dep_mtimes["src_headers"])

    def make_compile_job(cmd: list[str], obj: str, dep_mt: int, base_dg_key: str, src: str) -> tuple:
        return (cmd, obj, dep_mt, base_dg_key, src)

    # 1. Assembly jobs (crt0.o, setjmp.o, unwind_asm.o)
    is_ccrh = cfg.get("abi") == "ccrh"
    mc_abi_flags = ["-defsym=RH850_CCRH=1"] if is_ccrh else []
    c_abi_flags = ["-mabi=ccrh"] if is_ccrh else []

    crt0_obj = os.path.join(work, "crt0.o")
    setjmp_obj = os.path.join(obj_c, "setjmp.o")
    unwind_asm_obj = os.path.join(obj_cxx, "unwind_asm.o")
    compile_jobs = [
        make_compile_job(
            [
                LLVM_MC,
                f"-triple={triple}",
                f"-mcpu={cpu}",
                *mc_abi_flags,
                "-I",
                ROOT,
                "-I",
                BSP_COMMON_DIR,
                "-filetype=obj",
                cfg["crt0"],
            ],
            crt0_obj,
            max(crt0_base_mt, mtime_ns(cfg["crt0"])),
            "crt0",
            cfg["crt0"],
        ),
        make_compile_job(
            [LLVM_MC, f"-triple={triple}", f"-mcpu={cpu}", *mc_abi_flags, "-filetype=obj", cfg["setjmp"]],
            setjmp_obj,
            max(mc_base_mt, mtime_ns(cfg["setjmp"])),
            "mc",
            cfg["setjmp"],
        ),
        make_compile_job(
            [LLVM_MC, f"-triple={triple}", f"-mcpu={cpu}", *mc_abi_flags, "-filetype=obj", cfg["unwind_asm"]],
            unwind_asm_obj,
            max(mc_base_mt, mtime_ns(cfg["unwind_asm"])),
            "mc",
            cfg["unwind_asm"],
        ),
    ]

    common_c_flags = [
        f"--target={triple}",
        f"-mcpu={cpu}",
        *c_abi_flags,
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

    # 2. compiler-rt builtins (libclang_rt.builtins.a)
    rt_objs = []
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
            ]
        )
        compile_jobs.append(
            make_compile_job(cmd, obj, max(clang_rt_base_mt, mtime_ns(src)), "clang_rt", src)
        )
        rt_objs.append(obj)

    # 3. Embedded libc.a, libm.a, libclang_rt.profile.a, libunwind.a, libc++.a
    libc_srcs = [
        "crt_start.c",
        "stack_protector.c",
        "atomic64.c",
        "string.c",
        "twoway.c",
        "decimal_float.c",
        "stdlib.c",
        "stdio.c",
        "ctype.c",
        "time.c",
        "fenv.c",
        "wchar.c",
    ]
    no_ssp_srcs = {"crt_start.c", "stack_protector.c"}
    c_objs = []
    for name in libc_srcs:
        src = os.path.join(RUNTIME_DIR, "src", name)
        obj = os.path.join(obj_c, name[:-2] + ".o")
        extra_flags = ["-fno-stack-protector"] if name in no_ssp_srcs else []
        cmd = [CLANG] + common_c_flags + extra_flags + ["-Wall", "-Werror", "-c", src]
        compile_jobs.append(
            make_compile_job(cmd, obj, max(clang_c_base_mt, mtime_ns(src)), "clang_c", src)
        )
        c_objs.append(obj)

    m_src = os.path.join(RUNTIME_DIR, "src", "math.c")
    m_obj = os.path.join(obj_m, "math.o")
    compile_jobs.append(
        make_compile_job(
            [CLANG] + common_c_flags + ["-Wall", "-Werror", "-c", m_src],
            m_obj,
            max(clang_c_base_mt, mtime_ns(m_src)),
            "clang_c",
            m_src,
        )
    )

    prof_src = os.path.join(RUNTIME_DIR, "src", "profile_baremetal.c")
    prof_obj = os.path.join(obj_rt, "profile_baremetal.o")
    compile_jobs.append(
        make_compile_job(
            [CLANG] + common_c_flags + ["-Wall", "-Werror", "-c", prof_src],
            prof_obj,
            max(clang_c_base_mt, mtime_ns(prof_src)),
            "clang_c",
            prof_src,
        )
    )

    cxx_src = os.path.join(RUNTIME_DIR, "src", "cxxabi.cpp")
    cxx_obj = os.path.join(obj_cxx, "cxxabi.o")
    mutex_src = os.path.join(RUNTIME_DIR, "src", "mutex.cpp")
    mutex_obj = os.path.join(obj_cxx, "mutex.o")
    unwind_src = os.path.join(RUNTIME_DIR, "src", "unwind.cpp")
    unwind_obj = os.path.join(obj_cxx, "unwind.o")
    unwind_core_src = os.path.join(RUNTIME_DIR, "src", "unwind_core.cpp")
    unwind_core_obj = os.path.join(obj_cxx, "unwind_core.o")
    cxx_common_flags = [
        f"--target={triple}",
        f"-mcpu={cpu}",
        *c_abi_flags,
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
    for src, obj in (
        (cxx_src, cxx_obj),
        (mutex_src, mutex_obj),
        (unwind_src, unwind_obj),
        (unwind_core_src, unwind_core_obj),
    ):
        compile_jobs.append(
            make_compile_job(
                [CLANGXX] + cxx_common_flags + ["-c", src],
                obj,
                max(clangxx_base_mt, mtime_ns(src)),
                "clangxx",
                src,
            )
        )

    rt_lib = os.path.join(work, "libclang_rt.builtins.a")
    prof_lib = os.path.join(work, "libclang_rt.profile.a")
    libc_lib = os.path.join(work, "libc.a")
    libm_lib = os.path.join(work, "libm.a")
    libunwind_lib = os.path.join(work, "libunwind.a")
    libcxx_lib = os.path.join(work, "libc++.a")

    ar_base_mt = max(script_mt, dep_mtimes["llvm_ar"])
    archives = [
        (rt_lib, rt_objs, max(ar_base_mt, dep_mtimes["builtins_cmake"]), "ar_rt"),
        (prof_lib, [prof_obj], ar_base_mt, "ar"),
        (libc_lib, c_objs + [setjmp_obj, crt0_obj], ar_base_mt, "ar"),
        (libm_lib, [m_obj], ar_base_mt, "ar"),
        (libunwind_lib, [unwind_core_obj, unwind_asm_obj], ar_base_mt, "ar"),
        (libcxx_lib, [cxx_obj, mutex_obj, unwind_obj, unwind_core_obj, unwind_asm_obj], ar_base_mt, "ar"),
    ]

    install_files = [
        (rt_lib, "libclang_rt.builtins.a"),
        (prof_lib, "libclang_rt.profile.a"),
        (crt0_obj, "crt0.o"),
        (libc_lib, "libc.a"),
        (libm_lib, "libm.a"),
        (libunwind_lib, "libunwind.a"),
        (libcxx_lib, "libc++.a"),
        (cfg["ld"], "default.ld"),
    ]

    return {
        "cfg": cfg,
        "compile_jobs": compile_jobs,
        "archives": archives,
        "install_files": install_files,
        "rt_count": len(rt_objs),
        "c_count": len(c_objs),
    }


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Build standalone C11/C++17 multilib runtimes and Clang BareMetal multilib.yaml."
    )
    parser.add_argument(
        "--force",
        action="store_true",
        help="Force full rebuild of all objects, archives, headers, and multilib.yaml.",
    )
    parser.add_argument(
        "--workers",
        type=int,
        default=min(16, os.cpu_count() or 4),
        help="Maximum parallel worker threads (default: min(16, cpu_count)).",
    )
    return parser.parse_args()


def _all_outputs_mtime_fresh(
    variants: list[dict],
    recorded_digests: dict[str, str],
    force: bool,
) -> bool:
    if force:
        return False
    for v in variants:
        for _cmd_prefix, obj_path, max_dep_mt, _base_key, _src in v["compile_jobs"]:
            rel_key = os.path.relpath(obj_path, OUT_ROOT)
            if rel_key not in recorded_digests:
                return False
            if not is_fresh(obj_path, max_dep_mt, force=False):
                return False
    for v in variants:
        for lib_path, objs, base_mt, _ar_key in v["archives"]:
            rel_key = os.path.relpath(lib_path, OUT_ROOT)
            if rel_key not in recorded_digests:
                return False
            max_obj_mt = max([base_mt] + [mtime_ns(o) for o in objs])
            if not is_fresh(lib_path, max_obj_mt, force=False):
                return False
    return True


def main() -> None:
    args = parse_args()
    force = args.force
    workers = max(1, args.workers)
    t0 = time.monotonic()

    # Remove stale pre-multilib flat triple directories and fallback builtins that shadow multilibs
    for stale in ("tricore-unknown-none-eabi", "rh850-unknown-none-eabi", "rh850-unknown-none-ccrh"):
        for base in (RUNTIMES_ROOT, CLANG_RT_ROOT):
            stale_path = os.path.join(base, stale)
            if os.path.isdir(stale_path):
                shutil.rmtree(stale_path)

    os.makedirs(RUNTIMES_ROOT, exist_ok=True)
    builtin_srcs = discover_builtin_sources()

    include_dir = os.path.join(RUNTIME_DIR, "include")
    src_dir = os.path.join(RUNTIME_DIR, "src")
    builtins_cmake = os.path.join(BUILTINS_DIR, "CMakeLists.txt")
    dep_mtimes = {
        "script": mtime_ns(SCRIPT_PATH),
        "clang": mtime_ns(CLANG),
        "clangxx": mtime_ns(CLANGXX),
        "llvm_mc": mtime_ns(LLVM_MC),
        "llvm_ar": mtime_ns(LLVM_AR),
        "bsp_common": max_tree_mtime_ns(BSP_COMMON_DIR),
        "c_headers": max_tree_mtime_ns(include_dir, exclude_subdir="c++"),
        "all_headers": max_tree_mtime_ns(include_dir),
        "src_headers": max_tree_mtime_ns(src_dir, suffix=".h"),
        "builtin_headers": max_tree_mtime_ns(BUILTINS_DIR, suffix=".h"),
        "builtins_cmake": mtime_ns(builtins_cmake),
    }

    digest_manifest_path = os.path.join(OUT_ROOT, ".digests.json")
    recorded_digests = load_digest_manifest(digest_manifest_path)

    variants = [prepare_variant(cfg, builtin_srcs, dep_mtimes) for cfg in MULTILIBS]

    rebuilt_objs = {v["cfg"]["dir"]: 0 for v in variants}
    rebuilt_ars = {v["cfg"]["dir"]: 0 for v in variants}

    if not _all_outputs_mtime_fresh(variants, recorded_digests, force):
        file_hashes: dict[str, str] = {}
        paths_to_hash: list[str] = [
            SCRIPT_PATH,
            CLANG,
            CLANGXX,
            LLVM_MC,
            LLVM_AR,
            builtins_cmake,
        ]
        paths_to_hash.extend(_collect_tree_files(BSP_COMMON_DIR))
        paths_to_hash.extend(_collect_tree_files(include_dir))
        paths_to_hash.extend(_collect_tree_files(src_dir, suffix=".h"))
        paths_to_hash.extend(_collect_tree_files(BUILTINS_DIR, suffix=".h"))
        for v in variants:
            for _cmd_prefix, _obj_path, _max_dep_mt, _base_key, src in v["compile_jobs"]:
                paths_to_hash.append(src)
        _prefetch_sha256(paths_to_hash, file_hashes, workers)

        dep_digests = {
            "script": _sha256_file(SCRIPT_PATH, file_hashes),
            "clang": _sha256_file(CLANG, file_hashes),
            "clangxx": _sha256_file(CLANGXX, file_hashes),
            "llvm_mc": _sha256_file(LLVM_MC, file_hashes),
            "llvm_ar": _sha256_file(LLVM_AR, file_hashes),
            "bsp_common": _tree_digest(BSP_COMMON_DIR, file_hashes),
            "c_headers": _tree_digest(include_dir, file_hashes, exclude_subdir="c++"),
            "all_headers": _tree_digest(include_dir, file_hashes),
            "src_headers": _tree_digest(src_dir, file_hashes, suffix=".h"),
            "builtin_headers": _tree_digest(BUILTINS_DIR, file_hashes, suffix=".h"),
            "builtins_cmake": _sha256_file(builtins_cmake, file_hashes),
        }

        script_dg = dep_digests["script"]
        mc_base_dg = _combine_digest([script_dg, dep_digests["llvm_mc"]])
        ar_base_dg = _combine_digest([script_dg, dep_digests["llvm_ar"]])
        base_digests = {
            "mc": mc_base_dg,
            "crt0": _combine_digest([mc_base_dg, dep_digests["bsp_common"]]),
            "clang_c": _combine_digest(
                [script_dg, dep_digests["clang"], dep_digests["c_headers"], dep_digests["src_headers"]]
            ),
            "clang_rt": _combine_digest(
                [script_dg, dep_digests["clang"], dep_digests["c_headers"], dep_digests["builtin_headers"]]
            ),
            "clangxx": _combine_digest(
                [script_dg, dep_digests["clangxx"], dep_digests["all_headers"], dep_digests["src_headers"]]
            ),
            "ar": ar_base_dg,
            "ar_rt": _combine_digest([ar_base_dg, dep_digests["builtins_cmake"]]),
        }

        updated_digests = dict(recorded_digests)

        # Single flattened ThreadPoolExecutor across all 5 MULTILIBS variants
        with ThreadPoolExecutor(max_workers=workers) as pool:
            # Phase 1: Assemble & compile all stale objects across all variants concurrently
            compile_futs = []
            for v in variants:
                subdir = v["cfg"]["dir"]
                for cmd_prefix, obj_path, max_dep_mt, base_key, src in v["compile_jobs"]:
                    job_dg = _combine_digest(
                        [base_digests[base_key], _sha256_file(src, file_hashes), *cmd_prefix]
                    )
                    rel_key = os.path.relpath(obj_path, OUT_ROOT)
                    if not is_fresh(
                        obj_path,
                        max_dep_mt,
                        force=force,
                        recorded_digest=recorded_digests.get(rel_key),
                        current_digest=job_dg,
                    ):
                        compile_futs.append(
                            (subdir, rel_key, job_dg, pool.submit(run_atomic_tool, cmd_prefix, obj_path))
                        )
                    else:
                        updated_digests[rel_key] = job_dg
            for subdir, rel_key, job_dg, fut in compile_futs:
                fut.result()
                updated_digests[rel_key] = job_dg
                rebuilt_objs[subdir] += 1

            # Phase 2: Archive all stale libraries across all variants concurrently
            archive_futs = []
            for v in variants:
                subdir = v["cfg"]["dir"]
                for lib_path, objs, base_mt, ar_key in v["archives"]:
                    max_obj_mt = max([base_mt] + [mtime_ns(o) for o in objs])
                    ar_dg = _combine_digest(
                        [base_digests[ar_key]]
                        + [updated_digests.get(os.path.relpath(o, OUT_ROOT), "") for o in objs]
                    )
                    rel_key = os.path.relpath(lib_path, OUT_ROOT)
                    if not is_fresh(
                        lib_path,
                        max_obj_mt,
                        force=force,
                        recorded_digest=recorded_digests.get(rel_key),
                        current_digest=ar_dg,
                    ):
                        archive_futs.append(
                            (subdir, rel_key, ar_dg, pool.submit(archive_atomic, lib_path, objs))
                        )
                    else:
                        updated_digests[rel_key] = ar_dg
            for subdir, rel_key, ar_dg, fut in archive_futs:
                fut.result()
                updated_digests[rel_key] = ar_dg
                rebuilt_ars[subdir] += 1

        save_digest_manifest(digest_manifest_path, updated_digests)

    # Phase 3: Incrementally install updated libraries & headers into multilib sysroot directories
    total_copied = 0
    for v in variants:
        cfg = v["cfg"]
        subdir = cfg["dir"]
        sysroot_dir = os.path.join(RUNTIMES_ROOT, subdir)
        sysroot_lib = os.path.join(sysroot_dir, "lib")
        sysroot_inc = os.path.join(sysroot_dir, "include")
        os.makedirs(sysroot_lib, exist_ok=True)
        copied_libs = 0
        for src_f, dst_name in v["install_files"]:
            if copy_file_if_newer(src_f, os.path.join(sysroot_lib, dst_name), force=force):
                copied_libs += 1
        copied_hdrs = sync_headers(sysroot_inc, force=force)
        total_copied += copied_libs + copied_hdrs
        print(
            f"[c-runtime] {subdir} ({cfg['triple']}, -mcpu={cfg['cpu']}): "
            f"{rebuilt_objs[subdir]} compiled, {rebuilt_ars[subdir]} archived, "
            f"{copied_libs} libs + {copied_hdrs} headers synced"
        )

    yaml_path = os.path.join(RUNTIMES_ROOT, "multilib.yaml")
    yaml_updated = write_text_if_changed(yaml_path, MULTILIB_YAML, force=force)

    # Ensure build/llvm-rustc/bin/ld.lld exists for in-tree driver invocations
    ld_lld = os.path.join(LLVM_BIN, "ld.lld")
    if not os.path.lexists(ld_lld) and os.path.exists(os.path.join(LLVM_BIN, "lld")):
        os.symlink("lld", ld_lld)

    dt = time.monotonic() - t0
    print(
        f"[c-runtime] Synced {len(MULTILIBS)} multilib variants "
        f"(multilib.yaml {'updated' if yaml_updated else 'up-to-date'}, "
        f"{sum(rebuilt_objs.values())} objs, {sum(rebuilt_ars.values())} archives, "
        f"{total_copied} files copied) into {RUNTIMES_ROOT} in {dt:.2f}s"
    )


if __name__ == "__main__":
    main()
