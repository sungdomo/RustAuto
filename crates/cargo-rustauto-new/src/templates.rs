use crate::{BoardMode, ResolvedAssets, TemplateKind};
use rustauto_targets::catalog::CatalogTarget;
use rustauto_targets::{Architecture, CpuProfile};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuDebuggerDevice {
    pub arch_label: &'static str,
    pub device_name: &'static str,
    pub ude_core: &'static str,
    pub winidea_core: &'static str,
    pub ude_interface: &'static str,
    pub t32_banner: &'static str,
}

pub fn resolve_cpu_debugger_device(cpu_profile: CpuProfile, cpu: &str) -> CpuDebuggerDevice {
    match (cpu_profile, cpu) {
        (CpuProfile::Tc162, "tc27x") => CpuDebuggerDevice {
            arch_label: "TriCore",
            device_name: "TC277TP",
            ude_core: "Core0",
            winidea_core: "CPU0",
            ude_interface: "DAS / UAD2pro",
            t32_banner: "Infineon AURIX TC3xx (TC1.6.2)",
        },
        (CpuProfile::Tc162, "tc39x") => CpuDebuggerDevice {
            arch_label: "TriCore",
            device_name: "TC397XP",
            ude_core: "Core0",
            winidea_core: "CPU0",
            ude_interface: "DAS / UAD2pro",
            t32_banner: "Infineon AURIX TC3xx (TC1.6.2)",
        },
        (CpuProfile::Tc162, _) => CpuDebuggerDevice {
            arch_label: "TriCore",
            device_name: "TC377TP",
            ude_core: "Core0",
            winidea_core: "CPU0",
            ude_interface: "DAS / UAD2pro",
            t32_banner: "Infineon AURIX TC3xx (TC1.6.2)",
        },
        (CpuProfile::Tc18, "tc49x") => CpuDebuggerDevice {
            arch_label: "TriCore",
            device_name: "TC499XE",
            ude_core: "Core0",
            winidea_core: "CPU0",
            ude_interface: "DAS / UAD2next",
            t32_banner: "Infineon AURIX TC4xx (TC1.8)",
        },
        (CpuProfile::Tc18, _) => CpuDebuggerDevice {
            arch_label: "TriCore",
            device_name: "TC4D9XP",
            ude_core: "Core0",
            winidea_core: "CPU0",
            ude_interface: "DAS / UAD2next",
            t32_banner: "Infineon AURIX TC4xx (TC1.8)",
        },
        (CpuProfile::G3m, _) => CpuDebuggerDevice {
            arch_label: "RH850",
            device_name: "R7F701587",
            ude_core: "PE1",
            winidea_core: "PE1",
            ude_interface: "UAD2pro / E2",
            t32_banner: "Renesas RH850/G3M",
        },
        (CpuProfile::G4mh, _) => CpuDebuggerDevice {
            arch_label: "RH850",
            device_name: "R7F702544",
            ude_core: "PE0",
            winidea_core: "PE0",
            ude_interface: "UAD2next / E2",
            t32_banner: "Renesas RH850/U2x (G4MH)",
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DebuggerProfile {
    pub arch_label: &'static str,
    pub device_name: &'static str,
    pub ude_core: &'static str,
    pub winidea_core: &'static str,
    pub ude_interface: &'static str,
    pub t32_banner: &'static str,
    pub t32_default_mode: &'static str,
    pub entry_symbol: &'static str,
    pub gdb_port: u16,
    pub board_label: &'static str,
    pub gdb_reg_cmd: &'static str,
    pub gdb_reg_doc: &'static str,
}

impl DebuggerProfile {
    pub fn resolve(
        target: &CatalogTarget,
        cpu: &str,
        template: TemplateKind,
        board: BoardMode,
    ) -> Self {
        let device = resolve_cpu_debugger_device(target.cpu_profile, cpu);
        let bsp = select_bsp(target, cpu, board);
        let entry_symbol = if target.os == "rustauto" || template == TemplateKind::CmakeCpp {
            "main"
        } else if target.abi == "ccrh" {
            "_rust_main"
        } else {
            "rust_main"
        };
        let t32_default_mode = match board {
            BoardMode::Silicon => "flash",
            BoardMode::Qemu | BoardMode::Iss | BoardMode::RamHil => "ram",
        };
        let board_label = match board {
            BoardMode::Qemu => "QEMU",
            BoardMode::Iss => "Renesas ISS",
            BoardMode::Silicon => "Silicon Probe",
            BoardMode::RamHil => "RAM-HIL Probe",
        };
        let (gdb_reg_cmd, gdb_reg_doc) = match target.arch {
            Architecture::TriCore => (
                "info registers d2 a0 a1 a8 a9 a10 a11 pc psw pcxi fcx lcx",
                "Inspect TriCore return register (d2), SDA bases (a0/a1/a8/a9), stack (a10), return addr (a11), and CSA state.",
            ),
            Architecture::Rh850 => (
                "info registers r3 r4 r5 r10 r30 r31 pc psw",
                "Inspect RH850 stack (r3/sp), gp (r4), tp (r5), return (r10), ep (r30), lp (r31), pc, and psw.",
            ),
        };
        Self {
            arch_label: device.arch_label,
            device_name: device.device_name,
            ude_core: device.ude_core,
            winidea_core: device.winidea_core,
            ude_interface: device.ude_interface,
            t32_banner: device.t32_banner,
            t32_default_mode,
            entry_symbol,
            gdb_port: bsp.gdb_port,
            board_label,
            gdb_reg_cmd,
            gdb_reg_doc,
        }
    }
}

pub struct BspSelection {
    pub bsp_subdir: &'static str,
    pub svd_file: &'static str,
    pub start_asm: &'static str,
    pub linker_script: &'static str,
    pub t32_cpu: &'static str,
    pub gdb_port: u16,
    pub needs_custom_link: bool,
}

pub fn select_bsp(target: &CatalogTarget, cpu: &str, board: BoardMode) -> BspSelection {
    let is_std = target.os == "rustauto";
    let (bsp_subdir, svd_file) = match target.cpu_profile {
        CpuProfile::Tc162 => ("tricore-tc3xx", "tricore-tc3xx.svd"),
        CpuProfile::Tc18 => ("tricore-tc4xx", "tricore-tc4xx.svd"),
        CpuProfile::G3m | CpuProfile::G4mh => ("rh850-u2x", "rh850-u2x.svd"),
    };
    let t32_cpu = resolve_cpu_debugger_device(target.cpu_profile, cpu).device_name;

    match board {
        BoardMode::Qemu => BspSelection {
            bsp_subdir,
            svd_file,
            start_asm: if target.cpu_profile == CpuProfile::Tc162 {
                "start_qemu.s"
            } else {
                "start.s"
            },
            linker_script: if target.cpu_profile == CpuProfile::Tc162 {
                "qemu-testboard.x"
            } else {
                "memory.x"
            },
            t32_cpu,
            gdb_port: 1234,
            needs_custom_link: false,
        },
        BoardMode::Iss => BspSelection {
            bsp_subdir,
            svd_file,
            start_asm: "start.s",
            linker_script: "memory.x",
            t32_cpu,
            gdb_port: 2331,
            needs_custom_link: true,
        },
        BoardMode::Silicon => BspSelection {
            bsp_subdir,
            svd_file,
            start_asm: "start.s",
            linker_script: "memory.x",
            t32_cpu,
            gdb_port: 2331,
            needs_custom_link: true,
        },
        BoardMode::RamHil => {
            let (start_asm, linker_script) = match target.cpu_profile {
                CpuProfile::Tc162 => ("start.s", "memory.x"),
                CpuProfile::Tc18 => (
                    "start_ram.s",
                    if is_std { "ram-hil-std.x" } else { "ram-hil.x" },
                ),
                CpuProfile::G3m | CpuProfile::G4mh => (
                    "start_ram.s",
                    if is_std {
                        "ram-hil-u2b-std.x"
                    } else {
                        "ram-hil-u2b.x"
                    },
                ),
            };
            BspSelection {
                bsp_subdir,
                svd_file,
                start_asm,
                linker_script,
                t32_cpu,
                gdb_port: 2331,
                needs_custom_link: true,
            }
        }
    }
}

pub fn trap_breakpoints(target: &CatalogTarget) -> &'static [&'static str] {
    match target.cpu_profile {
        CpuProfile::Tc162 => &["_default_trap_handler"],
        CpuProfile::Tc18 => &["_default_trap_handler", "_default_hv_trap_handler"],
        CpuProfile::G3m | CpuProfile::G4mh => &["_default_exception_handler"],
    }
}

pub fn sfr_peripherals(target: &CatalogTarget) -> &'static [&'static str] {
    match target.cpu_profile {
        CpuProfile::Tc162 => &["SCU", "WDT", "SRC", "STM0", "P00"],
        CpuProfile::Tc18 => &["SCU", "WDT", "SRC", "CPU0_PROT", "P00"],
        CpuProfile::G3m | CpuProfile::G4mh => &["CKSC", "WDTA0", "INTC1", "OSTM0", "PORT0"],
    }
}

fn trace_interface(target: &CatalogTarget) -> &'static str {
    match target.arch {
        Architecture::TriCore => "MCDS",
        Architecture::Rh850 => "Nexus",
    }
}

fn resolved_svd_path(target: &CatalogTarget, assets: &ResolvedAssets) -> String {
    let bsp = select_bsp(target, target.default_cpu, BoardMode::Silicon);
    path_str(&assets.bsp_dir.join(bsp.bsp_subdir).join(bsp.svd_file))
}

fn resolved_gdb_helper_path(assets: &ResolvedAssets) -> String {
    path_str(&assets.bsp_dir.join("common").join("rustauto_gdb.py"))
}

