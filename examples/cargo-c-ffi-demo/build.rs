use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let tc = rustauto_cc::Toolchain::from_env()?;

    tc.build()
        .file("csrc/sensor_c.c")
        .cpp_file("csrc/ctrl_cpp.cpp")
        .include("csrc")
        .header("csrc/mixed_native.h")
        .export_compile_commands(true)
        .compile("mixed_native")?;

    tc.bindgen()
        .header("csrc/mixed_native.h")
        .include("csrc")
        .allowlist_type("SensorSample")
        .allowlist_function("c_sensor_scale")
        .allowlist_function("cpp_pid_eval")
        .generate_to_out_dir("bindings.rs")?;

    Ok(())
}
