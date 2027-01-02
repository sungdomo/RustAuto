//! Zero-dependency static Freedom from Interference (FFI) checker for
//! TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) ELF32 objects (`ET_REL`) and
//! executables (`ET_EXEC`).

pub mod decode;
pub mod policy;
pub mod report;

use crate::decode::{
    RelocTarget, SmallDataBases, decode_rh850_memory_accesses, decode_tricore_memory_accesses,
    parse_elf32_relas,
};
use crate::policy::{AccessDecision, AccessKind, FfiPolicy, PartitionId};
use rustauto_elf::decode::{
    CallEdge, CallEdgeKind, IndirectCallSite, decode_rh850_calls_and_dynamic_with_rodata,
    decode_tricore_calls_and_dynamic_with_rodata,
};
use rustauto_elf::{
    EM_TRICORE, EM_V800, ET_EXEC, ET_REL, Elf32Shdr, Elf32Sym, PartitionRange,
    PartitionSectionKind, SHF_ALLOC, SHF_EXECINSTR, SHF_WRITE, SHN_LORESERVE, SHN_UNDEF,
    SHT_PROGBITS, STT_FUNC, classify_address_partition, classify_autosar_section,
    classify_symbol_partition, extract_autosar_partition_ranges, parse_elf32, parse_elf32_sections,
    parse_elf32_symbols,
};
use std::collections::{BTreeMap, BTreeSet};

pub use crate::policy::{
    AccessMatrixOverride, CustomPartitionSpec, GatewaySpec, parse_policy_json,
};
pub use crate::report::{
    render_csv, render_csv_with_options, render_json, render_json_with_options, render_sarif,
    render_sarif_with_options, render_text, render_text_with_options,
};

/// Specific transfer or memory-access mechanism that triggered a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TransferKind {
    DirectCall,
    FastCall,
    TailJump,
    BoundIndirectCall,
    MemoryRead,
    MemoryWrite,
}

impl TransferKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DirectCall => "direct_call",
            Self::FastCall => "fast_call",
            Self::TailJump => "tail_jump",
            Self::BoundIndirectCall => "bound_indirect_call",
            Self::MemoryRead => "memory_read",
            Self::MemoryWrite => "memory_write",
        }
    }

    #[must_use]
    pub const fn access_kind(self) -> AccessKind {
        match self {
            Self::DirectCall | Self::FastCall | Self::TailJump | Self::BoundIndirectCall => {
                AccessKind::Execute
            }
            Self::MemoryRead => AccessKind::Read,
            Self::MemoryWrite => AccessKind::Write,
        }
    }
}

/// A policy violation detected between a source function and a target symbol/address.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FfiViolation {
    pub source_symbol: String,
    pub source_partition: String,
    pub target_symbol: String,
    pub target_partition: String,
    pub target_addr: Option<u32>,
    pub offset: Option<u32>,
    pub access_kind: AccessKind,
    pub transfer_kind: TransferKind,
    pub reason: String,
}

/// An indirect call/jump site without configured target bounds.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnresolvedIndirect {
    pub source_symbol: String,
    pub source_partition: Option<String>,
    pub offset: u32,
    pub kind: CallEdgeKind,
}

/// A dynamic register-indirect store whose destination could not be resolved statically.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnresolvedStore {
    pub source_symbol: String,
    pub source_partition: Option<String>,
    pub offset: u32,
    pub base_reg: String,
}

/// Classified summary of an analyzed function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedFunction {
    pub name: String,
    pub addr: u32,
    pub size: u32,
    pub section: String,
    pub partition: Option<String>,
}

/// Complete deterministic FFI verification report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FfiReport {
    pub arch: String,
    pub e_machine: u16,
    pub elf_type: String,
    pub strict: bool,
    pub functions: BTreeMap<String, ClassifiedFunction>,
    pub checked_calls: usize,
    pub checked_reads: usize,
    pub checked_writes: usize,
    pub gateway_calls_allowed: usize,
    pub violations: Vec<FfiViolation>,
    pub unresolved_indirects: Vec<UnresolvedIndirect>,
    pub unresolved_stores: Vec<UnresolvedStore>,
    pub unclassified_symbols: BTreeSet<String>,
}

