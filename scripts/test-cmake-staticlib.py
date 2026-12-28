#!/usr/bin/env python3
"""Regression tests for CMake staticlib helper & TriCore/RH850 toolchain hardening."""

import os
import pathlib
import shutil
import stat
import subprocess
import sys
import tempfile
import time

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
CMAKE_DIR = REPO_ROOT / "cmake"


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
        '  printf "%s\\n" "$0 $* [RUSTC=${RUSTC:-} RUSTFLAGS=${RUSTFLAGS:-} ENCODED=${CARGO_ENCODED_RUSTFLAGS:-}]" >> "$RUSTAUTO_LOG"\n'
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
        f'exec "{real_rustc}" "$@"\n',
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


def test_cpus_build_types_env_and_source_header(tmp: pathlib.Path) -> None:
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
    src_abs = str((proj / "crate" / "src" / "lib.rs").resolve())
    for tc, cpu, triple in cpu_matrix:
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

    # 2. Explicit target-cpu override does not duplicate target-cpu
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

    # 3. Build types: C/C++ INIT flags + Cargo profile + SOURCE opt-level
    build_types = [
        ("", False, "dev", "opt-level=0"),
        ("Debug", False, "dev", "opt-level=0"),
        ("Release", True, "release", "opt-level=2"),
        ("RelWithDebInfo", True, "release", "opt-level=2"),
        ("MinSizeRel", True, "release", "opt-level=z"),
    ]
    for tc in ("tricore-rustauto.cmake", "rh850-rustauto.cmake"):
        tc_tag = tc.split("-")[0]
        for btype, expect_release, expect_prof, expect_opt in build_types:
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
                assert "-fstack-size-section" in line, f"{tc} {bt_tag} missing -fstack-size-section: {line}"
                assert f"-ffile-prefix-map={proj}=/src" in line, f"{tc} {bt_tag} missing prefix-map: {line}"

            run(["cmake", "--build", str(bdir), "--target", "rust_dsp_rustauto_build"], env={"RUSTAUTO_LOG": str(log)})
            log_txt = log.read_text(encoding="utf-8")
            assert ("--release" in log_txt) == expect_release, f"{tc} {bt_tag} release mismatch: {log_txt}"
            assert f'profile."{expect_prof}".debug=2' in log_txt, f"{tc} {bt_tag} debuginfo profile mismatch: {log_txt}"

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
                assert f"-C {expect_opt}" in log_s_txt, f"SOURCE {bt_tag} missing -C {expect_opt}: {log_s_txt}"

    # PROFILE override on Debug build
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
    assert "--release" in log_po.read_text(encoding="utf-8"), "PROFILE release did not override Debug"

    # 4. ENV{RUSTAUTO_RUSTC} and ENV{RUSTAUTO_CARGO} discovery & validation
    alt_dir = tmp / "alt-tools"
    alt_dir.mkdir()
    alt_rustc = alt_dir / "rustc"
    alt_cargo = alt_dir / "cargo"
    shutil.copy2(tc_root / "bin" / "rustc", alt_rustc)
    shutil.copy2(tc_root / "bin" / "cargo", alt_cargo)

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


def test_safety_check_fail_closed_and_warnings(tmp: pathlib.Path) -> None:
    """Verify CMake toolchain safety-check fail-closed on explicit opt-in, warning on default fallback,
    and silent explicit opt-out when rustauto-safety-check is missing."""
    tc_root = tmp / "safety-tc"
    setup_mock_toolchain(tc_root)
    expected_bin = str(tc_root / "bin" / "rustauto-safety-check")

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


def main() -> int:
    triple = host_triple()
    with tempfile.TemporaryDirectory(prefix="rustauto-cmake-staticlib-") as td:
        tmp = pathlib.Path(td)
        test_real_cargo_layering_and_incremental(tmp, triple)
        test_cpus_build_types_env_and_source_header(tmp)
        test_safety_check_fail_closed_and_warnings(tmp)
    print("[cmake-staticlib] All Cargo layering, incremental, CPU, build-type, env, SOURCE+HEADER, and safety-check tests passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
