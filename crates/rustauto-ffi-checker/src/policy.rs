//! JSON policy manifest and ISO 26262-6 FFI access-rights evaluation.

use rustauto_elf::{PartitionSectionKind, SafetyLevel};
use rustauto_targets::json::{JsonValue, parse_json};
use std::collections::{BTreeMap, BTreeSet};

/// Type of cross-partition access being checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccessKind {
    Read,
    Write,
    Execute,
}

impl AccessKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Execute => "execute",
        }
    }
}

/// Resolved partition identity (standard ISO 26262 level or custom policy partition).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartitionId {
    pub name: String,
    pub level: Option<SafetyLevel>,
}

impl PartitionId {
    #[must_use]
    pub fn from_level(level: SafetyLevel) -> Self {
        Self {
            name: level.as_str().to_string(),
            level: Some(level),
        }
    }
}

/// Custom partition declaration in the JSON policy manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomPartitionSpec {
    pub name: String,
    pub level: Option<SafetyLevel>,
    pub sections: Vec<String>,
    pub symbols: Vec<String>,
}

/// Explicit read/write/execute override for a `(from, to)` partition pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessMatrixOverride {
    pub from: String,
    pub to: String,
    pub read: Option<bool>,
    pub write: Option<bool>,
    pub execute: Option<bool>,
}

/// Trusted gateway function declaration permitting cross-partition calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewaySpec {
    pub symbol: String,
    /// Empty means any partition may call this gateway; otherwise only listed
    /// caller partition names are permitted.
    pub allowed_callers: BTreeSet<String>,
}

/// Complete FFI policy configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FfiPolicy {
    pub default_iso26262_rules: bool,
    pub strict: bool,
    pub custom_partitions: BTreeMap<String, CustomPartitionSpec>,
    pub access_matrix: Vec<AccessMatrixOverride>,
    pub gateways: BTreeMap<String, GatewaySpec>,
    /// Indirect-call bounds keyed by `"caller"` or `"caller@0x<offset>"`.
    pub indirect_calls: BTreeMap<String, BTreeSet<String>>,
}

impl Default for FfiPolicy {
    fn default() -> Self {
        Self {
            default_iso26262_rules: true,
            strict: false,
            custom_partitions: BTreeMap::new(),
            access_matrix: Vec::new(),
            gateways: BTreeMap::new(),
            indirect_calls: BTreeMap::new(),
        }
    }
}

/// Decision produced by [`FfiPolicy::evaluate_access`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessDecision {
    Allowed { reason: String },
    Denied { reason: String },
}

impl FfiPolicy {
    /// Normalize a partition name: canonicalizes standard ISO 26262 names
    /// (`"qm"` -> `"QM"`, `"asil_d"` -> `"ASIL_D"`) while preserving custom names.
    #[must_use]
    pub fn normalize_partition_name(raw: &str) -> String {
        if let Some(level) = SafetyLevel::parse(raw) {
            level.as_str().to_string()
        } else {
            raw.trim().to_string()
        }
    }

    /// Resolve a custom partition for a section name, if any.
    #[must_use]
    pub fn classify_custom_section(&self, section_name: &str) -> Option<PartitionId> {
        for spec in self.custom_partitions.values() {
            for pat in &spec.sections {
                if section_name == pat
                    || section_name
                        .strip_prefix(pat.as_str())
                        .is_some_and(|rest| rest.starts_with('.'))
                {
                    return Some(PartitionId {
                        name: spec.name.clone(),
                        level: spec.level,
                    });
                }
            }
        }
        None
    }

    /// Resolve a custom partition for a symbol name, if any.
    #[must_use]
    pub fn classify_custom_symbol(&self, symbol_name: &str) -> Option<PartitionId> {
        for spec in self.custom_partitions.values() {
            if spec.symbols.iter().any(|s| s == symbol_name) {
                return Some(PartitionId {
                    name: spec.name.clone(),
                    level: spec.level,
                });
            }
        }
        None
    }

    /// Return whether `target_symbol` is an approved gateway callable from `from_partition`.
    #[must_use]
    pub fn is_allowed_gateway(&self, from_partition: &str, target_symbol: &str) -> bool {
        let Some(gw) = self.gateways.get(target_symbol) else {
            return false;
        };
        if gw.allowed_callers.is_empty() {
            return true;
        }
        let norm_from = Self::normalize_partition_name(from_partition);
        gw.allowed_callers.contains(&norm_from)
    }