impl FfiReport {
    /// Returns `true` when zero policy violations were detected.
    #[must_use]
    pub fn policy_passed(&self) -> bool {
        self.violations.is_empty()
    }

    /// Returns `true` when zero strict-mode completeness gaps exist.
    #[must_use]
    pub fn strict_passed(&self) -> bool {
        self.unresolved_indirects.is_empty()
            && self.unresolved_stores.is_empty()
            && self.unclassified_symbols.is_empty()
    }

    /// Overall pass/fail status respecting `self.strict`.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.policy_passed() && (!self.strict || self.strict_passed())
    }
}

struct ClassifiedEntity {
    partition: PartitionId,
    section_kind: Option<PartitionSectionKind>,
}

fn classify_section_with_policy(
    section_name: &str,
    sh_flags: u32,
    policy: &FfiPolicy,
) -> Option<ClassifiedEntity> {
    if let Some(part) = policy.classify_custom_section(section_name) {
        let kind = infer_section_kind(section_name, sh_flags);
        return Some(ClassifiedEntity {
            partition: part,
            section_kind: Some(kind),
        });
    }
    if let Some(cls) = classify_autosar_section(section_name) {
        return Some(ClassifiedEntity {
            partition: PartitionId::from_level(cls.level),
            section_kind: Some(cls.kind),
        });
    }
    None
}

fn infer_section_kind(section_name: &str, sh_flags: u32) -> PartitionSectionKind {
    if let Some(cls) = classify_autosar_section(section_name) {
        return cls.kind;
    }
    if (sh_flags & SHF_EXECINSTR) != 0 {
        PartitionSectionKind::Code
    } else if (sh_flags & SHF_WRITE) != 0 {
        if section_name.contains("noinit") {
            PartitionSectionKind::NoInit
        } else if section_name.contains("bss") {
            PartitionSectionKind::Bss
        } else {
            PartitionSectionKind::Data
        }
    } else {
        PartitionSectionKind::Const
    }
}

fn classify_symbol_with_policy(
    sym: &Elf32Sym,
    sections: &[Elf32Shdr],
    ranges: &[PartitionRange],
    policy: &FfiPolicy,
) -> Option<ClassifiedEntity> {
    let owning_sec = if sym.st_shndx != SHN_UNDEF && sym.st_shndx < SHN_LORESERVE {
        sections.get(sym.st_shndx as usize)
    } else {
        None
    };

    if let Some(part) = policy.classify_custom_symbol(&sym.name) {
        let kind = owning_sec.map(|sh| infer_section_kind(&sh.name, sh.sh_flags));
        return Some(ClassifiedEntity {
            partition: part,
            section_kind: kind,
        });
    }
    if let Some(sh) = owning_sec
        && let Some(entity) = classify_section_with_policy(&sh.name, sh.sh_flags, policy)
    {
        return Some(entity);
    }
    if let Some(cls) = classify_symbol_partition(sym, sections, ranges) {
        return Some(ClassifiedEntity {
            partition: PartitionId::from_level(cls.level),
            section_kind: Some(cls.kind),
        });
    }
    None
}

fn classify_address_with_policy(
    addr: u32,
    sections: &[Elf32Shdr],
    ranges: &[PartitionRange],
    policy: &FfiPolicy,
) -> Option<ClassifiedEntity> {
    // Check custom policy sections by VMA range first.
    for sh in sections {
        if sh.sh_size == 0 || (sh.sh_flags & SHF_ALLOC) == 0 {
            continue;
        }
        if let Some(end) = sh.sh_addr.checked_add(sh.sh_size)
            && addr >= sh.sh_addr
            && addr < end
            && let Some(part) = policy.classify_custom_section(&sh.name)
        {
            return Some(ClassifiedEntity {
                partition: part,
                section_kind: Some(infer_section_kind(&sh.name, sh.sh_flags)),
            });
        }
    }
    if let Some(cls) = classify_address_partition(addr, ranges) {
        return Some(ClassifiedEntity {
            partition: PartitionId::from_level(cls.level),
            section_kind: Some(cls.kind),
        });
    }
    None
}

