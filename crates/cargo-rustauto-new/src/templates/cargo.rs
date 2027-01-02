use super::*;
use crate::ResolvedAssets;
use rustauto_targets::Architecture;
use rustauto_targets::catalog::CatalogTarget;
use std::path::Path;

pub fn render_clang_tidy() -> &'static str {
    r#"# Starter RustAuto automotive safety clang-tidy configuration.
# Derived from cmake/clang-tidy/cpp17-automotive.clang-tidy (clang-tidy
# automatically scopes C++-only checks to C++ translation units).
---
Checks: >
  -*,
  cert-*,
  bugprone-*,
  clang-analyzer-*,
  cppcoreguidelines-*,
  hicpp-*,
  -clang-analyzer-osx.*,
  -clang-analyzer-fuchsia.*,
  -clang-analyzer-webkit.*,
  -clang-analyzer-optin.osx.*,
  -clang-analyzer-optin.mpi.*,
  -clang-analyzer-optin.performance.GCDAntipattern,
  -bugprone-easily-swappable-parameters,
  -bugprone-reserved-identifier,
  -cert-dcl37-c,
  -cert-dcl51-cpp,
  -cppcoreguidelines-avoid-c-arrays,
  -cppcoreguidelines-avoid-magic-numbers,
  -cppcoreguidelines-avoid-non-const-global-variables,
  -cppcoreguidelines-macro-usage,
  -cppcoreguidelines-owning-memory,
  -cppcoreguidelines-pro-bounds-array-to-pointer-decay,
  -cppcoreguidelines-pro-bounds-pointer-arithmetic,
  -cppcoreguidelines-pro-type-reinterpret-cast,
  -cppcoreguidelines-pro-type-vararg,
  -hicpp-avoid-c-arrays,
  -hicpp-braces-around-statements,
  -hicpp-no-array-decay,
  -hicpp-no-assembler,
  -hicpp-uppercase-literal-suffix,
  -hicpp-vararg
WarningsAsErrors: '*'
SystemHeaders: false
FormatStyle: none
...
"#
}

pub(super) fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub fn sanitize_cmake_ident(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for (idx, ch) in name.chars().enumerate() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            if idx == 0 && ch.is_ascii_digit() {
                out.push('_');
            }
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "rustauto_app".to_string()
    } else {
        out
    }
}

pub const AUTOMOTIVE_NOSTD_CLIPPY_LINTS: &str = r#"[lints.clippy]
panic = "deny"
unwrap_used = "deny"
expect_used = "deny"
indexing_slicing = "deny"
unreachable = "deny"
unimplemented = "deny"
todo = "deny"
cast_possible_truncation = "deny"
cast_sign_loss = "deny"
cast_possible_wrap = "deny"
cast_lossless = "deny"
float_cmp = "deny"
undocumented_unsafe_blocks = "deny"
multiple_unsafe_ops_per_block = "deny"
fn_to_numeric_cast_any = "deny"
ptr_as_ptr = "deny"
transmute_ptr_to_ptr = "deny"
mem_forget = "deny"
large_stack_arrays = "deny"
empty_loop = "deny"
"#;

pub const fn multicore_hal_max_cores(target: &CatalogTarget) -> usize {
    match target.arch {
        Architecture::TriCore => 6,
        Architecture::Rh850 => 4,
    }
}

pub const fn multicore_hal_bringup_feature(target: &CatalogTarget, cores: usize) -> &'static str {
    if cores >= multicore_hal_max_cores(target) {
        "bringup-flash-smp"
    } else {
        "bringup-flash"
    }
}