    /// Evaluate whether `from` may perform `access` on `to` (with optional target
    /// section kind and target symbol name for gateway lookup).
    #[must_use]
    pub fn evaluate_access(
        &self,
        from: &PartitionId,
        to: &PartitionId,
        access: AccessKind,
        target_kind: Option<PartitionSectionKind>,
        target_symbol: Option<&str>,
    ) -> AccessDecision {
        // Structural memory-protection invariants:
        // Writing to read-only const or code sections is always illegal.
        if access == AccessKind::Write
            && let Some(kind) = target_kind
            && !kind.is_writable()
        {
            return AccessDecision::Denied {
                reason: format!(
                    "write to read-only {} section in partition '{}'",
                    kind.as_str(),
                    to.name
                ),
            };
        }
        // Executing non-code sections is always illegal.
        if access == AccessKind::Execute
            && let Some(kind) = target_kind
            && !kind.is_executable()
        {
            return AccessDecision::Denied {
                reason: format!(
                    "execute access into non-code {} section in partition '{}'",
                    kind.as_str(),
                    to.name
                ),
            };
        }

        // Trusted gateway exception for cross-partition Execute calls.
        if access == AccessKind::Execute
            && let Some(sym) = target_symbol
            && self.is_allowed_gateway(&from.name, sym)
        {
            return AccessDecision::Allowed {
                reason: format!("trusted gateway '{sym}'"),
            };
        }

        // Explicit access_matrix override takes precedence over default rules.
        let mut explicit: Option<bool> = None;
        for rule in &self.access_matrix {
            if rule.from == from.name && rule.to == to.name {
                let val = match access {
                    AccessKind::Read => rule.read,
                    AccessKind::Write => rule.write,
                    AccessKind::Execute => rule.execute,
                };
                if val.is_some() {
                    explicit = val;
                }
            }
        }
        if let Some(allowed) = explicit {
            return if allowed {
                AccessDecision::Allowed {
                    reason: format!(
                        "explicit policy allow for {} -> {} ({})",
                        from.name,
                        to.name,
                        access.as_str()
                    ),
                }
            } else {
                AccessDecision::Denied {
                    reason: format!(
                        "policy denies {} from '{}' to '{}'",
                        access.as_str(),
                        from.name,
                        to.name
                    ),
                }
            };
        }

        // Same partition: R/W/X allowed (writable/executable checks already passed above).
        if from.name == to.name {
            return AccessDecision::Allowed {
                reason: format!("same partition '{}'", from.name),
            };
        }

        // Default ISO 26262-6 FFI rules.
        if self.default_iso26262_rules {
            match (from.level, to.level) {
                (Some(from_lvl), Some(to_lvl)) => {
                    if from_lvl.rank() < to_lvl.rank() {
                        match access {
                            AccessKind::Write => {
                                return AccessDecision::Denied {
                                    reason: format!(
                                        "ISO 26262-6 FFI: lower-criticality '{}' cannot write to higher-criticality '{}'",
                                        from.name, to.name
                                    ),
                                };
                            }
                            AccessKind::Execute => {
                                return AccessDecision::Denied {
                                    reason: format!(
                                        "ISO 26262-6 FFI: lower-criticality '{}' cannot call higher-criticality '{}' directly (declare a trusted gateway or policy override)",
                                        from.name, to.name
                                    ),
                                };
                            }
                            AccessKind::Read => {
                                return AccessDecision::Allowed {
                                    reason: format!(
                                        "default ISO 26262-6 read from '{}' to '{}'",
                                        from.name, to.name
                                    ),
                                };
                            }
                        }
                    }
                    // Equal rank (different custom partition names at same ASIL) -> deny cross-partition writes/calls
                    if from_lvl.rank() == to_lvl.rank() {
                        return match access {
                            AccessKind::Read => AccessDecision::Allowed {
                                reason: format!(
                                    "same-ASIL read from '{}' to '{}'",
                                    from.name, to.name
                                ),
                            },
                            AccessKind::Write | AccessKind::Execute => AccessDecision::Denied {
                                reason: format!(
                                    "ISO 26262-6 FFI: isolated partition '{}' cannot {} peer partition '{}'",
                                    from.name,
                                    access.as_str(),
                                    to.name
                                ),
                            },
                        };
                    }
                    // Higher ASIL -> Lower ASIL: allowed by default unless overridden in access_matrix.
                    return AccessDecision::Allowed {
                        reason: format!(
                            "higher-criticality '{}' {} to '{}'",
                            from.name,
                            access.as_str(),
                            to.name
                        ),
                    };
                }
                _ => {
                    // Cross-partition access involving custom partition without a SafetyLevel rank:
                    // fail closed for write/execute unless explicitly allowed in access_matrix.
                    return match access {
                        AccessKind::Read => AccessDecision::Allowed {
                            reason: format!("default read from '{}' to '{}'", from.name, to.name),
                        },
                        AccessKind::Write | AccessKind::Execute => AccessDecision::Denied {
                            reason: format!(
                                "no policy rule permits '{}' to {} custom partition '{}'",
                                from.name,
                                access.as_str(),
                                to.name
                            ),
                        },
                    };
                }
            }
        }

        // When default_iso26262_rules is false, deny cross-partition accesses unless explicitly allowed.
        AccessDecision::Denied {
            reason: format!(
                "default-deny policy: no allow rule for {} from '{}' to '{}'",
                access.as_str(),
                from.name,
                to.name
            ),
        }
    }
}

