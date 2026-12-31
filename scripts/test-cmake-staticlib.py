#!/usr/bin/env python3
"""Regression tests for CMake staticlib helper & TriCore/RH850 toolchain hardening."""

from __future__ import annotations

import argparse
from collections.abc import Callable, Sequence
from concurrent.futures import ThreadPoolExecutor
import os
import pathlib
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import traceback

import cli_util

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
CMAKE_DIR = REPO_ROOT / "cmake"
JOBS_ENV_VAR = "RUSTAUTO_TEST_JOBS"


class _TaskResult:
    __slots__ = ("name", "ok", "error")

    def __init__(self, name: str, ok: bool, error: str = "") -> None:
        self.name = name
        self.ok = ok
        self.error = error


def _format_exception(exc: BaseException) -> str:
    parts: list[str] = []
    if isinstance(exc, subprocess.CalledProcessError):
        cmd_str = " ".join(str(part) for part in exc.cmd) if isinstance(exc.cmd, (list, tuple)) else str(exc.cmd)
        parts.append(f"Command failed (exit {exc.returncode}): {cmd_str}")
        if exc.stdout:
            parts.append(f"STDOUT:\n{exc.stdout.rstrip()}")
        if exc.stderr:
            parts.append(f"STDERR:\n{exc.stderr.rstrip()}")
    tb = traceback.format_exc().rstrip()
    if tb:
        parts.append(tb)
    return "\n".join(parts)


def _safe_run_task(name: str, fn: Callable[[], None]) -> _TaskResult:
    try:
        fn()
    except Exception as exc:
        return _TaskResult(name=name, ok=False, error=_format_exception(exc))
    return _TaskResult(name=name, ok=True)


def _run_batch(
    tasks: Sequence[tuple[str, Callable[[], None]]],
    jobs: int,
) -> list[_TaskResult]:
    if not tasks:
        return []
    if jobs == 1 or len(tasks) == 1:
        return [_safe_run_task(name, fn) for name, fn in tasks]

    workers = min(jobs, len(tasks))
    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = [pool.submit(_safe_run_task, name, fn) for name, fn in tasks]
        return [fut.result() for fut in futures]


def _default_jobs(num_tasks: int) -> int:
    return min(max(1, num_tasks), os.cpu_count() or 4)


def _resolve_jobs(cli_jobs: int | None, num_tasks: int) -> int:
    if cli_jobs is not None:
        return cli_jobs
    raw_env = os.environ.get(JOBS_ENV_VAR, "").strip()
    if raw_env:
        try:
            return cli_util.positive_int(raw_env)
        except argparse.ArgumentTypeError as exc:
            raise ValueError(f"invalid {JOBS_ENV_VAR}={raw_env!r}: {exc}") from exc
    return _default_jobs(num_tasks)