pub(crate) fn escape_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii_control() => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn escape_rust_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii_control() => {
                out.push_str(&format!("\\u{{{:04x}}}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn sanitize_comment(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

pub(crate) fn sanitize_xml_comment(s: &str) -> String {
    let mut out = sanitize_comment(s);
    while out.contains("--") {
        out = out.replace("--", "- -");
    }
    if out.ends_with('-') {
        out.push(' ');
    }
    out
}

pub(crate) fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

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

fn path_str(p: &Path) -> String {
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

pub fn render_cargo_toml(
    package_name: &str,
    template: TemplateKind,
    target: &CatalogTarget,
    rustauto_cc_path: Option<&Path>,
    rustauto_bmhd_path: Option<&Path>,
) -> String {
    let is_std = target.os == "rustauto";
    let mut out = format!(
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        escape_quoted(package_name)
    );

    if let Some(bmhd_path) = rustauto_bmhd_path {
        out.push_str(&format!(
            "\n[dependencies]\nrustauto-bmhd = {{ path = \"{}\" }}\n",
            escape_quoted(&path_str(bmhd_path))
        ));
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
            "\n[profile.dev]\npanic = \"abort\"\n\n[profile.release]\nopt-level = {opt}\npanic = \"abort\"\nlto = false\noverflow-checks = true\n\n[lints.clippy]\npanic = \"deny\"\nunwrap_used = \"deny\"\nexpect_used = \"deny\"\nindexing_slicing = \"deny\"\nundocumented_unsafe_blocks = \"deny\"\n"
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

pub fn render_cargo_config(
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    let bsp = select_bsp(target, cpu, board);
    let is_std = target.os == "rustauto";
    let mut out = format!(
        "[build]\ntarget = \"{}\"\n\n[target.{}]\n",
        target.triple, target.triple
    );

    if board == BoardMode::Qemu && target.arch == Architecture::TriCore {
        out.push_str(&format!("runner = \"rustauto-runner --cpu {cpu}\"\n"));
    } else if board == BoardMode::Iss && target.arch == Architecture::Rh850 {
        out.push_str(&format!(
            "runner = \"rustauto-runner --backend renesas-iss --cpu {cpu}\"\n"
        ));
    }

    if is_std {
        if bsp.needs_custom_link {
            let ld_path = assets.bsp_dir.join(bsp.bsp_subdir).join(bsp.linker_script);
            out.push_str(&format!(
                "# Custom {} linker script override (sysroot crt0/libc/libunwind linked automatically)\nrustflags = [\n  \"-C\", \"link-arg=-T{}\",\n]\n",
                board.as_str(),
                escape_quoted(&path_str(&ld_path))
            ));
        } else {
            out.push_str(
                "# *-unknown-rustauto-eabi links sysroot crt0.o, libc/libm/libunwind, and default.ld automatically.\n",
            );
        }
    } else if bsp.needs_custom_link {
        let ld_path = assets.bsp_dir.join(bsp.bsp_subdir).join(bsp.linker_script);
        let start_path = assets.bsp_dir.join(bsp.bsp_subdir).join(bsp.start_asm);
        out.push_str(&format!(
            "# {} board mode: links {} and startup assembled from {} via build.rs\nrustflags = [\n  \"-C\", \"link-arg=-T{}\",\n  \"-Z\", \"emit-stack-sizes\",\n  \"--remap-path-prefix=.=/src\",\n]\n",
            board.as_str(),
            bsp.linker_script,
            sanitize_comment(&path_str(&start_path)),
            escape_quoted(&path_str(&ld_path))
        ));
    } else {
        out.push_str(
            "rustflags = [\n  \"-C\", \"link-arg=-Tdefault.ld\",\n  \"-C\", \"link-arg=-l:start.o\",\n  \"-Z\", \"emit-stack-sizes\",\n  \"--remap-path-prefix=.=/src\",\n]\n",
        );
    }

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

struct BspAssemblySnippets {
    locate_fn: String,
    assemble_block: String,
}

fn render_bsp_assembly_snippets(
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
    let (command_import, locate_fn_section, bsp_assembly) = if !is_std && bsp.needs_custom_link {
        let start_s = assets.bsp_dir.join(bsp.bsp_subdir).join(bsp.start_asm);
        let snippets = render_bsp_assembly_snippets(target, cpu, board, assets);
        (
            "use std::process::Command;\n",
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
        r##"use std::env;
use std::error::Error;
use std::fs;
use std::path::PathBuf;
{command_import}
const FALLBACK_BINDINGS: &str = r#"#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct SensorSample {{
    pub raw: i32,
    pub gain: i32,
}}

unsafe extern "C" {{
    pub fn c_sensor_scale(s: SensorSample, bias_out: *mut i32) -> i32;
    pub fn cpp_pid_eval(e0: i32, e1: i32) -> i32;
}}
"#;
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

    match tc
        .bindgen()
        .header("csrc/native.h")
        .include("csrc")
        .allowlist_type("SensorSample")
        .allowlist_function("c_sensor_scale")
        .allowlist_function("cpp_pid_eval")
        .generate_to_out_dir("bindings.rs")
    {{
        Ok(_) => {{}}
        Err(rustauto_cc::Error::BindgenNotFound {{ .. }}) => {{
            let out_dir = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR not set")?);
            fs::write(out_dir.join("bindings.rs"), FALLBACK_BINDINGS)?;
        }}
        Err(err) => return Err(err.into()),
    }}
{bsp_assembly}
    Ok(())
}}
"##
    )
}

pub fn render_silicon_boot_header(target: &CatalogTarget, board: BoardMode) -> &'static str {
    if board != BoardMode::Silicon {
        return "";
    }
    match target.cpu_profile {
        CpuProfile::Tc162 => {
            r#"
use rustauto_bmhd::{BMI_TC3XX_DEFAULT, Tc3xxBmhd};

#[unsafe(link_section = ".bmhd_0")]
#[used]
static BMHD0_ORIG: Tc3xxBmhd = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);

#[unsafe(link_section = ".bmhd_0_copy")]
#[used]
static BMHD0_COPY: Tc3xxBmhd = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);
"#
        }
        CpuProfile::Tc18 => {
            r#"
use rustauto_bmhd::{BMI_TC4XX_DEFAULT, Tc4xxBmhd};

#[unsafe(link_section = ".bmhd_0")]
#[used]
static BMHD0_ORIG: Tc4xxBmhd = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000);

#[unsafe(link_section = ".bmhd_0_copy")]
#[used]
static BMHD0_COPY: Tc4xxBmhd = Tc4xxBmhd::new_copy(BMI_TC4XX_DEFAULT, 0x8000_0000);
"#
        }
        CpuProfile::G3m | CpuProfile::G4mh => {
            r#"
use rustauto_bmhd::Rh850OptionBytes;

#[unsafe(link_section = ".opbt")]
#[used]
static RH850_OPBT: Rh850OptionBytes = Rh850OptionBytes::default_u2x();
"#
        }
    }
}

pub fn render_nostd_main_rs() -> &'static str {
    r#"#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU32, Ordering};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

static COUNTER: AtomicU32 = AtomicU32::new(10);

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let prev = COUNTER.fetch_add(black_box(15), Ordering::SeqCst);
    let cur = COUNTER.load(Ordering::Acquire);
    let q = (black_box(125u32) / black_box(5u32))
        .wrapping_add(prev)
        .wrapping_add(cur);
    let fp = ((black_box(3.5f32) * black_box(4.0f32)) + black_box(2.0f32)) as u32;
    q.wrapping_add(fp)
}
"#
}

pub fn render_nostd_main_rs_for(target: &CatalogTarget, board: BoardMode) -> String {
    let base = render_nostd_main_rs();
    let header = render_silicon_boot_header(target, board);
    if header.is_empty() {
        base.to_string()
    } else {
        format!("{base}{header}")
    }
}

pub fn render_std_main_rs_for(target: &CatalogTarget, board: BoardMode) -> String {
    let base = render_std_main_rs();
    let header = render_silicon_boot_header(target, board);
    if header.is_empty() {
        base.to_string()
    } else {
        format!("{base}{header}")
    }
}

pub fn render_c_ffi_main_rs_for(target: &CatalogTarget, board: BoardMode) -> String {
    let base = render_c_ffi_main_rs(target);
    let header = render_silicon_boot_header(target, board);
    if header.is_empty() {
        base.to_string()
    } else {
        format!("{base}{header}")
    }
}

pub fn render_std_main_rs() -> &'static str {
    r#"use std::panic::catch_unwind;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

const CAP: usize = 128;
static BUF: [AtomicU8; CAP] = [const { AtomicU8::new(0) }; CAP];
static LEN: AtomicUsize = AtomicUsize::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn _rustauto_putc(c: i32) -> i32 {
    let idx = LEN.fetch_add(1, Ordering::Relaxed);
    if idx < CAP {
        BUF[idx].store(c as u8, Ordering::Relaxed);
    }
    c & 0xFF
}

fn main() -> ExitCode {
    let values: Vec<u32> = (1..=5u32).map(|i| i * i).collect();
    let sum: u32 = values.iter().sum();
    if sum != 55 {
        return ExitCode::from(1);
    }

    let msg = format!("sum={sum}");
    println!("{msg}");

    let caught = catch_unwind(|| -> i32 {
        panic!("rustauto-std-check");
    });
    if caught.is_ok() {
        return ExitCode::from(2);
    }

    ExitCode::from(0)
}
"#
}

pub fn render_c_ffi_main_rs(target: &CatalogTarget) -> &'static str {
    if target.os == "rustauto" {
        r#"use std::hint::black_box;
use std::process::ExitCode;

mod ffi {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}

use ffi::{SensorSample, c_sensor_scale, cpp_pid_eval};

fn main() -> ExitCode {
    let sample = SensorSample {
        raw: black_box(12),
        gain: black_box(5),
    };
    let mut bias: i32 = 0;
    // SAFETY: `c_sensor_scale` is a C ABI function compiled into `libnative_drivers.a`
    // that reads `sample` by value and writes an initialized `i32` to `bias`.
    let c_res = unsafe { c_sensor_scale(sample, &mut bias) };
    // SAFETY: `cpp_pid_eval` is a C ABI wrapper over stateless C++17 arithmetic
    // compiled into `libnative_drivers.a` with no pointer dereferences.
    let cpp_res = unsafe { cpp_pid_eval(black_box(4), black_box(6)) };
    let total = c_res + bias + cpp_res;
    if total == 182 {
        ExitCode::from(0)
    } else {
        ExitCode::from(1)
    }
}
"#
    } else {
        r#"#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;

mod ffi {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}

use ffi::{SensorSample, c_sensor_scale, cpp_pid_eval};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let sample = SensorSample {
        raw: black_box(12),
        gain: black_box(5),
    };
    let mut bias: i32 = 0;
    // SAFETY: `c_sensor_scale` is a C ABI function compiled into `libnative_drivers.a`
    // that reads `sample` by value and writes an initialized `i32` to `bias`.
    let c_res = unsafe { c_sensor_scale(sample, &mut bias) };
    // SAFETY: `cpp_pid_eval` is a C ABI wrapper over stateless C++17 arithmetic
    // compiled into `libnative_drivers.a` with no pointer dereferences.
    let cpp_res = unsafe { cpp_pid_eval(black_box(4), black_box(6)) };
    (c_res + bias + cpp_res) as u32
}
"#
    }
}

