use crate::{
    Architecture, CpuProfile, ValidationOptions, ValidationProfile, VendorToolchain,
    validate_spec_str_with_options,
};
use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogTarget {
    pub triple: &'static str,
    pub llvm_target: &'static str,
    pub data_layout: &'static str,
    pub arch_str: &'static str,
    pub arch: Architecture,
    pub default_cpu: &'static str,
    pub allowed_cpus: &'static [&'static str],
    pub cpu_profile: CpuProfile,
    pub vendor_toolchain: VendorToolchain,
    pub features: &'static str,
    pub llvm_abiname: Option<&'static str>,
    pub target_endian: &'static str,
    pub pointer_width: u32,
    pub c_int_width: u32,
    pub os: &'static str,
    pub env: &'static str,
    pub abi: &'static str,
    pub executables: bool,
    pub linker: &'static str,
    pub linker_flavor: &'static str,
    pub post_link_args: &'static [&'static str],
    pub panic_strategy: &'static str,
    pub relocation_model: &'static str,
    pub max_atomic_width: i64,
    pub emit_debug_gdb_scripts: bool,
    pub eh_frame_header: bool,
    pub validation_profile: ValidationProfile,
    pub shipped_json: bool,
}

const TC162_CPUS: &[&str] = &["tc27x", "tc37x", "tc39x"];
const TC18_CPUS: &[&str] = &["tc49x", "tc4dx"];
const G3M_CPUS: &[&str] = &["rh850g3m", "rh850g3kh"];
const G4MH_CPUS: &[&str] = &["rh850g4mh", "rh850g4mh-fxu"];
const NOSTD_POST_LINK_ARGS: &[&str] = &["-z", "dead-reloc-in-nonalloc=.debug_info=0xffffffff"];
const STD_POST_LINK_ARGS: &[&str] = &[
    "--default-script=default.ld",
    "-z",
    "dead-reloc-in-nonalloc=.debug_info=0xffffffff",
];