/// Parse a JSON FFI policy manifest into [`FfiPolicy`].
pub fn parse_policy_json(raw: &str) -> Result<FfiPolicy, String> {
    let val = parse_json(raw).map_err(|e| format!("invalid JSON policy: {e}"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| "FFI policy root must be a JSON object".to_string())?;

    let mut policy = FfiPolicy::default();

    for (key, value) in obj {
        match key.as_str() {
            "default_iso26262_rules" => {
                policy.default_iso26262_rules = value.as_bool().ok_or_else(|| {
                    format!(
                        "'default_iso26262_rules' must be a boolean, got {}",
                        value.type_name()
                    )
                })?;
            }
            "strict" => {
                policy.strict = value.as_bool().ok_or_else(|| {
                    format!("'strict' must be a boolean, got {}", value.type_name())
                })?;
            }
            "partitions" => {
                let parts = value.as_object().ok_or_else(|| {
                    format!("'partitions' must be an object, got {}", value.type_name())
                })?;
                for (part_name, spec_val) in parts {
                    let norm_name = FfiPolicy::normalize_partition_name(part_name);
                    if norm_name.is_empty() {
                        return Err("partition name in 'partitions' cannot be empty".to_string());
                    }
                    let spec_obj = spec_val.as_object().ok_or_else(|| {
                        format!(
                            "partition '{part_name}' must be an object, got {}",
                            spec_val.type_name()
                        )
                    })?;
                    let mut level = SafetyLevel::parse(&norm_name);
                    let mut sections = Vec::new();
                    let mut symbols = Vec::new();
                    for (sk, sv) in spec_obj {
                        match sk.as_str() {
                            "level" => {
                                if !matches!(sv, JsonValue::Null) {
                                    let lvl_str = sv.as_str().ok_or_else(|| {
                                        format!(
                                            "partition '{part_name}'.level must be a string or null, got {}",
                                            sv.type_name()
                                        )
                                    })?;
                                    level = Some(SafetyLevel::parse(lvl_str).ok_or_else(|| {
                                        format!(
                                            "partition '{part_name}'.level has unknown safety level '{lvl_str}' (expected QM, ASIL_A, ASIL_B, ASIL_C, or ASIL_D)"
                                        )
                                    })?);
                                }
                            }
                            "sections" => {
                                sections = parse_string_array(
                                    sv,
                                    &format!("partitions.{part_name}.sections"),
                                )?;
                            }
                            "symbols" => {
                                symbols = parse_string_array(
                                    sv,
                                    &format!("partitions.{part_name}.symbols"),
                                )?;
                            }
                            other => {
                                return Err(format!(
                                    "unknown key '{other}' in partitions.{part_name}"
                                ));
                            }
                        }
                    }
                    policy.custom_partitions.insert(
                        norm_name.clone(),
                        CustomPartitionSpec {
                            name: norm_name,
                            level,
                            sections,
                            symbols,
                        },
                    );
                }
            }
            "access_matrix" => {
                let arr = value.as_array().ok_or_else(|| {
                    format!(
                        "'access_matrix' must be an array, got {}",
                        value.type_name()
                    )
                })?;
                for (idx, item) in arr.iter().enumerate() {
                    let rule_obj = item.as_object().ok_or_else(|| {
                        format!(
                            "access_matrix[{idx}] must be an object, got {}",
                            item.type_name()
                        )
                    })?;
                    let mut from: Option<String> = None;
                    let mut to: Option<String> = None;
                    let mut read: Option<bool> = None;
                    let mut write: Option<bool> = None;
                    let mut execute: Option<bool> = None;
                    for (rk, rv) in rule_obj {
                        match rk.as_str() {
                            "from" => {
                                let s = rv.as_str().ok_or_else(|| {
                                    format!("access_matrix[{idx}].from must be a string")
                                })?;
                                from = Some(FfiPolicy::normalize_partition_name(s));
                            }
                            "to" => {
                                let s = rv.as_str().ok_or_else(|| {
                                    format!("access_matrix[{idx}].to must be a string")
                                })?;
                                to = Some(FfiPolicy::normalize_partition_name(s));
                            }
                            "read" => {
                                read = Some(rv.as_bool().ok_or_else(|| {
                                    format!("access_matrix[{idx}].read must be a boolean")
                                })?);
                            }
                            "write" => {
                                write = Some(rv.as_bool().ok_or_else(|| {
                                    format!("access_matrix[{idx}].write must be a boolean")
                                })?);
                            }
                            "execute" => {
                                execute = Some(rv.as_bool().ok_or_else(|| {
                                    format!("access_matrix[{idx}].execute must be a boolean")
                                })?);
                            }
                            other => {
                                return Err(format!(
                                    "unknown key '{other}' in access_matrix[{idx}]"
                                ));
                            }
                        }
                    }
                    let from = from.ok_or_else(|| {
                        format!("access_matrix[{idx}] is missing required field 'from'")
                    })?;
                    let to = to.ok_or_else(|| {
                        format!("access_matrix[{idx}] is missing required field 'to'")
                    })?;
                    if from.is_empty() || to.is_empty() {
                        return Err(format!(
                            "access_matrix[{idx}] 'from' and 'to' cannot be empty"
                        ));
                    }
                    policy.access_matrix.push(AccessMatrixOverride {
                        from,
                        to,
                        read,
                        write,
                        execute,
                    });
                }
            }
            "gateways" => {
                let arr = value.as_array().ok_or_else(|| {
                    format!("'gateways' must be an array, got {}", value.type_name())
                })?;
                for (idx, item) in arr.iter().enumerate() {
                    if let Some(sym) = item.as_str() {
                        if sym.trim().is_empty() {
                            return Err(format!("gateways[{idx}] symbol name cannot be empty"));
                        }
                        policy.gateways.insert(
                            sym.to_string(),
                            GatewaySpec {
                                symbol: sym.to_string(),
                                allowed_callers: BTreeSet::new(),
                            },
                        );
                    } else if let Some(gw_obj) = item.as_object() {
                        let mut symbol: Option<String> = None;
                        let mut allowed_callers = BTreeSet::new();
                        for (gk, gv) in gw_obj {
                            match gk.as_str() {
                                "symbol" => {
                                    let s = gv.as_str().ok_or_else(|| {
                                        format!("gateways[{idx}].symbol must be a string")
                                    })?;
                                    symbol = Some(s.to_string());
                                }
                                "allowed_callers" => {
                                    let callers = parse_string_array(
                                        gv,
                                        &format!("gateways[{idx}].allowed_callers"),
                                    )?;
                                    for c in callers {
                                        allowed_callers
                                            .insert(FfiPolicy::normalize_partition_name(&c));
                                    }
                                }
                                other => {
                                    return Err(format!(
                                        "unknown key '{other}' in gateways[{idx}]"
                                    ));
                                }
                            }
                        }
                        let sym = symbol.ok_or_else(|| {
                            format!("gateways[{idx}] is missing required field 'symbol'")
                        })?;
                        if sym.trim().is_empty() {
                            return Err(format!("gateways[{idx}].symbol cannot be empty"));
                        }
                        policy.gateways.insert(
                            sym.clone(),
                            GatewaySpec {
                                symbol: sym,
                                allowed_callers,
                            },
                        );
                    } else {
                        return Err(format!(
                            "gateways[{idx}] must be a string or object, got {}",
                            item.type_name()
                        ));
                    }
                }
            }
            "indirect_calls" => {
                let map = value.as_object().ok_or_else(|| {
                    format!(
                        "'indirect_calls' must be an object, got {}",
                        value.type_name()
                    )
                })?;
                for (caller, targets_val) in map {
                    if caller.trim().is_empty() {
                        return Err("empty caller key in 'indirect_calls'".to_string());
                    }
                    let targets =
                        parse_string_array(targets_val, &format!("indirect_calls.{caller}"))?;
                    let entry = policy.indirect_calls.entry(caller.clone()).or_default();
                    for t in targets {
                        entry.insert(t);
                    }
                }
            }
            other => {
                return Err(format!(
                    "unknown top-level key '{other}' in FFI policy JSON"
                ));
            }
        }
    }

    Ok(policy)
}

fn parse_string_array(val: &JsonValue, context: &str) -> Result<Vec<String>, String> {
    let arr = val.as_array().ok_or_else(|| {
        format!(
            "'{context}' must be an array of strings, got {}",
            val.type_name()
        )
    })?;
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let s = item.as_str().ok_or_else(|| {
            format!(
                "'{context}[{idx}]' must be a string, got {}",
                item.type_name()
            )
        })?;
        if s.trim().is_empty() {
            return Err(format!("'{context}[{idx}]' cannot be empty"));
        }
        out.push(s.to_string());
    }
    Ok(out)
}
