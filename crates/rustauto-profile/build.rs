use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();

    // Bare-metal targets link against the toolchain's `libclang_rt.profile.a`.
    if target_os == "none"
        || target_os == "rustauto"
        || target_arch == "tricore"
        || target_arch == "rh850"
    {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");
    let runtime_c = repo_root.join("runtime").join("c");
    let prof_c = runtime_c.join("src").join("profile_baremetal.c");
    let host_c = manifest_dir.join("tests").join("host_sections.c");

    println!("cargo:rerun-if-changed={}", prof_c.display());
    println!(
        "cargo:rerun-if-changed={}",
        runtime_c
            .join("include")
            .join("rustauto_profile.h")
            .display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        runtime_c.join("src").join("rustauto_lock.h").display()
    );
    println!("cargo:rerun-if-changed={}", host_c.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let ar = env::var("AR").unwrap_or_else(|_| "ar".to_string());

    let prof_o = out_dir.join("profile_baremetal.o");
    let host_o = out_dir.join("host_sections.o");
    let lib_a = out_dir.join("librustauto_profile_host_test.a");

    let compile = |src: &PathBuf, obj: &PathBuf| {
        let status = Command::new(&cc)
            .args([
                "-std=c11",
                "-O2",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-DRUSTAUTO_PROFILE_TEST_HOOKS=1",
                "-I",
                runtime_c.join("include").to_str().unwrap(),
                "-I",
                runtime_c.join("src").to_str().unwrap(),
                "-c",
                src.to_str().unwrap(),
                "-o",
                obj.to_str().unwrap(),
            ])
            .status()
            .expect("failed to invoke C compiler for host profile runtime tests");
        assert!(status.success(), "failed to compile {}", src.display());
    };

    compile(&prof_c, &prof_o);
    compile(&host_c, &host_o);

    let status = Command::new(&ar)
        .args([
            "rcs",
            lib_a.to_str().unwrap(),
            prof_o.to_str().unwrap(),
            host_o.to_str().unwrap(),
        ])
        .status()
        .expect("failed to invoke ar for host profile runtime tests");
    assert!(status.success(), "failed to archive {}", lib_a.display());

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=rustauto_profile_host_test");
}