def write_exec(path: pathlib.Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def run(cmd, cwd=None, env=None, check=True):
    merged_env = os.environ.copy()
    if env is not None:
        merged_env.update(env)
    return subprocess.run(
        cmd,
        cwd=cwd,
        env=merged_env,
        capture_output=True,
        text=True,
        check=check,
    )


def host_triple() -> str:
    res = run(["rustc", "-vV"])
    for line in res.stdout.splitlines():
        if line.startswith("host: "):
            return line.split("host: ", 1)[1].strip()
    raise RuntimeError("Could not determine host triple from rustc -vV")


def setup_mock_toolchain(tc_root: pathlib.Path) -> None:
    bin_dir = tc_root / "bin"
    bin_dir.mkdir(parents=True, exist_ok=True)
    mock_compiler = (
        "#!/bin/sh\n"
        'if [ -n "${RUSTAUTO_LOG:-}" ]; then\n'
        '  printf "%s\\n" "$0 $* [RUSTC=${RUSTC:-} RUSTFLAGS=${RUSTFLAGS:-}]" >> "$RUSTAUTO_LOG"\n'
        "fi\n"
        'out=""\n'
        "while [ $# -gt 0 ]; do\n"
        '  if [ "$1" = "-o" ]; then out="$2"; shift 2; continue; fi\n'
        "  shift\n"
        "done\n"
        'if [ -n "$out" ]; then mkdir -p "$(dirname "$out")"; : > "$out"; fi\n'
    )
    for tool in ("clang", "clang++", "ld.lld", "rustc"):
        write_exec(bin_dir / tool, mock_compiler)

    mock_cargo = (
        "#!/bin/sh\n"
        'if [ -n "${RUSTAUTO_LOG:-}" ]; then\n'
        '  printf "%s\\n" "$0 $* [RUSTC=${RUSTC:-} RUSTC_WRAPPER=${RUSTC_WRAPPER:-} RUSTFLAGS=${RUSTFLAGS:-} ENCODED=${CARGO_ENCODED_RUSTFLAGS:-}]" >> "$RUSTAUTO_LOG"\n'
        "fi\n"
        'tgt=""; tdir=""; prof="debug"\n'
        "while [ $# -gt 0 ]; do\n"
        '  case "$1" in\n'
        '    --target) tgt="$2"; shift 2 ;;\n'
        '    --target-dir) tdir="$2"; shift 2 ;;\n'
        '    --release) prof="release"; shift ;;\n'
        '    --profile) prof="$2"; shift 2 ;;\n'
        "    *) shift ;;\n"
        "  esac\n"
        "done\n"
        'mkdir -p "$tdir/$tgt/$prof"\n'
        ': > "$tdir/$tgt/$prof/librust_dsp.a"\n'
    )
    write_exec(bin_dir / "cargo", mock_cargo)

    mock_safety_check = (
        "#!/bin/sh\n"
        'if [ -n "${RUSTAUTO_LOG:-}" ]; then\n'
        '  printf "%s\\n" "$0 $*" >> "$RUSTAUTO_LOG"\n'
        "fi\n"
        'exec "$@"\n'
    )
    write_exec(bin_dir / "rustauto-safety-check", mock_safety_check)

    mock_cbindgen = (
        "#!/bin/sh\n"
        'if [ -n "${RUSTAUTO_LOG:-}" ]; then printf "%s\\n" "$0 $*" >> "$RUSTAUTO_LOG"; fi\n'
        'out=""\n'
        "while [ $# -gt 0 ]; do\n"
        '  if [ "$1" = "--output" ]; then out="$2"; shift 2; continue; fi\n'
        "  shift\n"
        "done\n"
        'mkdir -p "$(dirname "$out")"\n'
        'printf "/* mock header */\\n" > "$out"\n'
    )
    write_exec(bin_dir / "cbindgen", mock_cbindgen)


def test_real_cargo_layering_and_incremental(tmp: pathlib.Path, triple: str) -> None:
    """Verify .cargo/config.toml layering, outer RUSTFLAGS/CARGO_ENCODED_RUSTFLAGS,
    incremental rebuilds on non-source Cargo inputs, and C relink avoidance."""
    real_rustc = shutil.which("rustc")
    real_cargo = shutil.which("cargo")
    assert real_rustc and real_cargo, "host rustc and cargo must be on PATH"

    rustc_wrap = tmp / "rustc-wrap.sh"
    write_exec(
        rustc_wrap,
        "#!/bin/sh\n"
        'if [ -n "${RUSTC_WRAP_LOG:-}" ]; then\n'
        '  printf "%s\\n" "$*" >> "$RUSTC_WRAP_LOG"\n'
        "fi\n"
        f'RUSTC_BOOTSTRAP=1 exec "{real_rustc}" "$@"\n',
    )

    proj = tmp / "real-proj"
    dep_dir = proj / "dep_crate"
    crate_dir = proj / "rust_inc"
    (dep_dir / "src").mkdir(parents=True)
    (crate_dir / "src").mkdir(parents=True)
    (crate_dir / ".cargo").mkdir(parents=True)
    (crate_dir / "assets").mkdir(parents=True)

    (dep_dir / "Cargo.toml").write_text(
        '[package]\nname = "dep_crate"\nversion = "0.1.0"\nedition = "2021"\n',
        encoding="utf-8",
    )
    (dep_dir / "src" / "lib.rs").write_text(
        "pub fn dep_val() -> i32 { 10 }\n",
        encoding="utf-8",
    )

    (crate_dir / "Cargo.toml").write_text(
        '[package]\nname = "rust_inc"\nversion = "0.1.0"\nedition = "2021"\n'
        '[lib]\ncrate-type = ["staticlib"]\n'
        '[dependencies]\ndep_crate = { path = "../dep_crate" }\n',
        encoding="utf-8",
    )
    (crate_dir / "build.rs").write_text(
        'use std::{env, fs, path::PathBuf, time::UNIX_EPOCH};\n'
        "fn main() {\n"
        '    println!("cargo:rerun-if-changed=Cargo.lock");\n'
        '    let lock_ns = fs::metadata("Cargo.lock")\n'
        "        .and_then(|m| m.modified())\n"
        "        .ok()\n"
        "        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())\n"
        "        .map(|d| (d.as_nanos() % 97) as i32)\n"
        "        .unwrap_or(0);\n"
        '    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("gen.rs");\n'
        '    fs::write(out, format!("pub const BUILD_RS_VAL: i32 = {};\\npub const LOCK_TAG: i32 = {};\\n", 100, lock_ns)).unwrap();\n'
        "}\n",
        encoding="utf-8",
    )
    (crate_dir / "assets" / "data.bin").write_bytes(b"\x01\x02")
    (crate_dir / ".cargo" / "config.toml").write_text(
        f'[target.{triple}]\nrustflags = ["--cfg", "from_cargo_config", "--cfg", "cfg_v1"]\n',
        encoding="utf-8",
    )
    (crate_dir / "src" / "lib.rs").write_text(
        'include!(concat!(env!("OUT_DIR"), "/gen.rs"));\n'
        'static ASSET: &[u8] = include_bytes!("../assets/data.bin");\n'
        "#[cfg(cfg_v1)]\nconst CFG_VAL: i32 = 1;\n"
        "#[cfg(not(cfg_v1))]\nconst CFG_VAL: i32 = 2;\n"
        "#[cfg(all(from_cargo_config, from_helper_arg))]\n"
        '#[no_mangle]\n'
        'pub extern "C" fn rust_val() -> i32 {\n'
        "    BUILD_RS_VAL + dep_crate::dep_val() + (ASSET[0] as i32) + CFG_VAL + LOCK_TAG\n"
        "}\n"
        "#[cfg(not(all(from_cargo_config, from_helper_arg)))]\n"
        '#[no_mangle]\n'
        'pub extern "C" fn rust_val() -> i32 { -1 }\n',
        encoding="utf-8",
    )

    # Pre-generate Cargo.lock so --offline works cleanly.
    run([real_cargo, "generate-lockfile", "--offline"], cwd=crate_dir)

    (proj / "main.c").write_text(
        '#include <stdio.h>\n'
        "extern int rust_val(void);\n"
        'int main(void) { printf("%d\\n", rust_val()); return 0; }\n',
        encoding="utf-8",
    )
    (proj / "CMakeLists.txt").write_text(
        "cmake_minimum_required(VERSION 3.20)\n"
        "project(real_inc LANGUAGES C)\n"
        f'include("{CMAKE_DIR / "rustauto-cargo-staticlib.cmake"}")\n'
        "rustauto_add_rust_staticlib(rust_inc\n"
        '  CRATE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/rust_inc"\n'
        f'  TARGET "{triple}"\n'
        "  OFFLINE\n"
        '  RUSTFLAGS "--cfg" "from_helper_arg"\n'
        ")\n"
        "add_executable(app main.c)\n"
        "target_link_libraries(app PRIVATE rust_inc)\n",
        encoding="utf-8",
    )

    generators = ["Unix Makefiles"]
    if shutil.which("ninja"):
        generators.append("Ninja")

    for gen in generators:
        tag = gen.lower().replace(" ", "_")
        bdir = tmp / f"real-build-{tag}"
        log = tmp / f"rustc-wrap-{tag}.log"
        run(
            [
                "cmake",
                "-G",
                gen,
                "-S",
                str(proj),
                "-B",
                str(bdir),
                f"-DRUSTAUTO_RUSTC={rustc_wrap}",
                f"-DRUSTAUTO_CARGO={real_cargo}",
            ]
        )

        # 1. Initial build: verify .cargo/config.toml + helper flags + debuginfo
        run(
            ["cmake", "--build", str(bdir)],
            env={"RUSTC_WRAP_LOG": str(log)},
        )
        log_text = log.read_text(encoding="utf-8")
        assert "--cfg from_cargo_config" in log_text, f"missing config.toml flag: {log_text}"
        assert "--cfg from_helper_arg" in log_text, f"missing helper flag: {log_text}"
        assert "debuginfo=2" in log_text, f"missing debuginfo=2: {log_text}"
        assert "-Z emit-stack-sizes" in log_text, f"missing -Z emit-stack-sizes: {log_text}"
        assert f"--remap-path-prefix={proj}=/src" in log_text, f"missing --remap-path-prefix: {log_text}"

        app = bdir / "app"
        staged = bdir / "rustauto_staticlib" / "rust_inc" / "librust_inc.a"
        assert staged.is_file(), f"staged archive missing: {staged}"
        v1 = int(run([str(app)]).stdout.strip())
        assert v1 > 0, f"expected positive value when both cfg flags present, got {v1}"

        # 2. Unchanged rebuild must NOT relink C executable
        app_mtime_1 = app.stat().st_mtime_ns
        staged_mtime_1 = staged.stat().st_mtime_ns
        time.sleep(0.05)
        run(["cmake", "--build", str(bdir)])
        assert app.stat().st_mtime_ns == app_mtime_1, f"{gen}: unchanged rebuild relinked app"
        assert staged.stat().st_mtime_ns == staged_mtime_1, f"{gen}: unchanged rebuild touched staged archive"

        if gen == "Unix Makefiles":
            # 3. Edit build.rs -> rebuilds archive and relinks app
            time.sleep(0.05)
            brs = crate_dir / "build.rs"
            brs.write_text(brs.read_text(encoding="utf-8").replace("100,", "200,"), encoding="utf-8")
            run(["cmake", "--build", str(bdir)])
            v2 = int(run([str(app)]).stdout.strip())
            assert v2 == v1 + 100, f"build.rs edit did not rebuild: {v1} -> {v2}"

            # 4. Edit include_bytes! asset -> rebuilds archive and relinks app
            time.sleep(0.05)
            (crate_dir / "assets" / "data.bin").write_bytes(b"\x06\x02")
            run(["cmake", "--build", str(bdir)])
            v3 = int(run([str(app)]).stdout.strip())
            assert v3 == v2 + 5, f"asset edit did not rebuild: {v2} -> {v3}"

            # 5. Edit local path dependency -> rebuilds archive and relinks app
            time.sleep(0.05)
            (dep_dir / "src" / "lib.rs").write_text("pub fn dep_val() -> i32 { 30 }\n", encoding="utf-8")
            run(["cmake", "--build", str(bdir)])
            v4 = int(run([str(app)]).stdout.strip())
            assert v4 == v3 + 20, f"path dep edit did not rebuild: {v3} -> {v4}"

            # 6. Edit .cargo/config.toml -> rebuilds archive and relinks app
            time.sleep(0.05)
            (crate_dir / ".cargo" / "config.toml").write_text(
                f'[target.{triple}]\nrustflags = ["--cfg", "from_cargo_config", "--cfg", "cfg_v2"]\n',
                encoding="utf-8",
            )
            run(["cmake", "--build", str(bdir)])
            v5 = int(run([str(app)]).stdout.strip())
            assert v5 == v4 + 1, f".cargo/config.toml edit did not rebuild: {v4} -> {v5}"

            # 7. Edit Cargo.lock -> rebuilds archive and relinks app
            time.sleep(0.05)
            lock_path = crate_dir / "Cargo.lock"
            lock_path.write_text(lock_path.read_text(encoding="utf-8") + "# bump\n", encoding="utf-8")
            log_lock = tmp / "rustc-wrap-lock.log"
            run(["cmake", "--build", str(bdir)], env={"RUSTC_WRAP_LOG": str(log_lock)})
            assert "--crate-name rust_inc" in log_lock.read_text(encoding="utf-8"), (
                "Cargo.lock edit did not trigger rust_inc recompilation"
            )

            # 8. Outer RUSTFLAGS preserves outer flags and appends helper flags
            log_outer = tmp / "rustc-wrap-outer.log"
            run(
                ["cmake", "--build", str(bdir)],
                env={
                    "RUSTC_WRAP_LOG": str(log_outer),
                    "RUSTFLAGS": "--cfg from_outer_env",
                },
            )
            outer_text = log_outer.read_text(encoding="utf-8")
            assert "--cfg from_outer_env" in outer_text, f"outer RUSTFLAGS dropped: {outer_text}"
            assert "--cfg from_helper_arg" in outer_text, f"helper flag missing with outer RUSTFLAGS: {outer_text}"

            # 9. Outer CARGO_ENCODED_RUSTFLAGS preserves outer flags and appends helper flags
            log_enc = tmp / "rustc-wrap-encoded.log"
            run(
                ["cmake", "--build", str(bdir)],
                env={
                    "RUSTC_WRAP_LOG": str(log_enc),
                    "CARGO_ENCODED_RUSTFLAGS": "--cfg\x1ffrom_encoded_env",
                },
            )
            enc_text = log_enc.read_text(encoding="utf-8")
            assert "--cfg from_encoded_env" in enc_text, f"outer CARGO_ENCODED_RUSTFLAGS dropped: {enc_text}"
            assert "--cfg from_helper_arg" in enc_text, f"helper flag missing with encoded RUSTFLAGS: {enc_text}"

            # Restore config.toml for Ninja pass
            (crate_dir / ".cargo" / "config.toml").write_text(
                f'[target.{triple}]\nrustflags = ["--cfg", "from_cargo_config", "--cfg", "cfg_v1"]\n',
                encoding="utf-8",
            )


def test_cpus_build_types_env_and_source_header(tmp: pathlib.Path, jobs: int = 1) -> None:
    """Verify all 9 CPUs in Cargo & SOURCE modes, build-type alignment & toolchain
    C/C++ flags, ENV{RUSTAUTO_RUSTC}/ENV{RUSTAUTO_CARGO}, and SOURCE+HEADER."""
    tc_root = tmp / "mock-tc"
    setup_mock_toolchain(tc_root)

    proj = tmp / "probe"
    (proj / "crate" / "src").mkdir(parents=True)
    (proj / "crate" / "Cargo.toml").write_text(
        '[package]\nname = "rust_dsp"\nversion = "0.1.0"\nedition = "2024"\n'
        '[lib]\ncrate-type = ["staticlib"]\n',
        encoding="utf-8",
    )
    (proj / "crate" / "src" / "lib.rs").write_text("#![no_std]\n", encoding="utf-8")
    (proj / "CMakeLists.txt").write_text(
        "cmake_minimum_required(VERSION 3.20)\n"
        "project(probe LANGUAGES NONE)\n"
        'file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/flags.txt"\n'
        '  "C_INIT=${CMAKE_C_FLAGS_INIT}\\nCXX_INIT=${CMAKE_CXX_FLAGS_INIT}\\n"\n'
        '  "EXE_LINKER_INIT=${CMAKE_EXE_LINKER_FLAGS_INIT}\\n"\n'
        '  "C_REL=${CMAKE_C_FLAGS_RELEASE}\\nCXX_REL=${CMAKE_CXX_FLAGS_RELEASE}\\n"\n'
        '  "C_MIN=${CMAKE_C_FLAGS_MINSIZEREL}\\nCXX_MIN=${CMAKE_CXX_FLAGS_MINSIZEREL}\\n")\n'
        'if(DEFINED TEST_MODE AND TEST_MODE STREQUAL "SOURCE_HEADER")\n'
        '  rustauto_add_rust_staticlib(rust_src\n'
        '    SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/crate/src/lib.rs"\n'
        '    CRATE_NAME rust_src\n'
        '    HEADER "rust_src.h"\n'
        "  )\n"
        'elseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "EXPLICIT_CPU")\n'
        '  rustauto_add_rust_staticlib(rust_dsp\n'
        '    CRATE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/crate"\n'
        '    RUSTFLAGS "-C" "target-cpu=tc39x"\n'
        "  )\n"
        'elseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "PROFILE_OVERRIDE")\n'
        '  rustauto_add_rust_staticlib(rust_dsp\n'
        '    CRATE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/crate"\n'
        '    PROFILE release\n'
        "  )\n"
        "else()\n"
        '  rustauto_add_rust_staticlib(rust_dsp\n'
        '    CRATE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/crate"\n'
        "  )\n"
        "endif()\n",
        encoding="utf-8",
    )

    alt_dir = tmp / "alt-tools"
    alt_dir.mkdir()
    alt_rustc = alt_dir / "rustc"
    alt_cargo = alt_dir / "cargo"
    shutil.copy2(tc_root / "bin" / "rustc", alt_rustc)
    shutil.copy2(tc_root / "bin" / "cargo", alt_cargo)

    src_abs = str((proj / "crate" / "src" / "lib.rs").resolve())
    safety_check_bin = str((tc_root / "bin" / "rustauto-safety-check").resolve())
    subtasks: list[tuple[str, Callable[[], None]]] = []

    # 1. All 9 CPUs in both Cargo and SOURCE modes + SOURCE+HEADER check
    cpu_matrix = [
        ("tricore-rustauto.cmake", "tc27x", "tricore-tc162-unknown-none-eabi"),
        ("tricore-rustauto.cmake", "tc37x", "tricore-tc162-unknown-none-eabi"),
        ("tricore-rustauto.cmake", "tc39x", "tricore-tc162-unknown-none-eabi"),
        ("tricore-rustauto.cmake", "tc49x", "tricore-tc18-unknown-none-eabi"),
        ("tricore-rustauto.cmake", "tc4dx", "tricore-tc18-unknown-none-eabi"),
        ("rh850-rustauto.cmake", "rh850g3m", "rh850-g3m-unknown-none-eabi"),
        ("rh850-rustauto.cmake", "rh850g3kh", "rh850-g3m-unknown-none-eabi"),
        ("rh850-rustauto.cmake", "rh850g4mh", "rh850-g4mh-unknown-none-eabi"),
        ("rh850-rustauto.cmake", "rh850g4mh-fxu", "rh850-g4mh-unknown-none-eabi"),
    ]

    def _check_cpu(tc: str, cpu: str, triple: str) -> None:
        bdir_c = tmp / f"cpu-cargo-{cpu}"
        log_c = tmp / f"cpu-cargo-{cpu}.log"
        run(
            [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(bdir_c),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / tc}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
                f"-DRUSTAUTO_CPU={cpu}",
            ]
        )
        run(["cmake", "--build", str(bdir_c), "--target", "rust_dsp_rustauto_build"], env={"RUSTAUTO_LOG": str(log_c)})
        text_c = log_c.read_text(encoding="utf-8")
        assert f"--target {triple}" in text_c, f"{cpu} Cargo missing triple {triple}: {text_c}"
        assert f'"-C","target-cpu={cpu}"' in text_c, f"{cpu} Cargo missing target-cpu: {text_c}"

        bdir_s = tmp / f"cpu-src-{cpu}"
        log_s = tmp / f"cpu-src-{cpu}.log"
        run(
            [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(bdir_s),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / tc}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
                f"-DRUSTAUTO_CPU={cpu}",
                "-DTEST_MODE=SOURCE_HEADER",
            ]
        )
        run(["cmake", "--build", str(bdir_s), "--target", "rust_src_rustauto_build"], env={"RUSTAUTO_LOG": str(log_s)})
        text_s = log_s.read_text(encoding="utf-8")
        assert f"--target {triple}" in text_s, f"{cpu} SOURCE missing triple {triple}: {text_s}"
        assert f"-C target-cpu={cpu}" in text_s, f"{cpu} SOURCE missing target-cpu: {text_s}"
        assert f"--output {bdir_s}/rustauto_staticlib/rust_src/include/rust_src.h {src_abs}" in text_s, (
            f"{cpu} SOURCE+HEADER did not pass source file to cbindgen: {text_s}"
        )

    for tc, cpu, triple in cpu_matrix:
        subtasks.append((f"cpu-{cpu}", lambda tc=tc, cpu=cpu, triple=triple: _check_cpu(tc, cpu, triple)))

    # 2. Explicit target-cpu override does not duplicate target-cpu
    def _check_explicit_cpu() -> None:
        bdir_ov = tmp / "explicit-cpu"
        log_ov = tmp / "explicit-cpu.log"
        run(
            [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(bdir_ov),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
                "-DRUSTAUTO_CPU=tc37x",
                "-DTEST_MODE=EXPLICIT_CPU",
            ]
        )
        run(["cmake", "--build", str(bdir_ov), "--target", "rust_dsp_rustauto_build"], env={"RUSTAUTO_LOG": str(log_ov)})
        text_ov = log_ov.read_text(encoding="utf-8")
        assert "target-cpu=tc39x" in text_ov and "target-cpu=tc37x" not in text_ov, (
            f"explicit target-cpu override failed: {text_ov}"
        )

    subtasks.append(("explicit-cpu", _check_explicit_cpu))

    # 3. Build types: C/C++ INIT flags + Cargo profile + SOURCE opt-level & safety parity
    build_types = [
        ("", False, "dev", "opt-level=0", "opt-level=0"),
        ("Debug", False, "dev", "opt-level=0", "opt-level=0"),
        ("Release", True, "release", "opt-level=2", "opt-level=2"),
        ("RelWithDebInfo", True, "release", "opt-level=2", "opt-level=2"),
        ("MinSizeRel", True, "release", 'opt-level="z"', "opt-level=z"),
    ]

    def _check_build_type(
        tc: str,
        btype: str,
        expect_release: bool,
        expect_prof: str,
        expect_cargo_opt: str,
        expect_src_opt: str,
    ) -> None:
        tc_tag = tc.split("-")[0]
        bt_tag = btype or "empty"
        bdir = tmp / f"bt-{tc_tag}-{bt_tag}"
        log = tmp / f"bt-{tc_tag}-{bt_tag}.log"
        cfg_cmd = [
            "cmake",
            "-S",
            str(proj),
            "-B",
            str(bdir),
            f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / tc}",
            f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
        ]
        if btype:
            cfg_cmd.append(f"-DCMAKE_BUILD_TYPE={btype}")
        run(cfg_cmd)

        flags_txt = (bdir / "flags.txt").read_text(encoding="utf-8")
        for key in ("C_INIT=", "CXX_INIT="):
            line = next(ln for ln in flags_txt.splitlines() if ln.startswith(key))
            assert "-ffunction-sections" in line, f"{tc} {bt_tag} missing -ffunction-sections: {line}"
            assert "-fdata-sections" in line, f"{tc} {bt_tag} missing -fdata-sections: {line}"
            assert "-fstack-size-section" in line, f"{tc} {bt_tag} missing -fstack-size-section: {line}"
            assert f"-ffile-prefix-map={proj}=/src" in line, f"{tc} {bt_tag} missing prefix-map: {line}"
        linker_line = next(ln for ln in flags_txt.splitlines() if ln.startswith("EXE_LINKER_INIT="))
        assert "-Wl,--gc-sections" in linker_line, f"{tc} {bt_tag} missing -Wl,--gc-sections: {linker_line}"

        run(["cmake", "--build", str(bdir), "--target", "rust_dsp_rustauto_build"], env={"RUSTAUTO_LOG": str(log)})
        log_txt = log.read_text(encoding="utf-8")
        assert ("--release" in log_txt) == expect_release, f"{tc} {bt_tag} release mismatch: {log_txt}"
        assert f'profile."{expect_prof}".debug=2' in log_txt, f"{tc} {bt_tag} debuginfo profile mismatch: {log_txt}"
        assert f'profile."{expect_prof}".{expect_cargo_opt}' in log_txt, (
            f"{tc} {bt_tag} missing {expect_cargo_opt}: {log_txt}"
        )
        assert f'profile."{expect_prof}".overflow-checks=true' in log_txt, (
            f"{tc} {bt_tag} missing overflow-checks=true: {log_txt}"
        )
        assert f'profile."{expect_prof}".panic="abort"' in log_txt, (
            f"{tc} {bt_tag} missing panic=abort: {log_txt}"
        )
        assert f"RUSTC_WRAPPER={safety_check_bin}" in log_txt, (
            f"{tc} {bt_tag} missing RUSTC_WRAPPER: {log_txt}"
        )
        assert '"-Z","emit-stack-sizes"' in log_txt, f"{tc} {bt_tag} missing -Z emit-stack-sizes: {log_txt}"
        assert f'"--remap-path-prefix={proj}=/src"' in log_txt, (
            f"{tc} {bt_tag} missing --remap-path-prefix: {log_txt}"
        )

        if tc_tag == "tricore":
            bdir_s = tmp / f"bt-src-{bt_tag}"
            log_s = tmp / f"bt-src-{bt_tag}.log"
            cfg_s = [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(bdir_s),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / tc}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
                "-DTEST_MODE=SOURCE_HEADER",
            ]
            if btype:
                cfg_s.append(f"-DCMAKE_BUILD_TYPE={btype}")
            run(cfg_s)
            run(["cmake", "--build", str(bdir_s), "--target", "rust_src_rustauto_build"], env={"RUSTAUTO_LOG": str(log_s)})
            log_s_txt = log_s.read_text(encoding="utf-8")
            assert f"{safety_check_bin} " in log_s_txt, f"SOURCE {bt_tag} missing safety-check wrapper: {log_s_txt}"
            assert "-C panic=abort" in log_s_txt, f"SOURCE {bt_tag} missing -C panic=abort: {log_s_txt}"
            assert "-C overflow-checks=yes" in log_s_txt, f"SOURCE {bt_tag} missing -C overflow-checks=yes: {log_s_txt}"
            assert f"-C {expect_src_opt}" in log_s_txt, f"SOURCE {bt_tag} missing -C {expect_src_opt}: {log_s_txt}"
            assert "-Z emit-stack-sizes" in log_s_txt, f"SOURCE {bt_tag} missing -Z emit-stack-sizes: {log_s_txt}"
            assert f"--remap-path-prefix={proj}=/src" in log_s_txt, (
                f"SOURCE {bt_tag} missing --remap-path-prefix: {log_s_txt}"
            )

    for tc in ("tricore-rustauto.cmake", "rh850-rustauto.cmake"):
        tc_tag = tc.split("-")[0]
        for btype, expect_release, expect_prof, expect_cargo_opt, expect_src_opt in build_types:
            bt_tag = btype or "empty"
            subtasks.append(
                (
                    f"bt-{tc_tag}-{bt_tag}",
                    lambda tc=tc, btype=btype, er=expect_release, ep=expect_prof, eco=expect_cargo_opt, eso=expect_src_opt: (
                        _check_build_type(tc, btype, er, ep, eco, eso)
                    ),
                )
            )

    # PROFILE override on Debug build preserves user profile without Debug opt-level override
    def _check_profile_override() -> None:
        bdir_po = tmp / "profile-override"
        log_po = tmp / "profile-override.log"
        run(
            [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(bdir_po),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
                "-DCMAKE_BUILD_TYPE=Debug",
                "-DTEST_MODE=PROFILE_OVERRIDE",
            ]
        )
        run(["cmake", "--build", str(bdir_po), "--target", "rust_dsp_rustauto_build"], env={"RUSTAUTO_LOG": str(log_po)})
        po_txt = log_po.read_text(encoding="utf-8")
        assert "--release" in po_txt, "PROFILE release did not override Debug"
        assert "opt-level=" not in po_txt, f"explicit PROFILE override should not inject opt-level: {po_txt}"

    subtasks.append(("profile-override", _check_profile_override))

    # 4. ENV{RUSTAUTO_RUSTC} and ENV{RUSTAUTO_CARGO} discovery & validation
    def _check_env_overrides() -> None:
        # File path overrides
        bdir_env_file = tmp / "env-file"
        run(
            [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(bdir_env_file),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
            ],
            env={"RUSTAUTO_RUSTC": str(alt_rustc), "RUSTAUTO_CARGO": str(alt_cargo)},
        )
        cache_file = (bdir_env_file / "CMakeCache.txt").read_text(encoding="utf-8")
        assert f"RUSTAUTO_RUSTC:FILEPATH={alt_rustc}" in cache_file
        assert f"RUSTAUTO_CARGO:FILEPATH={alt_cargo}" in cache_file

        # Directory path overrides
        bdir_env_dir = tmp / "env-dir"
        run(
            [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(bdir_env_dir),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
            ],
            env={"RUSTAUTO_RUSTC": str(alt_dir), "RUSTAUTO_CARGO": str(alt_dir)},
        )
        cache_dir = (bdir_env_dir / "CMakeCache.txt").read_text(encoding="utf-8")
        assert f"RUSTAUTO_RUSTC:FILEPATH={alt_rustc}" in cache_dir
        assert f"RUSTAUTO_CARGO:FILEPATH={alt_cargo}" in cache_dir

        # Invalid ENV paths fail at configure time
        bad_rustc = run(
            [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(tmp / "env-bad-rustc"),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
            ],
            env={"RUSTAUTO_RUSTC": "/nonexistent/rustc"},
            check=False,
        )
        assert bad_rustc.returncode != 0 and "ENV{RUSTAUTO_RUSTC}" in bad_rustc.stderr

        bad_cargo = run(
            [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(tmp / "env-bad-cargo"),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
            ],
            env={"RUSTAUTO_CARGO": "/nonexistent/cargo"},
            check=False,
        )
        assert bad_cargo.returncode != 0 and "ENV{RUSTAUTO_CARGO}" in bad_cargo.stderr

    subtasks.append(("env-overrides", _check_env_overrides))

    results = _run_batch(subtasks, jobs)
    failures = [res for res in results if not res.ok]
    if failures:
        details = "\n\n".join(f"[{res.name}]\n{res.error}" for res in failures)
        raise RuntimeError(f"{len(failures)} CPU/build-type sub-check(s) failed:\n{details}")


