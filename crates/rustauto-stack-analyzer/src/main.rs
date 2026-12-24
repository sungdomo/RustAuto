use rustauto_stack_analyzer::{analyze_elf, render_dot, render_json};
use std::env;
use std::fs;
use std::process;

fn usage() -> ! {
    eprintln!(
        "Usage: rustauto-stack-analyzer <elf32> [--entry <sym>]... \
         [--max-stack <bytes>] [--max-csa <frames>] [--indirect-calls <file>] \
         [--strict] [--json] [--dot <path>]"
    );
    process::exit(2);
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }

    let mut elf_path: Option<String> = None;
    let mut entries: Vec<String> = Vec::new();
    let mut max_stack: Option<u64> = None;
    let mut max_csa: Option<u64> = None;
    let mut indirect_path: Option<String> = None;
    let mut dot_path: Option<String> = None;
    let mut strict = false;
    let mut as_json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--entry" => {
                i += 1;
                entries.push(args.get(i).cloned().unwrap_or_else(|| usage()));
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
    let indirect_spec = indirect_path.as_ref().map(|p| {
        fs::read_to_string(p).unwrap_or_else(|e| {
            eprintln!("error reading indirect-calls file {p}: {e}");
            process::exit(1);
        })
    });

    let report =
        analyze_elf(&bytes, &entries, indirect_spec.as_deref()).unwrap_or_else(|e| {
            eprintln!("analysis error: {e}");
            process::exit(1);
        });

    if let Some(dp) = dot_path {
        fs::write(&dp, render_dot(&report)).unwrap_or_else(|e| {
            eprintln!("error writing DOT {dp}: {e}");
            process::exit(1);
        });
    }

    if as_json {
        print!("{}", render_json(&report));
    } else {
        println!(
            "rustauto-stack-analyzer: arch={} functions={} recursive_sccs={} unresolved_indirect={}",
            report.arch,
            report.functions.len(),
            report.recursive_sccs.len(),
            report.unresolved_indirect_callers.len()
        );
        for e in &report.entries {
            println!(
                "  entry={} worst_stack={} B worst_csa={} cycle={} unresolved_indirect={} chain={}",
                e.entry,
                e.worst_stack_bytes,
                e.worst_csa_frames,
                e.has_cycle,
                e.unresolved_indirect,
                e.critical_chain.join(" -> ")
            );
        }
    }

    let mut failed = false;
    if strict && (!report.recursive_sccs.is_empty() || !report.unresolved_indirect_callers.is_empty())
    {
        eprintln!("strict check failed: recursion or unresolved indirect calls detected");
        failed = true;
    }
    if let Some(limit) = max_stack {
        for e in &report.entries {
            if e.worst_stack_bytes > limit {
                eprintln!(
                    "stack budget exceeded for {}: {} B > {} B",
                    e.entry, e.worst_stack_bytes, limit
                );
                failed = true;
            }
        }
    }
    if let Some(limit) = max_csa {
        for e in &report.entries {
            if e.worst_csa_frames > limit {
                eprintln!(
                    "CSA budget exceeded for {}: {} > {}",
                    e.entry, e.worst_csa_frames, limit
                );
                failed = true;
            }
        }
    }
    if failed {
        process::exit(1);
    }
}