pub fn render_cargo_toml(
    package_name: &str,
    template: TemplateKind,
    target: &CatalogTarget,
    rustauto_cc_path: Option<&Path>,
    rustauto_bmhd_path: Option<&Path>,
    rustauto_hal_dep: Option<(&str, &Path, &str)>,
) -> String {
    let is_std = target.os == "rustauto";
    let mut out = format!(
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        escape_quoted(package_name)
    );

    if rustauto_bmhd_path.is_some() || rustauto_hal_dep.is_some() {
        out.push_str("\n[dependencies]\n");
        if let Some(bmhd_path) = rustauto_bmhd_path {
            out.push_str(&format!(
                "rustauto-bmhd = {{ path = \"{}\" }}\n",
                escape_quoted(&path_str(bmhd_path))
            ));
        }
        if let Some((hal_crate, hal_path, hal_feature)) = rustauto_hal_dep {
            out.push_str(&format!(
                "{hal_crate} = {{ path = \"{}\", features = [\"{hal_feature}\"] }}\n",
                escape_quoted(&path_str(hal_path))
            ));
        }
    }

    if template == TemplateKind::CFfi
        && let Some(cc_path) = rustauto_cc_path
    {
        out.push_str(&format!(
            "\n[build-dependencies]\nrustauto-cc = {{ path = \"{}\" }}\n",
            escape_quoted(&path_str(cc_path))
        ));
    }

    if is_std {
        out.push_str(
            "\n[profile.dev]\npanic = \"unwind\"\n\n[profile.release]\nopt-level = \"z\"\npanic = \"unwind\"\nlto = \"fat\"\n",
        );
    } else {
        let opt = if template == TemplateKind::CFfi {
            "2"
        } else {
            "\"z\""
        };
        out.push_str(&format!(
            "\n[profile.dev]\npanic = \"abort\"\n\n[profile.release]\nopt-level = {opt}\npanic = \"abort\"\nlto = false\noverflow-checks = true\n\n{AUTOMOTIVE_NOSTD_CLIPPY_LINTS}"
        ));
    }

    out
}

pub fn render_rust_toolchain_toml(rustup_toolchain: &str) -> String {
    format!(
        "[toolchain]\nchannel = \"{}\"\n",
        escape_quoted(rustup_toolchain)
    )
}

fn render_cargo_config_target_section(
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
    map_stem: Option<&str>,
    emit_linker_map: bool,
) -> String {
    let bsp = select_bsp(target, cpu, board);
    let is_std = target.os == "rustauto";
    let mut out = format!("[target.{}]\n", target.triple);

    if board == BoardMode::Qemu && target.arch == Architecture::TriCore {
        out.push_str(&format!("runner = \"rustauto-runner --cpu {cpu}\"\n"));
    } else if board == BoardMode::Iss && target.arch == Architecture::Rh850 {
        out.push_str(&format!(
            "runner = \"rustauto-runner --backend renesas-iss --cpu {cpu}\"\n"
        ));
    }

    let map_flags = if emit_linker_map {
        let stem = escape_quoted(map_stem.unwrap_or(target.triple));
        format!("  \"-C\", \"link-arg=-Map={stem}.map\",\n  \"-C\", \"link-arg=--cref\",\n")
    } else {
        String::new()
    };

    if is_std {
        if bsp.needs_custom_link {
            let ld_path = assets.bsp_dir.join(bsp.bsp_subdir).join(bsp.linker_script);
            out.push_str(&format!(
                "# Custom {} linker script override (sysroot crt0/libc/libunwind linked automatically)\nrustflags = [\n  \"-C\", \"link-arg=-T{}\",\n  \"-C\", \"link-arg=--print-memory-usage\",\n{map_flags}]\n",
                board.as_str(),
                escape_quoted(&path_str(&ld_path))
            ));
        } else {
            out.push_str(&format!(
                "# *-unknown-rustauto-eabi links sysroot crt0.o, libc/libm/libunwind, and default.ld automatically.\nrustflags = [\n  \"-C\", \"link-arg=--print-memory-usage\",\n{map_flags}]\n"
            ));
        }
    } else if bsp.needs_custom_link {
        let ld_path = assets.bsp_dir.join(bsp.bsp_subdir).join(bsp.linker_script);
        let start_path = assets.bsp_dir.join(bsp.bsp_subdir).join(bsp.start_asm);
        out.push_str(&format!(
            "# {} board mode: links {} and startup assembled from {} via build.rs\nrustflags = [\n  \"-C\", \"link-arg=-T{}\",\n  \"-C\", \"link-arg=--print-memory-usage\",\n{map_flags}  \"-Z\", \"emit-stack-sizes\",\n  \"--remap-path-prefix=.=/src\",\n]\n",
            board.as_str(),
            bsp.linker_script,
            sanitize_comment(&path_str(&start_path)),
            escape_quoted(&path_str(&ld_path))
        ));
    } else {
        out.push_str(&format!(
            "rustflags = [\n  \"-C\", \"link-arg=-Tdefault.ld\",\n  \"-C\", \"link-arg=-l:start.o\",\n  \"-C\", \"link-arg=--print-memory-usage\",\n{map_flags}  \"-Z\", \"emit-stack-sizes\",\n  \"--remap-path-prefix=.=/src\",\n]\n"
        ));
    }

    out
}

