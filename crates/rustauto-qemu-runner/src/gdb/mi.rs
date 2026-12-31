use super::script::{format_gdb_path, format_mi_console_cmd};
use super::{
    GdbConfig, GdbRunReport, HIL_MAILBOX_SIZE, MAX_RTT_UP_BUFFERS, MailboxReport,
    decode_hil_mailbox, trap_registers_for_arch,
};
use crate::{
    DEFAULT_RTT_POLL_INTERVAL_MS, RttControlBlock32, RttStreamState, SEGGER_RTT_CB_MIN_SIZE_32,
    SEGGER_RTT_CB_SIZE_32, SEGGER_RTT_DESC_SIZE_32, wait_child_with_timeout,
};
use rustauto_targets::Architecture;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub(super) fn encode_hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub(super) fn decode_hex_bytes(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let raw = hex.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        let hi = (raw[i] as char).to_digit(16)?;
        let lo = (raw[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
        i += 2;
    }
    Some(out)
}

pub(super) fn parse_mi_memory_bytes(line: &str) -> Option<Vec<u8>> {
    let start = line.find("contents=\"")? + "contents=\"".len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    decode_hex_bytes(&rest[..end])
}

pub(super) fn parse_mi_value_u32(line: &str) -> Option<u32> {
    let start = line.find("value=\"")? + "value=\"".len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    let token = rest[..end].split_whitespace().next()?;
    if let Some(hex) = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()
    } else {
        token.parse::<u32>().ok()
    }
}

pub(super) fn parse_mi_value_str(line: &str) -> Option<String> {
    let start = line.find("value=\"")? + "value=\"".len();
    let rest = &line[start..];
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => {
                let esc = chars.next()?;
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            }
            other => out.push(other),
        }
    }
    None
}

pub(super) fn unescape_mi_console_line(line: &str) -> Option<String> {
    let trimmed = line.trim_end_matches(['\r', '\n']);
    let inner = trimmed.strip_prefix("~\"")?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

const GDB_MI_CLEANUP_GRACE_MS: u64 = 500;
const GDB_TIMEOUT_DIAG_GRACE_MS: u64 = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MiStopKind {
    HaltOrExit,
    Interrupted,
}

pub(super) fn classify_mi_stopped(line: &str) -> MiStopKind {
    if line.contains("reason=\"breakpoint-hit\"")
        || line.contains("reason=\"exited")
        || line.contains("reason=\"watchpoint-trigger\"")
        || (line.contains("reason=\"signal-received\"")
            && (line.contains("signal-name=\"SIGSEGV\"")
                || line.contains("signal-name=\"SIGBUS\"")
                || line.contains("signal-name=\"SIGILL\"")
                || line.contains("signal-name=\"SIGABRT\"")
                || line.contains("signal-name=\"SIGFPE\"")))
    {
        MiStopKind::HaltOrExit
    } else {
        MiStopKind::Interrupted
    }
}

pub(super) fn stopped_at_addr(line: &str, expected: u32) -> bool {
    let Some(start) = line.find("addr=\"") else {
        return false;
    };
    let rest = &line[start + "addr=\"".len()..];
    let Some(end) = rest.find('"') else {
        return false;
    };
    let token = rest[..end].trim();
    let parsed = if let Some(hex) = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()
    } else {
        token.parse::<u32>().ok()
    };
    parsed == Some(expected)
}

#[derive(Debug, Clone, Copy)]
pub(super) struct GdbElfSymbols {
    pub(super) entry: u32,
    pub(super) halt_addr: Option<u32>,
    pub(super) mb_addr: Option<u32>,
    pub(super) rtt_addr: Option<u32>,
    pub(super) rtt_entry_addr: Option<u32>,
    pub(super) rtt_dropped_addr: Option<u32>,
}

pub(super) fn validate_mi_command(cmd: &str) -> Result<(), String> {
    if cmd
        .chars()
        .any(|c| matches!(c, '\n' | '\r' | '\0') || c.is_control())
    {
        return Err(
            "GDB-MI command must not contain newlines, carriage returns, or control characters"
                .to_string(),
        );
    }
    Ok(())
}