pub fn render_c_ffi_header() -> &'static str {
    r#"#ifndef RUSTAUTO_NATIVE_H
#define RUSTAUTO_NATIVE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct SensorSample {
  int32_t raw;
  int32_t gain;
} SensorSample;

int32_t c_sensor_scale(SensorSample s, int32_t *bias_out);
int32_t cpp_pid_eval(int32_t e0, int32_t e1);

#ifdef __cplusplus
}
#endif

#endif
"#
}

pub fn render_c_ffi_c() -> &'static str {
    r#"#include "native.h"

int32_t c_sensor_scale(SensorSample s, int32_t *bias_out) {
  int32_t scaled = s.raw * s.gain;
  if (bias_out)
    *bias_out = scaled + 7;
  return scaled - 3;
}
"#
}

pub fn render_c_ffi_cpp() -> &'static str {
    r#"#include "native.h"

#include <cstdint>

class PidAccumulator {
  int32_t kp_;
  int32_t ki_;
  int32_t integral_{0};

public:
  constexpr PidAccumulator(int32_t kp, int32_t ki) : kp_(kp), ki_(ki) {}
  int32_t step(int32_t err) {
    integral_ += err;
    return kp_ * err + ki_ * integral_;
  }
};

extern "C" int32_t cpp_pid_eval(int32_t e0, int32_t e1) {
  PidAccumulator pid(3, 2);
  return pid.step(e0) + pid.step(e1);
}
"#
}

pub fn render_cmake_lists(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    assets: &ResolvedAssets,
) -> String {
    let cmake_ident = sanitize_cmake_ident(project_name);
    let toolchain_file_name = match target.arch {
        Architecture::TriCore => "tricore-rustauto.cmake",
        Architecture::Rh850 => "rh850-rustauto.cmake",
    };
    let toolchain_file = assets.cmake_dir.join(toolchain_file_name);
    let toolchain_dir = sanitize_comment(&path_str(&assets.prefix_dir));

    format!(
        r#"cmake_minimum_required(VERSION 3.20)
# Configure and build with CMakePresets.json:
#   cmake --preset debug && cmake --build --preset debug
#   cmake --preset release && cmake --build --preset release
#   cmake --preset analyze && cmake --build --preset analyze
#
# Manual configure fallback:
#   cmake -S . -B build \
#     -DCMAKE_TOOLCHAIN_FILE="{toolchain_file}" \
#     -DRUSTAUTO_TOOLCHAIN_DIR="{toolchain_dir}" \
#     -DRUSTAUTO_CPU={cpu} \
#     -DCMAKE_BUILD_TYPE=Release
project({cmake_ident} LANGUAGES C CXX)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_library(dsp_c STATIC src/dsp_c.c)
target_include_directories(dsp_c PUBLIC src)
target_compile_options(dsp_c PRIVATE -Wall -Werror -g)

add_executable({project_name}.elf src/main.cpp)
target_link_libraries({project_name}.elf PRIVATE dsp_c m)
target_compile_options({project_name}.elf PRIVATE -fno-exceptions -fno-rtti -Wall -Werror -g)

option(RUSTAUTO_ENABLE_RUST_STATICLIB "Build and link the #![no_std] Rust staticlib into {project_name}.elf" OFF)
option(RUSTAUTO_ENABLE_THIN_LTO "Enable cross-language ThinLTO between C/C++ and Rust staticlib" OFF)
if(RUSTAUTO_ENABLE_RUST_STATICLIB AND COMMAND rustauto_add_rust_staticlib)
  set(_rust_dsp_extra_args "")
  if(RUSTAUTO_ENABLE_THIN_LTO)
    list(APPEND _rust_dsp_extra_args THIN_LTO)
    target_compile_options(dsp_c PRIVATE -flto=thin)
  endif()
  rustauto_add_rust_staticlib(rust_dsp
    CRATE_DIR "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_dsp"
    HEADER "rust_dsp.h"
    CBINDGEN_CONFIG "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_dsp/cbindgen.toml"
    OFFLINE
    ${{_rust_dsp_extra_args}}
  )
  target_link_libraries({project_name}.elf PRIVATE rust_dsp)
  target_compile_definitions({project_name}.elf PRIVATE RUSTAUTO_WITH_RUST_STATICLIB=1)
endif()

option(RUSTAUTO_ENABLE_STACK_CHECK "Run rustauto-stack-analyzer --strict after linking" OFF)
if(RUSTAUTO_ENABLE_STACK_CHECK AND COMMAND rustauto_add_stack_check)
  rustauto_add_stack_check({project_name}.elf
    CSV "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.stack.csv"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.stack.sarif"
  )
endif()

option(RUSTAUTO_ENABLE_FLASH_IMAGES "Generate .hex and .srec flash images via rustauto-image after linking" ON)
if(RUSTAUTO_ENABLE_FLASH_IMAGES AND COMMAND rustauto_add_flash_images)
  rustauto_add_flash_images({project_name}.elf
    HEX "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.hex"
    SREC "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.srec"
  )
endif()

option(RUSTAUTO_ENABLE_CLANG_TIDY "Run clang-tidy automotive safety checks on C/C++ sources" OFF)
if(RUSTAUTO_ENABLE_CLANG_TIDY AND COMMAND rustauto_add_clang_tidy)
  set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
  rustauto_add_clang_tidy(dsp_c
    PRESET c11
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/dsp_c.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/dsp_c.clang-tidy.sarif"
  )
  rustauto_add_clang_tidy({project_name}.elf
    PRESET cpp17
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.sarif"
  )
endif()
"#,
        toolchain_file = sanitize_comment(&path_str(&toolchain_file)),
        cpu = cpu,
        cmake_ident = cmake_ident,
        project_name = project_name,
    )
}

pub fn render_cmake_presets(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    assets: &ResolvedAssets,
) -> String {
    let toolchain_file_name = match target.arch {
        Architecture::TriCore => "tricore-rustauto.cmake",
        Architecture::Rh850 => "rh850-rustauto.cmake",
    };
    let toolchain_file = escape_quoted(&path_str(&assets.cmake_dir.join(toolchain_file_name)));
    let toolchain_dir = escape_quoted(&path_str(&assets.prefix_dir));
    let project_label = escape_quoted(project_name);
    let cpu_escaped = escape_quoted(cpu);
    let abi_escaped = escape_quoted(target.abi);

    format!(
        r#"{{
  "version": 6,
  "cmakeMinimumRequired": {{
    "major": 3,
    "minor": 25,
    "patch": 0
  }},
  "configurePresets": [
    {{
      "name": "rustauto-base",
      "hidden": true,
      "toolchainFile": "{toolchain_file}",
      "cacheVariables": {{
        "RUSTAUTO_TOOLCHAIN_DIR": "{toolchain_dir}",
        "RUSTAUTO_CPU": "{cpu_escaped}",
        "RUSTAUTO_ABI": "{abi_escaped}",
        "CMAKE_EXPORT_COMPILE_COMMANDS": "ON"
      }}
    }},
    {{
      "name": "debug",
      "displayName": "{project_label} Debug ({cpu_escaped})",
      "description": "Debug build with symbols for GDB, TRACE32, PLS UDE, and TASKING winIDEA",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug"
      }}
    }},
    {{
      "name": "release",
      "displayName": "{project_label} Release ({cpu_escaped})",
      "description": "Optimized release firmware build",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-release",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Release"
      }}
    }},
    {{
      "name": "analyze",
      "displayName": "{project_label} Analyze ({cpu_escaped})",
      "description": "Debug build with automotive clang-tidy static analysis enabled",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-analyze",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug",
        "RUSTAUTO_ENABLE_CLANG_TIDY": "ON"
      }}
    }}
  ],
  "buildPresets": [
    {{
      "name": "debug",
      "displayName": "Build Debug ({cpu_escaped})",
      "configurePreset": "debug"
    }},
    {{
      "name": "release",
      "displayName": "Build Release ({cpu_escaped})",
      "configurePreset": "release"
    }},
    {{
      "name": "analyze",
      "displayName": "Build & Analyze with clang-tidy ({cpu_escaped})",
      "configurePreset": "analyze"
    }}
  ]
}}
"#
    )
}

pub fn render_cmake_dsp_h() -> &'static str {
    r#"#ifndef RUSTAUTO_DSP_C_H
#define RUSTAUTO_DSP_C_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
  int32_t acc;
  uint32_t crc;
} DspState;

void dsp_update(DspState *st, const int16_t *samples, size_t n, float gain);

#ifdef __cplusplus
}
#endif

#endif
"#
}

pub fn render_cmake_dsp_c() -> &'static str {
    r#"#include "dsp_c.h"

#include <math.h>

void dsp_update(DspState *st, const int16_t *samples, size_t n, float gain) {
  if (!st || !samples)
    return;
  uint32_t h = st->crc ? st->crc : 2166136261u;
  int32_t acc = st->acc;
  for (size_t i = 0; i < n; ++i) {
    float scaled = (float)samples[i] * gain;
    int32_t v = (int32_t)floorf(scaled + 0.5f);
    acc += v;
    h = (h ^ (uint32_t)acc) * 16777619u;
  }
  st->acc = acc;
  st->crc = h;
}
"#
}

pub fn render_cmake_main_cpp() -> &'static str {
    r#"#include "dsp_c.h"
#ifdef RUSTAUTO_WITH_RUST_STATICLIB
#include "rust_dsp.h"
#endif

#include <algorithm>
#include <array>
#include <cstdint>
#include <memory>
#include <optional>

static std::optional<int32_t> bounded_bias(int32_t x) {
  if (x < -100 || x > 100)
    return std::nullopt;
  return std::clamp(x, -50, 50);
}