pub fn render_cargo_config(
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    render_cargo_config_with_options(target, cpu, board, assets, None, true)
}

pub fn render_cargo_config_with_options(
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
    map_stem: Option<&str>,
    emit_linker_map: bool,
) -> String {
    let target_section =
        render_cargo_config_target_section(target, cpu, board, assets, map_stem, emit_linker_map);
    format!(
        "[build]\ntarget = \"{}\"\n\n{target_section}",
        target.triple
    )
}

pub fn render_workspace_root_cargo_toml(rustauto_bmhd_path: Option<&Path>, cores: usize) -> String {
    let mut members = vec!["\"crates/core\"".to_string()];
    if cores > 1 {
        for idx in 0..cores {
            members.push(format!("\"crates/core{idx}\""));
        }
    } else {
        members.push("\"crates/firmware\"".to_string());
    }
    let members_body = members
        .iter()
        .map(|m| format!("    {m},"))
        .collect::<Vec<_>>()
        .join("\n");

    let mut out = format!(
        r#"[workspace]
resolver = "2"
members = [
{members_body}
]
default-members = [
    "crates/core",
]

[workspace.package]
version = "0.1.0"
edition = "2024"
"#
    );

    if let Some(bmhd_path) = rustauto_bmhd_path {
        out.push_str(&format!(
            "\n[workspace.dependencies]\nrustauto-bmhd = {{ path = \"{}\" }}\n",
            escape_quoted(&path_str(bmhd_path))
        ));
    }

    out.push_str(
        r#"
[profile.release]
opt-level = "z"
panic = "abort"
lto = false
overflow-checks = true

"#,
    );
    out.push_str(
        &AUTOMOTIVE_NOSTD_CLIPPY_LINTS.replace("[lints.clippy]", "[workspace.lints.clippy]"),
    );

    out
}

pub fn render_workspace_core_cargo_toml(package_name: &str) -> String {
    let core_pkg = workspace_core_package_name(package_name);
    format!(
        r#"[package]
name = "{}"
version.workspace = true
edition.workspace = true

[lints]
workspace = true
"#,
        escape_quoted(&core_pkg)
    )
}

pub fn render_workspace_firmware_cargo_toml(
    package_name: &str,
    core_index: Option<usize>,
    include_bmhd: bool,
) -> String {
    let core_pkg = workspace_core_package_name(package_name);
    let fw_pkg = workspace_firmware_package_name(package_name, core_index);
    let bmhd_dep = if include_bmhd {
        "rustauto-bmhd = { workspace = true }\n"
    } else {
        ""
    };
    format!(
        r#"[package]
name = "{fw_pkg}"
version.workspace = true
edition.workspace = true

[[bin]]
name = "{fw_pkg}"
path = "src/main.rs"
test = false

[dependencies]
{core_pkg} = {{ path = "../core" }}
{bmhd_dep}
[lints]
workspace = true
"#,
        fw_pkg = escape_quoted(&fw_pkg),
        core_pkg = escape_quoted(&core_pkg),
    )
}