def test_safety_check_toggle_dedup_and_real_validator(tmp: pathlib.Path) -> None:
    """Verify RUSTAUTO_SAFETY_CHECK toggling, duplicate flag avoidance, and real
    rustauto-safety-check validation in SOURCE mode across Debug/Release/MinSizeRel."""
    tc_root = tmp / "mock-tc-safety"
    setup_mock_toolchain(tc_root)

    proj = tmp / "safety-probe"
    (proj / "crate" / "src").mkdir(parents=True)
    (proj / "crate" / "Cargo.toml").write_text(
        '[package]\nname = "rust_dsp"\nversion = "0.1.0"\nedition = "2024"\n'
        '[lib]\ncrate-type = ["staticlib"]\n',
        encoding="utf-8",
    )
    (proj / "crate" / "src" / "lib.rs").write_text("#![no_std]\n", encoding="utf-8")
    (proj / "CMakeLists.txt").write_text(
        "cmake_minimum_required(VERSION 3.20)\n"
        "project(safety_probe LANGUAGES NONE)\n"
        'if(DEFINED TEST_MODE AND TEST_MODE STREQUAL "SOURCE")\n'
        "  rustauto_add_rust_staticlib(rust_src\n"
        '    SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/crate/src/lib.rs"\n'
        "    CRATE_NAME rust_src\n"
        "  )\n"
        'elseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "SOURCE_DEDUP")\n'
        "  rustauto_add_rust_staticlib(rust_src\n"
        '    SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/crate/src/lib.rs"\n'
        "    CRATE_NAME rust_src\n"
        '    RUSTFLAGS "-Z" "emit-stack-sizes" "--remap-path-prefix=/custom=/src"\n'
        "  )\n"
        'elseif(DEFINED TEST_MODE AND TEST_MODE STREQUAL "CARGO_DEDUP")\n'
        "  rustauto_add_rust_staticlib(rust_dsp\n"
        '    CRATE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/crate"\n'
        '    RUSTFLAGS "-Zemit-stack-sizes" "--remap-path-prefix=/custom=/src"\n'
        "  )\n"
        "else()\n"
        "  rustauto_add_rust_staticlib(rust_dsp\n"
        '    CRATE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/crate"\n'
        "  )\n"
        "endif()\n",
        encoding="utf-8",
    )

    safety_bin = str((tc_root / "bin" / "rustauto-safety-check").resolve())

    # 1. RUSTAUTO_SAFETY_CHECK=OFF disables RUSTC_WRAPPER in Cargo mode and wrapper in SOURCE mode
    for mode, target in (("CARGO", "rust_dsp_rustauto_build"), ("SOURCE", "rust_src_rustauto_build")):
        for sc_val in ("ON", "OFF"):
            bdir = tmp / f"sc-{mode.lower()}-{sc_val.lower()}"
            log = tmp / f"sc-{mode.lower()}-{sc_val.lower()}.log"
            cfg_cmd = [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(bdir),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
                "-DCMAKE_BUILD_TYPE=Release",
                f"-DRUSTAUTO_SAFETY_CHECK={sc_val}",
            ]
            if mode == "SOURCE":
                cfg_cmd.append("-DTEST_MODE=SOURCE")
            run(cfg_cmd)
            run(["cmake", "--build", str(bdir), "--target", target], env={"RUSTAUTO_LOG": str(log)})
            log_txt = log.read_text(encoding="utf-8")
            if mode == "CARGO":
                if sc_val == "ON":
                    assert f"RUSTC_WRAPPER={safety_bin}" in log_txt, f"Cargo ON missing wrapper: {log_txt}"
                else:
                    assert "RUSTC_WRAPPER= " in log_txt, f"Cargo OFF should not set RUSTC_WRAPPER: {log_txt}"
            else:
                if sc_val == "ON":
                    assert f"{safety_bin} " in log_txt, f"SOURCE ON missing wrapper: {log_txt}"
                else:
                    assert "rustauto-safety-check" not in log_txt, f"SOURCE OFF should bypass wrapper: {log_txt}"

    # 2. Duplicate flag suppression in RUSTFLAGS (Cargo & SOURCE) and outer env (RUSTFLAGS / CARGO_ENCODED_RUSTFLAGS)
    for mode, target in (("CARGO_DEDUP", "rust_dsp_rustauto_build"), ("SOURCE_DEDUP", "rust_src_rustauto_build")):
        bdir = tmp / f"dedup-{mode.lower()}"
        log = tmp / f"dedup-{mode.lower()}.log"
        run(
            [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(bdir),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DRUSTAUTO_SAFETY_CHECK=OFF",
                f"-DTEST_MODE={mode}",
            ]
        )
        run(["cmake", "--build", str(bdir), "--target", target], env={"RUSTAUTO_LOG": str(log)})
        log_txt = log.read_text(encoding="utf-8")
        assert log_txt.count("emit-stack-sizes") == 1, f"{mode} duplicated emit-stack-sizes: {log_txt}"
        assert log_txt.count("--remap-path-prefix=") == 1, f"{mode} duplicated --remap-path-prefix: {log_txt}"
        assert "/custom=/src" in log_txt, f"{mode} dropped explicit remap-path-prefix: {log_txt}"

    # Outer ENV{RUSTFLAGS} and ENV{CARGO_ENCODED_RUSTFLAGS} deduplication in Cargo mode
    bdir_env_dedup = tmp / "dedup-cargo-env"
    run(
        [
            "cmake",
            "-S",
            str(proj),
            "-B",
            str(bdir_env_dedup),
            f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
            f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
            "-DCMAKE_BUILD_TYPE=Release",
        ]
    )
    log_env_rf = tmp / "dedup-cargo-env-rf.log"
    run(
        ["cmake", "--build", str(bdir_env_dedup), "--target", "rust_dsp_rustauto_build"],
        env={
            "RUSTAUTO_LOG": str(log_env_rf),
            "RUSTFLAGS": "-Z emit-stack-sizes --remap-path-prefix=/env=/src",
        },
    )
    rf_txt = log_env_rf.read_text(encoding="utf-8")
    assert rf_txt.count("emit-stack-sizes") == 1, f"outer RUSTFLAGS duplicated emit-stack-sizes: {rf_txt}"
    assert rf_txt.count("--remap-path-prefix=") == 1, f"outer RUSTFLAGS duplicated --remap-path-prefix: {rf_txt}"

    log_env_enc = tmp / "dedup-cargo-env-enc.log"
    run(
        ["cmake", "--build", str(bdir_env_dedup), "--target", "rust_dsp_rustauto_build"],
        env={
            "RUSTAUTO_LOG": str(log_env_enc),
            "CARGO_ENCODED_RUSTFLAGS": "-Z\x1femit-stack-sizes\x1f--remap-path-prefix=/enc=/src",
        },
    )
    enc_txt = log_env_enc.read_text(encoding="utf-8")
    assert enc_txt.count("emit-stack-sizes") == 1, f"outer ENCODED duplicated emit-stack-sizes: {enc_txt}"
    assert enc_txt.count("--remap-path-prefix=") == 1, f"outer ENCODED duplicated --remap-path-prefix: {enc_txt}"

    # 3. Validate SOURCE mode flags with the real rustauto-safety-check binary
    real_cargo = shutil.which("cargo")
    assert real_cargo, "host cargo must be on PATH"
    real_sc = REPO_ROOT / "target" / "debug" / "rustauto-safety-check"
    if not real_sc.is_file():
        run([real_cargo, "build", "--offline", "--bin", "rustauto-safety-check"], cwd=REPO_ROOT)
    assert real_sc.is_file(), f"expected rustauto-safety-check binary at {real_sc}"

    tc_real_sc = tmp / "mock-tc-real-sc"
    setup_mock_toolchain(tc_real_sc)
    shutil.copy2(real_sc, tc_real_sc / "bin" / "rustauto-safety-check")

    for btype in ("Debug", "Release", "RelWithDebInfo", "MinSizeRel"):
        bdir_rsc = tmp / f"real-sc-src-{btype.lower()}"
        run(
            [
                "cmake",
                "-S",
                str(proj),
                "-B",
                str(bdir_rsc),
                f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
                f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_real_sc}",
                f"-DCMAKE_BUILD_TYPE={btype}",
                "-DTEST_MODE=SOURCE",
            ]
        )
        run(["cmake", "--build", str(bdir_rsc), "--target", "rust_src_rustauto_build"])