pub const TARGET_CATALOG: &[CatalogTarget] = &[
    CatalogTarget {
        triple: "tricore-tc162-unknown-none-eabi",
        llvm_target: "tricore-unknown-none-eabi",
        data_layout: "e-m:e-p:32:32-i64:32-n32-S64",
        arch_str: "tricore",
        arch: Architecture::TriCore,
        default_cpu: "tc37x",
        allowed_cpus: TC162_CPUS,
        cpu_profile: CpuProfile::Tc162,
        vendor_toolchain: VendorToolchain::InfineonTaskingAds,
        features: "+tc162,+fpu",
        llvm_abiname: None,
        target_endian: "little",
        pointer_width: 32,
        c_int_width: 32,
        os: "none",
        env: "",
        abi: "eabi",
        executables: true,
        linker: "rust-lld",
        linker_flavor: "gnu-lld",
        post_link_args: NOSTD_POST_LINK_ARGS,
        panic_strategy: "abort",
        relocation_model: "static",
        max_atomic_width: 32,
        emit_debug_gdb_scripts: false,
        eh_frame_header: false,
        validation_profile: ValidationProfile::SafetyNoStd,
        shipped_json: true,
    },
    CatalogTarget {
        triple: "tricore-tc18-unknown-none-eabi",
        llvm_target: "tricore-unknown-none-eabi",
        data_layout: "e-m:e-p:32:32-i64:32-n32-S64",
        arch_str: "tricore",
        arch: Architecture::TriCore,
        default_cpu: "tc49x",
        allowed_cpus: TC18_CPUS,
        cpu_profile: CpuProfile::Tc18,
        vendor_toolchain: VendorToolchain::InfineonTaskingAds,
        features: "+tc18,+fpu,+dfpu,+hv",
        llvm_abiname: None,
        target_endian: "little",
        pointer_width: 32,
        c_int_width: 32,
        os: "none",
        env: "",
        abi: "eabi",
        executables: true,
        linker: "rust-lld",
        linker_flavor: "gnu-lld",
        post_link_args: NOSTD_POST_LINK_ARGS,
        panic_strategy: "abort",
        relocation_model: "static",
        max_atomic_width: 32,
        emit_debug_gdb_scripts: false,
        eh_frame_header: false,
        validation_profile: ValidationProfile::SafetyNoStd,
        shipped_json: true,
    },
    CatalogTarget {
        triple: "rh850-g3m-unknown-none-eabi",
        llvm_target: "rh850-unknown-none-eabi",
        data_layout: "e-m:e-p:32:32-i64:32-n32-S32",
        arch_str: "rh850",
        arch: Architecture::Rh850,
        default_cpu: "rh850g3m",
        allowed_cpus: G3M_CPUS,
        cpu_profile: CpuProfile::G3m,
        vendor_toolchain: VendorToolchain::RenesasCcRh,
        features: "+g3m,+fpu",
        llvm_abiname: None,
        target_endian: "little",
        pointer_width: 32,
        c_int_width: 32,
        os: "none",
        env: "",
        abi: "eabi",
        executables: true,
        linker: "rust-lld",
        linker_flavor: "gnu-lld",
        post_link_args: NOSTD_POST_LINK_ARGS,
        panic_strategy: "abort",
        relocation_model: "static",
        max_atomic_width: 32,
        emit_debug_gdb_scripts: false,
        eh_frame_header: false,
        validation_profile: ValidationProfile::SafetyNoStd,
        shipped_json: true,
    },
    CatalogTarget {
        triple: "rh850-g3m-unknown-none-ccrh",
        llvm_target: "rh850-unknown-none-ccrh",
        data_layout: "e-m:o-p:32:32-i64:32-n32-S32",
        arch_str: "rh850",
        arch: Architecture::Rh850,
        default_cpu: "rh850g3m",
        allowed_cpus: G3M_CPUS,
        cpu_profile: CpuProfile::G3m,
        vendor_toolchain: VendorToolchain::RenesasCcRh,
        features: "+g3m,+fpu",
        llvm_abiname: Some("ccrh"),
        target_endian: "little",
        pointer_width: 32,
        c_int_width: 32,
        os: "none",
        env: "",
        abi: "ccrh",
        executables: true,
        linker: "rust-lld",
        linker_flavor: "gnu-lld",
        post_link_args: NOSTD_POST_LINK_ARGS,
        panic_strategy: "abort",
        relocation_model: "static",
        max_atomic_width: 32,
        emit_debug_gdb_scripts: false,
        eh_frame_header: false,
        validation_profile: ValidationProfile::SafetyNoStd,
        shipped_json: true,
    },
    CatalogTarget {
        triple: "rh850-g4mh-unknown-none-eabi",
        llvm_target: "rh850-unknown-none-eabi",
        data_layout: "e-m:e-p:32:32-i64:32-n32-S32",
        arch_str: "rh850",
        arch: Architecture::Rh850,
        default_cpu: "rh850g4mh",
        allowed_cpus: G4MH_CPUS,
        cpu_profile: CpuProfile::G4mh,
        vendor_toolchain: VendorToolchain::RenesasCcRh,
        features: "+g4mh,+fpu,+hv",
        llvm_abiname: None,
        target_endian: "little",
        pointer_width: 32,
        c_int_width: 32,
        os: "none",
        env: "",
        abi: "eabi",
        executables: true,
        linker: "rust-lld",
        linker_flavor: "gnu-lld",
        post_link_args: NOSTD_POST_LINK_ARGS,
        panic_strategy: "abort",
        relocation_model: "static",
        max_atomic_width: 32,
        emit_debug_gdb_scripts: false,
        eh_frame_header: false,
        validation_profile: ValidationProfile::SafetyNoStd,
        shipped_json: true,
    },
    CatalogTarget {
        triple: "rh850-g4mh-unknown-none-ccrh",
        llvm_target: "rh850-unknown-none-ccrh",
        data_layout: "e-m:o-p:32:32-i64:32-n32-S32",
        arch_str: "rh850",
        arch: Architecture::Rh850,
        default_cpu: "rh850g4mh",
        allowed_cpus: G4MH_CPUS,
        cpu_profile: CpuProfile::G4mh,
        vendor_toolchain: VendorToolchain::RenesasCcRh,
        features: "+g4mh,+fpu,+hv",
        llvm_abiname: Some("ccrh"),
        target_endian: "little",
        pointer_width: 32,
        c_int_width: 32,
        os: "none",
        env: "",
        abi: "ccrh",
        executables: true,
        linker: "rust-lld",
        linker_flavor: "gnu-lld",
        post_link_args: NOSTD_POST_LINK_ARGS,
        panic_strategy: "abort",
        relocation_model: "static",
        max_atomic_width: 32,
        emit_debug_gdb_scripts: false,
        eh_frame_header: false,
        validation_profile: ValidationProfile::SafetyNoStd,
        shipped_json: true,
    },
    CatalogTarget {
        triple: "tricore-tc162-unknown-rustauto-eabi",
        llvm_target: "tricore-unknown-none-eabi",
        data_layout: "e-m:e-p:32:32-i64:32-n32-S64",
        arch_str: "tricore",
        arch: Architecture::TriCore,
        default_cpu: "tc37x",
        allowed_cpus: TC162_CPUS,
        cpu_profile: CpuProfile::Tc162,
        vendor_toolchain: VendorToolchain::InfineonTaskingAds,
        features: "+tc162,+fpu",
        llvm_abiname: None,
        target_endian: "little",
        pointer_width: 32,
        c_int_width: 32,
        os: "rustauto",
        env: "",
        abi: "eabi",
        executables: true,
        linker: "rust-lld",
        linker_flavor: "gnu-lld",
        post_link_args: STD_POST_LINK_ARGS,
        panic_strategy: "unwind",
        relocation_model: "static",
        max_atomic_width: 32,
        emit_debug_gdb_scripts: false,
        eh_frame_header: true,
        validation_profile: ValidationProfile::StdUnwind,
        shipped_json: false,
    },
    CatalogTarget {
        triple: "tricore-tc18-unknown-rustauto-eabi",
        llvm_target: "tricore-unknown-none-eabi",
        data_layout: "e-m:e-p:32:32-i64:32-n32-S64",
        arch_str: "tricore",
        arch: Architecture::TriCore,
        default_cpu: "tc49x",
        allowed_cpus: TC18_CPUS,
        cpu_profile: CpuProfile::Tc18,
        vendor_toolchain: VendorToolchain::InfineonTaskingAds,
        features: "+tc18,+fpu,+dfpu,+hv",
        llvm_abiname: None,
        target_endian: "little",
        pointer_width: 32,
        c_int_width: 32,
        os: "rustauto",
        env: "",
        abi: "eabi",
        executables: true,
        linker: "rust-lld",
        linker_flavor: "gnu-lld",
        post_link_args: STD_POST_LINK_ARGS,
        panic_strategy: "unwind",
        relocation_model: "static",
        max_atomic_width: 32,
        emit_debug_gdb_scripts: false,
        eh_frame_header: true,
        validation_profile: ValidationProfile::StdUnwind,
        shipped_json: false,
    },
    CatalogTarget {
        triple: "rh850-g3m-unknown-rustauto-eabi",
        llvm_target: "rh850-unknown-none-eabi",
        data_layout: "e-m:e-p:32:32-i64:32-n32-S32",
        arch_str: "rh850",
        arch: Architecture::Rh850,
        default_cpu: "rh850g3m",
        allowed_cpus: G3M_CPUS,
        cpu_profile: CpuProfile::G3m,
        vendor_toolchain: VendorToolchain::RenesasCcRh,
        features: "+g3m,+fpu",
        llvm_abiname: None,
        target_endian: "little",
        pointer_width: 32,
        c_int_width: 32,
        os: "rustauto",
        env: "",
        abi: "eabi",
        executables: true,
        linker: "rust-lld",
        linker_flavor: "gnu-lld",
        post_link_args: STD_POST_LINK_ARGS,
        panic_strategy: "unwind",
        relocation_model: "static",
        max_atomic_width: 32,
        emit_debug_gdb_scripts: false,
        eh_frame_header: true,
        validation_profile: ValidationProfile::StdUnwind,
        shipped_json: false,
    },
    CatalogTarget {
        triple: "rh850-g4mh-unknown-rustauto-eabi",
        llvm_target: "rh850-unknown-none-eabi",
        data_layout: "e-m:e-p:32:32-i64:32-n32-S32",
        arch_str: "rh850",
        arch: Architecture::Rh850,
        default_cpu: "rh850g4mh",
        allowed_cpus: G4MH_CPUS,
        cpu_profile: CpuProfile::G4mh,
        vendor_toolchain: VendorToolchain::RenesasCcRh,
        features: "+g4mh,+fpu,+hv",
        llvm_abiname: None,
        target_endian: "little",
        pointer_width: 32,
        c_int_width: 32,
        os: "rustauto",
        env: "",
        abi: "eabi",
        executables: true,
        linker: "rust-lld",
        linker_flavor: "gnu-lld",
        post_link_args: STD_POST_LINK_ARGS,
        panic_strategy: "unwind",
        relocation_model: "static",
        max_atomic_width: 32,
        emit_debug_gdb_scripts: false,
        eh_frame_header: true,
        validation_profile: ValidationProfile::StdUnwind,
        shipped_json: false,
    },
];

