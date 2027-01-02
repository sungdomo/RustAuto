use super::*;
use crate::ResolvedAssets;
use rustauto_targets::Architecture;
use rustauto_targets::catalog::CatalogTarget;

fn compilation_database_dir(template: TemplateKind) -> &'static str {
    match template {
        TemplateKind::CmakeCpp | TemplateKind::AutosarSwc => "build",
        TemplateKind::CFfi
        | TemplateKind::NoStd
        | TemplateKind::Std
        | TemplateKind::MultiCore
        | TemplateKind::Workspace => "target/rustauto",
    }
}

pub fn render_clangd(_target: &CatalogTarget, _cpu: &str, template: TemplateKind) -> String {
    let db_dir = compilation_database_dir(template);
    format!("CompileFlags:\n  CompilationDatabase: {db_dir}\n")
}

pub fn render_vscode_settings(
    target: &CatalogTarget,
    template: TemplateKind,
    rustup_toolchain: &str,
    assets: &ResolvedAssets,
) -> String {
    let svd_path = escape_quoted(&resolved_svd_path(target, assets));
    let tc = escape_quoted(rustup_toolchain);
    let mut entries = Vec::new();

    let linked_crate = match template {
        TemplateKind::AutosarSwc => Some("rust_swc/Cargo.toml"),
        TemplateKind::CmakeCpp => Some("rust_dsp/Cargo.toml"),
        TemplateKind::NoStd
        | TemplateKind::Std
        | TemplateKind::MultiCore
        | TemplateKind::CFfi
        | TemplateKind::Workspace => None,
    };
    if let Some(linked_crate) = linked_crate {
        entries.push(format!(
            "  \"rust-analyzer.linkedProjects\": [\n    \"{linked_crate}\"\n  ]"
        ));
    }

    if template == TemplateKind::Workspace {
        entries.push(format!(
            r#"  "rust-analyzer.cargo.allTargets": true,
  "rust-analyzer.cargo.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "{tc}"
  }},
  "rust-analyzer.server.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "{tc}"
  }},
  "rust-analyzer.check.command": "clippy",
  "rust-analyzer.check.allTargets": true,
  "rust-analyzer.check.workspace": false,
  "rust-analyzer.check.extraArgs": [
    "--offline"
  ],
  "rust-analyzer.procMacro.enable": true"#
        ));
    } else {
        entries.push(format!(
            r#"  "rust-analyzer.cargo.target": "{triple}",
  "rust-analyzer.cargo.allTargets": false,
  "rust-analyzer.cargo.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "{tc}"
  }},
  "rust-analyzer.server.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "{tc}"
  }}"#,
            triple = target.triple,
        ));

        if !template.is_cmake() {
            entries.push(
                r#"  "rust-analyzer.check.command": "clippy",
  "rust-analyzer.check.allTargets": false,
  "rust-analyzer.check.extraArgs": [
    "--offline"
  ],
  "rust-analyzer.procMacro.enable": true"#
                    .to_string(),
            );
        }
    }

    if matches!(
        template,
        TemplateKind::CFfi | TemplateKind::CmakeCpp | TemplateKind::AutosarSwc
    ) {
        let clangd_path = escape_quoted(&path_str(&assets.prefix_dir.join("bin").join("clangd")));
        let clang_glob = escape_quoted(&path_str(&assets.prefix_dir.join("bin").join("clang*")));
        let db_dir = compilation_database_dir(template);
        entries.push(format!(
            r#"  "clangd.path": "{clangd_path}",
  "clangd.arguments": [
    "--background-index",
    "--compile-commands-dir=${{workspaceFolder}}/{db_dir}",
    "--query-driver={clang_glob}"
  ]"#
        ));
    }

    entries.push(format!("  \"rustauto.svdFile\": \"{svd_path}\""));

    format!("{{\n{}\n}}\n", entries.join(",\n"))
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
        TemplateKind::NoStd
        | TemplateKind::Std
        | TemplateKind::MultiCore
        | TemplateKind::Workspace => {}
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
const TASK_MEMORY_REPORT_DEBUG: &str = "RustAuto: Memory Report (Debug)";
const TASK_MEMORY_REPORT_RELEASE: &str = "RustAuto: Memory Report (Release)";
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
    let default_cores = resolve_cpu_debugger_device(target.cpu_profile, cpu).default_cores;
    render_vscode_tasks_with_cores(
        project_name,
        target,
        cpu,
        template,
        board,
        assets,
        default_cores,
    )
}

