//! Vendor compiler & linker flag translation (TASKING, HighTec GCC, Renesas CC-RH)
//! to RustAuto Clang and LLD equivalents.

use crate::ide_import::VendorIde;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EclipseBooleanOption {
    pub id: String,
    pub super_class: String,
    pub name: String,
    pub value: bool,
}

impl EclipseBooleanOption {
    pub fn display_label(&self) -> String {
        let key = if !self.super_class.is_empty() {
            &self.super_class
        } else if !self.id.is_empty() {
            &self.id
        } else {
            &self.name
        };
        format!("{key}={}", self.value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagTranslation {
    pub vendor_flag: String,
    pub rustauto_flags: Vec<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmappedFlag {
    pub vendor_flag: String,
    pub remediation: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlagTranslationResult {
    pub compile_flags: Vec<String>,
    pub link_flags: Vec<String>,
    pub translations: Vec<FlagTranslation>,
    pub unmapped: Vec<UnmappedFlag>,
}

impl FlagTranslationResult {
    pub fn extend_from(&mut self, other: &FlagTranslationResult) {
        for f in &other.compile_flags {
            if !self.compile_flags.contains(f) {
                self.compile_flags.push(f.clone());
            }
        }
        for f in &other.link_flags {
            if !self.link_flags.contains(f) {
                self.link_flags.push(f.clone());
            }
        }
        for tr in &other.translations {
            if !self.translations.contains(tr) {
                self.translations.push(tr.clone());
            }
        }
        for u in &other.unmapped {
            if !self.unmapped.iter().any(|x| x.vendor_flag == u.vendor_flag) {
                self.unmapped.push(u.clone());
            }
        }
    }
}

/// Translates a list of raw vendor compiler/linker flags into RustAuto Clang/LLD
/// flags while recording unmapped options with actionable remediation guidance.
pub fn translate_vendor_flags(ide: VendorIde, raw_flags: &[String]) -> FlagTranslationResult {
    translate_vendor_flags_and_booleans(ide, raw_flags, &[])
}

/// Translates both raw vendor flags and Eclipse CDT `valueType="boolean"` options
/// into RustAuto Clang/LLD flags while recording unrecognized options for reporting.
pub fn translate_vendor_flags_and_booleans(
    ide: VendorIde,
    raw_flags: &[String],
    boolean_options: &[EclipseBooleanOption],
) -> FlagTranslationResult {
    let mut result = FlagTranslationResult::default();
    let mut seen_compile = Vec::<String>::new();
    let mut seen_link = Vec::<String>::new();

    for raw in raw_flags {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Split whitespace-delimited flag groups while respecting basic quotes.
        for token in split_flag_tokens(trimmed) {
            if token.is_empty() {
                continue;
            }
            let outcome = translate_single_flag(ide, &token);
            apply_outcome(
                token,
                outcome,
                &mut seen_compile,
                &mut seen_link,
                &mut result,
            );
        }
    }

    for opt in boolean_options {
        let label = opt.display_label();
        apply_outcome(
            label,
            translate_eclipse_boolean_option(ide, opt),
            &mut seen_compile,
            &mut seen_link,
            &mut result,
        );
    }

    result.compile_flags = seen_compile;
    result.link_flags = seen_link;
    result
}

fn apply_outcome(
    vendor_flag: String,
    outcome: SingleFlagOutcome,
    seen_compile: &mut Vec<String>,
    seen_link: &mut Vec<String>,
    result: &mut FlagTranslationResult,
) {
    match outcome {
        SingleFlagOutcome::Compile { flags, note } => {
            for f in &flags {
                if !seen_compile.contains(f) {
                    seen_compile.push(f.clone());
                }
            }
            result.translations.push(FlagTranslation {
                vendor_flag,
                rustauto_flags: flags,
                note,
            });
        }
        SingleFlagOutcome::Link { flags, note } => {
            for f in &flags {
                if !seen_link.contains(f) {
                    seen_link.push(f.clone());
                }
            }
            result.translations.push(FlagTranslation {
                vendor_flag,
                rustauto_flags: flags,
                note,
            });
        }
        SingleFlagOutcome::HandledByToolchain(note) => {
            result.translations.push(FlagTranslation {
                vendor_flag,
                rustauto_flags: Vec::new(),
                note: Some(note),
            });
        }
        SingleFlagOutcome::Unmapped(remediation) => {
            if !result.unmapped.iter().any(|u| u.vendor_flag == vendor_flag) {
                result.unmapped.push(UnmappedFlag {
                    vendor_flag,
                    remediation,
                });
            }
        }
    }
}

fn translate_eclipse_boolean_option(
    ide: VendorIde,
    opt: &EclipseBooleanOption,
) -> SingleFlagOutcome {
    let combined = format!("{} {} {}", opt.super_class, opt.id, opt.name).to_ascii_lowercase();
    let label = opt.display_label();

    let bool_compile = |flag: &str, desc: &str| {
        if opt.value {
            SingleFlagOutcome::Compile {
                flags: vec![flag.to_string()],
                note: Some(format!(
                    "Mapped Eclipse boolean option ({desc}) to '{flag}'"
                )),
            }
        } else {
            SingleFlagOutcome::HandledByToolchain(format!(
                "Eclipse boolean option ({desc}) is disabled (false)"
            ))
        }
    };
    let bool_link = |flag: &str, desc: &str| {
        if opt.value {
            SingleFlagOutcome::Link {
                flags: vec![flag.to_string()],
                note: Some(format!(
                    "Mapped Eclipse boolean option ({desc}) to '{flag}'"
                )),
            }
        } else {
            SingleFlagOutcome::HandledByToolchain(format!(
                "Eclipse boolean option ({desc}) is disabled (false)"
            ))
        }
    };

    if combined.contains("no.strict.aliasing")
        || combined.contains("nostrictaliasing")
        || combined.contains("no_strict_aliasing")
        || combined.contains("fno-strict-aliasing")
    {
        return bool_compile("-fno-strict-aliasing", "disable strict aliasing");
    }
    if combined.contains("strict.aliasing")
        || combined.contains("strictaliasing")
        || combined.contains("strict_aliasing")
    {
        return if opt.value {
            SingleFlagOutcome::Compile {
                flags: vec!["-fstrict-aliasing".to_string()],
                note: Some(
                    "Mapped Eclipse strict-aliasing=true to '-fstrict-aliasing'".to_string(),
                ),
            }
        } else {
            SingleFlagOutcome::Compile {
                flags: vec!["-fno-strict-aliasing".to_string()],
                note: Some(
                    "Mapped Eclipse strict-aliasing=false to '-fno-strict-aliasing'".to_string(),
                ),
            }
        };
    }
    if combined.contains("no.double")
        || combined.contains("nodouble")
        || combined.contains("no_double")
        || combined.contains("single.precision")
        || combined.contains("singleprecision")
        || combined.contains("single_precision")
        || combined.contains("fsingle-precision-constant")
        || combined.contains("double.as.float")
        || combined.contains("dbl_size")
    {
        return bool_compile("-fsingle-precision-constant", "single-precision constants");
    }
    if combined.contains("unsigned.char")
        || combined.contains("unsignedchar")
        || combined.contains("unsigned_char")
        || combined.contains("uchar")
        || combined.contains("char.unsigned")
    {
        return bool_compile("-funsigned-char", "unsigned char");
    }
    if combined.contains("signed.char")
        || combined.contains("signedchar")
        || combined.contains("signed_char")
        || combined.contains("char.signed")
    {
        return bool_compile("-fsigned-char", "signed char");
    }
    if combined.contains("warnings.as.errors")
        || combined.contains("warnings_as_errors")
        || combined.contains("warnings.toerrors")
        || combined.contains("warning.error")
        || combined.contains("warning_error")
        || combined.contains("werror")
    {
        return bool_compile("-Werror", "warnings as errors");
    }
    if combined.contains("warnings.allwarn")
        || combined.contains("all.warnings")
        || combined.contains("allwarn")
        || combined.contains("all_warnings")
    {
        return bool_compile("-Wall", "all warnings");
    }
    if combined.contains("warnings.extrawarn")
        || combined.contains("extra.warnings")
        || combined.contains("extrawarn")
        || combined.contains("wextra")
    {
        return bool_compile("-Wextra", "extra warnings");
    }
    if combined.contains("warnings.pedantic") || combined.contains("pedantic") {
        return bool_compile("-Wpedantic", "pedantic warnings");
    }
    if combined.contains("function.sections")
        || combined.contains("functionsections")
        || combined.contains("function_sections")
        || combined.contains("ffunction-sections")
    {
        return bool_compile("-ffunction-sections", "function sections");
    }
    if combined.contains("data.sections")
        || combined.contains("datasections")
        || combined.contains("data_sections")
        || combined.contains("fdata-sections")
    {
        return bool_compile("-fdata-sections", "data sections");
    }
    if combined.contains("gc.sections")
        || combined.contains("gcsections")
        || combined.contains("gc_sections")
        || combined.contains("dead.strip")
        || combined.contains("remove.unused")
    {
        return bool_link("-Wl,--gc-sections", "garbage-collect unused sections");
    }
    if combined.contains("no.exceptions")
        || combined.contains("noexceptions")
        || combined.contains("no_exceptions")
        || combined.contains("fno-exceptions")
    {
        return bool_compile("-fno-exceptions", "disable C++ exceptions");
    }
    if combined.contains("no.rtti")
        || combined.contains("nortti")
        || combined.contains("no_rtti")
        || combined.contains("fno-rtti")
    {
        return bool_compile("-fno-rtti", "disable C++ RTTI");
    }
    if combined.contains("short.enums")
        || combined.contains("shortenums")
        || combined.contains("short_enums")
    {
        return bool_compile("-fshort-enums", "short enums");
    }
    if combined.contains("no.common")
        || combined.contains("nocommon")
        || combined.contains("no_common")
    {
        return bool_compile("-fno-common", "no common symbols");
    }
    if combined.contains("freestanding") {
        return bool_compile("-ffreestanding", "freestanding environment");
    }
    if combined.contains("no.builtin")
        || combined.contains("nobuiltin")
        || combined.contains("no_builtin")
    {
        return bool_compile("-fno-builtin", "disable compiler builtins");
    }
    if combined.contains("omit.frame.pointer")
        || combined.contains("omitframepointer")
        || combined.contains("omit_frame_pointer")
    {
        return bool_compile("-fomit-frame-pointer", "omit frame pointer");
    }
    if combined.contains("debug.info")
        || combined.contains("debuginfo")
        || combined.contains("debug_info")
        || combined.contains("generate.debug")
        || combined.contains("debugging")
    {
        return bool_compile("-g", "debug information");
    }
    if combined.contains("nostartfiles")
        || combined.contains("no.startfiles")
        || combined.contains("nostart")
    {
        return bool_link("-nostartfiles", "do not link standard startfiles");
    }
    if combined.contains("nostdlib")
        || combined.contains("no.stdlib")
        || combined.contains("nostdlibs")
        || combined.contains("nodeflibs")
        || combined.contains("no.defaultlibs")
    {
        return bool_link("-nostdlib", "do not link standard libraries");
    }

    SingleFlagOutcome::Unmapped(format!(
        "Unrecognized {} Eclipse boolean option '{label}': review the vendor toolchain setting and add an equivalent Clang/LLD flag to CMakeLists.txt if required.",
        ide.display_name()
    ))
}

enum SingleFlagOutcome {
    Compile {
        flags: Vec<String>,
        note: Option<String>,
    },
    Link {
        flags: Vec<String>,
        note: Option<String>,
    },
    HandledByToolchain(String),
    Unmapped(String),
}

fn translate_single_flag(ide: VendorIde, flag: &str) -> SingleFlagOutcome {
    // Common GCC/Clang flags shared across HighTec, ADS, and e2 studio
    match flag {
        "-O0" | "-O1" | "-O2" | "-O3" | "-Os" | "-Oz" | "-Og" => {
            return SingleFlagOutcome::Compile {
                flags: vec![flag.to_string()],
                note: None,
            };
        }
        "-Ofast" => {
            return SingleFlagOutcome::Unmapped(
                "Replace '-Ofast' with '-O2' or '-O3'; -Ofast violates IEEE-754 and is rejected by rustauto-safety-check.".to_string(),
            );
        }
        "-g" | "-g1" | "-g2" | "-g3" | "-gdwarf-2" | "-gdwarf-3" | "-gdwarf-4" | "-gdwarf-5" => {
            return SingleFlagOutcome::Compile {
                flags: vec!["-g".to_string()],
                note: if flag != "-g" {
                    Some("Normalized debug info flag to Clang '-g'".to_string())
                } else {
                    None
                },
            };
        }
        "-Wall"
        | "-Wextra"
        | "-Werror"
        | "-Wpedantic"
        | "-ffunction-sections"
        | "-fdata-sections"
        | "-fno-common"
        | "-fshort-enums"
        | "-funsigned-char"
        | "-fsigned-char"
        | "-fno-exceptions"
        | "-fno-rtti"
        | "-ffreestanding"
        | "-fno-builtin"
        | "-fno-strict-aliasing"
        | "-fstrict-aliasing"
        | "-fsingle-precision-constant"
        | "-fomit-frame-pointer" => {
            return SingleFlagOutcome::Compile {
                flags: vec![flag.to_string()],
                note: None,
            };
        }
        "-nostdlib" | "-nostartfiles" => {
            return SingleFlagOutcome::Link {
                flags: vec![flag.to_string()],
                note: None,
            };
        }
        "--gc-sections" | "-Wl,--gc-sections" => {
            return SingleFlagOutcome::Link {
                flags: vec!["-Wl,--gc-sections".to_string()],
                note: None,
            };
        }
        _ => {}
    }

    if let Some(std_value) = flag.strip_prefix("-std=") {
        if is_valid_prefix_flag_suffix(std_value) {
            return SingleFlagOutcome::Compile {
                flags: vec![flag.to_string()],
                note: None,
            };
        }
        return SingleFlagOutcome::Unmapped(format!(
            "Rejected malformed language standard flag '{flag}': expected '-std=<standard>' using only [A-Za-z0-9_+.-]. Configure a valid standard flag manually in CMakeLists.txt if required."
        ));
    }
    if let Some(warn_name) = flag.strip_prefix("-Wno-") {
        if is_valid_prefix_flag_suffix(warn_name) {
            return SingleFlagOutcome::Compile {
                flags: vec![flag.to_string()],
                note: None,
            };
        }
        return SingleFlagOutcome::Unmapped(format!(
            "Rejected malformed warning suppression flag '{flag}': expected '-Wno-<warning>' using only [A-Za-z0-9_+.-]. Configure a valid warning flag manually in CMakeLists.txt if required."
        ));
    }
    if let Some(map_file) = flag.strip_prefix("-Wl,-Map=") {
        return match validate_safe_map_path(map_file) {
            Some(normalized) => SingleFlagOutcome::Link {
                flags: vec![format!("-Wl,-Map={normalized}")],
                note: None,
            },
            None => SingleFlagOutcome::Unmapped(format!(
                "Rejected unsafe linker map flag '{flag}': map path must be a safe relative path within the build directory using only [A-Za-z0-9._/-] without commas, '..' traversal, absolute prefixes, drive letters, backslashes, whitespace, control characters, or leading '-'/'@'. Configure a safe '-Wl,-Map=<name>.map' option manually in CMakeLists.txt if needed."
            )),
        };
    }
    if let Some(wa_args) = flag.strip_prefix("-Wa,") {
        if is_safe_assembler_passthrough(wa_args) {
            return SingleFlagOutcome::Compile {
                flags: vec![flag.to_string()],
                note: None,
            };
        }
        return SingleFlagOutcome::Unmapped(format!(
            "Rejected assembler passthrough option '{flag}': only safe, file-I/O-free -Wa, flags (such as -Wa,-g, -Wa,--noexecstack, -Wa,--fatal-warnings, -Wa,--no-warn) are forwarded automatically; review and add manually to CMakeLists.txt if required."
        ));
    }
    if let Some(map_file) = flag.strip_prefix("-Wl,--Map=") {
        return match validate_safe_map_path(map_file) {
            Some(normalized) => SingleFlagOutcome::Link {
                flags: vec![format!("-Wl,--Map={normalized}")],
                note: None,
            },
            None => SingleFlagOutcome::Unmapped(format!(
                "Rejected unsafe linker map flag '{flag}': map path must be a safe relative path within the build directory using only [A-Za-z0-9._/-] without commas, '..' traversal, absolute prefixes, drive letters, backslashes, whitespace, control characters, or leading '-'/'@'. Configure a safe '-Wl,-Map=<name>.map' option manually in CMakeLists.txt if needed."
            )),
        };
    }
    if let Some(map_file) = flag.strip_prefix("-Map=") {
        return match validate_safe_map_path(map_file) {
            Some(normalized) => SingleFlagOutcome::Link {
                flags: vec![format!("-Wl,-Map={normalized}")],
                note: Some("Forwarded map output flag to LLD".to_string()),
            },
            None => SingleFlagOutcome::Unmapped(format!(
                "Rejected unsafe linker map flag '{flag}': map path must be a safe relative path within the build directory using only [A-Za-z0-9._/-] without commas, '..' traversal, absolute prefixes, drive letters, backslashes, whitespace, control characters, or leading '-'/'@'. Configure a safe '-Wl,-Map=<name>.map' option manually in CMakeLists.txt if needed."
            )),
        };
    }

    // Target/CPU flags already handled by the RustAuto CMake toolchain file
    if flag.starts_with("-mcpu=")
        || flag.starts_with("--cpu=")
        || flag.starts_with("-Xcpu=")
        || flag.starts_with("-Xcommon=")
        || flag.starts_with("--core=")
    {
        return SingleFlagOutcome::HandledByToolchain(
            "CPU architecture selection is managed by RUSTAUTO_CPU in CMakePresets.json"
                .to_string(),
        );
    }

    // IDE-specific translations
    match ide {
        VendorIde::Ads => translate_tasking_flag(flag),
        VendorIde::HighTec => translate_hightec_flag(flag),
        VendorIde::CsPlus | VendorIde::E2Studio => translate_ccrh_flag(flag),
        VendorIde::Auto => {
            // Try TASKING then CC-RH then HighTec heuristics
            let t = translate_tasking_flag(flag);
            if !matches!(t, SingleFlagOutcome::Unmapped(_)) {
                return t;
            }
            let c = translate_ccrh_flag(flag);
            if !matches!(c, SingleFlagOutcome::Unmapped(_)) {
                return c;
            }
            translate_hightec_flag(flag)
        }
    }
}

fn is_safe_assembler_passthrough(args: &str) -> bool {
    if args.is_empty() {
        return false;
    }
    args.split(',').all(|part| {
        matches!(
            part,
            "-g" | "-gdwarf-2"
                | "-gdwarf-3"
                | "-gdwarf-4"
                | "-gdwarf-5"
                | "--noexecstack"
                | "--fatal-warnings"
                | "--no-warn"
                | "-W"
                | "--warn"
        )
    })
}

fn translate_tasking_flag(flag: &str) -> SingleFlagOutcome {
    match flag {
        "-Ot" | "--optimize=2" | "-O2" => SingleFlagOutcome::Compile {
            flags: vec!["-O2".to_string()],
            note: Some("Mapped TASKING speed optimization to Clang '-O2'".to_string()),
        },
        "--optimize=0" => SingleFlagOutcome::Compile {
            flags: vec!["-O0".to_string()],
            note: Some("Mapped TASKING --optimize=0 to '-O0'".to_string()),
        },
        "--optimize=1" => SingleFlagOutcome::Compile {
            flags: vec!["-O1".to_string()],
            note: Some("Mapped TASKING --optimize=1 to '-O1'".to_string()),
        },
        "--optimize=3" => SingleFlagOutcome::Compile {
            flags: vec!["-O3".to_string()],
            note: Some("Mapped TASKING --optimize=3 to '-O3'".to_string()),
        },
        "-Osize" => SingleFlagOutcome::Compile {
            flags: vec!["-Os".to_string()],
            note: Some("Mapped TASKING size optimization to Clang '-Os'".to_string()),
        },
        "--debug-info" | "-g" => SingleFlagOutcome::Compile {
            flags: vec!["-g".to_string()],
            note: Some("Mapped TASKING debug info to '-g'".to_string()),
        },
        "--iso=99" | "--c99" => SingleFlagOutcome::Compile {
            flags: vec!["-std=c99".to_string()],
            note: Some("Mapped TASKING C99 mode to '-std=c99'".to_string()),
        },
        "--iso=11" | "--c11" => SingleFlagOutcome::Compile {
            flags: vec!["-std=c11".to_string()],
            note: Some("Mapped TASKING C11 mode to '-std=c11'".to_string()),
        },
        "--iso=90" | "--c90" => SingleFlagOutcome::Compile {
            flags: vec!["-std=c90".to_string()],
            note: Some("Mapped TASKING C90 mode to '-std=c90'".to_string()),
        },
        "--uchar" => SingleFlagOutcome::Compile {
            flags: vec!["-funsigned-char".to_string()],
            note: Some("Mapped TASKING --uchar to '-funsigned-char'".to_string()),
        },
        "--no-double" | "--fp-model=3" => SingleFlagOutcome::Compile {
            flags: vec!["-fsingle-precision-constant".to_string()],
            note: Some("Mapped TASKING single-precision float option to Clang".to_string()),
        },
        "--warnings-as-errors" => SingleFlagOutcome::Compile {
            flags: vec!["-Werror".to_string()],
            note: Some("Mapped TASKING --warnings-as-errors to '-Werror'".to_string()),
        },
        _ if flag.starts_with("--tradeoff=") => SingleFlagOutcome::Unmapped(
            "TASKING --tradeoff has no direct Clang equivalent; select -O2 (speed) or -Os/-Oz (size) in CMakeLists.txt.".to_string(),
        ),
        _ if flag.starts_with("--silicon-bug") => SingleFlagOutcome::Unmapped(
            "Review AURIX silicon errata workarounds manually against LLVM TriCore target features.".to_string(),
        ),
        _ if flag.starts_with("--misrac") => SingleFlagOutcome::Unmapped(
            "Enable RustAuto clang-tidy preset ('cmake --preset analyze') for static analysis instead of TASKING --misrac.".to_string(),
        ),
        _ => SingleFlagOutcome::Unmapped(format!(
            "Unmapped TASKING option '{flag}': review TASKING ctc/ltc manual and add equivalent Clang/LLD flag to CMakeLists.txt if required."
        )),
    }
}

fn translate_hightec_flag(flag: &str) -> SingleFlagOutcome {
    match flag {
        "-mversion-info" => SingleFlagOutcome::HandledByToolchain(
            "HighTec -mversion-info metadata is omitted under Clang".to_string(),
        ),
        "-maligned-data-sections" => SingleFlagOutcome::Unmapped(
            "HighTec -maligned-data-sections is vendor-specific; verify section alignment in linker script or use __attribute__((aligned(...))).".to_string(),
        ),
        _ if flag.starts_with("-mtc") => SingleFlagOutcome::HandledByToolchain(
            "TriCore derivative selection is managed by RUSTAUTO_CPU in CMakePresets.json"
                .to_string(),
        ),
        _ => SingleFlagOutcome::Unmapped(format!(
            "Unmapped HighTec GCC option '{flag}': verify whether a Clang or LLD equivalent is needed in CMakeLists.txt."
        )),
    }
}

fn translate_ccrh_flag(flag: &str) -> SingleFlagOutcome {
    match flag {
        "-Onothing" => SingleFlagOutcome::Compile {
            flags: vec!["-O0".to_string()],
            note: Some("Mapped CC-RH -Onothing to Clang '-O0'".to_string()),
        },
        "-Odefault" => SingleFlagOutcome::Compile {
            flags: vec!["-O1".to_string()],
            note: Some("Mapped CC-RH -Odefault to Clang '-O1'".to_string()),
        },
        "-Ospeed" => SingleFlagOutcome::Compile {
            flags: vec!["-O2".to_string()],
            note: Some("Mapped CC-RH -Ospeed to Clang '-O2'".to_string()),
        },
        "-Osize" => SingleFlagOutcome::Compile {
            flags: vec!["-Os".to_string()],
            note: Some("Mapped CC-RH -Osize to Clang '-Os'".to_string()),
        },
        "-Omax" => SingleFlagOutcome::Compile {
            flags: vec!["-O3".to_string()],
            note: Some("Mapped CC-RH -Omax to Clang '-O3'".to_string()),
        },
        "-goptimize" | "-Xdebug" | "-Xdebug_info" | "-g_line" => SingleFlagOutcome::Compile {
            flags: vec!["-g".to_string()],
            note: Some("Mapped CC-RH debug flag to Clang '-g'".to_string()),
        },
        "-Xansi" | "-Xc99" | "-lang=c99" => SingleFlagOutcome::Compile {
            flags: vec!["-std=c99".to_string()],
            note: Some("Mapped CC-RH C99 mode to '-std=c99'".to_string()),
        },
        "-Xc11" | "-lang=c" => SingleFlagOutcome::Compile {
            flags: vec!["-std=c11".to_string()],
            note: Some("Mapped CC-RH C11 mode to '-std=c11'".to_string()),
        },
        "-Xchar=unsigned" => SingleFlagOutcome::Compile {
            flags: vec!["-funsigned-char".to_string()],
            note: Some("Mapped CC-RH -Xchar=unsigned to '-funsigned-char'".to_string()),
        },
        "-Xchar=signed" => SingleFlagOutcome::Compile {
            flags: vec!["-fsigned-char".to_string()],
            note: Some("Mapped CC-RH -Xchar=signed to '-fsigned-char'".to_string()),
        },
        "-Xenum_type=auto" => SingleFlagOutcome::Compile {
            flags: vec!["-fshort-enums".to_string()],
            note: Some("Mapped CC-RH -Xenum_type=auto to '-fshort-enums'".to_string()),
        },
        "-Xdbl_size=4" => SingleFlagOutcome::Compile {
            flags: vec!["-fsingle-precision-constant".to_string()],
            note: Some("Mapped CC-RH -Xdbl_size=4 to '-fsingle-precision-constant'".to_string()),
        },
        "-Xwarning_error" => SingleFlagOutcome::Compile {
            flags: vec!["-Werror".to_string()],
            note: Some("Mapped CC-RH -Xwarning_error to '-Werror'".to_string()),
        },
        "-optimize=symbol_delete" => SingleFlagOutcome::Link {
            flags: vec!["-Wl,--gc-sections".to_string()],
            note: Some("Mapped rlink -optimize=symbol_delete to LLD '-Wl,--gc-sections'".to_string()),
        },
        "-nologo" | "-nomessage" | "-noprelink" => SingleFlagOutcome::HandledByToolchain(
            format!("CC-RH/rlink '{flag}' is not needed under Clang/LLD"),
        ),
        "-list" => SingleFlagOutcome::Unmapped(
            "rlink '-list' without a path has no direct LLD flag; add '-Wl,-Map=<name>.map' to CMakeLists.txt if a link map is required.".to_string(),
        ),
        "-stack" => SingleFlagOutcome::Unmapped(
            "Use 'rustauto-stack-analyzer' for static worst-case stack and call-graph analysis instead of rlink '-stack'.".to_string(),
        ),
        _ if flag.starts_with("-list=") => {
            let raw_map = &flag["-list=".len()..];
            match validate_safe_map_path(raw_map) {
                Some(normalized) => SingleFlagOutcome::Link {
                    flags: vec![format!("-Wl,-Map={normalized}")],
                    note: Some("Mapped rlink -list=<map> to LLD '-Wl,-Map=<map>'".to_string()),
                },
                None => SingleFlagOutcome::Unmapped(format!(
                    "Rejected unsafe rlink map flag '{flag}': map path must be a safe relative path within the build directory. Configure a safe '-Wl,-Map=<name>.map' option manually in CMakeLists.txt if needed."
                )),
            }
        }
        _ if flag.starts_with("-entry=") => {
            let sym = &flag["-entry=".len()..];
            if is_valid_linker_symbol_name(sym) {
                SingleFlagOutcome::Link {
                    flags: vec![format!("-Wl,-e,{sym}")],
                    note: Some(format!("Mapped rlink -entry={sym} to LLD '-Wl,-e,{sym}'")),
                }
            } else {
                SingleFlagOutcome::Unmapped(format!(
                    "Rejected unsafe rlink entry symbol flag '{flag}': symbol name must use only [A-Za-z0-9_.$] and not start with '-' or '@'."
                ))
            }
        }
        _ if flag.starts_with("-form=") => SingleFlagOutcome::HandledByToolchain(
            "Output image format (SREC/HEX/BIN) is handled by rustauto-image in CMakeLists.txt"
                .to_string(),
        ),
        _ if flag.starts_with("-output=") => SingleFlagOutcome::HandledByToolchain(
            "Output artifact path is managed by CMake target configuration".to_string(),
        ),
        _ if flag.starts_with("-device=") => SingleFlagOutcome::HandledByToolchain(
            "Target device selection is managed by RUSTAUTO_CPU in CMakePresets.json".to_string(),
        ),
        _ if flag.starts_with("-Xpreprocess=") => SingleFlagOutcome::HandledByToolchain(
            "Clang preprocesses .S assembly sources automatically".to_string(),
        ),
        _ if flag.starts_with("-Xasm_path=") => SingleFlagOutcome::Unmapped(
            "CC-RH assembler search path '-Xasm_path' should be added as an ASM include directory in CMakeLists.txt if assembly .include directives depend on it.".to_string(),
        ),
        _ if flag.starts_with("-Xfpu=") || flag == "-Xnofpu" => SingleFlagOutcome::Unmapped(
            "CC-RH FPU mode is controlled by RUSTAUTO_CPU / target features in CMakePresets.json; verify single vs double precision settings.".to_string(),
        ),
        _ if flag.starts_with("-start=")
            || flag.starts_with("-rom=")
            || flag.starts_with("-fsymbol=")
            || flag.starts_with("-vect=") =>
        {
            SingleFlagOutcome::Unmapped(format!(
                "rlink layout flag '{flag}' should be represented in the translated GNU linker script (see scripts/rlink-to-ld.py)."
            ))
        }
        _ if flag.starts_with("-Xpack=") => SingleFlagOutcome::Unmapped(
            "CC-RH -Xpack affects struct packing globally; use explicit __attribute__((packed)) or #pragma pack in affected headers.".to_string(),
        ),
        _ if flag.starts_with("-Xmisra") => SingleFlagOutcome::Unmapped(
            "Enable RustAuto clang-tidy preset ('cmake --preset analyze') instead of CC-RH -Xmisra.".to_string(),
        ),
        _ if flag.starts_with("-Xreg_mode=")
            || flag.starts_with("-Xep=")
            || flag.starts_with("-Xgp=")
            || flag.starts_with("-Xr4=") =>
        {
            SingleFlagOutcome::Unmapped(
                "CC-RH register/SDA reservation option affects RH850 ABI; verify ABI compatibility and consider --target rh850-*-unknown-none-ccrh.".to_string(),
            )
        }
        _ => SingleFlagOutcome::Unmapped(format!(
            "Unmapped Renesas CC-RH option '{flag}': review CC-RH compiler/assembler/rlink manual and add equivalent Clang/LLD flag to CMakeLists.txt if required."
        )),
    }
}

fn is_valid_linker_symbol_name(sym: &str) -> bool {
    !sym.is_empty()
        && !sym.starts_with('-')
        && !sym.starts_with('@')
        && sym
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$'))
}

fn split_flag_tokens(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quote: Option<char> = None;

    for ch in raw.chars() {
        if let Some(q) = in_quote {
            if ch == q {
                in_quote = None;
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_quote = Some(ch),
            c if c.is_ascii_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn is_valid_prefix_flag_suffix(suffix: &str) -> bool {
    !suffix.is_empty()
        && suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'.' | b'-'))
}

fn validate_safe_map_path(raw: &str) -> Option<String> {
    if raw.is_empty()
        || raw.starts_with('-')
        || raw.starts_with('@')
        || raw.starts_with('/')
        || raw.ends_with('/')
        || raw == "."
        || raw.ends_with("/.")
    {
        return None;
    }

    if !raw
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b'-'))
    {
        return None;
    }

    let mut normalized = Vec::new();
    for segment in raw.split('/') {
        if segment.is_empty() || segment == ".." {
            return None;
        }
        if segment == "." {
            continue;
        }
        normalized.push(segment);
    }

    if normalized.is_empty() || normalized[0].starts_with('-') {
        return None;
    }

    Some(normalized.join("/"))
}