impl CatalogTarget {
    pub fn json_filename(&self) -> String {
        format!("{}.json", self.triple)
    }

    pub fn rustc_spec_filename(&self) -> String {
        format!("{}.rs", self.triple.replace('-', "_"))
    }

    pub fn render_json(&self) -> String {
        let abiname_line = match self.llvm_abiname {
            Some(abi) => format!("  \"llvm-abiname\": \"{abi}\",\n"),
            None => String::new(),
        };
        let post_link_args_block = if self.post_link_args.is_empty() {
            String::new()
        } else {
            let rendered_args = self
                .post_link_args
                .iter()
                .map(|arg| format!("      \"{arg}\""))
                .collect::<Vec<_>>()
                .join(",\n");
            format!(
                "  \"post-link-args\": {{\n    \"{}\": [\n{rendered_args}\n    ]\n  }},\n",
                self.linker_flavor
            )
        };
        format!(
            concat!(
                "{{\n",
                "  \"llvm-target\": \"{}\",\n",
                "  \"data-layout\": \"{}\",\n",
                "  \"arch\": \"{}\",\n",
                "  \"cpu\": \"{}\",\n",
                "  \"features\": \"{}\",\n",
                "{}",
                "  \"target-endian\": \"{}\",\n",
                "  \"target-pointer-width\": \"{}\",\n",
                "  \"target-c-int-width\": \"{}\",\n",
                "  \"os\": \"{}\",\n",
                "  \"env\": \"{}\",\n",
                "  \"abi\": \"{}\",\n",
                "  \"executables\": {},\n",
                "  \"linker\": \"{}\",\n",
                "  \"linker-flavor\": \"{}\",\n",
                "{}",
                "  \"panic-strategy\": \"{}\",\n",
                "  \"relocation-model\": \"{}\",\n",
                "  \"max-atomic-width\": {},\n",
                "  \"emit-debug-gdb-scripts\": {},\n",
                "  \"eh-frame-header\": {}\n",
                "}}\n"
            ),
            self.llvm_target,
            self.data_layout,
            self.arch_str,
            self.default_cpu,
            self.features,
            abiname_line,
            self.target_endian,
            self.pointer_width,
            self.c_int_width,
            self.os,
            self.env,
            self.abi,
            self.executables,
            self.linker,
            self.linker_flavor,
            post_link_args_block,
            self.panic_strategy,
            self.relocation_model,
            self.max_atomic_width,
            self.emit_debug_gdb_scripts,
            self.eh_frame_header
        )
    }
}