def test_cargo_header_only_ffi_edit(tmp: pathlib.Path, triple: str) -> None:
    """Verify Cargo mode regenerates C headers on header-only FFI edits even when
    compiled archive bytes stay unchanged, and avoids C recompilation when header
    bytes stay identical."""
    real_rustc = shutil.which("rustc")
    real_cargo = shutil.which("cargo")
    assert real_rustc and real_cargo, "host rustc and cargo must be on PATH"

    rustc_wrap = tmp / "rustc-wrap-hdr.sh"
    write_exec(
        rustc_wrap,
        f'#!/bin/sh\nRUSTC_BOOTSTRAP=1 exec "{real_rustc}" "$@"\n',
    )

    # Dynamic mock cbindgen that reads `// HEADER_CONST: <N>` from src/lib.rs
    dyn_cbindgen = tmp / "dyn-cbindgen.py"
    write_exec(
        dyn_cbindgen,
        "#!/usr/bin/env python3\n"
        "import pathlib, re, sys\n"
        "out = None\n"
        "inp = None\n"
        "args = sys.argv[1:]\n"
        "i = 0\n"
        "while i < len(args):\n"
        "    if args[i] == '--output':\n"
        "        out = pathlib.Path(args[i + 1])\n"
        "        i += 2\n"
        "    elif args[i] in ('--lang', '--config'):\n"
        "        i += 2\n"
        "    else:\n"
        "        inp = pathlib.Path(args[i])\n"
        "        i += 1\n"
        "src = (inp / 'src' / 'lib.rs') if inp.is_dir() else inp\n"
        "text = src.read_text(encoding='utf-8')\n"
        "m = re.search(r'HEADER_CONST:\\s*(\\d+)', text)\n"
        "ver = m.group(1) if m else '0'\n"
        "out.parent.mkdir(parents=True, exist_ok=True)\n"
        "out.write_text(\n"
        "    f'#ifndef RUST_HDR_H\\n#define RUST_HDR_H\\n'\n"
        "    f'#define RUST_HDR_VER {ver}\\n'\n"
        "    f'int rust_hdr_val(void);\\n'\n"
        "    f'#endif\\n',\n"
        "    encoding='utf-8',\n"
        ")\n",
    )

    proj = tmp / "hdr-proj"
    crate_dir = proj / "rust_hdr"
    (crate_dir / "src").mkdir(parents=True)
    (crate_dir / "Cargo.toml").write_text(
        '[package]\nname = "rust_hdr"\nversion = "0.1.0"\nedition = "2021"\n'
        '[lib]\ncrate-type = ["staticlib"]\n',
        encoding="utf-8",
    )
    lib_rs = crate_dir / "src" / "lib.rs"
    lib_rs.write_text(
        "// HEADER_CONST: 1\n"
        "#[no_mangle]\n"
        'pub extern "C" fn rust_hdr_val() -> i32 { 42 }\n',
        encoding="utf-8",
    )
    run([real_cargo, "generate-lockfile", "--offline"], cwd=crate_dir)

    (proj / "main.c").write_text(
        '#include <stdio.h>\n'
        '#include "rust_hdr.h"\n'
        'int main(void) { printf("%d\\n", RUST_HDR_VER + rust_hdr_val()); return 0; }\n',
        encoding="utf-8",
    )
    (proj / "CMakeLists.txt").write_text(
        "cmake_minimum_required(VERSION 3.20)\n"
        "project(hdr_proj LANGUAGES C)\n"
        f'include("{CMAKE_DIR / "rustauto-cargo-staticlib.cmake"}")\n'
        "rustauto_add_rust_staticlib(rust_hdr\n"
        '  CRATE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/rust_hdr"\n'
        f'  TARGET "{triple}"\n'
        '  HEADER "rust_hdr.h"\n'
        "  OFFLINE\n"
        ")\n"
        "add_executable(app main.c)\n"
        "target_link_libraries(app PRIVATE rust_hdr)\n",
        encoding="utf-8",
    )

    generators = ["Unix Makefiles"]
    if shutil.which("ninja"):
        generators.append("Ninja")

    for gen in generators:
        # Reset lib.rs before each generator pass
        lib_rs.write_text(
            "// HEADER_CONST: 1\n"
            "#[no_mangle]\n"
            'pub extern "C" fn rust_hdr_val() -> i32 { 42 }\n',
            encoding="utf-8",
        )
        tag = gen.lower().replace(" ", "_")
        bdir = tmp / f"hdr-build-{tag}"
        run(
            [
                "cmake",
                "-G",
                gen,
                "-S",
                str(proj),
                "-B",
                str(bdir),
                "-DCMAKE_BUILD_TYPE=Release",
                f"-DRUSTAUTO_RUSTC={rustc_wrap}",
                f"-DRUSTAUTO_CARGO={real_cargo}",
                f"-DRUSTAUTO_CBINDGEN={dyn_cbindgen}",
            ]
        )

        # 1. Initial build
        run(["cmake", "--build", str(bdir)])
        app = bdir / "app"
        staged_arc = bdir / "rustauto_staticlib" / "rust_hdr" / "librust_hdr.a"
        staged_hdr = bdir / "rustauto_staticlib" / "rust_hdr" / "include" / "rust_hdr.h"
        assert staged_arc.is_file() and staged_hdr.is_file()
        assert run([str(app)]).stdout.strip() == "43"

        # 2. Unchanged rebuild does not touch header, archive, or app
        app_mtime_1 = app.stat().st_mtime_ns
        arc_mtime_1 = staged_arc.stat().st_mtime_ns
        hdr_mtime_1 = staged_hdr.stat().st_mtime_ns
        time.sleep(0.05)
        run(["cmake", "--build", str(bdir)])
        assert hdr_mtime_1 == staged_hdr.stat().st_mtime_ns, f"{gen}: unchanged rebuild touched staged header"
        assert arc_mtime_1 == staged_arc.stat().st_mtime_ns, f"{gen}: unchanged rebuild touched staged archive"
        assert app_mtime_1 == app.stat().st_mtime_ns, f"{gen}: unchanged rebuild relinked app"

        # 3. Header-only edit (comment change -> identical archive bytes) updates header and rebuilds app
        time.sleep(0.05)
        lib_rs.write_text(
            "// HEADER_CONST: 2\n"
            "#[no_mangle]\n"
            'pub extern "C" fn rust_hdr_val() -> i32 { 42 }\n',
            encoding="utf-8",
        )
        run(["cmake", "--build", str(bdir)])
        assert "#define RUST_HDR_VER 2" in staged_hdr.read_text(encoding="utf-8"), (
            f"{gen}: header-only FFI edit did not update staged header"
        )
        assert staged_arc.stat().st_mtime_ns == arc_mtime_1, (
            f"{gen}: expected archive bytes/mtime to remain unchanged on comment-only edit"
        )
        assert run([str(app)]).stdout.strip() == "44", (
            f"{gen}: app did not pick up updated C header after header-only FFI edit"
        )


