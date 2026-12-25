use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=csrc/sensor_c.c");
    println!("cargo:rerun-if-changed=csrc/ctrl_cpp.cpp");

    let target = env::var("TARGET").expect("TARGET not set");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));

    let tc_bin = if let Ok(dir) = env::var("RUSTAUTO_TOOLCHAIN_DIR") {
        PathBuf::from(dir).join("bin")
    } else {
        let rustc = PathBuf::from(env::var("RUSTC").expect("RUSTC not set"));
        let rustc_parent = rustc.parent().filter(|p| !p.as_os_str().is_empty());
        if let Some(dir) = rustc_parent {
            dir.to_path_buf()
        } else {
            let cargo = PathBuf::from(env::var("CARGO").expect("CARGO not set"));
            cargo
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .expect("cargo parent dir")
                .to_path_buf()
        }
    };

    let (clang_triple, cpu) = match target.as_str() {
        t if t.starts_with("tricore-tc162") => ("tricore-unknown-none-eabi", "tc37x"),
        t if t.starts_with("tricore-tc18") => ("tricore-unknown-none-eabi", "tc49x"),
        t if t.starts_with("rh850-g3m") => ("rh850-unknown-none-eabi", "rh850g3m"),
        t if t.starts_with("rh850-g4mh") => ("rh850-unknown-none-eabi", "rh850g4mh"),
        other => panic!("Unsupported target for cargo-c-ffi-demo: {other}"),
    };

    let clang = tc_bin.join("clang");
    let clangxx = tc_bin.join("clang++");
    let llvm_ar = tc_bin.join("llvm-ar");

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

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=mixed_native");
}