pub fn lookup_target(triple: &str) -> Option<&'static CatalogTarget> {
    TARGET_CATALOG.iter().find(|t| t.triple == triple)
}

pub fn shipped_json_targets() -> impl Iterator<Item = &'static CatalogTarget> {
    TARGET_CATALOG.iter().filter(|t| t.shipped_json)
}

pub fn lookup_arch_cpu(
    arch_str: &str,
    cpu: &str,
) -> Option<(Architecture, CpuProfile, VendorToolchain)> {
    TARGET_CATALOG
        .iter()
        .find(|t| t.arch_str == arch_str && t.allowed_cpus.contains(&cpu))
        .map(|t| (t.arch, t.cpu_profile, t.vendor_toolchain))
}

pub fn allowed_arch_cpu_summary() -> String {
    let mut pairs = Vec::new();
    let mut seen = BTreeSet::new();
    for t in TARGET_CATALOG {
        for &cpu in t.allowed_cpus {
            let pair = format!("{}/{}", t.arch_str, cpu);
            if seen.insert(pair.clone()) {
                pairs.push(pair);
            }
        }
    }
    pairs.join(", ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParityError {
    pub source: String,
    pub target: String,
    pub message: String,
}

impl fmt::Display for ParityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}: {}", self.source, self.target, self.message)
    }
}