def test_safety_check_fail_closed_and_warnings(tmp: pathlib.Path) -> None:
    """Verify CMake toolchain safety-check fail-closed on explicit opt-in, warning on default fallback,
    and silent explicit opt-out when rustauto-safety-check is missing."""
    tc_root = tmp / "safety-tc"
    setup_mock_toolchain(tc_root)
    expected_bin_path = tc_root / "bin" / "rustauto-safety-check"
    expected_bin_path.unlink(missing_ok=True)
    expected_bin = str(expected_bin_path)

    proj = tmp / "safety-probe"
    proj.mkdir(parents=True)
    (proj / "CMakeLists.txt").write_text(
        "cmake_minimum_required(VERSION 3.20)\n"
        "project(safety_probe LANGUAGES NONE)\n"
        'file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/launchers.txt"\n'
        '  "C_LAUNCHER=${CMAKE_C_COMPILER_LAUNCHER}\\n"\n'
        '  "CXX_LAUNCHER=${CMAKE_CXX_COMPILER_LAUNCHER}\\n")\n',
        encoding="utf-8",
    )

    def run_cmake(tag: str, tc_file: str, extra_args=None, env_overrides=None, check=True):
        bdir = tmp / f"safety-{tag}"
        cmd = [
            "cmake",
            "-S",
            str(proj),
            "-B",
            str(bdir),
            f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / tc_file}",
            f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
        ]
        if extra_args:
            cmd.extend(extra_args)
        merged_env = os.environ.copy()
        merged_env.pop("RUSTAUTO_SAFETY_CHECK", None)
        if env_overrides:
            merged_env.update(env_overrides)
        res = subprocess.run(
            cmd,
            env=merged_env,
            capture_output=True,
            text=True,
            check=check,
        )
        return res, bdir

    # 1. Explicit -DRUSTAUTO_SAFETY_CHECK=ON fails closed on both TriCore and RH850.
    for tc_file, tc_tag in (
        ("tricore-rustauto.cmake", "tricore"),
        ("rh850-rustauto.cmake", "rh850"),
    ):
        res, _ = run_cmake(
            f"explicit-var-{tc_tag}",
            tc_file,
            extra_args=["-DRUSTAUTO_SAFETY_CHECK=ON"],
            check=False,
        )
        assert res.returncode != 0, f"{tc_tag} -DRUSTAUTO_SAFETY_CHECK=ON should fail when binary missing"
        assert "RUSTAUTO_SAFETY_CHECK" in res.stderr, f"missing source in stderr: {res.stderr}"
        assert expected_bin in res.stderr, f"missing expected binary path in stderr: {res.stderr}"
        assert "-DRUSTAUTO_SAFETY_CHECK=OFF" in res.stderr, f"missing opt-out flag in stderr: {res.stderr}"

    # 2. Explicit ENV{RUSTAUTO_SAFETY_CHECK}=1 fails closed.
    res_env, _ = run_cmake(
        "explicit-env",
        "tricore-rustauto.cmake",
        env_overrides={"RUSTAUTO_SAFETY_CHECK": "1"},
        check=False,
    )
    assert res_env.returncode != 0, "ENV{RUSTAUTO_SAFETY_CHECK}=1 should fail when binary missing"
    assert "ENV{RUSTAUTO_SAFETY_CHECK}" in res_env.stderr, f"missing env source in stderr: {res_env.stderr}"
    assert expected_bin in res_env.stderr, f"missing expected path in stderr: {res_env.stderr}"
    assert "-DRUSTAUTO_SAFETY_CHECK=OFF" in res_env.stderr, f"missing opt-out flag in stderr: {res_env.stderr}"

    # 3. Implicit default mode (unset and whitespace-only ENV) succeeds with CMake Warning.
    for tag, env_ov in (("default-unset", None), ("default-blank-env", {"RUSTAUTO_SAFETY_CHECK": "   "})):
        res_def, bdir_def = run_cmake(tag, "tricore-rustauto.cmake", env_overrides=env_ov)
        assert "CMake Warning" in res_def.stderr, f"{tag} expected CMake Warning in stderr: {res_def.stderr}"
        assert expected_bin in res_def.stderr, f"{tag} missing expected path in warning: {res_def.stderr}"
        assert "-DRUSTAUTO_SAFETY_CHECK=OFF" in res_def.stderr, f"{tag} missing opt-out flag in warning: {res_def.stderr}"
        launchers = (bdir_def / "launchers.txt").read_text(encoding="utf-8")
        assert "C_LAUNCHER=\n" in launchers and "CXX_LAUNCHER=\n" in launchers, f"unexpected launcher: {launchers}"

    # 4. Explicit opt-out (-DRUSTAUTO_SAFETY_CHECK=OFF, ENV=0, and -D overriding ENV=1) is silent.
    opt_out_cases = [
        ("optout-var", ["-DRUSTAUTO_SAFETY_CHECK=OFF"], None),
        ("optout-env", None, {"RUSTAUTO_SAFETY_CHECK": "0"}),
        ("optout-var-overrides-env", ["-DRUSTAUTO_SAFETY_CHECK=OFF"], {"RUSTAUTO_SAFETY_CHECK": "1"}),
    ]
    for tag, extra, env_ov in opt_out_cases:
        res_off, bdir_off = run_cmake(tag, "tricore-rustauto.cmake", extra_args=extra, env_overrides=env_ov)
        assert "CMake Warning" not in res_off.stderr, f"{tag} should not warn on opt-out: {res_off.stderr}"
        assert "rustauto-safety-check" not in res_off.stderr, f"{tag} unexpected stderr: {res_off.stderr}"
        launchers = (bdir_off / "launchers.txt").read_text(encoding="utf-8")
        assert "C_LAUNCHER=\n" in launchers and "CXX_LAUNCHER=\n" in launchers, f"unexpected launcher: {launchers}"

    # 5. When rustauto-safety-check is present, explicit opt-in and default succeed silently and set launchers.
    write_exec(tc_root / "bin" / "rustauto-safety-check", '#!/bin/sh\nexec "$@"\n')
    for tag, extra in (("present-default", None), ("present-explicit", ["-DRUSTAUTO_SAFETY_CHECK=ON"])):
        res_ok, bdir_ok = run_cmake(tag, "tricore-rustauto.cmake", extra_args=extra)
        assert "CMake Warning" not in res_ok.stderr, f"{tag} unexpected warning: {res_ok.stderr}"
        launchers = (bdir_ok / "launchers.txt").read_text(encoding="utf-8")
        assert f"C_LAUNCHER={expected_bin}\n" in launchers, f"{tag} missing C launcher: {launchers}"
        assert f"CXX_LAUNCHER={expected_bin}\n" in launchers, f"{tag} missing CXX launcher: {launchers}"