pub fn render_workspace_cargo_config(
    package_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
    cores: usize,
) -> String {
    render_workspace_cargo_config_with_options(
        package_name,
        target,
        cpu,
        board,
        assets,
        cores,
        true,
    )
}

pub fn render_workspace_cargo_config_with_options(
    package_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
    cores: usize,
    emit_linker_map: bool,
) -> String {
    let primary_fw = workspace_primary_firmware_package_name(package_name, cores);
    let escaped_primary = escape_quoted(&primary_fw);
    let triple = target.triple;

    let mut out = String::from(
        "# No global [build] target so plain `cargo test` runs on the host.\n\
# Use the [alias] commands below (or pass `--target <triple>`) for firmware builds.\n\n\
[alias]\n",
    );
    out.push_str(&format!(
        "build-fw = \"build -p {escaped_primary} --target {triple}\"\n"
    ));
    out.push_str(&format!(
        "build-fw-release = \"build -p {escaped_primary} --target {triple} --release\"\n"
    ));
    out.push_str(&format!(
        "run-fw = \"run -p {escaped_primary} --target {triple}\"\n"
    ));
    out.push_str(&format!(
        "clippy-fw = \"clippy -p {escaped_primary} --target {triple}\"\n"
    ));
    if cores > 1 {
        for idx in 0..cores {
            let core_pkg = escape_quoted(&workspace_firmware_package_name(package_name, Some(idx)));
            out.push_str(&format!(
                "build-core{idx} = \"build -p {core_pkg} --target {triple}\"\n"
            ));
        }
    }
    out.push('\n');
    out.push_str(&render_cargo_config_target_section(
        target,
        cpu,
        board,
        assets,
        Some(&primary_fw),
        emit_linker_map,
    ));
    out
}

pub(crate) fn resolve_bsp_root(bsp_dir: &Path) -> Result<&Path, String> {
    if bsp_dir.as_os_str().is_empty() {
        return Err("invalid resolved bsp_dir: path is empty".to_string());
    }
    match bsp_dir.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => Ok(parent),
        Some(_) => Ok(Path::new(".")),
        None => Err(format!(
            "invalid resolved bsp_dir '{}': cannot determine parent directory",
            bsp_dir.display()
        )),
    }
}

pub(super) struct BspAssemblySnippets {
    locate_fn: String,
    assemble_block: String,
}