pub fn generate_target_jsons(repo_root: &Path) -> Result<Vec<PathBuf>, String> {
    let targets_dir = repo_root.join("targets");
    fs::create_dir_all(&targets_dir)
        .map_err(|e| format!("failed to create {}: {e}", targets_dir.display()))?;

    let mut written = Vec::new();
    for target in shipped_json_targets() {
        let path = targets_dir.join(target.json_filename());
        fs::write(&path, target.render_json())
            .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        written.push(path);
    }
    Ok(written)
}

pub fn check_repo_parity(repo_root: &Path) -> Result<(), Vec<ParityError>> {
    let mut errors = Vec::new();
    check_targets_dir(repo_root, &mut errors);
    check_rustc_patch(repo_root, &mut errors);
    check_safety_manual(repo_root, &mut errors);

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn check_targets_dir(repo_root: &Path, errors: &mut Vec<ParityError>) {
    let targets_dir = repo_root.join("targets");
    let mut expected_files = BTreeSet::new();

    for target in shipped_json_targets() {
        let filename = target.json_filename();
        expected_files.insert(filename.clone());
        let path = targets_dir.join(&filename);
        let expected_content = target.render_json();

        match fs::read_to_string(&path) {
            Ok(actual) => {
                if actual != expected_content {
                    errors.push(ParityError {
                        source: format!("targets/{filename}"),
                        target: target.triple.to_string(),
                        message: "target JSON drifted from canonical catalog (run `make generate-targets`)".to_string(),
                    });
                }
                if let Err(err) = validate_spec_str_with_options(
                    &actual,
                    ValidationOptions::for_profile(target.validation_profile),
                ) {
                    errors.push(ParityError {
                        source: format!("targets/{filename}"),
                        target: target.triple.to_string(),
                        message: format!("target JSON failed validation: {err}"),
                    });
                }
            }
            Err(e) => {
                errors.push(ParityError {
                    source: format!("targets/{filename}"),
                    target: target.triple.to_string(),
                    message: format!("missing or unreadable target spec: {e}"),
                });
            }
        }
    }

    match fs::read_dir(&targets_dir) {
        Ok(entries) => {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) == Some("json")
                    && let Some(name) = path.file_name().and_then(|s| s.to_str())
                    && !expected_files.contains(name)
                {
                    errors.push(ParityError {
                        source: format!("targets/{name}"),
                        target: name.to_string(),
                        message:
                            "unexpected JSON file in targets/ not present in canonical catalog"
                                .to_string(),
                    });
                }
            }
        }
        Err(e) => {
            errors.push(ParityError {
                source: "targets/".to_string(),
                target: "*".to_string(),
                message: format!("failed to read targets directory: {e}"),
            });
        }
    }
}

fn check_rustc_patch(repo_root: &Path, errors: &mut Vec<ParityError>) {
    let patch_path = repo_root.join("patches/rust-1.100-rustauto.patch");
    let raw = match fs::read_to_string(&patch_path) {
        Ok(s) => s,
        Err(e) => {
            errors.push(ParityError {
                source: "patches/rust-1.100-rustauto.patch".to_string(),
                target: "*".to_string(),
                message: format!("failed to read patch file: {e}"),
            });
            return;
        }
    };

    check_rustc_patch_str(&raw, errors);
}