def test_workspace_package_and_cbindgen(tmp: pathlib.Path, triple: str) -> None:
    """Verify rustauto_add_rust_staticlib() PACKAGE and PACKAGE_DIR support for Cargo workspaces."""
    real_rustc = shutil.which("rustc")
    real_cargo = shutil.which("cargo")
    assert real_rustc and real_cargo, "host rustc and cargo must be on PATH"

    rustc_wrap = tmp / "rustc-wrap-ws.sh"
    write_exec(
        rustc_wrap,
        f'#!/bin/sh\nRUSTC_BOOTSTRAP=1 exec "{real_rustc}" "$@"\n',
    )

    cargo_wrap = tmp / "cargo-wrap-ws.sh"
    write_exec(
        cargo_wrap,
        "#!/bin/sh\n"
        'if [ -n "${CARGO_WRAP_LOG:-}" ]; then\n'
        '  printf "%s\\n" "$*" >> "$CARGO_WRAP_LOG"\n'
        "fi\n"
        f'exec "{real_cargo}" "$@"\n',
    )

    dyn_cbindgen = tmp / "ws-cbindgen.py"
    write_exec(
        dyn_cbindgen,
        "#!/usr/bin/env python3\n"
        "import os, pathlib, sys\n"
        "out = None\n"
        "inp = None\n"
        "args = sys.argv[1:]\n"
        "i = 0\n"
        "while i < len(args):\n"
        "    if args[i] == '--output':\n"
        "        out = pathlib.Path(args[i + 1])\n"
        "        i += 2\n"
        "    elif args[i] in ('--lang', '--config'):\n"
        "        i += 2\n"
        "    else:\n"
        "        inp = pathlib.Path(args[i])\n"
        "        i += 1\n"
        "log_path = os.environ.get('CBINDGEN_LOG')\n"
        "if log_path:\n"
        "    with open(log_path, 'a', encoding='utf-8') as f:\n"
        "        f.write(f'INPUT={inp} CWD={os.getcwd()}\\n')\n"
        "lib_rs = inp / 'src' / 'lib.rs'\n"
        "if not lib_rs.is_file():\n"
        "    sys.stderr.write(f'expected member crate dir with src/lib.rs, got {inp}\\n')\n"
        "    sys.exit(2)\n"
        "out.parent.mkdir(parents=True, exist_ok=True)\n"
        "out.write_text(\n"
        "    '#ifndef DSP_FFI_H\\n#define DSP_FFI_H\\n'\n"
        "    'int ws_dsp_eval(int x);\\n'\n"
        "    '#endif\\n',\n"
        "    encoding='utf-8',\n"
        ")\n",
    )

    proj = tmp / "ws-proj"
    helper_dir = proj / "crates" / "ws_helper"
    member_dir = proj / "crates" / "dsp_ffi"
    (helper_dir / "src").mkdir(parents=True)
    (member_dir / "src").mkdir(parents=True)

    (proj / "Cargo.toml").write_text(
        '[workspace]\nresolver = "2"\nmembers = ["crates/ws_helper", "crates/dsp_ffi"]\n',
        encoding="utf-8",
    )
    (helper_dir / "Cargo.toml").write_text(
        '[package]\nname = "ws-helper"\nversion = "0.1.0"\nedition = "2021"\n',
        encoding="utf-8",
    )
    (helper_dir / "src" / "lib.rs").write_text(
        "pub fn add_bias(x: i32) -> i32 { x + 7 }\n",
        encoding="utf-8",
    )
    (member_dir / "Cargo.toml").write_text(
        '[package]\nname = "dsp-ffi"\nversion = "0.1.0"\nedition = "2021"\n'
        '[lib]\ncrate-type = ["staticlib"]\n'
        '[dependencies]\nws-helper = { path = "../ws_helper" }\n',
        encoding="utf-8",
    )
    (member_dir / "src" / "lib.rs").write_text(
        "#[no_mangle]\n"
        'pub extern "C" fn ws_dsp_eval(x: i32) -> i32 { ws_helper::add_bias(x * 3) }\n',
        encoding="utf-8",
    )
    run([real_cargo, "generate-lockfile", "--offline"], cwd=proj)

    (proj / "main.c").write_text(
        '#include <stdio.h>\n'
        '#include "dsp_ffi.h"\n'
        'int main(void) { printf("%d\\n", ws_dsp_eval(10)); return 0; }\n',
        encoding="utf-8",
    )
    (proj / "CMakeLists.txt").write_text(
        "cmake_minimum_required(VERSION 3.20)\n"
        "project(ws_proj LANGUAGES C)\n"
        f'include("{CMAKE_DIR / "rustauto-cargo-staticlib.cmake"}")\n'
        'if(DEFINED WS_MODE AND WS_MODE STREQUAL "EXPLICIT_DIR")\n'
        "  rustauto_add_rust_staticlib(ws_dsp_target\n"
        '    MANIFEST_PATH "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"\n'
        '    PACKAGE "dsp-ffi"\n'
        '    PACKAGE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/crates/dsp_ffi"\n'
        f'    TARGET "{triple}"\n'
        '    HEADER "dsp_ffi.h"\n'
        "    OFFLINE\n"
        "  )\n"
        'elseif(DEFINED WS_MODE AND WS_MODE STREQUAL "BAD_PACKAGE")\n'
        "  rustauto_add_rust_staticlib(ws_dsp_target\n"
        '    MANIFEST_PATH "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"\n'
        '    PACKAGE "nonexistent-member"\n'
        f'    TARGET "{triple}"\n'
        '    HEADER "dsp_ffi.h"\n'
        "    OFFLINE\n"
        "  )\n"
        'elseif(DEFINED WS_MODE AND WS_MODE STREQUAL "SOURCE_WITH_PACKAGE")\n'
        "  rustauto_add_rust_staticlib(ws_dsp_target\n"
        '    SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/crates/dsp_ffi/src/lib.rs"\n'
        '    PACKAGE "dsp-ffi"\n'
        f'    TARGET "{triple}"\n'
        "  )\n"
        "else()\n"
        "  rustauto_add_rust_staticlib(ws_dsp_target\n"
        '    MANIFEST_PATH "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"\n'
        '    PACKAGE "dsp-ffi"\n'
        f'    TARGET "{triple}"\n'
        '    HEADER "dsp_ffi.h"\n'
        "    OFFLINE\n"
        "  )\n"
        "endif()\n"
        "add_executable(app main.c)\n"
        "target_link_libraries(app PRIVATE ws_dsp_target)\n",
        encoding="utf-8",
    )

    # 1. Auto-resolved workspace member directory via `cargo metadata`
    bdir_auto = tmp / "ws-build-auto"
    cargo_log = tmp / "ws-cargo-auto.log"
    cb_log = tmp / "ws-cbindgen-auto.log"
    run(
        [
            "cmake",
            "-S",
            str(proj),
            "-B",
            str(bdir_auto),
            "-DCMAKE_BUILD_TYPE=Release",
            f"-DRUSTAUTO_RUSTC={rustc_wrap}",
            f"-DRUSTAUTO_CARGO={cargo_wrap}",
            f"-DRUSTAUTO_CBINDGEN={dyn_cbindgen}",
        ]
    )
    run(
        ["cmake", "--build", str(bdir_auto)],
        env={"CARGO_WRAP_LOG": str(cargo_log), "CBINDGEN_LOG": str(cb_log)},
    )
    cargo_log_text = cargo_log.read_text(encoding="utf-8")
    assert "-p dsp-ffi" in cargo_log_text, f"missing -p dsp-ffi in cargo args: {cargo_log_text}"
    cb_log_text = cb_log.read_text(encoding="utf-8")
    expected_member = str(member_dir.resolve())
    assert f"INPUT={expected_member}" in cb_log_text, (
        f"cbindgen did not receive member crate dir {expected_member}: {cb_log_text}"
    )
    assert f"CWD={expected_member}" in cb_log_text, (
        f"cbindgen CWD was not member crate dir {expected_member}: {cb_log_text}"
    )
    assert run([str(bdir_auto / "app")]).stdout.strip() == "37"

    # 2. Explicit PACKAGE_DIR override
    bdir_dir = tmp / "ws-build-dir"
    cb_log_dir = tmp / "ws-cbindgen-dir.log"
    run(
        [
            "cmake",
            "-S",
            str(proj),
            "-B",
            str(bdir_dir),
            "-DCMAKE_BUILD_TYPE=Release",
            "-DWS_MODE=EXPLICIT_DIR",
            f"-DRUSTAUTO_RUSTC={rustc_wrap}",
            f"-DRUSTAUTO_CARGO={cargo_wrap}",
            f"-DRUSTAUTO_CBINDGEN={dyn_cbindgen}",
        ]
    )
    run(["cmake", "--build", str(bdir_dir)], env={"CBINDGEN_LOG": str(cb_log_dir)})
    assert f"INPUT={expected_member}" in cb_log_dir.read_text(encoding="utf-8")
    assert run([str(bdir_dir / "app")]).stdout.strip() == "37"

    # 3. Unknown PACKAGE with HEADER fails closed at configure time
    bad_pkg = run(
        [
            "cmake",
            "-S",
            str(proj),
            "-B",
            str(tmp / "ws-build-bad-pkg"),
            "-DWS_MODE=BAD_PACKAGE",
            f"-DRUSTAUTO_RUSTC={rustc_wrap}",
            f"-DRUSTAUTO_CARGO={cargo_wrap}",
            f"-DRUSTAUTO_CBINDGEN={dyn_cbindgen}",
        ],
        check=False,
    )
    assert bad_pkg.returncode != 0, "expected unknown PACKAGE with HEADER to fail closed"
    assert "nonexistent-member" in bad_pkg.stderr and "PACKAGE_DIR" in bad_pkg.stderr, (
        f"unexpected diagnostic for bad PACKAGE: {bad_pkg.stderr}"
    )

    # 4. PACKAGE with SOURCE fails closed at configure time
    bad_src = run(
        [
            "cmake",
            "-S",
            str(proj),
            "-B",
            str(tmp / "ws-build-bad-src"),
            "-DWS_MODE=SOURCE_WITH_PACKAGE",
            f"-DRUSTAUTO_RUSTC={rustc_wrap}",
        ],
        check=False,
    )
    assert bad_src.returncode != 0, "expected PACKAGE with SOURCE to fail closed"
    assert "PACKAGE" in bad_src.stderr and "SOURCE" in bad_src.stderr, (
        f"unexpected diagnostic for SOURCE+PACKAGE: {bad_src.stderr}"
    )


