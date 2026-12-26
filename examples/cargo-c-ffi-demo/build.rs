fn main() {
    let tc = rustauto_cc::Toolchain::from_env().expect("failed to discover RustAuto toolchain");

    tc.build()
        .file("csrc/sensor_c.c")
        .cpp_file("csrc/ctrl_cpp.cpp")
        .include("csrc")
        .header("csrc/mixed_native.h")
        .compile("mixed_native")
        .expect("failed to compile mixed_native C/C++ library");

    tc.bindgen()
        .header("csrc/mixed_native.h")
        .include("csrc")
        .allowlist_type("SensorSample")
        .allowlist_function("c_sensor_scale")
        .allowlist_function("cpp_pid_eval")
        .generate_to_out_dir("bindings.rs")
        .expect("failed to generate Rust FFI bindings from csrc/mixed_native.h");
}