pub fn check_rustc_patch_str(raw: &str, errors: &mut Vec<ParityError>) {
    for target in TARGET_CATALOG {
        let spec_file = format!(
            "compiler/rustc_target/src/spec/targets/{}",
            target.rustc_spec_filename()
        );
        let Some(body) = extract_patch_added_file(raw, &spec_file) else {
            errors.push(ParityError {
                source: "patches/rust-1.100-rustauto.patch".to_string(),
                target: target.triple.to_string(),
                message: format!("missing target definition file '{spec_file}' in patch"),
            });
            continue;
        };

        let expected_arch = match target.arch {
            Architecture::TriCore => "Arch::TriCore",
            Architecture::Rh850 => "Arch::Rh850",
        };
        let expected_panic = match target.panic_strategy {
            "abort" => "PanicStrategy::Abort",
            "unwind" => "PanicStrategy::Unwind",
            other => other,
        };
        let expected_reloc = match target.relocation_model {
            "static" => "RelocModel::Static",
            other => other,
        };

        let required_snippets = [
            (
                "data_layout",
                format!("data_layout: \"{}\".into()", target.data_layout),
            ),
            (
                "llvm_target",
                format!("llvm_target: \"{}\".into()", target.llvm_target),
            ),
            (
                "pointer_width",
                format!("pointer_width: {}", target.pointer_width),
            ),
            ("arch", format!("arch: {expected_arch}")),
            (
                "c_int_width",
                format!("c_int_width: {}", target.c_int_width),
            ),
            (
                "linker",
                format!("linker: Some(\"{}\".into())", target.linker),
            ),
            ("cpu", format!("cpu: \"{}\".into()", target.default_cpu)),
            (
                "features",
                format!("features: \"{}\".into()", target.features),
            ),
            (
                "max_atomic_width",
                format!("max_atomic_width: Some({})", target.max_atomic_width),
            ),
            (
                "panic_strategy",
                format!("panic_strategy: {expected_panic}"),
            ),
            (
                "relocation_model",
                format!("relocation_model: {expected_reloc}"),
            ),
            (
                "emit_debug_gdb_scripts",
                format!("emit_debug_gdb_scripts: {}", target.emit_debug_gdb_scripts),
            ),
            (
                "eh_frame_header",
                format!("eh_frame_header: {}", target.eh_frame_header),
            ),
        ];

        for (field, snippet) in required_snippets {
            if !body.contains(&snippet) {
                errors.push(ParityError {
                    source: format!("patches/rust-1.100-rustauto.patch ({spec_file})"),
                    target: target.triple.to_string(),
                    message: format!("field '{field}' does not match expected '{snippet}'"),
                });
            }
        }

        if let Some("ccrh") = target.llvm_abiname {
            let expected_abi = "llvm_abiname: LlvmAbi::Ccrh";
            if !body.contains(expected_abi) {
                errors.push(ParityError {
                    source: format!("patches/rust-1.100-rustauto.patch ({spec_file})"),
                    target: target.triple.to_string(),
                    message: format!(
                        "field 'llvm_abiname' does not match expected '{expected_abi}'"
                    ),
                });
            }
        }

        if !target.post_link_args.is_empty() {
            if !body.contains("post_link_args: TargetOptions::link_args(") {
                errors.push(ParityError {
                    source: format!("patches/rust-1.100-rustauto.patch ({spec_file})"),
                    target: target.triple.to_string(),
                    message: "missing expected 'post_link_args: TargetOptions::link_args('"
                        .to_string(),
                });
            } else {
                for arg in target.post_link_args {
                    let quoted = format!("\"{arg}\"");
                    if !body.contains(&quoted) {
                        errors.push(ParityError {
                            source: format!("patches/rust-1.100-rustauto.patch ({spec_file})"),
                            target: target.triple.to_string(),
                            message: format!("post_link_args missing expected argument {quoted}"),
                        });
                    }
                }
            }
        }

        match target.os {
            "rustauto" => {
                if !body.contains("os: Os::RustAuto") {
                    errors.push(ParityError {
                        source: format!("patches/rust-1.100-rustauto.patch ({spec_file})"),
                        target: target.triple.to_string(),
                        message: "expected 'os: Os::RustAuto' for rustauto target".to_string(),
                    });
                }
            }
            "none" if body.contains("os: Os::RustAuto") => {
                errors.push(ParityError {
                    source: format!("patches/rust-1.100-rustauto.patch ({spec_file})"),
                    target: target.triple.to_string(),
                    message: "unexpected 'os: Os::RustAuto' on bare-metal none target".to_string(),
                });
            }
            _ => {}
        }
    }
}