int main() {
  std::array<int16_t, 6> samples{4, -8, 12, 7, -3, 19};
  DspState st{0, 0};
  dsp_update(&st, samples.data(), samples.size(), 1.5f);

  std::unique_ptr<int32_t> extra(new int32_t(bounded_bias(72).value_or(0)));
#ifdef RUSTAUTO_WITH_RUST_STATICLIB
  RustDspInput rust_in{st.acc, st.crc};
  uint32_t h = rust_dsp_mix(rust_in, *extra);
#else
  uint32_t h = st.crc ^ static_cast<uint32_t>(st.acc + *extra);
#endif
  return static_cast<int>((h % 120u) + 5u);
}
"#
}

pub fn render_rust_dsp_cargo_toml() -> &'static str {
    r#"[package]
name = "rust_dsp"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["staticlib"]

[profile.dev]
panic = "abort"

[profile.release]
opt-level = 2
panic = "abort"
lto = false
"#
}

pub fn render_rust_dsp_cbindgen_toml(project_name: &str) -> String {
    format!(
        r#"language = "C"
cpp_compat = true
include_guard = "RUSTAUTO_RUST_DSP_H"
pragma_once = false
autogen_warning = "/* Generated by cbindgen from {project_name}/rust_dsp — do not edit manually. */"
style = "both"
"#
    )
}

pub fn render_rust_dsp_lib_rs() -> &'static str {
    r#"#![no_std]

use core::panic::PanicInfo;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RustDspInput {
    pub acc: i32,
    pub crc: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_dsp_mix(input: RustDspInput, extra: i32) -> u32 {
    input.crc ^ (input.acc.wrapping_add(extra) as u32)
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
"#
}

pub fn render_autosar_cmake_lists(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    assets: &ResolvedAssets,
) -> String {
    let cmake_ident = sanitize_cmake_ident(project_name);
    let toolchain_file_name = match target.arch {
        Architecture::TriCore => "tricore-rustauto.cmake",
        Architecture::Rh850 => "rh850-rustauto.cmake",
    };
    let toolchain_file = assets.cmake_dir.join(toolchain_file_name);
    let toolchain_dir = sanitize_comment(&path_str(&assets.prefix_dir));

    format!(
        r#"cmake_minimum_required(VERSION 3.20)
# Configure and build with CMakePresets.json (enables opt-in AUTOSAR Classic headers):
#   cmake --preset debug && cmake --build --preset debug
#   cmake --preset release && cmake --build --preset release
#   cmake --preset analyze && cmake --build --preset analyze
#
# Manual configure fallback:
#   cmake -S . -B build \
#     -DCMAKE_TOOLCHAIN_FILE="{toolchain_file}" \
#     -DRUSTAUTO_TOOLCHAIN_DIR="{toolchain_dir}" \
#     -DRUSTAUTO_CPU={cpu} \
#     -DRUSTAUTO_ENABLE_AUTOSAR_HEADERS=ON \
#     -DCMAKE_BUILD_TYPE=Release
project({cmake_ident} LANGUAGES C)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_library(bsw_stub STATIC src/bsw_stub.c)
target_include_directories(bsw_stub PUBLIC include)
target_compile_options(bsw_stub PRIVATE -Wall -Werror -g)

add_executable({project_name}.elf src/main.c)
target_link_libraries({project_name}.elf PRIVATE bsw_stub)
target_compile_options({project_name}.elf PRIVATE -Wall -Werror -g)

option(RUSTAUTO_ENABLE_RUST_STATICLIB "Build and link the #![no_std] Rust SW-C staticlib into {project_name}.elf" OFF)
option(RUSTAUTO_ENABLE_THIN_LTO "Enable cross-language ThinLTO between C BSW and Rust SW-C staticlib" OFF)
if(RUSTAUTO_ENABLE_RUST_STATICLIB AND COMMAND rustauto_add_rust_staticlib)
  set(_rust_swc_extra_args "")
  if(RUSTAUTO_ENABLE_THIN_LTO)
    list(APPEND _rust_swc_extra_args THIN_LTO)
    target_compile_options(bsw_stub PRIVATE -flto=thin)
  endif()
  rustauto_add_rust_staticlib(rust_swc
    CRATE_DIR "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_swc"
    HEADER "rust_swc.h"
    CBINDGEN_CONFIG "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_swc/cbindgen.toml"
    OFFLINE
    ${{_rust_swc_extra_args}}
  )
  target_link_libraries({project_name}.elf PRIVATE rust_swc)
  target_compile_definitions({project_name}.elf PRIVATE RUSTAUTO_WITH_RUST_SWC=1)
endif()

option(RUSTAUTO_ENABLE_STACK_CHECK "Run rustauto-stack-analyzer --strict after linking" OFF)
if(RUSTAUTO_ENABLE_STACK_CHECK AND COMMAND rustauto_add_stack_check)
  rustauto_add_stack_check({project_name}.elf
    CSV "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.stack.csv"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.stack.sarif"
  )
endif()

option(RUSTAUTO_ENABLE_CLANG_TIDY "Run clang-tidy automotive safety checks on C BSW sources" OFF)
if(RUSTAUTO_ENABLE_CLANG_TIDY AND COMMAND rustauto_add_clang_tidy)
  set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
  rustauto_add_clang_tidy(bsw_stub
    PRESET c11
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/bsw_stub.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/bsw_stub.clang-tidy.sarif"
  )
  rustauto_add_clang_tidy({project_name}.elf
    PRESET c11
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.sarif"
  )
endif()
"#,
        toolchain_file = sanitize_comment(&path_str(&toolchain_file)),
        cpu = cpu,
        cmake_ident = cmake_ident,
        project_name = project_name,
    )
}

pub fn render_autosar_cmake_presets(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    assets: &ResolvedAssets,
) -> String {
    let toolchain_file_name = match target.arch {
        Architecture::TriCore => "tricore-rustauto.cmake",
        Architecture::Rh850 => "rh850-rustauto.cmake",
    };
    let toolchain_file = escape_quoted(&path_str(&assets.cmake_dir.join(toolchain_file_name)));
    let toolchain_dir = escape_quoted(&path_str(&assets.prefix_dir));
    let project_label = escape_quoted(project_name);
    let cpu_escaped = escape_quoted(cpu);
    let abi_escaped = escape_quoted(target.abi);

    format!(
        r#"{{
  "version": 6,
  "cmakeMinimumRequired": {{
    "major": 3,
    "minor": 25,
    "patch": 0
  }},
  "configurePresets": [
    {{
      "name": "rustauto-base",
      "hidden": true,
      "toolchainFile": "{toolchain_file}",
      "cacheVariables": {{
        "RUSTAUTO_TOOLCHAIN_DIR": "{toolchain_dir}",
        "RUSTAUTO_CPU": "{cpu_escaped}",
        "RUSTAUTO_ABI": "{abi_escaped}",
        "RUSTAUTO_ENABLE_AUTOSAR_HEADERS": "ON",
        "CMAKE_EXPORT_COMPILE_COMMANDS": "ON"
      }}
    }},
    {{
      "name": "debug",
      "displayName": "{project_label} Debug ({cpu_escaped})",
      "description": "AUTOSAR Classic Debug build with symbols for GDB, TRACE32, PLS UDE, and TASKING winIDEA",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug"
      }}
    }},
    {{
      "name": "release",
      "displayName": "{project_label} Release ({cpu_escaped})",
      "description": "Optimized AUTOSAR Classic release firmware build",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-release",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Release"
      }}
    }},
    {{
      "name": "analyze",
      "displayName": "{project_label} Analyze ({cpu_escaped})",
      "description": "Debug build with automotive clang-tidy static analysis enabled",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-analyze",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug",
        "RUSTAUTO_ENABLE_CLANG_TIDY": "ON"
      }}
    }}
  ],
  "buildPresets": [
    {{
      "name": "debug",
      "displayName": "Build Debug ({cpu_escaped})",
      "configurePreset": "debug"
    }},
    {{
      "name": "release",
      "displayName": "Build Release ({cpu_escaped})",
      "configurePreset": "release"
    }},
    {{
      "name": "analyze",
      "displayName": "Build & Analyze with clang-tidy ({cpu_escaped})",
      "configurePreset": "analyze"
    }}
  ]
}}
"#
    )
}

pub fn render_autosar_compiler_cfg_h() -> &'static str {
    r#"#ifndef COMPILER_CFG_H
#define COMPILER_CFG_H

/* Project-local AUTOSAR Classic 4.x Compiler_Cfg.h overrides. */

#define APPL_CODE
#define APPL_CONST
#define APPL_DATA

#define BSW_CODE
#define BSW_CONST
#define BSW_VAR_INIT
#define BSW_VAR_CLEARED
#define BSW_VAR_NO_INIT
#define BSW_APPL_DATA
#define BSW_APPL_CONST

#define SWC_CODE
#define SWC_CONST
#define SWC_VAR_INIT
#define SWC_VAR_CLEARED
#define SWC_VAR_NO_INIT
#define SWC_APPL_DATA
#define SWC_APPL_CONST

#define RTE_CODE
#define RTE_APPL_CODE
#define RTE_APPL_DATA
#define RTE_APPL_CONST

#endif /* COMPILER_CFG_H */
"#
}

pub fn render_autosar_memmap_h() -> &'static str {
    r#"/*
 * Project-local AUTOSAR Classic 4.x MemMap.h (intentionally has NO include guard).
 * Maps SW-C and BSW memory sections onto RustAuto #pragma section primitives
 * (TASKING on TriCore, CC-RH on RH850).
 */

#define MEMMAP_ERROR

#if defined(BSW_START_SEC_CODE)
#undef BSW_START_SEC_CODE
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section code ".text.bsw_code"
#elif defined(__RH850__)
#pragma section text .text.bsw_code
#endif

#elif defined(BSW_STOP_SEC_CODE)
#undef BSW_STOP_SEC_CODE
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section code restore
#elif defined(__RH850__)
#pragma section text default
#endif

#elif defined(BSW_START_SEC_CONST_32)
#undef BSW_START_SEC_CONST_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section farrom ".rodata.bsw_const"
#elif defined(__RH850__)
#pragma section const ".rodata.bsw_const"
#endif

#elif defined(BSW_STOP_SEC_CONST_32)
#undef BSW_STOP_SEC_CONST_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section restore
#elif defined(__RH850__)
#pragma section default
#endif

#elif defined(BSW_START_SEC_VAR_INIT_32)
#undef BSW_START_SEC_VAR_INIT_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section fardata ".data.bsw_data"
#elif defined(__RH850__)
#pragma section data .data.bsw_data
#endif