fn resolve_indirect_bounds(caller: &str, offset: u32, policy: &FfiPolicy) -> BTreeSet<String> {
    let hex_key = format!("{caller}@0x{offset:x}");
    if let Some(targets) = policy.indirect_calls.get(&hex_key) {
        return targets.clone();
    }
    let hex_upper_key = format!("{caller}@0x{offset:X}");
    if let Some(targets) = policy.indirect_calls.get(&hex_upper_key) {
        return targets.clone();
    }
    let dec_key = format!("{caller}@{offset}");
    if let Some(targets) = policy.indirect_calls.get(&dec_key) {
        return targets.clone();
    }
    if let Some(targets) = policy.indirect_calls.get(caller) {
        return targets.clone();
    }
    BTreeSet::new()
}

fn find_symbol_at_addr(addr: u32, sym_ranges: &[(u32, u32, String)]) -> Option<&str> {
    for (start, end, name) in sym_ranges {
        if addr >= *start && addr < *end {
            return Some(name.as_str());
        }
    }
    None
}

/// Analyze a TriCore (`EM_TRICORE`) or RH850 (`EM_V800`) ELF32 binary (`ET_EXEC`
/// or `ET_REL`) against `policy` and return a deterministic [`FfiReport`].
pub fn analyze_elf_ffi(bytes: &[u8], policy: &FfiPolicy) -> Result<FfiReport, String> {
    let (hdr, _phdrs) = parse_elf32(bytes)?;
    let arch = match hdr.e_machine {
        EM_TRICORE => "tricore",
        EM_V800 => "rh850",
        other => {
            return Err(format!(
                "unsupported ELF32 e_machine {other} (expected EM_TRICORE={EM_TRICORE} or EM_V800={EM_V800})"
            ));
        }
    };
    let elf_type = match hdr.e_type {
        ET_EXEC => "ET_EXEC",
        ET_REL => "ET_REL",
        other => {
            return Err(format!(
                "unsupported ELF32 e_type {other} (expected ET_EXEC={ET_EXEC} or ET_REL={ET_REL})"
            ));
        }
    };

    let sections = parse_elf32_sections(bytes, &hdr)?;
    let symbols = parse_elf32_symbols(bytes, &sections)?;
    let ranges = extract_autosar_partition_ranges(&sections, &symbols);
    let bases = SmallDataBases::from_symbols(&symbols);
    let relas_by_sec = if hdr.e_type == ET_REL {
        parse_elf32_relas(bytes, &sections, &symbols)?
    } else {
        BTreeMap::new()
    };

    // Collect read-only data sections for intra-function switch jump-table suppression.
    let mut rodata_slices: Vec<(u32, &[u8])> = Vec::new();
    for sh in &sections {
        if sh.sh_type == SHT_PROGBITS
            && sh.sh_size > 0
            && (sh.sh_flags & SHF_ALLOC) != 0
            && (sh.sh_flags & SHF_WRITE) == 0
            && (sh.sh_flags & SHF_EXECINSTR) == 0
            && let Some(end) = (sh.sh_offset as usize).checked_add(sh.sh_size as usize)
            && let Some(slice) = bytes.get(sh.sh_offset as usize..end)
        {
            rodata_slices.push((sh.sh_addr, slice));
        }
    }

    // Index defined symbols by name and by VMA span for target resolution.
    let mut sym_by_name: BTreeMap<String, Elf32Sym> = BTreeMap::new();
    let mut addr_to_func: BTreeMap<u32, String> = BTreeMap::new();
    let mut data_sym_ranges: Vec<(u32, u32, String)> = Vec::new();
    let mut exec_funcs: Vec<(String, Elf32Sym, usize)> = Vec::new();

    for sym in &symbols {
        if sym.name.is_empty() || sym.st_shndx == SHN_UNDEF {
            continue;
        }
        sym_by_name
            .entry(sym.name.clone())
            .or_insert_with(|| sym.clone());

        if sym.st_shndx < SHN_LORESERVE {
            let sec_idx = sym.st_shndx as usize;
            if let Some(sh) = sections.get(sec_idx) {
                if sym.st_type() == STT_FUNC && (sh.sh_flags & SHF_EXECINSTR) != 0 {
                    if hdr.e_type == ET_EXEC {
                        addr_to_func
                            .entry(sym.st_value)
                            .or_insert_with(|| sym.name.clone());
                    }
                    exec_funcs.push((sym.name.clone(), sym.clone(), sec_idx));
                } else if hdr.e_type == ET_EXEC && sh.sh_size > 0 && (sh.sh_flags & SHF_ALLOC) != 0
                {
                    let len = if sym.st_size > 0 { sym.st_size } else { 1 };
                    if let Some(end) = sym.st_value.checked_add(len) {
                        data_sym_ranges.push((sym.st_value, end, sym.name.clone()));
                    }
                }
            }
        }
    }

    // Sort data symbol ranges deterministically (prefer larger/exact matches).
    data_sym_ranges.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
    exec_funcs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.st_value.cmp(&b.1.st_value)));

    let mut report = FfiReport {
        arch: arch.to_string(),
        e_machine: hdr.e_machine,
        elf_type: elf_type.to_string(),
        strict: policy.strict,
        functions: BTreeMap::new(),
        checked_calls: 0,
        checked_reads: 0,
        checked_writes: 0,
        gateway_calls_allowed: 0,
        violations: Vec::new(),
        unresolved_indirects: Vec::new(),
        unresolved_stores: Vec::new(),
        unclassified_symbols: BTreeSet::new(),
    };

    let eval_ctx = EvalContext {
        sym_by_name: &sym_by_name,
        sections: &sections,
        ranges: &ranges,
        policy,
    };

    for (func_name, sym, sec_idx) in &exec_funcs {
        let sh = &sections[*sec_idx];
        let src_entity = classify_symbol_with_policy(sym, &sections, &ranges, policy);
        let src_part_name = src_entity.as_ref().map(|e| e.partition.name.clone());

        report.functions.insert(
            func_name.clone(),
            ClassifiedFunction {
                name: func_name.clone(),
                addr: sym.st_value,
                size: sym.st_size,
                section: sh.name.clone(),
                partition: src_part_name.clone(),
            },
        );

        if src_entity.is_none() {
            report.unclassified_symbols.insert(func_name.clone());
        }

        if sh.sh_type != SHT_PROGBITS || sym.st_size == 0 {
            continue;
        }
        let sec_rel_off = if hdr.e_type == ET_REL {
            sym.st_value as usize
        } else {
            let Some(rel) = sym.st_value.checked_sub(sh.sh_addr) else {
                continue;
            };
            rel as usize
        };
        let file_start = (sh.sh_offset as usize).checked_add(sec_rel_off);
        let file_end = file_start.and_then(|s| s.checked_add(sym.st_size as usize));
        let Some(code) = file_start.zip(file_end).and_then(|(s, e)| bytes.get(s..e)) else {
            continue;
        };

        let base_addr = sym.st_value;
        let func_end = sym.st_value.wrapping_add(sym.st_size);

        // Slice ET_REL relocations belonging to this function's byte span.
        let func_relocs: Option<BTreeMap<u32, RelocTarget>> = relas_by_sec.get(sec_idx).map(|m| {
            let start = sec_rel_off as u32;
            let end = start.saturating_add(sym.st_size);
            m.range(start..end)
                .map(|(&r_off, target)| (r_off - start, target.clone()))
                .collect()
        });

        // 1. Decode direct calls, fast calls, tail jumps, and indirect call sites using shared decoder.
        let mut direct_calls: BTreeSet<CallEdge> = BTreeSet::new();
        let mut indirect_sites: Vec<IndirectCallSite> = Vec::new();

        if hdr.e_machine == EM_TRICORE {
            let _ = decode_tricore_calls_and_dynamic_with_rodata(
                code,
                base_addr,
                func_end,
                &addr_to_func,
                &rodata_slices,
                &mut direct_calls,
                &mut indirect_sites,
            );
        } else {
            let _ = decode_rh850_calls_and_dynamic_with_rodata(
                code,
                base_addr,
                func_end,
                &addr_to_func,
                &rodata_slices,
                &mut direct_calls,
                &mut indirect_sites,
            );
        }

        // 2. Decode memory loads/stores and ET_REL relocated calls.
        let mem_res = if hdr.e_machine == EM_TRICORE {
            decode_tricore_memory_accesses(code, &bases, func_relocs.as_ref())
        } else {
            decode_rh850_memory_accesses(code, &bases, func_relocs.as_ref())
        };

        for rel_edge in mem_res.reloc_calls {
            direct_calls.insert(rel_edge);
        }

        // 3. Evaluate direct calls, fast calls, and tail jumps.
        for edge in &direct_calls {
            let transfer_kind = match edge.kind {
                CallEdgeKind::Call => TransferKind::DirectCall,
                CallEdgeKind::FastCall => TransferKind::FastCall,
                CallEdgeKind::TailJump => TransferKind::TailJump,
            };
            evaluate_call_target(
                func_name,
                src_entity.as_ref(),
                &edge.target,
                None,
                transfer_kind,
                &eval_ctx,
                &mut report,
            );
        }

        // 4. Evaluate indirect call sites against configured bounds.
        for site in &indirect_sites {
            let bounds = resolve_indirect_bounds(func_name, site.offset, policy);
            if bounds.is_empty() {
                report.unresolved_indirects.push(UnresolvedIndirect {
                    source_symbol: func_name.clone(),
                    source_partition: src_part_name.clone(),
                    offset: site.offset,
                    kind: site.kind,
                });
            } else {
                for callee in &bounds {
                    evaluate_call_target(
                        func_name,
                        src_entity.as_ref(),
                        callee,
                        Some(site.offset),
                        TransferKind::BoundIndirectCall,
                        &eval_ctx,
                        &mut report,
                    );
                }
            }
        }

        // 5. Evaluate statically resolved memory reads and writes.
        for access in &mem_res.memory_accesses {
            let target_sym_name = access.target_symbol.clone().or_else(|| {
                access
                    .target_addr
                    .and_then(|a| find_symbol_at_addr(a, &data_sym_ranges).map(String::from))
            });

            let target_entity = if let Some(sym_name) = &target_sym_name
                && let Some(tsym) = sym_by_name.get(sym_name)
            {
                classify_symbol_with_policy(tsym, &sections, &ranges, policy)
            } else if let Some(sec_name) = &access.target_section {
                let flags = sections
                    .iter()
                    .find(|s| &s.name == sec_name)
                    .map_or(0, |s| s.sh_flags);
                classify_section_with_policy(sec_name, flags, policy)
            } else if let Some(addr) = access.target_addr {
                classify_address_with_policy(addr, &sections, &ranges, policy)
            } else {
                None
            };

            let target_label = target_sym_name
                .clone()
                .or_else(|| access.target_section.clone())
                .or_else(|| access.target_addr.map(|a| format!("0x{a:08x}")))
                .unwrap_or_else(|| "<unknown>".to_string());

            match access.kind {
                AccessKind::Read => report.checked_reads += 1,
                AccessKind::Write => report.checked_writes += 1,
                AccessKind::Execute => {}
            }

            if target_entity.is_none() {
                report.unclassified_symbols.insert(target_label.clone());
            }

            if let (Some(src), Some(dst)) = (src_entity.as_ref(), target_entity.as_ref()) {
                let decision = policy.evaluate_access(
                    &src.partition,
                    &dst.partition,
                    access.kind,
                    dst.section_kind,
                    target_sym_name.as_deref(),
                );
                if let AccessDecision::Denied { reason } = decision {
                    report.violations.push(FfiViolation {
                        source_symbol: func_name.clone(),
                        source_partition: src.partition.name.clone(),
                        target_symbol: target_label,
                        target_partition: dst.partition.name.clone(),
                        target_addr: access.target_addr,
                        offset: Some(access.offset),
                        access_kind: access.kind,
                        transfer_kind: match access.kind {
                            AccessKind::Read => TransferKind::MemoryRead,
                            AccessKind::Write => TransferKind::MemoryWrite,
                            AccessKind::Execute => TransferKind::DirectCall,
                        },
                        reason,
                    });
                }
            }
        }

        // 6. Record unresolved dynamic stores for strict-mode checking.
        for site in mem_res.unresolved_stores {
            report.unresolved_stores.push(UnresolvedStore {
                source_symbol: func_name.clone(),
                source_partition: src_part_name.clone(),
                offset: site.offset,
                base_reg: site.base_reg,
            });
        }
    }

    // Canonical deterministic ordering for all output vectors.
    report.violations.sort();
    report.violations.dedup();
    report.unresolved_indirects.sort();
    report.unresolved_indirects.dedup();
    report.unresolved_stores.sort();
    report.unresolved_stores.dedup();

    Ok(report)
}

