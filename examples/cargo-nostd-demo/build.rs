use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn resolve_toolchain_bin() -> PathBuf {
    if let Ok(dir) = env::var("RUSTAUTO_TOOLCHAIN_DIR") {
        let bin = PathBuf::from(dir).join("bin");
        if bin.join("llvm-mc").exists() || bin.join("clang").exists() {
            return bin;
        }
    }

    let rustc = PathBuf::from(env::var("RUSTC").expect("RUSTC not set"));
    if let Some(parent) = rustc.parent() {
        if parent.join("llvm-mc").exists() || parent.join("clang").exists() {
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
        bin.join("llvm-mc").exists() || bin.join("clang").exists(),
        "Could not locate llvm-mc or clang in toolchain bin directory ({}); set RUSTAUTO_TOOLCHAIN_DIR",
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
    } else if clang.exists() {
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
    } else {
        panic!(
            "Neither llvm-mc nor clang found in {}",
            tc_bin.display()
        );
    };

    assert!(
        status.success(),
        "failed to assemble startup file {} for {triple} ({cpu})",
        src.display()
    );
}

fn main() {
    println!("cargo:rerun-if-env-changed=RUSTAUTO_TOOLCHAIN_DIR");

    let target = env::var("TARGET").expect("TARGET not set");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));

    let (triple, cpu, start_rel) = match target.as_str() {
        "tricore-tc162-unknown-none-eabi" => (
            "tricore-unknown-none-eabi",
            "tc37x",
            "../../bsp/tricore-tc3xx/start_qemu.s",
        ),
        "tricore-tc18-unknown-none-eabi" => (
            "tricore-unknown-none-eabi",
            "tc49x",
            "../../bsp/tricore-tc4xx/start.s",
        ),
        "rh850-g3m-unknown-none-eabi" => (
            "rh850-unknown-none-eabi",
            "rh850g3m",
            "../../bsp/rh850-u2x/start.s",
        ),
        "rh850-g4mh-unknown-none-eabi" => (
            "rh850-unknown-none-eabi",
            "rh850g4mh",
            "../../bsp/rh850-u2x/start.s",
        ),
        other => panic!("Unsupported target for cargo-nostd-demo: {other}"),
    };

    let start_src = manifest_dir.join(start_rel);
    assert!(
        start_src.exists(),
        "Startup assembly not found at {}",
        start_src.display()
    );
    println!("cargo:rerun-if-changed={}", start_src.display());

    let tc_bin = resolve_toolchain_bin();
    let start_obj = out_dir.join("start.o");
    assemble_startup(&tc_bin, triple, cpu, &start_src, &start_obj);

    println!("cargo:rustc-link-arg={}", start_obj.display());
}