pub(super) fn render_bsp_assembly_snippets(
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> BspAssemblySnippets {
    let bsp = select_bsp(target, cpu, board);
    let start_s = assets.bsp_dir.join(bsp.bsp_subdir).join(bsp.start_asm);
    let bsp_root = resolve_bsp_root(&assets.bsp_dir).unwrap_or(Path::new("."));
    let bsp_common = assets.bsp_dir.join("common");
    let prefix_bin = assets.prefix_dir.join("bin");
    let ccrh_flag = if target.abi == "ccrh" {
        "    cmd.arg(\"-defsym=RH850_CCRH=1\");\n"
    } else {
        ""
    };

    let locate_fn = format!(
        r#"fn locate_llvm_mc() -> PathBuf {{
    if let Ok(explicit) = env::var("LLVM_MC")
        && !explicit.is_empty()
    {{
        return PathBuf::from(explicit);
    }}
    if let Ok(tc_dir) = env::var("RUSTAUTO_TOOLCHAIN_DIR")
        && !tc_dir.is_empty()
    {{
        let candidate = PathBuf::from(tc_dir).join("bin").join("llvm-mc");
        if candidate.is_file() {{
            return candidate;
        }}
    }}
    if let Ok(rustc) = env::var("RUSTC")
        && let Some(bin_dir) = PathBuf::from(rustc).parent()
    {{
        let candidate = bin_dir.join("llvm-mc");
        if candidate.is_file() {{
            return candidate;
        }}
    }}
    let staged = PathBuf::from("{prefix_bin}").join("llvm-mc");
    if staged.is_file() {{
        return staged;
    }}
    PathBuf::from("llvm-mc")
}}"#,
        prefix_bin = escape_rust_string(&path_str(&prefix_bin)),
    );

    let assemble_block = format!(
        r#"    let start_src = "{start_s}";
    let bsp_root = "{bsp_root}";
    let bsp_common = "{bsp_common}";
    println!("cargo:rerun-if-changed={{start_src}}");
    println!("cargo:rerun-if-changed={{bsp_common}}");
    println!("cargo:rerun-if-env-changed=LLVM_MC");
    println!("cargo:rerun-if-env-changed=RUSTAUTO_TOOLCHAIN_DIR");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR not set")?);
    let start_obj = out_dir.join("start_bsp.o");

    let llvm_mc = locate_llvm_mc();
    let mut cmd = Command::new(&llvm_mc);
    cmd.arg("-triple={llvm_target}")
        .arg("-mcpu={cpu}")
        .arg("-I")
        .arg(bsp_root)
        .arg("-I")
        .arg(bsp_common);
{ccrh_flag}    cmd.arg("-filetype=obj")
        .arg(start_src)
        .arg("-o")
        .arg(&start_obj);

    let status = cmd
        .status()
        .map_err(|e| format!("failed to run {{}}: {{e}}", llvm_mc.display()))?;
    if !status.success() {{
        return Err(
            format!("llvm-mc failed assembling {{start_src}} with status {{status}}").into(),
        );
    }}

    println!("cargo:rustc-link-arg={{}}", start_obj.display());"#,
        start_s = escape_rust_string(&path_str(&start_s)),
        bsp_root = escape_rust_string(&path_str(bsp_root)),
        bsp_common = escape_rust_string(&path_str(&bsp_common)),
        llvm_target = target.llvm_target,
        cpu = cpu,
        ccrh_flag = ccrh_flag,
    );

    BspAssemblySnippets {
        locate_fn,
        assemble_block,
    }
}

pub fn render_bsp_build_rs(
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    let snippets = render_bsp_assembly_snippets(target, cpu, board, assets);

    format!(
        r#"use std::env;
use std::error::Error;
use std::path::PathBuf;
use std::process::Command;

{locate_fn}

fn main() -> Result<(), Box<dyn Error>> {{
{assemble_block}
    Ok(())
}}
"#,
        locate_fn = snippets.locate_fn,
        assemble_block = snippets.assemble_block,
    )
}

pub fn render_c_ffi_build_rs(
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    let bsp = select_bsp(target, cpu, board);
    let is_std = target.os == "rustauto";
    let (extra_imports, locate_fn_section, bsp_assembly) = if !is_std && bsp.needs_custom_link {
        let start_s = assets.bsp_dir.join(bsp.bsp_subdir).join(bsp.start_asm);
        let snippets = render_bsp_assembly_snippets(target, cpu, board, assets);
        (
            "use std::env;\nuse std::path::PathBuf;\nuse std::process::Command;\n",
            format!("\n{}\n", snippets.locate_fn),
            format!(
                "\n    // Assemble physical BSP startup ({})\n{}\n",
                sanitize_comment(&path_str(&start_s)),
                snippets.assemble_block
            ),
        )
    } else {
        ("", String::new(), String::new())
    };

    format!(
        r##"{extra_imports}use std::error::Error;
{locate_fn_section}
fn main() -> Result<(), Box<dyn Error>> {{
    let tc = rustauto_cc::Toolchain::from_env()?;

    tc.build()
        .file("csrc/native_c.c")
        .cpp_file("csrc/native_cpp.cpp")
        .include("csrc")
        .header("csrc/native.h")
        .export_compile_commands(true)
        .compile("native_drivers")?;

    tc.bindgen()
        .header("csrc/native.h")
        .include("csrc")
        .allowlist_type("SensorSample")
        .allowlist_function("c_sensor_scale")
        .allowlist_function("cpp_pid_eval")
        .generate_to_out_dir("bindings.rs")?;
{bsp_assembly}
    Ok(())
}}
"##
    )
}
