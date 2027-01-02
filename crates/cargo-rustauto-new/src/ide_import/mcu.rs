//! Mapping vendor MCU / derivative identifiers to RustAuto `TARGET_CATALOG`
//! target triples and CPU derivatives.

use rustauto_targets::catalog::{CatalogTarget, TARGET_CATALOG, lookup_target};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedMcu {
    pub target: &'static CatalogTarget,
    pub cpu: &'static str,
    pub fallback_note: Option<String>,
}

/// Maps a raw vendor MCU / derivative string (e.g., `"TC377TP"`, `"TC4D9XP"`,
/// `"R7F702544"`, `"RH850G4MH"`, `"tc39xx"`) to a valid `TARGET_CATALOG` entry.
///
/// Returns a clear error pointing to `--target` and `--cpu` when the string is
/// empty, unrecognized, or ambiguous.
pub fn map_mcu_to_target(raw_mcu: &str) -> Result<ResolvedMcu, String> {
    let trimmed = raw_mcu.trim();
    if trimmed.is_empty() {
        return Err(
            "could not detect target MCU derivative from vendor project; pass explicit --target <TRIPLE> and --cpu <CPU>"
                .to_string(),
        );
    }

    let upper = trimmed.to_ascii_uppercase();
    // Normalize common prefixes and separators.
    let norm = upper
        .replace([' ', '_', '/', '-'], "")
        .trim_start_matches("INFINEON")
        .trim_start_matches("AURIX")
        .trim_start_matches("RENESAS")
        .trim_start_matches("TRICORE")
        .to_string();

    // Check explicit ambiguous family names first so we never silently guess.
    if matches!(
        norm.as_str(),
        "TC2XX" | "TC3XX" | "TC4XX" | "TC162" | "TC18" | "RH850" | "U2X" | "F1X"
    ) {
        return Err(format!(
            "ambiguous MCU derivative '{trimmed}': specify exact derivative with --target <TRIPLE> and --cpu <CPU>"
        ));
    }

    // TriCore TC1.6.2 exact catalog derivatives
    if norm.starts_with("TC27") || norm == "TC27X" {
        return resolve_catalog_pair("tricore-tc162-unknown-none-eabi", "tc27x");
    }
    if norm.starts_with("TC37") || norm == "TC37X" {
        return resolve_catalog_pair("tricore-tc162-unknown-none-eabi", "tc37x");
    }
    if norm.starts_with("TC39") || norm == "TC39X" {
        return resolve_catalog_pair("tricore-tc162-unknown-none-eabi", "tc39x");
    }

    // Production AURIX TC2xx derivatives mapped to the tc27x core profile
    if ["TC21", "TC22", "TC23", "TC24", "TC26", "TC29"]
        .iter()
        .any(|prefix| norm.starts_with(prefix))
    {
        return resolve_catalog_pair_with_fallback(
            "tricore-tc162-unknown-none-eabi",
            "tc27x",
            format!(
                "Detected AURIX derivative '{trimmed}' mapped to TARGET_CATALOG core profile 'tc27x' (tricore-tc162-unknown-none-eabi)"
            ),
        );
    }

    // Production AURIX TC3xx derivatives mapped to the tc37x TC1.6.2 core profile
    if ["TC32", "TC33", "TC35", "TC36", "TC38", "TC3E"]
        .iter()
        .any(|prefix| norm.starts_with(prefix))
    {
        return resolve_catalog_pair_with_fallback(
            "tricore-tc162-unknown-none-eabi",
            "tc37x",
            format!(
                "Detected AURIX derivative '{trimmed}' mapped to TARGET_CATALOG core profile 'tc37x' (tricore-tc162-unknown-none-eabi)"
            ),
        );
    }

    // TriCore TC1.8 exact catalog derivatives
    if norm.starts_with("TC49") || norm == "TC49X" {
        return resolve_catalog_pair("tricore-tc18-unknown-none-eabi", "tc49x");
    }
    if norm.starts_with("TC4D") || norm == "TC4DX" {
        return resolve_catalog_pair("tricore-tc18-unknown-none-eabi", "tc4dx");
    }

    // Production AURIX TC4xx derivatives mapped to the tc49x TC1.8 core profile
    if ["TC44", "TC45", "TC46", "TC47", "TC48", "TC4A", "TC4S"]
        .iter()
        .any(|prefix| norm.starts_with(prefix))
    {
        return resolve_catalog_pair_with_fallback(
            "tricore-tc18-unknown-none-eabi",
            "tc49x",
            format!(
                "Detected AURIX derivative '{trimmed}' mapped to TARGET_CATALOG core profile 'tc49x' (tricore-tc18-unknown-none-eabi)"
            ),
        );
    }

    // RH850 G4MH / U2x derivatives (check FXU before plain G4MH)
    if norm.contains("G4MHFXU") || norm.contains("RH850G4MHFXU") {
        return resolve_catalog_pair("rh850-g4mh-unknown-none-eabi", "rh850g4mh-fxu");
    }
    if norm.contains("G4MH")
        || norm.starts_with("R7F7025")
        || norm.starts_with("R7F7023")
        || norm.starts_with("U2A")
        || norm.starts_with("U2B")
        || norm.contains("RH850U2A")
        || norm.contains("RH850U2B")
    {
        return resolve_catalog_pair("rh850-g4mh-unknown-none-eabi", "rh850g4mh");
    }

    // RH850 G3KH derivatives (check before G3M/F1x)
    if norm.contains("G3KH") || norm.starts_with("R7F70168") {
        return resolve_catalog_pair("rh850-g3m-unknown-none-eabi", "rh850g3kh");
    }

    // RH850 G3M / F1x derivatives
    if norm.contains("G3M")
        || norm.starts_with("R7F7015")
        || norm.starts_with("R7F7016")
        || norm.starts_with("F1K")
        || norm.starts_with("F1L")
        || norm.contains("RH850F1K")
        || norm.contains("RH850F1L")
    {
        return resolve_catalog_pair("rh850-g3m-unknown-none-eabi", "rh850g3m");
    }

    Err(format!(
        "unsupported or unrecognized MCU derivative '{trimmed}'; specify explicit --target <TRIPLE> and --cpu <CPU>"
    ))
}