#elif defined(BSW_STOP_SEC_VAR_INIT_32)
#undef BSW_STOP_SEC_VAR_INIT_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section restore
#elif defined(__RH850__)
#pragma section default
#endif

#elif defined(BSW_START_SEC_VAR_CLEARED_32)
#undef BSW_START_SEC_VAR_CLEARED_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section farbss ".bss.bsw_bss"
#elif defined(__RH850__)
#pragma section bss .bss.bsw_bss
#endif

#elif defined(BSW_STOP_SEC_VAR_CLEARED_32)
#undef BSW_STOP_SEC_VAR_CLEARED_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section restore
#elif defined(__RH850__)
#pragma section default
#endif

#elif defined(SWC_START_SEC_CODE)
#undef SWC_START_SEC_CODE
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section code ".text.swc_code"
#elif defined(__RH850__)
#pragma section text .text.swc_code
#endif

#elif defined(SWC_STOP_SEC_CODE)
#undef SWC_STOP_SEC_CODE
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section code restore
#elif defined(__RH850__)
#pragma section text default
#endif
#endif

#ifdef MEMMAP_ERROR
#error "MemMap.h: unknown or missing AUTOSAR memory section macro"
#endif
"#
}

pub fn render_autosar_bsw_stub_h() -> &'static str {
    r#"#ifndef RUSTAUTO_BSW_STUB_H
#define RUSTAUTO_BSW_STUB_H

#include <Std_Types.h>

#ifdef __cplusplus
extern "C" {
#endif

FUNC(Std_ReturnType, BSW_CODE) Bsw_Init(void);
FUNC(Std_ReturnType, BSW_CODE) Bsw_ReadSensor(
    P2VAR(uint32, AUTOMATIC, BSW_APPL_DATA) out_value);
FUNC(Std_ReturnType, BSW_CODE) Bsw_ReportActuator(uint32 command);

#ifdef __cplusplus
}
#endif

#endif /* RUSTAUTO_BSW_STUB_H */
"#
}

pub fn render_autosar_bsw_stub_c() -> &'static str {
    r#"#include "bsw_stub.h"

#define BSW_START_SEC_CONST_32
#include "MemMap.h"
STATIC CONST(uint32, BSW_CONST) k_bsw_sensor_bias = 12U;
#define BSW_STOP_SEC_CONST_32
#include "MemMap.h"

#define BSW_START_SEC_VAR_INIT_32
#include "MemMap.h"
STATIC VAR(uint32, BSW_VAR_INIT) g_bsw_sensor_raw = 30U;
#define BSW_STOP_SEC_VAR_INIT_32
#include "MemMap.h"

#define BSW_START_SEC_VAR_CLEARED_32
#include "MemMap.h"
STATIC VAR(uint32, BSW_VAR_CLEARED) g_bsw_last_command = 0U;
#define BSW_STOP_SEC_VAR_CLEARED_32
#include "MemMap.h"

#define BSW_START_SEC_CODE
#include "MemMap.h"
FUNC(Std_ReturnType, BSW_CODE) Bsw_Init(void) {
  g_bsw_last_command = 0U;
  return E_OK;
}

FUNC(Std_ReturnType, BSW_CODE) Bsw_ReadSensor(
    P2VAR(uint32, AUTOMATIC, BSW_APPL_DATA) out_value) {
  if (out_value == NULL_PTR) {
    return E_NOT_OK;
  }
  *out_value = g_bsw_sensor_raw + k_bsw_sensor_bias;
  return E_OK;
}

FUNC(Std_ReturnType, BSW_CODE) Bsw_ReportActuator(uint32 command) {
  g_bsw_last_command = command;
  return E_OK;
}
#define BSW_STOP_SEC_CODE
#include "MemMap.h"
"#
}

pub fn render_autosar_main_c() -> &'static str {
    r#"#include "bsw_stub.h"
#ifdef RUSTAUTO_WITH_RUST_SWC
#include "rust_swc.h"
#endif

#define SWC_START_SEC_CODE
#include "MemMap.h"
STATIC FUNC(uint32, SWC_CODE) swc_run_cycle(uint32 sensor_val) {
#ifdef RUSTAUTO_WITH_RUST_SWC
  return rust_swc_step(sensor_val, 3U);
#else
  return (sensor_val * 2U) + 3U;
#endif
}
#define SWC_STOP_SEC_CODE
#include "MemMap.h"

int main(void) {
  VAR(uint32, AUTOMATIC) sensor_val = 0U;
  VAR(uint32, AUTOMATIC) cmd = 0U;

  if (Bsw_Init() != E_OK) {
    return 1;
  }
  if (Bsw_ReadSensor(&sensor_val) != E_OK) {
    return 2;
  }
  cmd = swc_run_cycle(sensor_val);
  if (Bsw_ReportActuator(cmd) != E_OK) {
    return 3;
  }
  return (int)(cmd % 120U);
}
"#
}

pub fn render_rust_swc_cargo_toml() -> &'static str {
    r#"[package]
name = "rust_swc"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["staticlib"]

[profile.dev]
panic = "abort"

[profile.release]
opt-level = 2
panic = "abort"
lto = false
overflow-checks = true

[lints.clippy]
panic = "deny"
unwrap_used = "deny"
expect_used = "deny"
indexing_slicing = "deny"
undocumented_unsafe_blocks = "deny"
"#
}

pub fn render_rust_swc_cbindgen_toml(project_name: &str) -> String {
    format!(
        r#"language = "C"
cpp_compat = true
include_guard = "RUSTAUTO_RUST_SWC_H"
pragma_once = false
autogen_warning = "/* Generated by cbindgen from {project_name}/rust_swc — do not edit manually. */"
style = "both"
"#
    )
}

pub fn render_rust_swc_lib_rs() -> &'static str {
    r#"#![no_std]

use core::panic::PanicInfo;

#[unsafe(no_mangle)]
pub extern "C" fn rust_swc_step(sensor_val: u32, offset: u32) -> u32 {
    sensor_val.wrapping_mul(2).wrapping_add(offset)
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
"#
}

pub fn render_clangd(_target: &CatalogTarget, _cpu: &str, template: TemplateKind) -> String {
    let db_dir = match template {
        TemplateKind::CmakeCpp | TemplateKind::AutosarSwc => "build",
        TemplateKind::CFfi | TemplateKind::NoStd | TemplateKind::Std => "target/rustauto",
    };
    format!("CompileFlags:\n  CompilationDatabase: {db_dir}\n")
}

pub fn render_vscode_settings(
    target: &CatalogTarget,
    template: TemplateKind,
    rustup_toolchain: &str,
    assets: &ResolvedAssets,
) -> String {
    let clangd_path = escape_quoted(&path_str(&assets.prefix_dir.join("bin").join("clangd")));
    let clang_glob = escape_quoted(&path_str(&assets.prefix_dir.join("bin").join("clang*")));
    let svd_path = escape_quoted(&resolved_svd_path(target, assets));
    let tc = escape_quoted(rustup_toolchain);

    match template {
        TemplateKind::NoStd | TemplateKind::Std => format!(
            r#"{{
  "rust-analyzer.cargo.target": "{triple}",
  "rust-analyzer.cargo.allTargets": false,
  "rust-analyzer.cargo.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "{tc}"
  }},
  "rust-analyzer.server.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "{tc}"
  }},
  "rust-analyzer.check.command": "clippy",
  "rust-analyzer.check.allTargets": false,
  "rust-analyzer.check.extraArgs": [
    "--offline"
  ],
  "rust-analyzer.procMacro.enable": true,
  "rustauto.svdFile": "{svd_path}"
}}
"#,
            triple = target.triple,
        ),
        TemplateKind::CFfi => format!(
            r#"{{
  "rust-analyzer.cargo.target": "{triple}",
  "rust-analyzer.cargo.allTargets": false,
  "rust-analyzer.cargo.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "{tc}"
  }},
  "rust-analyzer.server.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "{tc}"
  }},
  "rust-analyzer.check.command": "clippy",
  "rust-analyzer.check.allTargets": false,
  "rust-analyzer.check.extraArgs": [
    "--offline"
  ],
  "rust-analyzer.procMacro.enable": true,
  "clangd.path": "{clangd_path}",
  "clangd.arguments": [
    "--background-index",
    "--compile-commands-dir=${{workspaceFolder}}/target/rustauto",
    "--query-driver={clang_glob}"
  ],
  "rustauto.svdFile": "{svd_path}"
}}
"#,
            triple = target.triple,
        ),
        TemplateKind::CmakeCpp | TemplateKind::AutosarSwc => {
            let linked_crate = if template == TemplateKind::AutosarSwc {
                "rust_swc/Cargo.toml"
            } else {
                "rust_dsp/Cargo.toml"
            };
            format!(
                r#"{{
  "rust-analyzer.linkedProjects": [
    "{linked_crate}"
  ],
  "rust-analyzer.cargo.target": "{triple}",
  "rust-analyzer.cargo.allTargets": false,
  "rust-analyzer.cargo.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "{tc}"
  }},
  "rust-analyzer.server.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "{tc}"
  }},
  "clangd.path": "{clangd_path}",
  "clangd.arguments": [
    "--background-index",
    "--compile-commands-dir=${{workspaceFolder}}/build",
    "--query-driver={clang_glob}"
  ],
  "rustauto.svdFile": "{svd_path}"
}}
"#,
                triple = target.triple,
            )
        }
    }
}

pub fn render_vscode_extensions(template: TemplateKind) -> String {
    let mut recs = vec![
        "mcu-debug.peripheral-viewer",
        "ms-vscode.cpptools",
        "rust-lang.rust-analyzer",
    ];
    match template {
        TemplateKind::CFfi => {
            recs.push("llvm-vs-code-extensions.vscode-clangd");
        }
        TemplateKind::CmakeCpp | TemplateKind::AutosarSwc => {
            recs.push("llvm-vs-code-extensions.vscode-clangd");
            recs.push("ms-vscode.cmake-tools");
        }
        TemplateKind::NoStd | TemplateKind::Std => {}
    }
    let items = recs
        .iter()
        .map(|id| format!("    \"{id}\""))
        .collect::<Vec<_>>()
        .join(",\n");
    format!("{{\n  \"recommendations\": [\n{items}\n  ]\n}}\n")
}

