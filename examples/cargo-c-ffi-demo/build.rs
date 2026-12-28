use std::env;
use std::error::Error;
use std::fs;
use std::path::PathBuf;

const FALLBACK_BINDINGS: &str = r#"#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct SensorSample {
    pub raw: i32,
    pub gain: i32,
}

unsafe extern "C" {
    pub fn c_sensor_scale(s: SensorSample, bias_out: *mut i32) -> i32;
    pub fn cpp_pid_eval(e0: i32, e1: i32) -> i32;
}
"#;

fn main() -> Result<(), Box<dyn Error>> {
    let tc = rustauto_cc::Toolchain::from_env()?;

    tc.build()
        .file("csrc/sensor_c.c")
        .cpp_file("csrc/ctrl_cpp.cpp")
        .include("csrc")
        .header("csrc/mixed_native.h")
        .export_compile_commands(true)
        .compile("mixed_native")?;

    match tc
        .bindgen()
        .header("csrc/mixed_native.h")
        .include("csrc")
        .allowlist_type("SensorSample")
        .allowlist_function("c_sensor_scale")
        .allowlist_function("cpp_pid_eval")
        .generate_to_out_dir("bindings.rs")
    {
        Ok(_) => {}
        Err(rustauto_cc::Error::BindgenNotFound { .. }) => {
            let out_dir = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR not set")?);
            fs::write(out_dir.join("bindings.rs"), FALLBACK_BINDINGS)?;
        }
        Err(err) => return Err(err.into()),
    }

    Ok(())
}