struct EvalContext<'a> {
    sym_by_name: &'a BTreeMap<String, Elf32Sym>,
    sections: &'a [Elf32Shdr],
    ranges: &'a [PartitionRange],
    policy: &'a FfiPolicy,
}

fn evaluate_call_target(
    source_symbol: &str,
    src_entity: Option<&ClassifiedEntity>,
    callee_name: &str,
    offset: Option<u32>,
    transfer_kind: TransferKind,
    ctx: &EvalContext<'_>,
    report: &mut FfiReport,
) {
    report.checked_calls += 1;

    let target_sym = ctx.sym_by_name.get(callee_name);
    let dst_entity = target_sym
        .and_then(|s| classify_symbol_with_policy(s, ctx.sections, ctx.ranges, ctx.policy))
        .or_else(|| {
            ctx.policy
                .classify_custom_symbol(callee_name)
                .map(|partition| ClassifiedEntity {
                    partition,
                    section_kind: Some(PartitionSectionKind::Code),
                })
        });

    if dst_entity.is_none() {
        report.unclassified_symbols.insert(callee_name.to_string());
    }

    if let (Some(src), Some(dst)) = (src_entity, dst_entity.as_ref()) {
        let decision = ctx.policy.evaluate_access(
            &src.partition,
            &dst.partition,
            AccessKind::Execute,
            dst.section_kind,
            Some(callee_name),
        );
        match decision {
            AccessDecision::Allowed { .. } => {
                if src.partition.name != dst.partition.name
                    && ctx
                        .policy
                        .is_allowed_gateway(&src.partition.name, callee_name)
                {
                    report.gateway_calls_allowed += 1;
                }
            }
            AccessDecision::Denied { reason } => {
                report.violations.push(FfiViolation {
                    source_symbol: source_symbol.to_string(),
                    source_partition: src.partition.name.clone(),
                    target_symbol: callee_name.to_string(),
                    target_partition: dst.partition.name.clone(),
                    target_addr: target_sym.map(|s| s.st_value),
                    offset,
                    access_kind: AccessKind::Execute,
                    transfer_kind,
                    reason,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests;
