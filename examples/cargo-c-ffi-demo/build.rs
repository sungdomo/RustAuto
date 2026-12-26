use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

struct RustAutoToolchain {
    bin_dir: Option<PathBuf>,
    clang_triple: &'static str,
    cpu: &'static str,
    extra_flags: &'static [&'static str],
}

impl RustAutoToolchain {
    const TARGET_MAP: &'static [(&'static str, &'static str, &'static str, &'static [&'static str])] =
        &[
            ("tricore-tc162", "tricore-unknown-none-eabi", "tc37x", &[]),
            ("tricore-tc18", "tricore-unknown-none-eabi", "tc49x", &[]),
            (
                "rh850-g3m-unknown-none-ccrh",
                "rh850-unknown-none-eabi",
                "rh850g3m",
                &["-mabi=ccrh"],
            ),
            (
                "rh850-g4mh-unknown-none-ccrh",
                "rh850-unknown-none-eabi",
                "rh850g4mh",
                &["-mabi=ccrh"],
            ),
            ("rh850-g3m", "rh850-unknown-none-eabi", "rh850g3m", &[]),
            ("rh850-g4mh", "rh850-unknown-none-eabi", "rh850g4mh", &[]),
        ];

    fn discover(target: &str) -> Self {
        let &(_, clang_triple, cpu, extra_flags) = Self::TARGET_MAP
            .iter()
            .find(|&&(prefix, _, _, _)| target.starts_with(prefix))
            .unwrap_or_else(|| panic!("Unsupported target for cargo-c-ffi-demo: {target}"));

        Self {
            bin_dir: Self::resolve_bin_dir(),
            clang_triple,
            cpu,
            extra_flags,
        }
    }

    fn resolve_bin_dir() -> Option<PathBuf> {
        if let Ok(dir) = env::var("RUSTAUTO_TOOLCHAIN_DIR") {
            return Some(PathBuf::from(dir).join("bin"));
        }
        if let Ok(rustc) = env::var("RUSTC") {
            let rustc_path = PathBuf::from(&rustc);
            if let Some(parent) = rustc_path.parent() {
                if parent.join("clang").is_file() {
                    return Some(parent.to_path_buf());
                }
            }
            if let Ok(out) = Command::new(&rustc_path).args(["--print", "sysroot"]).output() {
                if out.status.success() {
                    let sysroot = String::from_utf8_lossy(&out.stdout);
                    let bin = PathBuf::from(sysroot.trim()).join("bin");
                    if bin.join("clang").is_file() {
                        return Some(bin);
                    }
                }
            }
        }
        None
    }

    fn tool(&self, name: &str) -> PathBuf {
        match &self.bin_dir {
            Some(dir) => dir.join(name),
            None => PathBuf::from(name),
        }
    }

    fn compile(&self, compiler: &str, flags: &[&str], src: &str, out: &Path) {
        let status = Command::new(self.tool(compiler))
            .arg(format!("--target={}", self.clang_triple))
            .arg(format!("-mcpu={}", self.cpu))
            .args(self.extra_flags)
            .args(flags)
            .args(["-ffreestanding", "-O2", "-g", "-Wall", "-Werror", "-c", src, "-o"])
            .arg(out)
            .status()
            .unwrap_or_else(|e| panic!("failed to invoke {compiler}: {e}"));
        assert!(status.success(), "{compiler} failed for {src}");
    }

    fn archive(&self, out: &Path, objs: &[&Path]) {
        let status = Command::new(self.tool("llvm-ar"))
            .arg("rcsD")
            .arg(out)
            .args(objs)
            .status()
            .expect("failed to invoke llvm-ar");
        assert!(status.success(), "llvm-ar failed");
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=RUSTAUTO_TOOLCHAIN_DIR");
    println!("cargo:rerun-if-changed=csrc/sensor_c.c");
    println!("cargo:rerun-if-changed=csrc/ctrl_cpp.cpp");

    let target = env::var("TARGET").expect("TARGET not set");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let tc = RustAutoToolchain::discover(&target);

    let obj_c = out_dir.join("sensor_c.o");
    let obj_cpp = out_dir.join("ctrl_cpp.o");
    let lib_a = out_dir.join("libmixed_native.a");

    tc.compile("clang", &[], "csrc/sensor_c.c", &obj_c);
    tc.compile(
        "clang++",
        &["-std=c++17", "-fno-exceptions", "-fno-rtti"],
        "csrc/ctrl_cpp.cpp",
        &obj_cpp,
    );
    tc.archive(&lib_a, &[&obj_c, &obj_cpp]);

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=mixed_native");
}