/// Resolves target and CPU using explicit CLI overrides when supplied, or
/// falling back to the detected vendor MCU derivative.
pub fn resolve_imported_target_and_cpu(
    detected_mcu: Option<&str>,
    cli_target: Option<&str>,
    cli_cpu: Option<&str>,
) -> Result<ResolvedMcu, String> {
    let detected = match detected_mcu {
        Some(mcu) if !mcu.trim().is_empty() => Some(map_mcu_to_target(mcu)),
        _ => None,
    };

    let resolved = match (cli_target, cli_cpu) {
        (Some(triple), Some(cpu)) => validate_pair(triple, cpu),
        (Some(triple), None) => {
            let target = lookup_or_err(triple)?;
            ensure_nostd_target(target)?;
            if let Some(Ok(det)) = detected
                && target.allowed_cpus.contains(&det.cpu)
            {
                return Ok(ResolvedMcu {
                    target,
                    cpu: det.cpu,
                    fallback_note: det.fallback_note,
                });
            }
            Ok(ResolvedMcu {
                target,
                cpu: target.default_cpu,
                fallback_note: None,
            })
        }
        (None, Some(cpu)) => {
            if let Some(Ok(det)) = detected
                && det.target.allowed_cpus.contains(&cpu)
            {
                return Ok(ResolvedMcu {
                    target: det.target,
                    cpu: det
                        .target
                        .allowed_cpus
                        .iter()
                        .copied()
                        .find(|&c| c == cpu)
                        .unwrap_or(det.cpu),
                    fallback_note: None,
                });
            }
            let matching: Vec<&'static CatalogTarget> = TARGET_CATALOG
                .iter()
                .filter(|t| t.os == "none" && t.abi == "eabi" && t.allowed_cpus.contains(&cpu))
                .collect();
            if matching.len() == 1 {
                let target = matching[0];
                let static_cpu = target
                    .allowed_cpus
                    .iter()
                    .copied()
                    .find(|&c| c == cpu)
                    .unwrap_or(target.default_cpu);
                Ok(ResolvedMcu {
                    target,
                    cpu: static_cpu,
                    fallback_note: None,
                })
            } else {
                Err(format!(
                    "cannot determine target triple for --cpu '{cpu}'; pass explicit --target <TRIPLE> alongside --cpu {cpu}"
                ))
            }
        }
        (None, None) => match detected {
            Some(Ok(res)) => Ok(res),
            Some(Err(err)) => Err(err),
            None => Err(
                "could not detect target MCU derivative from vendor project; pass explicit --target <TRIPLE> and --cpu <CPU>"
                    .to_string(),
            ),
        },
    }?;
    ensure_nostd_target(resolved.target)?;
    Ok(resolved)
}

fn ensure_nostd_target(target: &'static CatalogTarget) -> Result<(), String> {
    if target.os != "none" {
        let valid: Vec<&str> = TARGET_CATALOG
            .iter()
            .filter(|t| t.os == "none")
            .map(|t| t.triple)
            .collect();
        return Err(format!(
            "--from-ide (CMake template 'cmake-cpp') requires a no_std target (*-unknown-none-*), got '{}' (valid targets: {})",
            target.triple,
            valid.join(", ")
        ));
    }
    Ok(())
}

fn lookup_or_err(triple: &str) -> Result<&'static CatalogTarget, String> {
    lookup_target(triple).ok_or_else(|| {
        let supported: Vec<&str> = TARGET_CATALOG.iter().map(|t| t.triple).collect();
        format!(
            "unsupported target '{triple}'. Supported targets: {}",
            supported.join(", ")
        )
    })
}

fn validate_pair(triple: &str, cpu: &str) -> Result<ResolvedMcu, String> {
    let target = lookup_or_err(triple)?;
    ensure_nostd_target(target)?;
    let static_cpu = target
        .allowed_cpus
        .iter()
        .copied()
        .find(|&c| c == cpu)
        .ok_or_else(|| {
            format!(
                "unsupported CPU '{cpu}' for target '{}' (allowed: {})",
                target.triple,
                target.allowed_cpus.join(", ")
            )
        })?;
    Ok(ResolvedMcu {
        target,
        cpu: static_cpu,
        fallback_note: None,
    })
}

fn resolve_catalog_pair(triple: &str, cpu: &str) -> Result<ResolvedMcu, String> {
    validate_pair(triple, cpu)
}

fn resolve_catalog_pair_with_fallback(
    triple: &str,
    cpu: &str,
    note: String,
) -> Result<ResolvedMcu, String> {
    let mut resolved = validate_pair(triple, cpu)?;
    resolved.fallback_note = Some(note);
    Ok(resolved)
}
