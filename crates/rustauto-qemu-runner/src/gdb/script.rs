use super::{
    GdbProbe, GdbRttScriptConfig, HIL_MAILBOX_SIZE, MAX_RTT_UP_BUFFERS, trap_registers_for_arch,
    validate_gdb_target, validate_halt_symbol,
};
use crate::{MAX_RTT_BUFFER_SIZE, RttControlBlock32, RttStreamState, SEGGER_RTT_CB_SIZE_32};
use rustauto_targets::Architecture;
use std::fs;
use std::path::Path;

pub(super) fn validate_gdb_path(path: &Path) -> Result<&str, String> {
    let raw = path
        .to_str()
        .ok_or_else(|| format!("GDB path '{}' is not valid UTF-8", path.display()))?;
    if raw.chars().any(char::is_control) {
        return Err(
            "GDB path must not contain newlines, carriage returns, or control characters"
                .to_string(),
        );
    }
    Ok(raw)
}

pub(super) fn format_gdb_path(path: &Path) -> Result<String, String> {
    let raw = validate_gdb_path(path)?;
    let needs_quote = raw.is_empty()
        || raw
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
    if !needs_quote {
        return Ok(raw.to_string());
    }
    let mut quoted = String::with_capacity(raw.len() + 2);
    quoted.push('"');
    for ch in raw.chars() {
        if matches!(ch, '"' | '\\') {
            quoted.push('\\');
        }
        quoted.push(ch);
    }
    quoted.push('"');
    Ok(quoted)
}