pub fn render_vscode_tasks_with_cores(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
    cores: usize,
) -> String {
    let bsp = select_bsp(target, cpu, board);
    let mut tasks: Vec<String> = Vec::new();
    let artifacts = DebuggerProfile::artifacts_with_cores(project_name, target, template, cores);
    let debug_elf = artifacts.vscode_debug_elf();
    let release_elf = artifacts.vscode_release_elf();

    match template {
        TemplateKind::NoStd | TemplateKind::Std | TemplateKind::CFfi | TemplateKind::MultiCore => {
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
        TemplateKind::Workspace => {
            let primary_fw = escape_quoted(&workspace_primary_firmware_package_name(
                project_name,
                cores,
            ));
            let triple = target.triple;
            tasks.push(format!(
                r#"    {{
      "label": "{TASK_BUILD_DEBUG}",
      "type": "shell",
      "command": "cargo",
      "args": [
        "build",
        "-p",
        "{primary_fw}",
        "--target",
        "{triple}",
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
        "-p",
        "{primary_fw}",
        "--target",
        "{triple}",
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
      "label": "RustAuto: Host Unit Tests",
      "type": "shell",
      "command": "cargo",
      "args": [
        "test",
        "--offline"
      ],
      "group": "test",
      "problemMatcher": [
        "$rustc"
      ]
    }"#
                .to_string(),
            );
            tasks.push(format!(
                r#"    {{
      "label": "RustAuto: Clippy (Firmware)",
      "type": "shell",
      "command": "cargo",
      "args": [
        "clippy",
        "-p",
        "{primary_fw}",
        "--target",
        "{triple}",
        "--offline"
      ],
      "problemMatcher": [
        "$rustc"
      ]
    }}"#
            ));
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

    let debug_out_base = artifacts.vscode_debug_flash_base();
    let release_out_base = artifacts.vscode_release_flash_base();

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

    for (label, depends_on, elf_path) in [
        (
            TASK_MEMORY_REPORT_DEBUG,
            TASK_BUILD_DEBUG,
            debug_elf.as_str(),
        ),
        (
            TASK_MEMORY_REPORT_RELEASE,
            TASK_BUILD_RELEASE,
            release_elf.as_str(),
        ),
    ] {
        let escaped_elf = escape_quoted(elf_path);
        tasks.push(format!(
            r#"    {{
      "label": "{label}",
      "type": "shell",
      "command": "rustauto-size",
      "args": [
        "{escaped_elf}",
        "--sections"
      ],
      "dependsOn": [
        "{depends_on}"
      ],
      "problemMatcher": []
    }}"#
        ));
    }

    if board == BoardMode::Qemu {
        let smp_args =
            if cores > 1 && !matches!(target.arch, Architecture::TriCore | Architecture::Rh850) {
                format!("\n        \"--smp\",\n        \"{cores}\",")
            } else {
                String::new()
            };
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
        "{cpu}",{smp_args}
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

pub(super) fn render_launch_setup_commands(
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
        "Load RustAuto GDB Python decoders and Rust/C++17 pretty-printers".to_string(),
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
    let default_cores = resolve_cpu_debugger_device(target.cpu_profile, cpu).default_cores;
    render_vscode_launch_with_cores(
        project_name,
        target,
        cpu,
        template,
        board,
        assets,
        default_cores,
    )
}

pub fn render_vscode_launch_with_cores(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
    cores: usize,
) -> String {
    let profile = DebuggerProfile::resolve_with_cores(target, cpu, template, board, cores);
    let entry_sym = profile.entry_symbol;
    let board_label = profile.board_label;
    let arch_label = profile.arch_label;
    let (debug_pre_launch, release_pre_launch) = if board == BoardMode::Qemu {
        (TASK_QEMU_GDB_DEBUG, TASK_QEMU_GDB_RELEASE)
    } else {
        (TASK_BUILD_DEBUG, TASK_BUILD_RELEASE)
    };
    let artifacts = DebuggerProfile::artifacts_with_cores(project_name, target, template, cores);
    let debug_program = artifacts.vscode_debug_elf();
    let release_program = artifacts.vscode_release_elf();
    let gdb_helper = resolved_gdb_helper_path(assets);
    let launch_setup = render_launch_setup_commands(target, Some(entry_sym), &gdb_helper);
    let attach_setup = render_launch_setup_commands(target, None, &gdb_helper);
    let port = profile.gdb_port;

    let mut configurations = vec![
        format!(
            r#"    {{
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
    }}"#
        ),
        format!(
            r#"    {{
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
    }}"#
        ),
        format!(
            r#"    {{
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
    }}"#
        ),
    ];

    let active_cores = profile.active_winidea_cores();
    let compounds_section = if active_cores.len() > 1 && board != BoardMode::Qemu {
        let mut compound_names = Vec::with_capacity(active_cores.len());
        for (idx, core_name) in active_cores.iter().enumerate() {
            let core_port = port.saturating_add(idx as u16);
            let cfg_name = format!(
                "Debug {project_name} {core_name} ({arch_label} {cpu} {board_label} :{core_port})"
            );
            let pre_launch_line = if idx == 0 {
                format!("      \"preLaunchTask\": \"{debug_pre_launch}\",\n")
            } else {
                String::new()
            };
            let core_setup = if idx == 0 {
                &launch_setup
            } else {
                &attach_setup
            };
            configurations.push(format!(
                r#"    {{
      "name": "{cfg_name}",
      "type": "cppdbg",
      "request": "launch",
      "program": "{debug_program}",
      "cwd": "${{workspaceFolder}}",
{pre_launch_line}      "MIMode": "gdb",
      "miDebuggerPath": "gdb-multiarch",
      "miDebuggerServerAddress": "localhost:{core_port}",
      "stopAtEntry": false,
      "svdFile": "${{config:rustauto.svdFile}}",
      "setupCommands": [
{core_setup}
      ]
    }}"#
            ));
            compound_names.push(format!("        \"{cfg_name}\""));
        }
        let cores_joined = active_cores.join(", ");
        let compound_list = compound_names.join(",\n");
        format!(
            r#",
  "compounds": [
    {{
      "name": "Debug {project_name} SMP ({core_count} cores: {cores_joined})",
      "configurations": [
{compound_list}
      ],
      "stopAll": true
    }}
  ]"#,
            core_count = active_cores.len(),
        )
    } else {
        String::new()
    };

    let configs_body = configurations.join(",\n");
    format!(
        r#"{{
  "version": "0.2.0",
  "configurations": [
{configs_body}
  ]{compounds_section}
}}
"#
    )
}