const TASK_BUILD_DEBUG: &str = "RustAuto: Build Debug";
const TASK_BUILD_RELEASE: &str = "RustAuto: Build Release";
const TASK_EXPORT_FLASH_DEBUG: &str = "RustAuto: Export Flash Images (Debug)";
const TASK_EXPORT_FLASH_RELEASE: &str = "RustAuto: Export Flash Images (Release)";
const TASK_QEMU_GDB_DEBUG: &str = "RustAuto: QEMU GDB Server (Debug)";
const TASK_QEMU_GDB_RELEASE: &str = "RustAuto: QEMU GDB Server (Release)";

pub fn render_vscode_tasks(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    let bsp = select_bsp(target, cpu, board);
    let mut tasks: Vec<String> = Vec::new();
    let (debug_elf, release_elf) = if template.is_cmake() {
        (
            format!("${{workspaceFolder}}/build/{project_name}.elf"),
            format!("${{workspaceFolder}}/build-release/{project_name}.elf"),
        )
    } else {
        (
            format!(
                "${{workspaceFolder}}/target/{}/debug/{project_name}",
                target.triple
            ),
            format!(
                "${{workspaceFolder}}/target/{}/release/{project_name}",
                target.triple
            ),
        )
    };

    match template {
        TemplateKind::NoStd | TemplateKind::Std | TemplateKind::CFfi => {
            tasks.push(format!(
                r#"    {{
      "label": "{TASK_BUILD_DEBUG}",
      "type": "shell",
      "command": "cargo",
      "args": [
        "build",
        "--offline"
      ],
      "group": {{
        "kind": "build",
        "isDefault": true
      }},
      "problemMatcher": [
        "$rustc"
      ]
    }}"#
            ));
            tasks.push(format!(
                r#"    {{
      "label": "{TASK_BUILD_RELEASE}",
      "type": "shell",
      "command": "cargo",
      "args": [
        "build",
        "--offline",
        "--release"
      ],
      "group": "build",
      "problemMatcher": [
        "$rustc"
      ]
    }}"#
            ));
            tasks.push(
                r#"    {
      "label": "RustAuto: Clippy",
      "type": "shell",
      "command": "cargo",
      "args": [
        "clippy",
        "--offline"
      ],
      "problemMatcher": [
        "$rustc"
      ]
    }"#
                .to_string(),
            );
            if template == TemplateKind::CFfi {
                let clang_tidy =
                    escape_quoted(&path_str(&assets.prefix_dir.join("bin").join("clang-tidy")));
                let abi_arg = if target.abi == "ccrh" {
                    "        \"-mabi=ccrh\",\n"
                } else {
                    ""
                };
                tasks.push(format!(
                    r#"    {{
      "label": "RustAuto: Analyze (clang-tidy)",
      "type": "shell",
      "command": "{clang_tidy}",
      "args": [
        "csrc/native_c.c",
        "csrc/native_cpp.cpp",
        "--",
        "--target={llvm_target}",
        "-mcpu={cpu}",
{abi_arg}        "-ffreestanding",
        "-Icsrc"
      ],
      "problemMatcher": []
    }}"#,
                    llvm_target = target.llvm_target,
                ));
            }
        }
        TemplateKind::CmakeCpp | TemplateKind::AutosarSwc => {
            tasks.push(
                r#"    {
      "label": "RustAuto: Configure Debug",
      "type": "shell",
      "command": "cmake",
      "args": [
        "--preset",
        "debug"
      ],
      "problemMatcher": []
    }"#
                .to_string(),
            );
            tasks.push(format!(
                r#"    {{
      "label": "{TASK_BUILD_DEBUG}",
      "type": "shell",
      "command": "cmake",
      "args": [
        "--build",
        "--preset",
        "debug"
      ],
      "dependsOn": [
        "RustAuto: Configure Debug"
      ],
      "group": {{
        "kind": "build",
        "isDefault": true
      }},
      "problemMatcher": [
        "$gcc"
      ]
    }}"#
            ));
            tasks.push(
                r#"    {
      "label": "RustAuto: Configure Release",
      "type": "shell",
      "command": "cmake",
      "args": [
        "--preset",
        "release"
      ],
      "problemMatcher": []
    }"#
                .to_string(),
            );
            tasks.push(format!(
                r#"    {{
      "label": "{TASK_BUILD_RELEASE}",
      "type": "shell",
      "command": "cmake",
      "args": [
        "--build",
        "--preset",
        "release"
      ],
      "dependsOn": [
        "RustAuto: Configure Release"
      ],
      "group": "build",
      "problemMatcher": [
        "$gcc"
      ]
    }}"#
            ));
            tasks.push(
                r#"    {
      "label": "RustAuto: Configure Analyze",
      "type": "shell",
      "command": "cmake",
      "args": [
        "--preset",
        "analyze"
      ],
      "problemMatcher": []
    }"#
                .to_string(),
            );
            tasks.push(
                r#"    {
      "label": "RustAuto: Analyze (clang-tidy)",
      "type": "shell",
      "command": "cmake",
      "args": [
        "--build",
        "--preset",
        "analyze"
      ],
      "dependsOn": [
        "RustAuto: Configure Analyze"
      ],
      "problemMatcher": [
        "$gcc"
      ]
    }"#
                .to_string(),
            );
        }
    }

    let (debug_out_base, release_out_base) = if template == TemplateKind::CmakeCpp {
        (
            format!("${{workspaceFolder}}/build/{project_name}"),
            format!("${{workspaceFolder}}/build-release/{project_name}"),
        )
    } else {
        (
            format!(
                "${{workspaceFolder}}/target/{}/debug/{project_name}",
                target.triple
            ),
            format!(
                "${{workspaceFolder}}/target/{}/release/{project_name}",
                target.triple
            ),
        )
    };

    for (label, depends_on, elf_path, out_base) in [
        (
            TASK_EXPORT_FLASH_DEBUG,
            TASK_BUILD_DEBUG,
            debug_elf.as_str(),
            debug_out_base.as_str(),
        ),
        (
            TASK_EXPORT_FLASH_RELEASE,
            TASK_BUILD_RELEASE,
            release_elf.as_str(),
            release_out_base.as_str(),
        ),
    ] {
        let escaped_elf = escape_quoted(elf_path);
        let escaped_hex = escape_quoted(&format!("{out_base}.hex"));
        let escaped_srec = escape_quoted(&format!("{out_base}.srec"));
        tasks.push(format!(
            r#"    {{
      "label": "{label}",
      "type": "shell",
      "command": "rustauto-image",
      "args": [
        "{escaped_elf}",
        "--hex",
        "{escaped_hex}",
        "--srec",
        "{escaped_srec}"
      ],
      "dependsOn": [
        "{depends_on}"
      ],
      "problemMatcher": []
    }}"#
        ));
    }

    if board == BoardMode::Qemu {
        for (label, depends_on, elf_path) in [
            (TASK_QEMU_GDB_DEBUG, TASK_BUILD_DEBUG, debug_elf),
            (TASK_QEMU_GDB_RELEASE, TASK_BUILD_RELEASE, release_elf),
        ] {
            let escaped_elf = escape_quoted(&elf_path);
            tasks.push(format!(
                r#"    {{
      "label": "{label}",
      "type": "shell",
      "command": "rustauto-runner",
      "args": [
        "--cpu",
        "{cpu}",
        "--gdb",
        "{port}",
        "{escaped_elf}"
      ],
      "dependsOn": [
        "{depends_on}"
      ],
      "isBackground": true,
      "problemMatcher": [
        {{
          "owner": "rustauto-qemu",
          "pattern": {{
            "regexp": "^$"
          }},
          "background": {{
            "activeOnStart": true,
            "beginsPattern": "^\\[rustauto-runner\\] Starting ",
            "endsPattern": "^\\[rustauto-runner\\] Attach with:"
          }}
        }}
      ]
    }}"#,
                port = bsp.gdb_port,
            ));
        }
    }

    format!(
        "{{\n  \"version\": \"2.0.0\",\n  \"tasks\": [\n{}\n  ]\n}}\n",
        tasks.join(",\n")
    )
}

fn default_debug_elf(project_name: &str, target: &CatalogTarget, template: TemplateKind) -> String {
    if template == TemplateKind::CmakeCpp {
        format!("build/{project_name}.elf")
    } else {
        format!("target/{}/debug/{project_name}", target.triple)
    }
}

fn render_launch_setup_commands(
    target: &CatalogTarget,
    entry_sym: Option<&str>,
    gdb_helper_escaped: &str,
) -> String {
    let mut cmds = vec![(
        "Enable pretty printing".to_string(),
        "-enable-pretty-printing".to_string(),
    )];
    if target.arch == Architecture::TriCore {
        let tc18_flag = if target.cpu_profile == CpuProfile::Tc18 {
            1
        } else {
            0
        };
        cmds.push((
            "Select TriCore PCXI CSA layout".to_string(),
            format!("set $rustauto_tc18 = {tc18_flag}"),
        ));
    }
    cmds.push((
        "Load RustAuto GDB Python decoders".to_string(),
        format!("source {gdb_helper_escaped}"),
    ));
    if let Some(entry) = entry_sym {
        cmds.push((format!("Break on {entry}"), format!("break {entry}")));
        cmds.push(("Break on _halt".to_string(), "break _halt".to_string()));
    }
    for sym in trap_breakpoints(target) {
        cmds.push((format!("Break on {sym}"), format!("break {sym}")));
    }

    cmds.into_iter()
        .map(|(desc, text)| {
            format!(
                r#"        {{
          "description": "{desc}",
          "text": "{text}",
          "ignoreFailures": true
        }}"#,
                desc = escape_quoted(&desc),
                text = escape_quoted(&text),
            )
        })
        .collect::<Vec<_>>()
        .join(",\n")
}

