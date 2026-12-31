use crate::{BoardMode, ResolvedAssets, TemplateKind};
use rustauto_targets::catalog::CatalogTarget;
use rustauto_targets::{Architecture, CpuProfile};

const TRICORE_3_UDE_CORES: &[&str] = &["Core0", "Core1", "Core2"];
const TRICORE_3_WINIDEA_CORES: &[&str] = &["CPU0", "CPU1", "CPU2"];
const TRICORE_6_UDE_CORES: &[&str] = &["Core0", "Core1", "Core2", "Core3", "Core4", "Core5"];
const TRICORE_6_WINIDEA_CORES: &[&str] = &["CPU0", "CPU1", "CPU2", "CPU3", "CPU4", "CPU5"];
const RH850_G3M_CORES: &[&str] = &["PE1", "PE2"];
const RH850_G4MH_CORES: &[&str] = &["PE0", "PE1", "PE2", "PE3"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuDebuggerDevice {
    pub arch_label: &'static str,
    pub device_name: &'static str,
    pub ude_core: &'static str,
    pub winidea_core: &'static str,
    pub ude_cores: &'static [&'static str],
    pub winidea_cores: &'static [&'static str],
    pub default_cores: usize,
    pub ude_interface: &'static str,
    pub t32_banner: &'static str,
}

impl CpuDebuggerDevice {
    pub const fn max_cores(&self) -> usize {
        self.ude_cores.len()
    }
}