fn extract_patch_added_file(patch: &str, rel_path: &str) -> Option<String> {
    let header = format!("diff --git a/{rel_path} b/{rel_path}");
    let mut in_section = false;
    let mut out = String::new();

    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            if in_section {
                break;
            }
            if line == header {
                in_section = true;
            }
            continue;
        }
        if !in_section {
            continue;
        }
        if line.starts_with("+++ ") || line.starts_with("--- ") || line.starts_with("@@ ") {
            continue;
        }
        if let Some(added) = line.strip_prefix('+') {
            out.push_str(added);
            out.push('\n');
        }
    }

    if in_section { Some(out) } else { None }
}

fn check_safety_manual(repo_root: &Path, errors: &mut Vec<ParityError>) {
    let manual_path = repo_root.join("qualification/SAFETY_MANUAL.md");
    let raw = match fs::read_to_string(&manual_path) {
        Ok(s) => s,
        Err(e) => {
            errors.push(ParityError {
                source: "qualification/SAFETY_MANUAL.md".to_string(),
                target: "*".to_string(),
                message: format!("failed to read safety manual: {e}"),
            });
            return;
        }
    };

    check_safety_manual_str(&raw, errors);
}

pub fn check_safety_manual_str(raw: &str, errors: &mut Vec<ParityError>) {
    for target in TARGET_CATALOG {
        if target.abi == "ccrh" {
            let token = format!("`{}`", target.triple);
            if !raw.contains(&token) {
                errors.push(ParityError {
                    source: "qualification/SAFETY_MANUAL.md".to_string(),
                    target: target.triple.to_string(),
                    message: format!("missing CC-RH target reference '{token}'"),
                });
            }
            continue;
        }
        let prefix = format!("- `{}`", target.triple);
        let Some(line) = raw.lines().find(|l| l.trim_start().starts_with(&prefix)) else {
            errors.push(ParityError {
                source: "qualification/SAFETY_MANUAL.md".to_string(),
                target: target.triple.to_string(),
                message: format!("missing target bullet line starting with '{prefix}'"),
            });
            continue;
        };

        let tokens = extract_backtick_tokens(line);
        if target.os == "none" {
            let expected_mcpu = format!("-mcpu={}", target.default_cpu);
            if !tokens.iter().any(|t| t == &expected_mcpu) {
                errors.push(ParityError {
                    source: "qualification/SAFETY_MANUAL.md".to_string(),
                    target: target.triple.to_string(),
                    message: format!("expected CPU token '`{expected_mcpu}`' on target line"),
                });
            }

            let feature_token = tokens.iter().find(|t| t.starts_with('+'));
            match feature_token {
                Some(actual) if *actual == target.features => {}
                Some(actual) => {
                    errors.push(ParityError {
                        source: "qualification/SAFETY_MANUAL.md".to_string(),
                        target: target.triple.to_string(),
                        message: format!(
                            "baseline features mismatch: expected '{}', found '{}'",
                            target.features, actual
                        ),
                    });
                }
                None => {
                    errors.push(ParityError {
                        source: "qualification/SAFETY_MANUAL.md".to_string(),
                        target: target.triple.to_string(),
                        message: format!(
                            "missing baseline features token '`{}`' on target line",
                            target.features
                        ),
                    });
                }
            }

            if target.triple == "rh850-g4mh-unknown-none-eabi" {
                let lower = line.to_ascii_lowercase();
                if !lower.contains("opt-in") || !tokens.contains(&"+simd") {
                    errors.push(ParityError {
                        source: "qualification/SAFETY_MANUAL.md".to_string(),
                        target: target.triple.to_string(),
                        message: "expected rh850-g4mh-unknown-none-eabi entry to document `+simd` as opt-in for FXU-equipped cores".to_string(),
                    });
                }
            }
        } else if !tokens.contains(&target.default_cpu) {
            errors.push(ParityError {
                source: "qualification/SAFETY_MANUAL.md".to_string(),
                target: target.triple.to_string(),
                message: format!(
                    "expected default CPU token '`{}`' on std target line",
                    target.default_cpu
                ),
            });
        }
    }
}

fn extract_backtick_tokens(line: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('`') else {
            break;
        };
        tokens.push(&after[..end]);
        rest = &after[end + 1..];
    }
    tokens
}