pub fn render_vscode_launch(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    let profile = DebuggerProfile::resolve(target, cpu, template, board);
    let entry_sym = profile.entry_symbol;
    let board_label = profile.board_label;
    let arch_label = profile.arch_label;
    let (debug_pre_launch, release_pre_launch) = if board == BoardMode::Qemu {
        (TASK_QEMU_GDB_DEBUG, TASK_QEMU_GDB_RELEASE)
    } else {
        (TASK_BUILD_DEBUG, TASK_BUILD_RELEASE)
    };
    let (debug_program, release_program) = if template.is_cmake() {
        (
            format!("${{workspaceFolder}}/build/{project_name}.elf"),
            format!("${{workspaceFolder}}/build-release/{project_name}.elf"),
        )
    } else {
        (
            format!(
                "${{workspaceFolder}}/target/{}/debug/{project_name}",
                target.triple
            ),
            format!(
                "${{workspaceFolder}}/target/{}/release/{project_name}",
                target.triple
            ),
        )
    };
    let gdb_helper = resolved_gdb_helper_path(assets);
    let launch_setup = render_launch_setup_commands(target, Some(entry_sym), &gdb_helper);
    let attach_setup = render_launch_setup_commands(target, None, &gdb_helper);

    format!(
        r#"{{
  "version": "0.2.0",
  "configurations": [
    {{
      "name": "Debug {project_name} ({arch_label} {cpu} {board_label} :{port})",
      "type": "cppdbg",
      "request": "launch",
      "program": "{debug_program}",
      "cwd": "${{workspaceFolder}}",
      "preLaunchTask": "{debug_pre_launch}",
      "MIMode": "gdb",
      "miDebuggerPath": "gdb-multiarch",
      "miDebuggerServerAddress": "localhost:{port}",
      "stopAtEntry": false,
      "svdFile": "${{config:rustauto.svdFile}}",
      "setupCommands": [
{launch_setup}
      ]
    }},
    {{
      "name": "Debug {project_name} Release ({arch_label} {cpu} {board_label} :{port})",
      "type": "cppdbg",
      "request": "launch",
      "program": "{release_program}",
      "cwd": "${{workspaceFolder}}",
      "preLaunchTask": "{release_pre_launch}",
      "MIMode": "gdb",
      "miDebuggerPath": "gdb-multiarch",
      "miDebuggerServerAddress": "localhost:{port}",
      "stopAtEntry": false,
      "svdFile": "${{config:rustauto.svdFile}}",
      "setupCommands": [
{launch_setup}
      ]
    }},
    {{
      "name": "Crash Attach (No Reset) {project_name} ({arch_label} {cpu} {board_label} :{port})",
      "type": "cppdbg",
      "request": "launch",
      "program": "{debug_program}",
      "cwd": "${{workspaceFolder}}",
      "MIMode": "gdb",
      "miDebuggerPath": "gdb-multiarch",
      "miDebuggerServerAddress": "localhost:{port}",
      "stopAtEntry": false,
      "svdFile": "${{config:rustauto.svdFile}}",
      "setupCommands": [
{attach_setup}
      ]
    }}
  ]
}}
"#,
        port = profile.gdb_port,
    )
}

pub fn render_debug_cmm(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
) -> String {
    let profile = DebuggerProfile::resolve(target, cpu, template, board);
    let default_elf = default_debug_elf(project_name, target, template);
    let entry_sym = profile.entry_symbol;
    let banner = profile.t32_banner;
    let trap_bp_blocks = trap_breakpoints(target)
        .iter()
        .map(|sym| format!("IF sYmbol.EXIST({sym})\n(\n  Break.Set {sym} /Program\n)"))
        .collect::<Vec<_>>()
        .join("\n");
    let sfr_hint = sfr_peripherals(target).join(", ");

    format!(
        r#"; =============================================================================
; RustAuto Lauterbach TRACE32 Script — {banner} ({project_name})
; =============================================================================
; Usage:
;   DO debug.cmm [path/to/firmware.elf] [{t32_cpu}] [ram|flash]
;
; Target: {triple} (board: {board})
; Starter SFR peripherals: {sfr_hint}
; =============================================================================

ENTRY &elf &cpu &mode

IF "&elf"==""
(
  &elf="{default_elf}"
)
IF "&cpu"==""
(
  &cpu="{t32_cpu}"
)
IF "&mode"==""
(
  &mode="{t32_mode}"
)

RESet
SYStem.CPU &cpu
SYStem.Up

IF STRing.LoWeR("&mode")=="flash"
(
  FLASH.ReProgram ALL /Erase
  Data.LOAD.Elf "&elf"
  FLASH.ReProgram off
  SYStem.RESetTarget
)
ELSE
(
  Data.LOAD.Elf "&elf"
)

IF sYmbol.EXIST({entry_sym})
(
  Break.Set {entry_sym} /Program
)
IF sYmbol.EXIST(_halt)
(
  Break.Set _halt /Program
)
{trap_bp_blocks}

; Starter source, register, SFR peripheral, call stack, and trace views
WinCLEAR
WinPOS 0% 0% 55% 60%
List.auto
WinPOS 55% 0% 45% 35%
Register.view /SpotLight
WinPOS 55% 35% 45% 25%
PER.view
WinPOS 0% 60% 55% 40%
Frame.view /Locals /Caller
WinPOS 55% 60% 45% 40%
Trace.List

ENDDO
"#,
        t32_cpu = profile.device_name,
        t32_mode = profile.t32_default_mode,
        triple = target.triple,
        board = board.as_str(),
    )
}

pub fn render_gdbinit(
    project_name: &str,
    target: &CatalogTarget,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    let profile = DebuggerProfile::resolve(target, target.default_cpu, template, board);
    let entry_sym = profile.entry_symbol;
    let arch_title = match target.cpu_profile {
        CpuProfile::Tc162 => "TriCore TC1.6.2",
        CpuProfile::Tc18 => "TriCore TC1.8",
        CpuProfile::G3m | CpuProfile::G4mh => "RH850",
    };
    let (reg_cmd, reg_doc, tc18_init) = match target.arch {
        Architecture::TriCore => (
            "info registers d2 d14 d15 a0 a1 a8 a9 a10 a11 pc psw pcxi fcx lcx",
            "Inspect TriCore return register (d2), trap class/TIN (d14/d15), SDA bases (a0/a1/a8/a9), stack (a10), return addr (a11), and CSA state.",
            if target.cpu_profile == CpuProfile::Tc18 {
                "set $rustauto_tc18 = 1\n"
            } else {
                "set $rustauto_tc18 = 0\n"
            },
        ),
        Architecture::Rh850 => (
            "info registers r3 r4 r5 r10 r30 r31 pc psw eiic feic eipc fepc",
            "Inspect RH850 stack (r3/sp), gp (r4), tp (r5), return/vector ID (r10), ep (r30), lp (r31), pc, psw, and exception cause/PC registers (eiic, feic, eipc, fepc).",
            "",
        ),
    };
    let trap_bps = trap_breakpoints(target)
        .iter()
        .map(|sym| format!("break {sym}"))
        .collect::<Vec<_>>()
        .join("\n");
    let gdb_helper = escape_quoted(&resolved_gdb_helper_path(assets));

    format!(
        r#"# RustAuto GDB Init — {project_name} ({triple}, board: {board})
set pagination off
set confirm off
set print pretty on
set disassemble-next-line auto
{tc18_init}
target remote localhost:{port}

break {entry_sym}
break _halt
{trap_bps}

define rustauto-regs
  printf "=== {arch_title} Key Registers ===\n"
  {reg_cmd}
end
document rustauto-regs
{reg_doc}
end

# Load RustAuto Python GDB decoders (rustauto-csa, rustauto-trap, rustauto-exc, rustauto-watch).
# If gdb-multiarch is built without Python support, GDB prints a warning below while
# rustauto-regs and the default breakpoints above remain active.
python
import os
_helper = "{gdb_helper}"
if os.path.isfile(_helper):
    with open(_helper, "rb") as _fh:
        exec(compile(_fh.read(), _helper, "exec"), globals())
else:
    print("WARNING: RustAuto GDB Python helper not found at " + _helper + " (rustauto-regs remains available)")
end
"#,
        triple = target.triple,
        board = board.as_str(),
        port = profile.gdb_port,
    )
}

pub fn render_pls_ude_wsx(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    let profile = DebuggerProfile::resolve(target, cpu, template, board);
    let default_elf = default_debug_elf(project_name, target, template);
    let entry_sym = profile.entry_symbol;
    let arch_name = profile.arch_label;
    let device_name = profile.device_name;
    let core_name = profile.ude_core;
    let interface_hint = profile.ude_interface;
    let trap_bps_xml = trap_breakpoints(target)
        .iter()
        .map(|sym| format!("    <Breakpoint Symbol=\"{sym}\" Enabled=\"true\" />"))
        .collect::<Vec<_>>()
        .join("\n");
    let sfr_views_xml = sfr_peripherals(target)
        .iter()
        .map(|periph| format!("    <SFRView Peripheral=\"{periph}\" OpenOnStart=\"true\" />"))
        .collect::<Vec<_>>()
        .join("\n");
    let svd_xml = escape_xml(&resolved_svd_path(target, assets));
    let trace_iface = trace_interface(target);

    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!--
  RustAuto PLS UDE Starter Workspace — {project_comment}
  Target: {triple_comment} (cpu: {cpu_comment}, board: {board_str})
  Open in PLS UDE, select your hardware target interface ({interface_hint}),
  and load the compiled ELF image to debug with full DWARF symbols.
-->
<UDEWorkspace version="1.0">
  <Project Name="{project_xml}" TargetTriple="{triple_xml}" BoardMode="{board_str}" />
  <Target>
    <Architecture>{arch_name}</Architecture>
    <Device>{device_name}</Device>
    <CpuProfile>{cpu_xml}</CpuProfile>
    <Core>{core_name}</Core>
    <Interface>{interface_hint}</Interface>
  </Target>
  <Program>
    <BinaryPath>{elf_xml}</BinaryPath>
    <LoadSymbols>true</LoadSymbols>
    <ResetOnConnect>true</ResetOnConnect>
  </Program>
  <Breakpoints>
    <Breakpoint Symbol="{entry_sym}" Enabled="true" />
    <Breakpoint Symbol="_halt" Enabled="true" />
{trap_bps_xml}
  </Breakpoints>
  <Peripherals>
    <SVDFile>{svd_xml}</SVDFile>
{sfr_views_xml}
  </Peripherals>
  <Trace>
    <Enabled>true</Enabled>
    <Interface>{trace_iface}</Interface>
    <OpenTraceWindow>true</OpenTraceWindow>
  </Trace>
</UDEWorkspace>
"#,
        project_comment = sanitize_xml_comment(project_name),
        triple_comment = sanitize_xml_comment(target.triple),
        cpu_comment = sanitize_xml_comment(cpu),
        board_str = board.as_str(),
        project_xml = escape_xml(project_name),
        triple_xml = escape_xml(target.triple),
        cpu_xml = escape_xml(cpu),
        elf_xml = escape_xml(&default_elf),
    )
}