pub fn resolve_cpu_debugger_device(cpu_profile: CpuProfile, cpu: &str) -> CpuDebuggerDevice {
    match (cpu_profile, cpu) {
        (CpuProfile::Tc162, "tc27x") => CpuDebuggerDevice {
            arch_label: "TriCore",
            device_name: "TC277TP",
            ude_core: "Core0",
            winidea_core: "CPU0",
            ude_cores: TRICORE_3_UDE_CORES,
            winidea_cores: TRICORE_3_WINIDEA_CORES,
            default_cores: 1,
            ude_interface: "DAS / UAD2pro",
            t32_banner: "Infineon AURIX TC3xx (TC1.6.2)",
        },
        (CpuProfile::Tc162, "tc39x") => CpuDebuggerDevice {
            arch_label: "TriCore",
            device_name: "TC397XP",
            ude_core: "Core0",
            winidea_core: "CPU0",
            ude_cores: TRICORE_6_UDE_CORES,
            winidea_cores: TRICORE_6_WINIDEA_CORES,
            default_cores: 1,
            ude_interface: "DAS / UAD2pro",
            t32_banner: "Infineon AURIX TC3xx (TC1.6.2)",
        },
        (CpuProfile::Tc162, _) => CpuDebuggerDevice {
            arch_label: "TriCore",
            device_name: "TC377TP",
            ude_core: "Core0",
            winidea_core: "CPU0",
            ude_cores: TRICORE_3_UDE_CORES,
            winidea_cores: TRICORE_3_WINIDEA_CORES,
            default_cores: 1,
            ude_interface: "DAS / UAD2pro",
            t32_banner: "Infineon AURIX TC3xx (TC1.6.2)",
        },
        (CpuProfile::Tc18, "tc49x") => CpuDebuggerDevice {
            arch_label: "TriCore",
            device_name: "TC499XE",
            ude_core: "Core0",
            winidea_core: "CPU0",
            ude_cores: TRICORE_6_UDE_CORES,
            winidea_cores: TRICORE_6_WINIDEA_CORES,
            default_cores: 1,
            ude_interface: "DAS / UAD2next",
            t32_banner: "Infineon AURIX TC4xx (TC1.8)",
        },
        (CpuProfile::Tc18, _) => CpuDebuggerDevice {
            arch_label: "TriCore",
            device_name: "TC4D9XP",
            ude_core: "Core0",
            winidea_core: "CPU0",
            ude_cores: TRICORE_6_UDE_CORES,
            winidea_cores: TRICORE_6_WINIDEA_CORES,
            default_cores: 1,
            ude_interface: "DAS / UAD2next",
            t32_banner: "Infineon AURIX TC4xx (TC1.8)",
        },
        (CpuProfile::G3m, _) => CpuDebuggerDevice {
            arch_label: "RH850",
            device_name: "R7F701587",
            ude_core: "PE1",
            winidea_core: "PE1",
            ude_cores: RH850_G3M_CORES,
            winidea_cores: RH850_G3M_CORES,
            default_cores: 1,
            ude_interface: "UAD2pro / E2",
            t32_banner: "Renesas RH850/G3M",
        },
        (CpuProfile::G4mh, _) => CpuDebuggerDevice {
            arch_label: "RH850",
            device_name: "R7F702544",
            ude_core: "PE0",
            winidea_core: "PE0",
            ude_cores: RH850_G4MH_CORES,
            winidea_cores: RH850_G4MH_CORES,
            default_cores: 1,
            ude_interface: "UAD2next / E2",
            t32_banner: "Renesas RH850/U2x (G4MH)",
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactPaths {
    pub debug_elf: String,
    pub release_elf: String,
    pub debug_flash_base: String,
    pub release_flash_base: String,
}

pub fn workspace_core_package_name(project_name: &str) -> String {
    format!("{project_name}-core")
}

pub fn workspace_firmware_package_name(project_name: &str, core_index: Option<usize>) -> String {
    match core_index {
        Some(idx) => format!("{project_name}-core{idx}"),
        None => format!("{project_name}-firmware"),
    }
}

pub fn workspace_primary_firmware_package_name(project_name: &str, cores: usize) -> String {
    if cores > 1 {
        workspace_firmware_package_name(project_name, Some(0))
    } else {
        workspace_firmware_package_name(project_name, None)
    }
}

impl ArtifactPaths {
    pub fn resolve(project_name: &str, target: &CatalogTarget, template: TemplateKind) -> Self {
        Self::resolve_with_cores(project_name, target, template, 1)
    }

    pub fn resolve_with_cores(
        project_name: &str,
        target: &CatalogTarget,
        template: TemplateKind,
        cores: usize,
    ) -> Self {
        if template.is_cmake() {
            Self {
                debug_elf: format!("build/{project_name}.elf"),
                release_elf: format!("build-release/{project_name}.elf"),
                debug_flash_base: format!("build/{project_name}"),
                release_flash_base: format!("build-release/{project_name}"),
            }
        } else {
            let bin_name = if template == TemplateKind::Workspace {
                workspace_primary_firmware_package_name(project_name, cores)
            } else {
                project_name.to_string()
            };
            let debug_base = format!("target/{}/debug/{bin_name}", target.triple);
            let release_base = format!("target/{}/release/{bin_name}", target.triple);
            Self {
                debug_elf: debug_base.clone(),
                release_elf: release_base.clone(),
                debug_flash_base: debug_base,
                release_flash_base: release_base,
            }
        }
    }

    pub fn vscode_debug_elf(&self) -> String {
        format!("${{workspaceFolder}}/{}", self.debug_elf)
    }

    pub fn vscode_release_elf(&self) -> String {
        format!("${{workspaceFolder}}/{}", self.release_elf)
    }

    pub fn vscode_debug_flash_base(&self) -> String {
        format!("${{workspaceFolder}}/{}", self.debug_flash_base)
    }

    pub fn vscode_release_flash_base(&self) -> String {
        format!("${{workspaceFolder}}/{}", self.release_flash_base)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DebuggerProfile {
    pub arch_label: &'static str,
    pub device_name: &'static str,
    pub ude_core: &'static str,
    pub winidea_core: &'static str,
    pub ude_cores: &'static [&'static str],
    pub winidea_cores: &'static [&'static str],
    pub cores: usize,
    pub ude_interface: &'static str,
    pub t32_banner: &'static str,
    pub t32_default_mode: &'static str,
    pub t32_flash_guard_prompt: &'static str,
    pub t32_flash_abort_msg: &'static str,
    pub t32_mailbox_range: Option<&'static str>,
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
        Self::resolve_with_cores(target, cpu, template, board, device.default_cores)
    }

    pub fn resolve_with_cores(
        target: &CatalogTarget,
        cpu: &str,
        template: TemplateKind,
        board: BoardMode,
        cores: usize,
    ) -> Self {
        let device = resolve_cpu_debugger_device(target.cpu_profile, cpu);
        let bsp = select_bsp(target, cpu, board);
        let clamped_cores = cores.clamp(1, device.max_cores());
        let entry_symbol = if target.os == "rustauto" || template.is_cmake() {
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
        let (t32_flash_guard_prompt, t32_flash_abort_msg, t32_mailbox_range) = match target
            .cpu_profile
        {
            CpuProfile::Tc162 => (
                "Erase and program PFLASH for '&elf'? Confirm UCB/BMHD blocks are unlocked (not CONFIRMATION_CONFIRMED 0x57B5327F) before continuing.",
                "PFLASH programming aborted by user.",
                None,
            ),
            CpuProfile::Tc18 => (
                "Erase and program PFLASH00 for '&elf'? Confirm UCB/BMHD blocks are unlocked (not CONFIRMATION_CONFIRMED 0x57B5327F) before continuing.",
                "PFLASH programming aborted by user.",
                Some("0x70030000++0x7F"),
            ),
            CpuProfile::G3m | CpuProfile::G4mh => (
                "Erase and program Code Flash for '&elf'? Confirm Option Bytes (OPBT) and security/UCB protection settings are safe before continuing.",
                "Code Flash programming aborted by user.",
                Some("0xFDE00000++0x3F"),
            ),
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
            ude_cores: device.ude_cores,
            winidea_cores: device.winidea_cores,
            cores: clamped_cores,
            ude_interface: device.ude_interface,
            t32_banner: device.t32_banner,
            t32_default_mode,
            t32_flash_guard_prompt,
            t32_flash_abort_msg,
            t32_mailbox_range,
            entry_symbol,
            gdb_port: bsp.gdb_port,
            board_label,
            gdb_reg_cmd,
            gdb_reg_doc,
        }
    }

    pub fn artifacts(
        project_name: &str,
        target: &CatalogTarget,
        template: TemplateKind,
    ) -> ArtifactPaths {
        ArtifactPaths::resolve(project_name, target, template)
    }

    pub fn artifacts_with_cores(
        project_name: &str,
        target: &CatalogTarget,
        template: TemplateKind,
        cores: usize,
    ) -> ArtifactPaths {
        ArtifactPaths::resolve_with_cores(project_name, target, template, cores)
    }

    pub fn active_ude_cores(&self) -> &'static [&'static str] {
        &self.ude_cores[..self.cores.min(self.ude_cores.len())]
    }

    pub fn active_winidea_cores(&self) -> &'static [&'static str] {
        &self.winidea_cores[..self.cores.min(self.winidea_cores.len())]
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

pub(super) fn trace_interface(target: &CatalogTarget) -> &'static str {
    match target.arch {
        Architecture::TriCore => "MCDS",
        Architecture::Rh850 => "Nexus",
    }
}

pub(super) fn resolved_svd_path(target: &CatalogTarget, assets: &ResolvedAssets) -> String {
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

mod cargo;
mod debuggers;
mod ide;
mod sources;

pub use cargo::*;
pub use debuggers::*;
pub use ide::*;
pub use sources::*;

pub fn render_gitignore(template: TemplateKind) -> &'static str {
    match template {
        TemplateKind::CmakeCpp => "/build\n/build-release\n/build-analyze\n/rust_dsp/target\n",
        TemplateKind::AutosarSwc => "/build\n/build-release\n/build-analyze\n/rust_swc/target\n",
        TemplateKind::NoStd
        | TemplateKind::Std
        | TemplateKind::CFfi
        | TemplateKind::MultiCore
        | TemplateKind::Workspace => "/target\n",
    }
}