def test_cbindgen_bundled_precedence_and_overrides(tmp: pathlib.Path) -> None:
    """Verify rustauto_add_rust_staticlib prefers <RUSTAUTO_TOOLCHAIN_DIR>/bin/cbindgen
    over PATH, and honors -DRUSTAUTO_CBINDGEN and ENV{RUSTAUTO_CBINDGEN} overrides."""
    tc_root = tmp / "cbindgen-tc"
    setup_mock_toolchain(tc_root)

    decoy_bin = tmp / "decoy-path-bin"
    write_exec(
        decoy_bin / "cbindgen",
        "#!/bin/sh\necho 'decoy PATH cbindgen must not be used' >&2\nexit 99\n",
    )

    alt_dir = tmp / "alt-cbindgen-dir"
    alt_dir.mkdir(parents=True, exist_ok=True)
    alt_cbindgen = alt_dir / "cbindgen"
    shutil.copy2(tc_root / "bin" / "cbindgen", alt_cbindgen)

    proj = tmp / "cbindgen-probe"
    (proj / "crate" / "src").mkdir(parents=True)
    (proj / "crate" / "Cargo.toml").write_text(
        '[package]\nname = "rust_dsp"\nversion = "0.1.0"\nedition = "2024"\n'
        '[lib]\ncrate-type = ["staticlib"]\n',
        encoding="utf-8",
    )
    (proj / "crate" / "src" / "lib.rs").write_text("#![no_std]\n", encoding="utf-8")
    (proj / "CMakeLists.txt").write_text(
        "cmake_minimum_required(VERSION 3.20)\n"
        "project(cbindgen_probe LANGUAGES NONE)\n"
        "rustauto_add_rust_staticlib(rust_dsp\n"
        '  CRATE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/crate"\n'
        '  HEADER "rust_dsp.h"\n'
        ")\n",
        encoding="utf-8",
    )

    bundled_cbindgen = (tc_root / "bin" / "cbindgen").resolve()
    path_with_decoy = f"{decoy_bin}:{os.environ.get('PATH', '')}"

    # 1. Bundled <prefix>/bin/cbindgen beats decoy cbindgen on PATH.
    bdir_bundled = tmp / "cb-bundled"
    run(
        [
            "cmake",
            "-S",
            str(proj),
            "-B",
            str(bdir_bundled),
            f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
            f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
        ],
        env={"PATH": path_with_decoy},
    )
    cache_bundled = (bdir_bundled / "CMakeCache.txt").read_text(encoding="utf-8")
    assert f"RUSTAUTO_CBINDGEN:FILEPATH={bundled_cbindgen}" in cache_bundled, cache_bundled
    run(["cmake", "--build", str(bdir_bundled), "--target", "rust_dsp_rustauto_build"], env={"PATH": path_with_decoy})

    # 2. ENV{RUSTAUTO_CBINDGEN} file & directory overrides work.
    bdir_env_file = tmp / "cb-env-file"
    run(
        [
            "cmake",
            "-S",
            str(proj),
            "-B",
            str(bdir_env_file),
            f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
            f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
        ],
        env={"PATH": path_with_decoy, "RUSTAUTO_CBINDGEN": str(alt_cbindgen)},
    )
    cache_env_file = (bdir_env_file / "CMakeCache.txt").read_text(encoding="utf-8")
    assert f"RUSTAUTO_CBINDGEN:FILEPATH={alt_cbindgen.resolve()}" in cache_env_file

    bdir_env_dir = tmp / "cb-env-dir"
    run(
        [
            "cmake",
            "-S",
            str(proj),
            "-B",
            str(bdir_env_dir),
            f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
            f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
        ],
        env={"PATH": path_with_decoy, "RUSTAUTO_CBINDGEN": str(alt_dir)},
    )
    cache_env_dir = (bdir_env_dir / "CMakeCache.txt").read_text(encoding="utf-8")
    assert f"RUSTAUTO_CBINDGEN:FILEPATH={alt_cbindgen.resolve()}" in cache_env_dir

    # 3. Invalid ENV{RUSTAUTO_CBINDGEN} fails closed at configure time.
    bad_env = run(
        [
            "cmake",
            "-S",
            str(proj),
            "-B",
            str(tmp / "cb-env-bad"),
            f"-DCMAKE_TOOLCHAIN_FILE={CMAKE_DIR / 'tricore-rustauto.cmake'}",
            f"-DRUSTAUTO_TOOLCHAIN_DIR={tc_root}",
        ],
        env={"PATH": path_with_decoy, "RUSTAUTO_CBINDGEN": "/nonexistent/cbindgen"},
        check=False,
    )
    assert bad_env.returncode != 0 and "ENV{RUSTAUTO_CBINDGEN}" in bad_env.stderr