pub fn render_winidea_xjrf(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    let profile = DebuggerProfile::resolve(target, cpu, template, board);
    let default_elf = default_debug_elf(project_name, target, template);
    let entry_sym = profile.entry_symbol;
    let arch_name = profile.arch_label;
    let device_name = profile.device_name;
    let core_name = profile.winidea_core;
    let trap_bps_xml = trap_breakpoints(target)
        .iter()
        .map(|sym| format!("        <Breakpoint Symbol=\"{sym}\" Enabled=\"true\" />"))
        .collect::<Vec<_>>()
        .join("\n");
    let sfr_views_xml = sfr_peripherals(target)
        .iter()
        .map(|periph| format!("        <SFRView Peripheral=\"{periph}\" OpenOnStart=\"true\" />"))
        .collect::<Vec<_>>()
        .join("\n");
    let svd_xml = escape_xml(&resolved_svd_path(target, assets));
    let trace_iface = trace_interface(target);

    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!--
  RustAuto TASKING winIDEA Starter Workspace — {project_comment}
  Target: {triple_comment} (cpu: {cpu_comment}, board: {board_str})
  Open in TASKING winIDEA (iC7mini / BlueBox) to download and debug the ELF image.
-->
<Root>
  <Options>
    <Project Name="{project_xml}" TargetTriple="{triple_xml}" BoardMode="{board_str}" />
    <Hardware>
      <Emulator>iC7mini</Emulator>
      <Architecture>{arch_name}</Architecture>
      <Device>{device_name}</Device>
      <SubCPU>{device_name}</SubCPU>
      <Core>{core_name}</Core>
      <CpuProfile>{cpu_xml}</CpuProfile>
    </Hardware>
    <Debug>
      <DownloadFiles>
        <File Path="{elf_xml}" Format="ELF" LoadCode="true" LoadSymbols="true" />
      </DownloadFiles>
      <Breakpoints>
        <Breakpoint Symbol="{entry_sym}" Enabled="true" />
        <Breakpoint Symbol="_halt" Enabled="true" />
{trap_bps_xml}
      </Breakpoints>
      <SFRViews>
        <SVDFile>{svd_xml}</SVDFile>
{sfr_views_xml}
      </SFRViews>
      <Trace>
        <Enabled>true</Enabled>
        <Interface>{trace_iface}</Interface>
        <OpenAnalyzerWindow>true</OpenAnalyzerWindow>
      </Trace>
    </Debug>
  </Options>
</Root>
"#,
        project_comment = sanitize_xml_comment(project_name),
        triple_comment = sanitize_xml_comment(target.triple),
        cpu_comment = sanitize_xml_comment(cpu),
        board_str = board.as_str(),
        project_xml = escape_xml(project_name),
        triple_xml = escape_xml(target.triple),
        cpu_xml = escape_xml(cpu),
        elf_xml = escape_xml(&default_elf),
    )
}

pub fn render_csplus_mtpj(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
) -> String {
    let default_elf = if template == TemplateKind::CmakeCpp {
        format!("build/{project_name}.elf")
    } else {
        format!("target/{}/debug/{project_name}", target.triple)
    };
    let entry_sym = if target.os == "rustauto" || template == TemplateKind::CmakeCpp {
        "main"
    } else {
        "rust_main"
    };
    let (device_id, core_name) = match target.cpu_profile {
        CpuProfile::G3m => ("R7F701587", "PE1"),
        _ => ("R7F702544", "PE0"),
    };
    let debug_tool = if board == BoardMode::Iss {
        "RH850 Simulator (ISS)"
    } else {
        "RH850 E2 Emulator"
    };

    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!--
  RustAuto Renesas CS+ Starter Project — {project_comment}
  Target: {triple_comment} (cpu: {cpu_comment}, device: {device_id}, board: {board_str})
  Open in Renesas CS+ for CC (with RH850 ISS or E2 Emulator) and run debug_csplus.py
  or download {elf_comment} to debug with full DWARF symbols.
-->
<MicomToolCommonProjectFile Version="1.00">
  <CreatorType Name="CubeSuite+" Version="V8.11.00" />
  <Project Name="{project_xml}" TargetTriple="{triple_xml}" BoardMode="{board_str}">
    <Device>{device_id}</Device>
    <CpuCore>{core_name}</CpuCore>
    <CpuProfile>{cpu_xml}</CpuProfile>
    <DebugTool>{debug_tool}</DebugTool>
    <DownloadFiles>
      <File Path="{elf_xml}" Format="ELF" LoadCode="true" LoadSymbols="true" />
    </DownloadFiles>
    <Breakpoints>
      <Breakpoint Symbol="{entry_sym}" Enabled="true" />
      <Breakpoint Symbol="_halt" Enabled="true" />
    </Breakpoints>
  </Project>
</MicomToolCommonProjectFile>
"#,
        project_comment = sanitize_xml_comment(project_name),
        triple_comment = sanitize_xml_comment(target.triple),
        cpu_comment = sanitize_xml_comment(cpu),
        elf_comment = sanitize_xml_comment(&default_elf),
        board_str = board.as_str(),
        project_xml = escape_xml(project_name),
        triple_xml = escape_xml(target.triple),
        cpu_xml = escape_xml(cpu),
        elf_xml = escape_xml(&default_elf),
    )
}

pub fn render_csplus_debug_py(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
) -> String {
    let default_elf = if template == TemplateKind::CmakeCpp {
        format!("build/{project_name}.elf")
    } else {
        format!("target/{}/debug/{project_name}", target.triple)
    };
    let entry_sym = if target.os == "rustauto" || template == TemplateKind::CmakeCpp {
        "main"
    } else {
        "rust_main"
    };
    let device_id = match target.cpu_profile {
        CpuProfile::G3m => "R7F701587",
        _ => "R7F702544",
    };
    let tool_mode = if board == BoardMode::Iss {
        "Simulator"
    } else {
        "E2"
    };

    format!(
        r#"# RustAuto Renesas CS+ Python Debug Script — {project_comment}
# Target: {triple_comment} (cpu: {cpu_comment}, device: {device_id}, board: {board_str})
# Run inside CS+ Python Console (or CubeSuite+.exe /ps debug_csplus.py).

ELF_PATH = "{elf_escaped}"
DEVICE_ID = "{device_id}"
DEBUG_TOOL = "{tool_mode}"
ENTRY_SYMBOL = "{entry_sym}"
HALT_SYMBOL = "_halt"


def run_session():
    debugger.Connect()
    debugger.Download.LoadModule(ELF_PATH, DownloadOption.All)
    debugger.Breakpoint.Set(ENTRY_SYMBOL)
    debugger.Breakpoint.Set(HALT_SYMBOL)
    debugger.Reset()
    debugger.Go()
    for reg in ("r3", "r4", "r5", "r10", "r30", "r31", "pc", "psw"):
        print("{{}} = 0x{{:08X}}".format(reg, debugger.Register.GetValue(reg)))


if __name__ == "__main__":
    run_session()
"#,
        project_comment = sanitize_comment(project_name),
        triple_comment = sanitize_comment(target.triple),
        cpu_comment = sanitize_comment(cpu),
        board_str = board.as_str(),
        elf_escaped = escape_quoted(&default_elf),
    )
}

pub fn render_e2studio_launch(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
) -> String {
    let default_elf = if template == TemplateKind::CmakeCpp {
        format!("build/{project_name}.elf")
    } else {
        format!("target/{}/debug/{project_name}", target.triple)
    };
    let entry_sym = if target.os == "rustauto" || template == TemplateKind::CmakeCpp {
        "main"
    } else {
        "rust_main"
    };
    let device_id = match target.cpu_profile {
        CpuProfile::G3m => "R7F701587",
        _ => "R7F702544",
    };
    let gdb_server_target = if board == BoardMode::Iss {
        "SIMULATOR"
    } else {
        "E2"
    };

    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!--
  RustAuto Renesas e2 studio Launch Configuration — {project_comment}
  Target: {triple_comment} (cpu: {cpu_comment}, device: {device_id}, board: {board_str})
  Import into Renesas e2 studio (Run -> Debug Configurations -> Renesas GDB Hardware Debugging).
-->
<launchConfiguration type="com.renesas.cdt.launch.dsf.gdbremote.launchConfigurationType">
    <stringAttribute key="com.renesas.cdt.core.targetDevice" value="{device_id}"/>
    <stringAttribute key="com.renesas.cdt.core.targetFamily" value="RH850"/>
    <stringAttribute key="com.renesas.cdt.core.cpuProfile" value="{cpu_xml}"/>
    <stringAttribute key="com.renesas.cdt.core.debugTarget" value="{gdb_server_target}"/>
    <stringAttribute key="org.eclipse.cdt.launch.PROGRAM_NAME" value="{elf_xml}"/>
    <stringAttribute key="org.eclipse.cdt.launch.PROJECT_ATTR" value="{project_xml}"/>
    <booleanAttribute key="org.eclipse.cdt.debug.gdbjtag.core.setStopAt" value="true"/>
    <stringAttribute key="org.eclipse.cdt.debug.gdbjtag.core.stopAt" value="{entry_sym}"/>
    <stringAttribute key="org.eclipse.cdt.debug.gdbjtag.core.initCommands" value="break {entry_sym}&#10;break _halt"/>
    <stringAttribute key="org.eclipse.cdt.debug.gdbjtag.core.ipAddress" value="localhost"/>
    <intAttribute key="org.eclipse.cdt.debug.gdbjtag.core.portNumber" value="61234"/>
</launchConfiguration>
"#,
        project_comment = sanitize_xml_comment(project_name),
        triple_comment = sanitize_xml_comment(target.triple),
        cpu_comment = sanitize_xml_comment(cpu),
        board_str = board.as_str(),
        cpu_xml = escape_xml(cpu),
        elf_xml = escape_xml(&default_elf),
        project_xml = escape_xml(project_name),
    )
}

pub fn render_gitignore(template: TemplateKind) -> &'static str {
    match template {
        TemplateKind::CmakeCpp => "/build\n/build-release\n/build-analyze\n/rust_dsp/target\n",
        TemplateKind::AutosarSwc => "/build\n/build-release\n/build-analyze\n/rust_swc/target\n",
        TemplateKind::NoStd | TemplateKind::Std | TemplateKind::CFfi => "/target\n",
    }
}