struct GdbMiSession {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<String>,
    stderr_handle: Option<thread::JoinHandle<Vec<u8>>>,
    raw_stdout: String,
}

impl GdbMiSession {
    fn spawn(gdb_bin: &str) -> Result<Self, String> {
        let mut child = Command::new(gdb_bin)
            .arg("-nx")
            .arg("--interpreter=mi2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("failed to spawn GDB '{gdb_bin}': {e}"))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| format!("failed to open stdin pipe for GDB '{gdb_bin}'"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("failed to open stdout pipe for GDB '{gdb_bin}'"))?;
        let stderr_handle = child.stderr.take().map(|mut pipe| {
            thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = pipe.read_to_end(&mut buf);
                buf
            })
        });

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if tx.send(line.clone()).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        Ok(Self {
            child,
            stdin,
            rx,
            stderr_handle,
            raw_stdout: String::new(),
        })
    }

    fn recv_line_until(&mut self, wait_until: Instant) -> Result<Option<String>, String> {
        let now = Instant::now();
        if now >= wait_until {
            return match self.rx.try_recv() {
                Ok(line) => {
                    self.raw_stdout.push_str(&line);
                    Ok(Some(line))
                }
                Err(mpsc::TryRecvError::Empty) => Ok(None),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("GDB-MI exited unexpectedly".to_string())
                }
            };
        }
        let wait = (wait_until - now).min(Duration::from_millis(50));
        match self.rx.recv_timeout(wait) {
            Ok(line) => {
                self.raw_stdout.push_str(&line);
                Ok(Some(line))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("GDB-MI exited unexpectedly".to_string())
            }
        }
    }

    fn recv_line(&mut self, deadline: Instant) -> Result<Option<String>, String> {
        if Instant::now() >= deadline {
            return Err("GDB-MI timed out".to_string());
        }
        self.recv_line_until(deadline)
    }

    fn wait_prompt(&mut self, deadline: Instant) -> Result<(), String> {
        loop {
            if let Some(line) = self.recv_line(deadline)?
                && line.trim() == "(gdb)"
            {
                return Ok(());
            }
        }
    }

    fn send_cmd(&mut self, cmd: &str, deadline: Instant) -> Result<String, String> {
        validate_mi_command(cmd)?;
        self.stdin
            .write_all(cmd.as_bytes())
            .and_then(|_| self.stdin.write_all(b"\n"))
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("failed to write GDB-MI command '{cmd}': {e}"))?;

        loop {
            if let Some(line) = self.recv_line(deadline)? {
                let trimmed = line.trim();
                if trimmed.starts_with("^done")
                    || trimmed.starts_with("^connected")
                    || trimmed.starts_with("^running")
                    || trimmed.starts_with("^exit")
                {
                    return Ok(trimmed.to_string());
                }
                if trimmed.starts_with("^error") {
                    return Err(format!("GDB-MI command '{cmd}' failed: {trimmed}"));
                }
            }
        }
    }

    fn send_cmd_collecting_console(
        &mut self,
        cmd: &str,
        deadline: Instant,
    ) -> Result<(String, String), String> {
        validate_mi_command(cmd)?;
        self.stdin
            .write_all(cmd.as_bytes())
            .and_then(|_| self.stdin.write_all(b"\n"))
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("failed to write GDB-MI command '{cmd}': {e}"))?;

        let mut console_out = String::new();
        loop {
            if let Some(line) = self.recv_line(deadline)? {
                if let Some(text) = unescape_mi_console_line(&line) {
                    console_out.push_str(&text);
                    continue;
                }
                let trimmed = line.trim();
                if trimmed.starts_with("^done")
                    || trimmed.starts_with("^connected")
                    || trimmed.starts_with("^running")
                    || trimmed.starts_with("^exit")
                {
                    return Ok((trimmed.to_string(), console_out));
                }
                if trimmed.starts_with("^error") {
                    return Err(format!("GDB-MI command '{cmd}' failed: {trimmed}"));
                }
            }
        }
    }

    fn capture_timeout_diagnostics(
        &mut self,
        arch: Architecture,
        deadline: Instant,
    ) -> Result<String, String> {
        let mut trap_lines = Vec::new();
        for reg in trap_registers_for_arch(arch) {
            if Instant::now() >= deadline {
                break;
            }
            let resp = self
                .send_cmd(
                    &format!("-data-evaluate-expression \"(unsigned int)${reg}\""),
                    deadline,
                )
                .or_else(|_| {
                    self.send_cmd(&format!("-data-evaluate-expression \"${reg}\""), deadline)
                });
            if let Ok(line) = resp {
                if let Some(val) = parse_mi_value_u32(&line) {
                    trap_lines.push(format!("  ${reg} = 0x{val:08x}"));
                } else if let Some(raw) = parse_mi_value_str(&line)
                    && !raw.trim().is_empty()
                {
                    trap_lines.push(format!("  ${reg} = {}", raw.trim()));
                }
            }
        }

        let reg_output = if Instant::now() < deadline {
            format_mi_console_cmd("info registers")
                .and_then(|cmd| self.send_cmd_collecting_console(&cmd, deadline))
                .map(|(_, out)| out)
                .unwrap_or_default()
        } else {
            String::new()
        };

        let bt_output = if Instant::now() < deadline {
            format_mi_console_cmd("bt 16")
                .and_then(|cmd| self.send_cmd_collecting_console(&cmd, deadline))
                .map(|(_, out)| out)
                .unwrap_or_default()
        } else {
            String::new()
        };

        let mut sections = Vec::new();
        if !trap_lines.is_empty() {
            sections.push(format!("TRAP_REGISTERS:\n{}", trap_lines.join("\n")));
        }
        if !reg_output.trim().is_empty() {
            sections.push(format!("REGISTERS:\n{}", reg_output.trim_end()));
        }
        if !bt_output.trim().is_empty() {
            sections.push(format!("BACKTRACE:\n{}", bt_output.trim_end()));
        }

        if sections.is_empty() {
            return Err("no register or backtrace output captured within grace window".to_string());
        }
        Ok(sections.join("\n"))
    }

    fn read_memory(&mut self, addr: u32, len: usize, deadline: Instant) -> Option<Vec<u8>> {
        if len == 0 {
            return Some(Vec::new());
        }
        let resp = self
            .send_cmd(
                &format!("-data-read-memory-bytes 0x{addr:08x} {len}"),
                deadline,
            )
            .ok()?;
        let bytes = parse_mi_memory_bytes(&resp)?;
        if bytes.len() < len {
            return None;
        }
        Some(bytes[..len].to_vec())
    }

    fn write_memory(&mut self, addr: u32, bytes: &[u8], deadline: Instant) -> bool {
        if bytes.is_empty() {
            return true;
        }
        let hex = encode_hex_bytes(bytes);
        self.send_cmd(
            &format!("-data-write-memory-bytes 0x{addr:08x} {hex}"),
            deadline,
        )
        .is_ok()
    }

    fn read_u32_le(&mut self, addr: u32, deadline: Instant) -> Option<u32> {
        let bytes = self.read_memory(addr, 4, deadline)?;
        let arr: [u8; 4] = bytes.try_into().ok()?;
        Some(u32::from_le_bytes(arr))
    }

    fn read_rtt_cb(
        &mut self,
        rtt_addr: u32,
        need_down: bool,
        deadline: Instant,
    ) -> Option<RttControlBlock32> {
        let initial_len = if need_down {
            SEGGER_RTT_CB_SIZE_32
        } else {
            SEGGER_RTT_CB_MIN_SIZE_32
        };
        let mut cb_bytes = self.read_memory(rtt_addr, initial_len, deadline)?;
        if need_down && cb_bytes.len() >= 24 {
            let max_up = i32::from_le_bytes(cb_bytes[16..20].try_into().ok()?);
            let max_down = i32::from_le_bytes(cb_bytes[20..24].try_into().ok()?);
            if max_up > 1 && (max_up as usize) <= MAX_RTT_UP_BUFFERS && max_down >= 1 {
                let needed = 24usize
                    .checked_add((max_up as usize + 1).checked_mul(SEGGER_RTT_DESC_SIZE_32)?)?;
                cb_bytes = self.read_memory(rtt_addr, needed, deadline)?;
            }
        }
        RttControlBlock32::parse(&cb_bytes)
    }

    fn inject_rtt_down(&mut self, rtt_addr: u32, stdin_data: &[u8], deadline: Instant) {
        if stdin_data.is_empty() {
            return;
        }
        let Some(cb) = self.read_rtt_cb(rtt_addr, true, deadline) else {
            return;
        };
        let Some(plan) = cb.plan_down_write(stdin_data) else {
            return;
        };
        if plan.written == 0 {
            return;
        }
        for (addr, chunk) in &plan.chunks {
            if !self.write_memory(*addr, chunk, deadline) {
                return;
            }
        }
        if let Some(wr_addr) = cb.down_wr_off_addr(rtt_addr) {
            let _ = self.write_memory(wr_addr, &plan.new_wr_off.to_le_bytes(), deadline);
        }
    }

    fn poll_rtt(
        &mut self,
        rtt_addr: u32,
        state: &mut RttStreamState,
        console_output: &mut String,
        stream_to: &mut Option<&mut dyn Write>,
        deadline: Instant,
    ) {
        let Some(cb) = self.read_rtt_cb(rtt_addr, false, deadline) else {
            return;
        };
        let bytes = state.drain_with(&cb, |addr, len| self.read_memory(addr, len, deadline));
        if bytes.is_empty() {
            return;
        }
        if let (Some(rd_addr), Some(new_rd)) = (cb.up_rd_off_addr(rtt_addr), state.host_rd_off()) {
            let _ = self.write_memory(rd_addr, &new_rd.to_le_bytes(), deadline);
        }
        if let Some(writer) = stream_to.as_deref_mut() {
            let _ = writer.write_all(&bytes);
            let _ = writer.flush();
        }
        console_output.push_str(&String::from_utf8_lossy(&bytes));
    }

    fn wait_for_stop(&mut self, deadline: Instant) -> Result<String, String> {
        loop {
            if let Some(line) = self.recv_line(deadline)?
                && line.trim_start().starts_with("*stopped")
            {
                return Ok(line);
            }
        }
    }

    fn interrupt_for_poll(&mut self, deadline: Instant) -> Result<MiStopKind, String> {
        self.stdin
            .write_all(b"-exec-interrupt\n")
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("failed to write GDB-MI command '-exec-interrupt': {e}"))?;

        let mut got_result = false;
        let mut stopped_kind: Option<MiStopKind> = None;
        loop {
            if let Some(line) = self.recv_line(deadline)? {
                let trimmed = line.trim();
                if trimmed.starts_with("*stopped") {
                    let kind = classify_mi_stopped(trimmed);
                    if got_result {
                        return Ok(kind);
                    }
                    stopped_kind = Some(kind);
                } else if trimmed.starts_with("^done")
                    || trimmed.starts_with("^connected")
                    || trimmed.starts_with("^running")
                {
                    if let Some(kind) = stopped_kind {
                        return Ok(kind);
                    }
                    got_result = true;
                } else if trimmed.starts_with("^error") {
                    if let Some(kind) = stopped_kind {
                        return Ok(kind);
                    }
                    let lower = trimmed.to_ascii_lowercase();
                    if lower.contains("not running") || lower.contains("no thread") {
                        return Ok(MiStopKind::HaltOrExit);
                    }
                    return Err(format!(
                        "GDB-MI command '-exec-interrupt' failed: {trimmed}"
                    ));
                }
            }
        }
    }

    fn finish(mut self, deadline: Instant) -> (String, String) {
        let exit_deadline =
            deadline.max(Instant::now() + Duration::from_millis(GDB_MI_CLEANUP_GRACE_MS));
        let _ = self.send_cmd("-target-detach", exit_deadline);
        let _ = self.send_cmd("-gdb-exit", exit_deadline);
        let remaining = exit_deadline.saturating_duration_since(Instant::now());
        let _ = wait_child_with_timeout(&mut self.child, remaining.min(Duration::from_millis(500)));
        let stderr_bytes = self
            .stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        (
            self.raw_stdout,
            String::from_utf8_lossy(&stderr_bytes).into_owned(),
        )
    }
}