def main(argv: list[str] | None = None) -> int:
    num_tasks = 7
    default_jobs = _default_jobs(num_tasks)
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog=(
            f"Environment variables: {JOBS_ENV_VAR} "
            f"(positive integer overriding default worker count of {default_jobs})."
        ),
    )
    parser.add_argument(
        "-j",
        "--jobs",
        type=cli_util.positive_int,
        default=None,
        help=(
            f"Maximum concurrent worker threads "
            f"(default: {JOBS_ENV_VAR} or {default_jobs})"
        ),
    )
    args = parser.parse_args(argv)
    try:
        jobs = _resolve_jobs(args.jobs, num_tasks)
    except ValueError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2

    triple = host_triple()
    with tempfile.TemporaryDirectory(prefix="rustauto-cmake-staticlib-") as td:
        tmp = pathlib.Path(td)
        test_specs: list[tuple[str, str, Callable[[pathlib.Path], None]]] = [
            (
                "test_real_cargo_layering_and_incremental",
                "real-cargo-layering",
                lambda sub: test_real_cargo_layering_and_incremental(sub, triple),
            ),
            (
                "test_cpus_build_types_env_and_source_header",
                "cpus-build-types-env",
                lambda sub: test_cpus_build_types_env_and_source_header(sub, jobs=jobs),
            ),
            (
                "test_safety_check_fail_closed_and_warnings",
                "safety-fail-closed",
                test_safety_check_fail_closed_and_warnings,
            ),
            (
                "test_safety_check_toggle_dedup_and_real_validator",
                "safety-toggle-dedup",
                test_safety_check_toggle_dedup_and_real_validator,
            ),
            (
                "test_cargo_header_only_ffi_edit",
                "cargo-header-only-ffi",
                lambda sub: test_cargo_header_only_ffi_edit(sub, triple),
            ),
            (
                "test_workspace_package_and_cbindgen",
                "workspace-package-cbindgen",
                lambda sub: test_workspace_package_and_cbindgen(sub, triple),
            ),
            (
                "test_cbindgen_bundled_precedence_and_overrides",
                "cbindgen-bundled-precedence",
                test_cbindgen_bundled_precedence_and_overrides,
            ),
        ]

        def _make_runner(subdir: pathlib.Path, fn: Callable[[pathlib.Path], None]) -> Callable[[], None]:
            def _run() -> None:
                subdir.mkdir(parents=True, exist_ok=True)
                fn(subdir)

            return _run

        tasks = [(name, _make_runner(tmp / slug, fn)) for name, slug, fn in test_specs]
        results = _run_batch(tasks, jobs)

    failures = [res for res in results if not res.ok]
    if failures:
        for res in failures:
            sys.stderr.write(f"FAIL: {res.name}\n{res.error}\n\n")
        return 1

    print(
        "[cmake-staticlib] All Cargo layering, incremental, CPU, build-type, env, "
        "safety-check, SOURCE+HEADER, and header-only FFI edit checks passed."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
