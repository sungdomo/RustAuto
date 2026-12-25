use rustauto_stack_analyzer::{
    AnalyzerConfig, IsrSpec, analyze_elf_with_config, parse_config_json, render_csv, render_dot,
    render_json, render_sarif,
};
use std::env;
use std::fs;
use std::process;

fn usage() -> ! {
    eprintln!(
        "Usage: rustauto-stack-analyzer <elf32> [--config <file.json>] [--entry <sym>]... \
         [--isr <sym>:<prio>]... [--max-stack <bytes>] [--max-csa <frames>] \
         [--indirect-calls <file>] [--strict] [--json] [--dot <path>] \
         [--csv <path>] [--sarif <path>]"
    );
    process::exit(2);
}

fn parse_indirect_lines(spec: &str, cfg: &mut AnalyzerConfig) {
    for line in spec.lines() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((caller, callees)) = trimmed.split_once(':') {
            let entry = cfg.indirect_calls.entry(caller.trim().to_string()).or_default();
            for c in callees.split(',') {
                let cn = c.trim();
                if !cn.is_empty() {
                    entry.insert(cn.to_string());
                }
            }
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }

    let mut elf_path: Option<String> = None;
    let mut config_path: Option<String> = None;
    let mut entries: Vec<String> = Vec::new();
    let mut isrs: Vec<IsrSpec> = Vec::new();
    let mut max_stack: Option<u64> = None;
    let mut max_csa: Option<u64> = None;
    let mut indirect_path: Option<String> = None;
    let mut dot_path: Option<String> = None;
    let mut csv_path: Option<String> = None;
    let mut sarif_path: Option<String> = None;
    let mut strict = false;
    let mut as_json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--config" => {
                i += 1;
                config_path = Some(args.get(i).cloned().unwrap_or_else(|| usage()));
            }
            "--entry" => {
                i += 1;
                entries.push(args.get(i).cloned().unwrap_or_else(|| usage()));
            }
            "--isr" => {
                i += 1;
                let spec = args.get(i).unwrap_or_else(|| usage());
                let (sym, prio_s) = spec.split_once(':').unwrap_or_else(|| usage());
                let priority: u32 = prio_s.parse().unwrap_or_else(|_| usage());
                isrs.push(IsrSpec {
                    symbol: sym.to_string(),
                    priority,
                });
            }
            "--max-stack" => {
                i += 1;
                let v = args.get(i).unwrap_or_else(|| usage());
                max_stack = Some(v.parse().unwrap_or_else(|_| usage()));
            }
            "--max-csa" => {
                i += 1;
                let v = args.get(i).unwrap_or_else(|| usage());
                max_csa = Some(v.parse().unwrap_or_else(|_| usage()));
            }
            "--indirect-calls" => {
                i += 1;
                indirect_path = Some(args.get(i).cloned().unwrap_or_else(|| usage()));
            }
            "--dot" => {
                i += 1;
                dot_path = Some(args.get(i).cloned().unwrap_or_else(|| usage()));
            }
            "--csv" => {
                i += 1;
                csv_path = Some(args.get(i).cloned().unwrap_or_else(|| usage()));
            }
            "--sarif" => {
                i += 1;
                sarif_path = Some(args.get(i).cloned().unwrap_or_else(|| usage()));
            }
            "--strict" => strict = true,
            "--json" => as_json = true,
            "--help" | "-h" => usage(),
            other if !other.starts_with('-') && elf_path.is_none() => {
                elf_path = Some(other.to_string());
            }
            _ => usage(),
        }
        i += 1;
    }

    let elf_path = elf_path.unwrap_or_else(|| usage());
    let bytes = fs::read(&elf_path).unwrap_or_else(|e| {
        eprintln!("error reading {elf_path}: {e}");
        process::exit(1);
    });

    let mut cfg = if let Some(cp) = config_path {
        let raw = fs::read_to_string(&cp).unwrap_or_else(|e| {
            eprintln!("error reading config {cp}: {e}");
            process::exit(1);
        });
        parse_config_json(&raw).unwrap_or_else(|e| {
            eprintln!("config parse error in {cp}: {e}");
            process::exit(1);
        })
    } else {
        AnalyzerConfig::default()
    };

    cfg.entries.extend(entries);
    cfg.isrs.extend(isrs);
    if let Some(p) = indirect_path {
        let raw = fs::read_to_string(&p).unwrap_or_else(|e| {
            eprintln!("error reading indirect-calls file {p}: {e}");
            process::exit(1);
        });
        parse_indirect_lines(&raw, &mut cfg);
    }
    if max_stack.is_some() {
        cfg.max_stack = max_stack;
    }
    if max_csa.is_some() {
        cfg.max_csa = max_csa;
    }
    cfg.strict |= strict;

    let report = analyze_elf_with_config(&bytes, &cfg).unwrap_or_else(|e| {
        eprintln!("analysis error: {e}");
        process::exit(1);
    });

    if let Some(dp) = dot_path {
        fs::write(&dp, render_dot(&report)).unwrap_or_else(|e| {
            eprintln!("error writing DOT {dp}: {e}");
            process::exit(1);
        });
    }
    if let Some(cp) = csv_path {
        fs::write(&cp, render_csv(&report)).unwrap_or_else(|e| {
            eprintln!("error writing CSV {cp}: {e}");
            process::exit(1);
        });
    }
    if let Some(sp) = sarif_path {
        fs::write(&sp, render_sarif(&report, Some(&elf_path))).unwrap_or_else(|e| {
            eprintln!("error writing SARIF {sp}: {e}");
            process::exit(1);
        });
    }

    if as_json {
        print!("{}", render_json(&report));
    } else {
        println!(
            "rustauto-stack-analyzer: arch={} functions={} recursive_sccs={} \
             unresolved_indirect={} unknown_frames={} dynamic_stack={} \
             system_worst_stack={} B system_worst_csa={}",
            report.arch,
            report.functions.len(),
            report.recursive_sccs.len(),
            report.unresolved_indirect_callers.len(),
            report.unknown_frame_functions.len(),
            report.dynamic_stack_functions.len(),
            report.system_worst_stack_bytes,
            report.system_worst_csa_frames
        );
        for e in &report.entries {
            println!(
                "  entry={} worst_stack={} B worst_csa={} (upper={} lower={}) cycle={} \
                 unresolved_indirect={} unknown={} dynamic={} chain={}",
                e.entry,
                e.worst_stack_bytes,
                e.worst_csa_frames,
                e.worst_upper_csa_frames,
                e.worst_lower_csa_frames,
                e.has_cycle,
                e.unresolved_indirect,
                e.has_unknown_frame,
                e.has_dynamic_stack,
                e.critical_chain.join(" -> ")
            );
        }
        for isr in &report.isrs {
            println!(
                "  isr={} prio={} worst_stack={} B worst_csa={} (upper={} lower={}) chain={}",
                isr.symbol,
                isr.priority,
                isr.worst_stack_bytes,
                isr.worst_csa_frames,
                isr.worst_upper_csa_frames,
                isr.worst_lower_csa_frames,
                isr.critical_chain.join(" -> ")
            );
        }
    }

    let mut failed = false;
    if cfg.strict {
        if !report.recursive_sccs.is_empty() || !report.unresolved_indirect_callers.is_empty() {
            eprintln!("strict check failed: recursion or unresolved indirect calls detected");
            failed = true;
        }
        if !report.unknown_frame_functions.is_empty() {
            eprintln!(
                "strict check failed: unknown stack frame size in reachable functions (add stack_overrides): {}",
                report.unknown_frame_functions.join(", ")
            );
            failed = true;
        }
        if !report.dynamic_stack_functions.is_empty() {
            eprintln!(
                "strict check failed: dynamic stack allocation in reachable functions (add stack_overrides): {}",
                report.dynamic_stack_functions.join(", ")
            );
            failed = true;
        }
    }
    if let Some(limit) = report.effective_max_stack_bytes {
        for e in &report.entries {
            if e.worst_stack_bytes > limit {
                eprintln!(
                    "stack budget exceeded for {}: {} B > {} B",
                    e.entry, e.worst_stack_bytes, limit
                );
                failed = true;
            }
        }
        if !report.isrs.is_empty() && report.system_worst_stack_bytes > limit {
            eprintln!(
                "system stack budget exceeded (entries + ISR preemption): {} B > {} B",
                report.system_worst_stack_bytes, limit
            );
            failed = true;
        }
    }
    if let Some(limit) = report.effective_max_csa_frames {
        for e in &report.entries {
            if e.worst_csa_frames > limit {
                eprintln!(
                    "CSA budget exceeded for {}: {} > {}",
                    e.entry, e.worst_csa_frames, limit
                );
                failed = true;
            }
        }
        if !report.isrs.is_empty() && report.system_worst_csa_frames > limit {
            eprintln!(
                "system CSA budget exceeded (entries + ISR preemption): {} > {}",
                report.system_worst_csa_frames, limit
            );
            failed = true;
        }
    }
    if failed {
        process::exit(1);
    }
}