pub(super) fn format_mi_console_cmd(console_cmd: &str) -> Result<String, String> {
    if console_cmd.chars().any(char::is_control) {
        return Err(
            "GDB-MI console command must not contain newlines, carriage returns, or control characters"
                .to_string(),
        );
    }
    let mut escaped = String::with_capacity(console_cmd.len());
    for ch in console_cmd.chars() {
        if matches!(ch, '"' | '\\') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    Ok(format!("-interpreter-exec console \"{escaped}\""))
}

fn build_gdb_script_preamble(
    target: &str,
    e_entry: Option<u32>,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    seg_files: &[(u32, &Path)],
    mailbox_zero: Option<(u32, &Path)>,
) -> Result<Vec<String>, String> {
    validate_gdb_target(target)?;
    validate_halt_symbol(halt_symbol)?;

    let mut lines = vec![
        "set pagination off".to_string(),
        "set confirm off".to_string(),
        format!("target remote {target}"),
    ];
    if let Some(entry) = e_entry {
        if let Some((mb_addr, zero_bin)) = mailbox_zero {
            lines.push(format!(
                "restore {} binary 0x{mb_addr:08x}",
                format_gdb_path(zero_bin)?
            ));
        }
        for (paddr, seg_path) in seg_files {
            lines.push(format!(
                "restore {} binary 0x{paddr:08x}",
                format_gdb_path(seg_path)?
            ));
        }
        lines.push(format!("set $pc = 0x{entry:08x}"));
    }
    match halt_addr {
        Some(addr) => lines.push(format!("break *0x{addr:08x}")),
        None => lines.push(format!("break {halt_symbol}")),
    }
    Ok(lines)
}

pub(super) fn append_rtt_down_inject_lines(
    lines: &mut Vec<String>,
    cb_addr: u32,
    down_path: &Path,
    down_len: usize,
) -> Result<(), String> {
    if down_len == 0 {
        return Ok(());
    }
    let formatted_down_path = format_gdb_path(down_path)?;
    let num_up_addr = cb_addr.wrapping_add(16);
    let num_down_addr = cb_addr.wrapping_add(20);
    lines.push(format!("set $rtt_num_up = *(int *)0x{num_up_addr:08x}"));
    lines.push(format!("set $rtt_num_down = *(int *)0x{num_down_addr:08x}"));
    lines.push(format!(
        "if $rtt_num_up >= 1 && $rtt_num_up <= {MAX_RTT_UP_BUFFERS} && $rtt_num_down >= 1"
    ));
    lines.push(format!(
        "  set $rtt_down0 = 0x{cb_addr:08x} + 24 + ($rtt_num_up * 24)"
    ));
    lines.push("  set $rtt_down_buf = *(unsigned int *)($rtt_down0 + 4)".to_string());
    lines.push("  set $rtt_down_sz = *(unsigned int *)($rtt_down0 + 8)".to_string());
    lines.push(format!(
        "  if $rtt_down_buf != 0 && $rtt_down_sz > 1 && $rtt_down_sz <= {MAX_RTT_BUFFER_SIZE}"
    ));
    lines.push(format!("    set $rtt_down_n = {down_len}"));
    lines.push("    if $rtt_down_n >= $rtt_down_sz".to_string());
    lines.push("      set $rtt_down_n = $rtt_down_sz - 1".to_string());
    lines.push("    end".to_string());
    lines.push("    if $rtt_down_n > 0".to_string());
    lines.push(format!(
        "      restore {formatted_down_path} binary $rtt_down_buf 0 $rtt_down_n"
    ));
    lines.push("      set *(unsigned int *)($rtt_down0 + 12) = $rtt_down_n".to_string());
    lines.push("    end".to_string());
    lines.push("  end".to_string());
    lines.push("end".to_string());
    Ok(())
}

fn append_deferred_rtt_down_inject_lines(
    lines: &mut Vec<String>,
    e_entry: u32,
    cb_addr: u32,
    down_path: &Path,
    down_len: usize,
    inject_addr: Option<u32>,
) -> Result<(), String> {
    if down_len == 0 {
        return Ok(());
    }
    validate_gdb_path(down_path)?;
    if let Some(addr) = inject_addr
        && addr != e_entry
    {
        lines.push(format!("tbreak *0x{addr:08x}"));
        lines.push("continue".to_string());
    }
    append_rtt_down_inject_lines(lines, cb_addr, down_path, down_len)
}

fn append_rtt_up_dump_lines(
    lines: &mut Vec<String>,
    cb_addr: u32,
    cb_out: &Path,
    up_out: &Path,
) -> Result<(), String> {
    let formatted_cb_out = format_gdb_path(cb_out)?;
    let formatted_up_out = format_gdb_path(up_out)?;
    let cb_end = cb_addr.wrapping_add(SEGGER_RTT_CB_SIZE_32 as u32);
    let num_up_addr = cb_addr.wrapping_add(16);
    let up_buf_addr = cb_addr.wrapping_add(28);
    let up_sz_addr = cb_addr.wrapping_add(32);
    lines.push(format!(
        "dump binary memory {formatted_cb_out} 0x{cb_addr:08x} 0x{cb_end:08x}"
    ));
    lines.push(format!("set $rtt_num_up = *(int *)0x{num_up_addr:08x}"));
    lines.push("if $rtt_num_up >= 1".to_string());
    lines.push(format!(
        "  set $rtt_up_buf = *(unsigned int *)0x{up_buf_addr:08x}"
    ));
    lines.push(format!(
        "  set $rtt_up_sz = *(unsigned int *)0x{up_sz_addr:08x}"
    ));
    lines.push(format!(
        "  if $rtt_up_buf != 0 && $rtt_up_sz > 1 && $rtt_up_sz <= {MAX_RTT_BUFFER_SIZE}"
    ));
    lines.push(format!(
        "    dump binary memory {formatted_up_out} $rtt_up_buf ($rtt_up_buf + $rtt_up_sz)"
    ));
    lines.push("  end".to_string());
    lines.push("end".to_string());
    Ok(())
}

/// Builds a GDB batch command script that connects to a remote target, loads all
/// `PT_LOAD` segments, sets `$pc` to `e_entry`, breaks at `halt_symbol`, runs to
/// completion, prints the return register, optionally dumps `HIL_MAILBOX`, and detaches.
pub fn build_gdb_batch_script(
    target: &str,
    e_entry: u32,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    return_register: &str,
    seg_files: &[(u32, &Path)],
    mailbox: Option<(u32, &Path, &Path)>,
) -> Result<String, String> {
    build_gdb_batch_script_with_rtt(
        target,
        e_entry,
        halt_symbol,
        halt_addr,
        return_register,
        seg_files,
        mailbox,
        None,
    )
}

/// Builds a GDB batch command script with optional `_SEGGER_RTT` down-buffer stdin
/// injection before `continue` and up-buffer console dumping at halt.
#[allow(clippy::too_many_arguments)]
pub fn build_gdb_batch_script_with_rtt(
    target: &str,
    e_entry: u32,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    return_register: &str,
    seg_files: &[(u32, &Path)],
    mailbox: Option<(u32, &Path, &Path)>,
    rtt: Option<GdbRttScriptConfig<'_>>,
) -> Result<String, String> {
    let mut lines = build_gdb_script_preamble(
        target,
        Some(e_entry),
        halt_symbol,
        halt_addr,
        seg_files,
        mailbox.map(|(mb_addr, zero_bin, _out_bin)| (mb_addr, zero_bin)),
    )?;
    if let Some(rtt_cfg) = rtt
        && let Some((down_path, down_len)) = rtt_cfg.down_in
    {
        append_deferred_rtt_down_inject_lines(
            &mut lines,
            e_entry,
            rtt_cfg.cb_addr,
            down_path,
            down_len,
            rtt_cfg.down_inject_addr,
        )?;
    }
    lines.push("continue".to_string());
    lines.push(format!(
        "printf \"RUSTAUTO_RET=0x%08x\\n\", (unsigned int)${return_register}"
    ));
    if let Some((mb_addr, _zero_bin, out_bin)) = mailbox {
        let mb_end = mb_addr.wrapping_add(HIL_MAILBOX_SIZE as u32);
        lines.push(format!(
            "dump binary memory {} 0x{mb_addr:08x} 0x{mb_end:08x}",
            format_gdb_path(out_bin)?
        ));
    }
    if let Some(rtt_cfg) = rtt {
        if let (Some(cb_out), Some(up_out)) = (rtt_cfg.cb_out, rtt_cfg.up_out) {
            append_rtt_up_dump_lines(&mut lines, rtt_cfg.cb_addr, cb_out, up_out)?;
        }
        if let Some(dropped_addr) = rtt_cfg.dropped_addr {
            lines.push(format!(
                "printf \"RUSTAUTO_RTT_DROPPED=%u\\n\", *(unsigned int *)0x{dropped_addr:08x}"
            ));
        }
    }
    lines.push("detach".to_string());
    lines.push("quit".to_string());
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Builds a GDB initialization script for interactive debugging (`--gdb-mode interactive`).
pub fn build_gdb_interactive_script(
    target: &str,
    e_entry: u32,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    seg_files: &[(u32, &Path)],
) -> Result<String, String> {
    build_gdb_interactive_script_with_rtt(target, e_entry, halt_symbol, halt_addr, seg_files, None)
}

/// Builds a GDB initialization script for interactive debugging with optional
/// `_SEGGER_RTT.aDown[0]` stdin preloading (deferred past startup when `down_inject_addr` is set).
pub fn build_gdb_interactive_script_with_rtt(
    target: &str,
    e_entry: u32,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    seg_files: &[(u32, &Path)],
    rtt: Option<GdbRttScriptConfig<'_>>,
) -> Result<String, String> {
    let mut lines = build_gdb_script_preamble(
        target,
        Some(e_entry),
        halt_symbol,
        halt_addr,
        seg_files,
        None,
    )?;
    if let Some(rtt_cfg) = rtt
        && let Some((down_path, down_len)) = rtt_cfg.down_in
    {
        append_deferred_rtt_down_inject_lines(
            &mut lines,
            e_entry,
            rtt_cfg.cb_addr,
            down_path,
            down_len,
            rtt_cfg.down_inject_addr,
        )?;
    }
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Builds a non-destructive GDB batch attach script (`--attach` / `--no-load`) that
/// connects to a running or pre-flashed target with symbols only, skipping `restore`,
/// `set $pc`, mailbox zeroing, and RTT down-buffer stdin injection.
pub fn build_gdb_attach_batch_script_with_rtt(
    target: &str,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    return_register: &str,
    mailbox_out: Option<(u32, &Path)>,
    rtt: Option<GdbRttScriptConfig<'_>>,
) -> Result<String, String> {
    let mut lines = build_gdb_script_preamble(target, None, halt_symbol, halt_addr, &[], None)?;
    lines.push("continue".to_string());
    lines.push(format!(
        "printf \"RUSTAUTO_RET=0x%08x\\n\", (unsigned int)${return_register}"
    ));
    if let Some((mb_addr, out_bin)) = mailbox_out {
        let mb_end = mb_addr.wrapping_add(HIL_MAILBOX_SIZE as u32);
        lines.push(format!(
            "dump binary memory {} 0x{mb_addr:08x} 0x{mb_end:08x}",
            format_gdb_path(out_bin)?
        ));
    }
    if let Some(rtt_cfg) = rtt {
        if let (Some(cb_out), Some(up_out)) = (rtt_cfg.cb_out, rtt_cfg.up_out) {
            append_rtt_up_dump_lines(&mut lines, rtt_cfg.cb_addr, cb_out, up_out)?;
        }
        if let Some(dropped_addr) = rtt_cfg.dropped_addr {
            lines.push(format!(
                "printf \"RUSTAUTO_RTT_DROPPED=%u\\n\", *(unsigned int *)0x{dropped_addr:08x}"
            ));
        }
    }
    lines.push("detach".to_string());
    lines.push("quit".to_string());
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Builds a non-destructive GDB interactive attach script (`--attach --gdb-mode interactive`)
/// that connects with `target remote` and sets the halt breakpoint without `restore` or `set $pc`.
pub fn build_gdb_attach_interactive_script(
    target: &str,
    halt_symbol: &str,
    halt_addr: Option<u32>,
) -> Result<String, String> {
    let lines = build_gdb_script_preamble(target, None, halt_symbol, halt_addr, &[], None)?;
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Builds a short non-destructive GDB batch probe script used after a batch timeout to
/// snapshot architecture trap registers, `info registers`, and `bt 16` without modifying target state.
pub fn build_gdb_timeout_diag_script(target: &str, arch: Architecture) -> Result<String, String> {
    validate_gdb_target(target)?;
    let mut lines = vec![
        "set pagination off".to_string(),
        "set confirm off".to_string(),
        format!("target remote {target}"),
        "printf \"TRAP_REGISTERS:\\n\"".to_string(),
    ];
    for reg in trap_registers_for_arch(arch) {
        lines.push(format!("printf \"  ${reg} = \""));
        lines.push(format!("output/x ${reg}"));
        lines.push("printf \"\\n\"".to_string());
    }
    lines.push("printf \"REGISTERS:\\n\"".to_string());
    lines.push("info registers".to_string());
    lines.push("printf \"BACKTRACE:\\n\"".to_string());
    lines.push("bt 16".to_string());
    lines.push("detach".to_string());
    lines.push("quit".to_string());
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Builds a GDB batch script for Flash programming (`--flash`), using GDB `load`,
/// `compare-sections`, and probe-specific target reset commands instead of RAM-only `restore`.
pub fn build_gdb_flash_batch_script(target: &str, probe: GdbProbe) -> Result<String, String> {
    validate_gdb_target(target)?;
    let mut lines = vec![
        "set pagination off".to_string(),
        "set confirm off".to_string(),
        format!("target remote {target}"),
    ];
    if let Some(cmd) = probe.pre_load_reset_cmd() {
        lines.push(cmd.to_string());
    }
    lines.push("load".to_string());
    lines.push("compare-sections".to_string());
    if let Some(cmd) = probe.post_load_batch_reset_cmd() {
        lines.push(cmd.to_string());
    }
    lines.push("detach".to_string());
    lines.push("quit".to_string());
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Builds a GDB interactive script for Flash programming (`--flash --gdb-mode interactive`),
/// programming Flash with `load` and `compare-sections`, resetting to halted state using
/// probe-specific reset commands, and setting a breakpoint at `halt_symbol`.
pub fn build_gdb_flash_interactive_script(
    target: &str,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    probe: GdbProbe,
) -> Result<String, String> {
    validate_gdb_target(target)?;
    validate_halt_symbol(halt_symbol)?;
    let mut lines = vec![
        "set pagination off".to_string(),
        "set confirm off".to_string(),
        format!("target remote {target}"),
    ];
    if let Some(cmd) = probe.pre_load_reset_cmd() {
        lines.push(cmd.to_string());
    }
    lines.push("load".to_string());
    lines.push("compare-sections".to_string());
    if let Some(cmd) = probe.post_load_interactive_reset_cmd() {
        lines.push(cmd.to_string());
    }
    match halt_addr {
        Some(addr) => lines.push(format!("break *0x{addr:08x}")),
        None => lines.push(format!("break {halt_symbol}")),
    }
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Parses GDB `load` and `compare-sections` output from a batch flash run and returns the
/// number of verified (`matched.`) sections.
///
/// Fails if any line reports `MIS-MATCHED!`, a load/flash `Error` or `failed` diagnostic,
/// or if `compare-sections` reports zero matched sections.
pub fn verify_gdb_flash_output(raw_stdout: &str, raw_stderr: &str) -> Result<usize, String> {
    let mut mismatch_lines = Vec::new();
    let mut error_lines = Vec::new();
    let mut matched_sections = 0usize;

    for line in raw_stdout.lines().chain(raw_stderr.lines()) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains("MIS-MATCHED!") {
            mismatch_lines.push(trimmed);
            continue;
        }
        if trimmed.ends_with("matched.") {
            matched_sections += 1;
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("reading symbols from")
            || lower.starts_with("loading section")
            || lower.starts_with("start address")
            || lower.starts_with("transfer rate")
            || lower.starts_with("warning:")
        {
            continue;
        }
        if lower.contains("error erasing")
            || lower.contains("error writing")
            || lower.contains("error flashing")
            || lower.contains("load failed")
            || lower.contains("failed to")
            || lower.contains("memory access error")
            || lower.contains("cannot access memory")
            || lower.contains("error:")
        {
            error_lines.push(trimmed);
        }
    }

    if !mismatch_lines.is_empty() {
        return Err(format!(
            "GDB compare-sections detected flash verification mismatch:\n{}",
            mismatch_lines.join("\n")
        ));
    }

    if !error_lines.is_empty() {
        return Err(format!(
            "GDB flash programming reported errors:\n{}",
            error_lines.join("\n")
        ));
    }

    if matched_sections == 0 {
        return Err(
            "GDB compare-sections reported 0 matched sections; flash verification could not be confirmed"
                .to_string(),
        );
    }

    Ok(matched_sections)
}

/// Parses the last `RUSTAUTO_RET=0x<hex>` marker emitted by the GDB batch script.
pub fn parse_gdb_return_value(stdout: &str) -> Option<u32> {
    parse_gdb_marker_u32(stdout, "RUSTAUTO_RET=")
}

/// Parses the last `RUSTAUTO_RTT_DROPPED=<u32>` marker emitted by the GDB batch script.
pub fn parse_gdb_rtt_dropped(stdout: &str) -> Option<u32> {
    parse_gdb_marker_u32(stdout, "RUSTAUTO_RTT_DROPPED=")
}

pub(super) fn parse_gdb_marker_u32(stdout: &str, prefix: &str) -> Option<u32> {
    let mut found = None;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let token = rest.split_whitespace().next().unwrap_or("");
            let parsed = if let Some(hex) = token
                .strip_prefix("0x")
                .or_else(|| token.strip_prefix("0X"))
            {
                u32::from_str_radix(hex, 16).ok()
            } else {
                token.parse::<u32>().ok()
            };
            if let Some(val) = parsed {
                found = Some(val);
            }
        }
    }
    found
}

pub(super) fn decode_rtt_dump(cb_path: &Path, up_path: &Path) -> String {
    let Ok(cb_bytes) = fs::read(cb_path) else {
        return String::new();
    };
    let Some(cb) = RttControlBlock32::parse(&cb_bytes) else {
        return String::new();
    };
    let Ok(up_bytes) = fs::read(up_path) else {
        return String::new();
    };
    if up_bytes.len() < cb.up.size as usize {
        return String::new();
    }
    let mut state = RttStreamState::default();
    let drained = state.drain_with(&cb, |addr, len| {
        let off = addr.checked_sub(cb.up.p_buffer)? as usize;
        let end = off.checked_add(len)?;
        up_bytes.get(off..end).map(|s| s.to_vec())
    });
    String::from_utf8_lossy(&drained).into_owned()
}