struct GdbMiRunOutcome {
    return_value: Option<u32>,
    mailbox: Option<MailboxReport>,
    console_output: String,
    rtt_dropped: Option<u32>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_elf_gdb_mi(
    elf_path: &Path,
    arch: Architecture,
    syms: GdbElfSymbols,
    ret_reg: &'static str,
    seg_refs: &[(u32, &Path)],
    zero_bin: Option<&Path>,
    gdb_bin: &str,
    cfg: &GdbConfig,
    mut stream_to: Option<&mut dyn Write>,
) -> Result<GdbRunReport, String> {
    let deadline = Instant::now() + Duration::from_millis(cfg.timeout_ms);
    let mut mi = GdbMiSession::spawn(gdb_bin)?;
    let poll_interval = Duration::from_millis(if cfg.rtt_poll_interval_ms == 0 {
        DEFAULT_RTT_POLL_INTERVAL_MS
    } else {
        cfg.rtt_poll_interval_ms
    });

    let run_res: Result<GdbMiRunOutcome, String> = (|| {
        mi.wait_prompt(deadline)?;
        mi.send_cmd("-gdb-set pagination off", deadline)?;
        mi.send_cmd("-gdb-set confirm off", deadline)?;
        let _ = mi.send_cmd("-gdb-set mi-async on", deadline);
        if cfg.no_load {
            let sym_path = format_gdb_path(elf_path)?;
            mi.send_cmd(&format!("-file-symbol-file {sym_path}"), deadline)?;
        }
        mi.send_cmd(&format!("-target-select remote {}", cfg.target), deadline)?;

        if !cfg.no_load {
            if let (Some(addr), Some(zpath)) = (syms.mb_addr, zero_bin) {
                let cmd = format!("restore {} binary 0x{addr:08x}", format_gdb_path(zpath)?);
                mi.send_cmd(&format_mi_console_cmd(&cmd)?, deadline)?;
            }
            for (paddr, seg_path) in seg_refs {
                let cmd = format!(
                    "restore {} binary 0x{paddr:08x}",
                    format_gdb_path(seg_path)?
                );
                mi.send_cmd(&format_mi_console_cmd(&cmd)?, deadline)?;
            }
            mi.send_cmd(&format!("-gdb-set $pc = 0x{:08x}", syms.entry), deadline)?;
        }
        match syms.halt_addr {
            Some(addr) => mi.send_cmd(&format!("-break-insert *0x{addr:08x}"), deadline)?,
            None => mi.send_cmd(&format!("-break-insert {}", cfg.halt_symbol), deadline)?,
        };

        let mut rtt_state = RttStreamState::default();
        let mut console_output = String::new();
        let mut already_halted = false;

        if !cfg.no_load
            && let Some(addr) = syms.rtt_addr
            && !cfg.stdin_data.is_empty()
        {
            if let Some(inject_addr) = syms.rtt_entry_addr
                && inject_addr != syms.entry
            {
                mi.send_cmd(&format!("-break-insert -t *0x{inject_addr:08x}"), deadline)?;
                mi.send_cmd("-exec-continue", deadline)?;
                match mi.wait_for_stop(deadline) {
                    Ok(stop_line) => {
                        if let Some(halt_addr) = syms.halt_addr
                            && halt_addr != inject_addr
                            && stopped_at_addr(&stop_line, halt_addr)
                        {
                            already_halted = true;
                        } else {
                            mi.inject_rtt_down(addr, &cfg.stdin_data, deadline);
                        }
                    }
                    Err(e) => {
                        let drain_deadline =
                            Instant::now() + Duration::from_millis(GDB_MI_CLEANUP_GRACE_MS);
                        let _ = mi.interrupt_for_poll(drain_deadline);
                        if cfg.capture_rtt {
                            mi.poll_rtt(
                                addr,
                                &mut rtt_state,
                                &mut console_output,
                                &mut stream_to,
                                drain_deadline,
                            );
                        }
                        let diag_deadline =
                            Instant::now() + Duration::from_millis(GDB_TIMEOUT_DIAG_GRACE_MS);
                        let diag_res = mi.capture_timeout_diagnostics(arch, diag_deadline);
                        let mut err_msg = format!(
                            "GDB ({gdb_bin}) timed out or disconnected before RTT stdin injection while running {} on {}: {e}",
                            elf_path.display(),
                            cfg.target
                        );
                        if !console_output.is_empty() {
                            err_msg.push_str("\nRTT_CONSOLE:\n");
                            err_msg.push_str(&console_output);
                        }
                        match diag_res {
                            Ok(diag) => {
                                err_msg.push_str("\nTIMEOUT_DIAGNOSTICS:\n");
                                err_msg.push_str(&diag);
                            }
                            Err(diag_err) => {
                                err_msg.push_str(&format!(
                                    "\n(timeout diagnostic register/backtrace capture failed: {diag_err})"
                                ));
                            }
                        }
                        return Err(err_msg);
                    }
                }
            } else {
                mi.inject_rtt_down(addr, &cfg.stdin_data, deadline);
            }
        }

        if !already_halted {
            mi.send_cmd("-exec-continue", deadline)?;
            let poll_rtt_live = syms.rtt_addr.is_some() && cfg.capture_rtt;
            let mut next_poll = Instant::now() + poll_interval;
            let mut timed_out = false;
            let mut disconnect_err: Option<String> = None;

            loop {
                let wait_until = if poll_rtt_live {
                    deadline.min(next_poll)
                } else {
                    deadline
                };
                match mi.recv_line_until(wait_until) {
                    Ok(Some(line)) => {
                        if line.trim_start().starts_with("*stopped") {
                            break;
                        }
                    }
                    Ok(None) => {
                        let now = Instant::now();
                        if now >= deadline {
                            timed_out = true;
                            break;
                        }
                        if poll_rtt_live
                            && now >= next_poll
                            && let Some(addr) = syms.rtt_addr
                        {
                            match mi.interrupt_for_poll(deadline) {
                                Ok(MiStopKind::HaltOrExit) => break,
                                Ok(MiStopKind::Interrupted) => {
                                    mi.poll_rtt(
                                        addr,
                                        &mut rtt_state,
                                        &mut console_output,
                                        &mut stream_to,
                                        deadline,
                                    );
                                    if Instant::now() >= deadline {
                                        timed_out = true;
                                        break;
                                    }
                                    if let Err(e) = mi.send_cmd("-exec-continue", deadline) {
                                        if Instant::now() >= deadline {
                                            timed_out = true;
                                        } else {
                                            disconnect_err = Some(e);
                                        }
                                        break;
                                    }
                                    next_poll = Instant::now() + poll_interval;
                                }
                                Err(_) => {
                                    // Async memory read fallback when stub does not require or
                                    // accept -exec-interrupt during execution.
                                    mi.poll_rtt(
                                        addr,
                                        &mut rtt_state,
                                        &mut console_output,
                                        &mut stream_to,
                                        deadline,
                                    );
                                    next_poll = Instant::now() + poll_interval;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        disconnect_err = Some(e);
                        break;
                    }
                }
            }

            if timed_out {
                let drain_deadline =
                    Instant::now() + Duration::from_millis(GDB_MI_CLEANUP_GRACE_MS);
                let _ = mi.interrupt_for_poll(drain_deadline);
                if let Some(addr) = syms.rtt_addr
                    && cfg.capture_rtt
                {
                    mi.poll_rtt(
                        addr,
                        &mut rtt_state,
                        &mut console_output,
                        &mut stream_to,
                        drain_deadline,
                    );
                }
                let diag_deadline =
                    Instant::now() + Duration::from_millis(GDB_TIMEOUT_DIAG_GRACE_MS);
                let diag_res = mi.capture_timeout_diagnostics(arch, diag_deadline);
                let mut err_msg = format!(
                    "GDB ({gdb_bin}) timed out after {}ms while running {} on {}",
                    cfg.timeout_ms,
                    elf_path.display(),
                    cfg.target
                );
                if !console_output.is_empty() {
                    err_msg.push_str("\nRTT_CONSOLE:\n");
                    err_msg.push_str(&console_output);
                }
                match diag_res {
                    Ok(diag) => {
                        err_msg.push_str("\nTIMEOUT_DIAGNOSTICS:\n");
                        err_msg.push_str(&diag);
                    }
                    Err(diag_err) => {
                        err_msg.push_str(&format!(
                            "\n(timeout diagnostic register/backtrace capture failed: {diag_err})"
                        ));
                    }
                }
                return Err(err_msg);
            }

            if let Some(e) = disconnect_err {
                return Err(format!(
                    "GDB ({gdb_bin}) timed out or disconnected while running {} on {}: {e}",
                    elf_path.display(),
                    cfg.target
                ));
            }
        }

        if let Some(addr) = syms.rtt_addr
            && cfg.capture_rtt
        {
            mi.poll_rtt(
                addr,
                &mut rtt_state,
                &mut console_output,
                &mut stream_to,
                deadline,
            );
        }

        let rtt_dropped = syms
            .rtt_dropped_addr
            .and_then(|addr| mi.read_u32_le(addr, deadline));
        if let Some(dropped) = rtt_dropped
            && dropped > 0
        {
            eprintln!(
                "[rustauto-runner] warning: _rustauto_rtt_dropped = {dropped} bytes were dropped while running {}",
                elf_path.display()
            );
        }

        let ret_resp = mi
            .send_cmd(
                &format!("-data-evaluate-expression \"(unsigned int)${ret_reg}\""),
                deadline,
            )
            .ok();
        let return_value = ret_resp.as_deref().and_then(parse_mi_value_u32);

        let mailbox = if let Some(addr) = syms.mb_addr {
            let raw_mb = mi
                .read_memory(addr, HIL_MAILBOX_SIZE, deadline)
                .ok_or_else(|| {
                    format!(
                        "failed to read HIL_MAILBOX over GDB-MI at 0x{addr:08x} for {}",
                        elf_path.display()
                    )
                })?;
            let report = decode_hil_mailbox(&raw_mb)?;
            if !report.passed {
                return Err(format!(
                    "HIL_MAILBOX verification failed for {} on {}: {}",
                    elf_path.display(),
                    cfg.target,
                    report.summary
                ));
            }
            Some(report)
        } else {
            None
        };

        Ok(GdbMiRunOutcome {
            return_value,
            mailbox,
            console_output,
            rtt_dropped,
        })
    })();

    let (raw_stdout, raw_stderr) = mi.finish(deadline);
    match run_res {
        Ok(outcome) => Ok(GdbRunReport {
            arch,
            entry: syms.entry,
            halt_addr: syms.halt_addr,
            return_register: ret_reg,
            return_value: outcome.return_value,
            mailbox: outcome.mailbox,
            console_output: outcome.console_output,
            raw_stdout,
            rtt_dropped: outcome.rtt_dropped,
            flash_verified_sections: 0,
        }),
        Err(err) => Err(format!(
            "{err}\nSTDOUT:\n{raw_stdout}\nSTDERR:\n{raw_stderr}"
        )),
    }
}
