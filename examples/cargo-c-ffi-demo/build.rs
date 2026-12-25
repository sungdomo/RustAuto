use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn resolve_toolchain_bin() -> PathBuf {
    if let Ok(dir) = env::var("RUSTAUTO_TOOLCHAIN_DIR") {
        let bin = PathBuf::from(dir).join("bin");
        if bin.join("clang").exists() {
            return bin;
        }
    }

    let rustc = PathBuf::from(env::var("RUSTC").expect("RUSTC not set"));
    if let Some(parent) = rustc.parent() {
        if parent.join("clang").exists() {
            return parent.to_path_buf();
        }
    }

    let out = Command::new(&rustc)
        .args(["--print", "sysroot"])
        .output()
        .expect("failed to query rustc sysroot");
    assert!(
        out.status.success(),
        "rustc --print sysroot failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let sysroot = String::from_utf8(out.stdout)
        .expect("non-UTF-8 rustc sysroot")
        .trim()
        .to_string();
    let bin = PathBuf::from(&sysroot).join("bin");
    assert!(
        bin.join("clang").exists(),
        "Could not locate clang in toolchain bin directory ({}); set RUSTAUTO_TOOLCHAIN_DIR",
        bin.display()
    );
    bin
}

fn assemble_startup(tc_bin: &Path, triple: &str, cpu: &str, src: &Path, dst: &Path) {
    let llvm_mc = tc_bin.join("llvm-mc");
    let clang = tc_bin.join("clang");

    let status = if llvm_mc.exists() {
        Command::new(&llvm_mc)
            .args([
                &format!("-triple={triple}"),
                &format!("-mcpu={cpu}"),
                "-filetype=obj",
            ])
            .arg(src)
            .arg("-o")
            .arg(dst)
            .status()
            .expect("failed to invoke llvm-mc")
    } else {
        Command::new(&clang)
            .args([
                &format!("--target={triple}"),
                &format!("-mcpu={cpu}"),
                "-c",
            ])
            .arg(src)
            .arg("-o")
            .arg(dst)
            .status()
            .expect("failed to invoke clang")
    };

    assert!(
        status.success(),
        "failed to assemble startup file {} for {triple} ({cpu})",
        src.display()
    );
}

fn main() {
    println!("cargo:rerun-if-changed=csrc/sensor_c.c");
    println!("cargo:rerun-if-changed=csrc/ctrl_cpp.cpp");
    println!("cargo:rerun-if-env-changed=RUSTAUTO_TOOLCHAIN_DIR");

    let target = env::var("TARGET").expect("TARGET not set");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));

    let (clang_triple, cpu, start_rel) = match target.as_str() {
        t if t.starts_with("tricore-tc162") => (
            "tricore-unknown-none-eabi",
            "tc37x",
            "../../bsp/tricore-tc3xx/start_qemu.s",
        ),
        t if t.starts_with("tricore-tc18") => (
            "tricore-unknown-none-eabi",
            "tc49x",
            "../../bsp/tricore-tc4xx/start.s",
        ),
        t if t.starts_with("rh850-g3m") => (
            "rh850-unknown-none-eabi",
            "rh850g3m",
            "../../bsp/rh850-u2x/start.s",
        ),
        t if t.starts_with("rh850-g4mh") => (
            "rh850-unknown-none-eabi",
            "rh850g4mh",
            "../../bsp/rh850-u2x/start.s",
        ),
        other => panic!("Unsupported target for cargo-c-ffi-demo: {other}"),
    };

    let start_src = manifest_dir.join(start_rel);
    assert!(
        start_src.exists(),
        "Startup assembly not found at {}",
        start_src.display()
    );
    println!("cargo:rerun-if-changed={}", start_src.display());

    let tc_bin = resolve_toolchain_bin();
    let clang = tc_bin.join("clang");
    let clangxx = tc_bin.join("clang++");
    let llvm_ar = tc_bin.join("llvm-ar");

    let start_obj = out_dir.join("start.o");
    assemble_startup(&tc_bin, clang_triple, cpu, &start_src, &start_obj);

    let obj_c = out_dir.join("sensor_c.o");
    let obj_cpp = out_dir.join("ctrl_cpp.o");
    let lib_a = out_dir.join("libmixed_native.a");

    let st_c = Command::new(&clang)
        .args([
            &format!("--target={clang_triple}"),
            &format!("-mcpu={cpu}"),
            "-ffreestanding",
            "-O2",
            "-g",
            "-Wall",
            "-Werror",
            "-c",
            "csrc/sensor_c.c",
            "-o",
        ])
        .arg(&obj_c)
        .status()
        .expect("failed to invoke clang");
    assert!(st_c.success(), "clang failed for sensor_c.c");

    let st_cpp = Command::new(&clangxx)
        .args([
            &format!("--target={clang_triple}"),
            &format!("-mcpu={cpu}"),
            "-std=c++17",
            "-ffreestanding",
            "-fno-exceptions",
            "-fno-rtti",
            "-O2",
            "-g",
            "-Wall",
            "-Werror",
            "-c",
            "csrc/ctrl_cpp.cpp",
            "-o",
        ])
        .arg(&obj_cpp)
        .status()
        .expect("failed to invoke clang++");
    assert!(st_cpp.success(), "clang++ failed for ctrl_cpp.cpp");

    let st_ar = Command::new(&llvm_ar)
        .arg("rcsD")
        .arg(&lib_a)
        .arg(&obj_c)
        .arg(&obj_cpp)
        .status()
        .expect("failed to invoke llvm-ar");
    assert!(st_ar.success(), "llvm-ar failed");

    println!("cargo:rustc-link-arg={}", start_obj.display());
    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=mixed_native");
}
