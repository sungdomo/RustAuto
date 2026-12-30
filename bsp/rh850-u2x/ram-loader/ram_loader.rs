#![no_std]
#![no_main]

//! Resident UART RAM-loader for Renesas RH850/U2B24-E HIL testing without a
//! JTAG/LPD debug probe.
//!
//! Compile-time board selection:
//! - Default (`board="u2b24e_tb"`): `Y-RH850-U2B24E-TB-RAA271084` USB-C UART
//!   (`RLIN33` on `P20_0`/`P20_3`, `20 MHz` MainOSC, `115_200 8N1`). Override
//!   port alternate-function codes via `RUSTAUTO_U2B24E_RLIN33_TX_ALT` and
//!   `RUSTAUTO_U2B24E_RLIN33_RX_ALT` after verifying against Renesas Appendix
//!   `E02-02_List of Port Functions.xlsx`.
//! - `--cfg 'board="qemu_u2b"'`: `qemu-system-rh850 -M rh850-u2b` (`RLIN30`,
//!   `80 MHz` peripheral clock, `115_200 8N1`).
//!
//! Line protocol (ASCII, LF-terminated):
//! - Banner: `READY U2B24E-LOADER v1\n`
//! - `PING` -> `PONG U2B24E-LOADER v1\n`
//! - `ZERO <addr_hex> <len_hex>` -> `OK\n` | `ERR RANGE\n` | `ERR SYNTAX\n`
//! - `WRITE <addr_hex> <len_hex> <hex_bytes> <crc32_hex>` -> `OK\n` | `ERR ...\n`
//! - `RUN <entry_hex> <halt_hex> <mb_hex>` -> `RESULT <128_hex> <crc32_hex>\n`

use core::panic::PanicInfo;
use core::ptr::{read_volatile, write_volatile};

use rustauto_rh850::uart::{Rlin3Uart, compute_baud};
use rustauto_rh850::{syncm, synci};

const LOCAL_RAM_LO: u32 = 0xFDE0_0000;
const LOCAL_RAM_HI: u32 = 0xFDE1_0000;
const CLUSTER_RAM_LO: u32 = 0xFE00_0000;
const CLUSTER_RAM_HI: u32 = 0xFE04_0000;
const MAILBOX_LEN: u32 = 64;
const MAX_WRITE_LEN: usize = 256;
const MAX_LINE_LEN: usize = 640;
const IO_TIMEOUT: u32 = 10_000_000;
const RX_POLL_TIMEOUT: u32 = 100_000_000;
const TARGET_BAUD: u32 = 115_200;

unsafe extern "C" {
    fn u2b24e_invoke_ram_target(entry: u32);
    static _u2b24e_loader_return: u8;
    static LOADER_TRAP_INFO: [u32; 5];
}

#[cfg(not(board = "qemu_u2b"))]
const fn parse_alt_fn(raw: Option<&'static str>, default: u8) -> u8 {
    let Some(s) = raw else {
        return default;
    };
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return default;
    }
    let mut val: u8 = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < b'0' || b > b'9' {
            return default;
        }
        val = val.saturating_mul(10).saturating_add(b - b'0');
        i += 1;
    }
    val & 0x0F
}

fn init_board_uart() -> Rlin3Uart {
    #[cfg(board = "qemu_u2b")]
    {
        let uart = match Rlin3Uart::for_channel(0) {
            Some(u) => u,
            None => halt_forever(),
        };
        let baud = match compute_baud(80_000_000, TARGET_BAUD) {
            Some(b) => b,
            None => halt_forever(),
        };
        // SAFETY: QEMU `-M rh850-u2b` maps RLIN30 at 0xFFC7_C000 with EIC622.
        if unsafe { uart.init_uart(baud, IO_TIMEOUT) }.is_err() {
            halt_forever();
        }
        uart
    }

    #[cfg(not(board = "qemu_u2b"))]
    {
        use rustauto_rh850::clock::{
            CLK_ENTRG_MASK, CLK_STAB_MASK, MOSCE, MOSCS, with_clk_write_enabled,
        };
        use rustauto_rh850::uart::{
            PWEP20_BIT, PortPinMux, RLIN_CLK_MOSC, Y_RH850_U2B24E_TB_RLIN33_RX_PIN,
            Y_RH850_U2B24E_TB_RLIN33_TX_PIN, configure_port_pin, release_rlin3_standby,
            select_rlin3_clock,
        };

        // Start 20 MHz MainOSC without modifying PLL or CPU clock source.
        // SAFETY: Running on RH850/U2B24-E supervisor reset context.
        unsafe {
            with_clk_write_enabled(|| {
                write_volatile(MOSCE as *mut u32, CLK_ENTRG_MASK);
            });
        }
        let mut mosc_ok = false;
        for _ in 0..IO_TIMEOUT {
            // SAFETY: Polling MOSCS stabilization flag.
            if (unsafe { read_volatile(MOSCS as *const u32) } & CLK_STAB_MASK) != 0 {
                mosc_ok = true;
                break;
            }
        }
        if !mosc_ok {
            halt_forever();
        }
        // SAFETY: MainOSC is stable; route 20 MHz CLK_MOSC to RLIN3 and release ch3.
        if unsafe { select_rlin3_clock(RLIN_CLK_MOSC, IO_TIMEOUT) }.is_err() {
            halt_forever();
        }
        if unsafe { release_rlin3_standby(3, IO_TIMEOUT) }.is_err() {
            halt_forever();
        }
        let tx_alt = parse_alt_fn(option_env!("RUSTAUTO_U2B24E_RLIN33_TX_ALT"), 1);
        let rx_alt = parse_alt_fn(option_env!("RUSTAUTO_U2B24E_RLIN33_RX_ALT"), 1);
        // SAFETY: P20_0 (RLIN33TX) and P20_3 (RLIN33RX) route to CP2102N on U2B24-E TB.
        unsafe {
            configure_port_pin(PortPinMux {
                port: Y_RH850_U2B24E_TB_RLIN33_TX_PIN.0,
                pin: Y_RH850_U2B24E_TB_RLIN33_TX_PIN.1,
                alt_fn: tx_alt,
                is_output: true,
                pwe_bit: PWEP20_BIT,
            });
            configure_port_pin(PortPinMux {
                port: Y_RH850_U2B24E_TB_RLIN33_RX_PIN.0,
                pin: Y_RH850_U2B24E_TB_RLIN33_RX_PIN.1,
                alt_fn: rx_alt,
                is_output: false,
                pwe_bit: PWEP20_BIT,
            });
        }
        let uart = match Rlin3Uart::for_channel(3) {
            Some(u) => u,
            None => halt_forever(),
        };
        let baud = match compute_baud(20_000_000, TARGET_BAUD) {
            Some(b) => b,
            None => halt_forever(),
        };
        // SAFETY: RLIN33 clock and standby are enabled; P20_0/P20_3 muxed.
        if unsafe { uart.init_uart(baud, IO_TIMEOUT) }.is_err() {
            halt_forever();
        }
        uart
    }
}

#[inline(never)]
fn halt_forever() -> ! {
    loop {
        // SAFETY: Terminal halt loop when fatal hardware initialization error occurs.
        unsafe {
            core::arch::asm!("halt", options(nomem, nostack, preserves_flags));
        }
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    if let Some(ch) = panic_uart() {
        let _ = unsafe { ch.write_bytes(b"ERR PANIC\n", IO_TIMEOUT) };
    }
    halt_forever()
}

fn panic_uart() -> Option<Rlin3Uart> {
    #[cfg(board = "qemu_u2b")]
    {
        Rlin3Uart::for_channel(0)
    }
    #[cfg(not(board = "qemu_u2b"))]
    {
        Rlin3Uart::for_channel(3)
    }
}

fn in_range(addr: u32, len: u32, lo: u32, hi: u32) -> bool {
    let Some(end) = addr.checked_add(len) else {
        return false;
    };
    addr >= lo && end <= hi
}

fn in_hil_ram(addr: u32, len: u32) -> bool {
    in_range(addr, len, LOCAL_RAM_LO, LOCAL_RAM_HI)
        || in_range(addr, len, CLUSTER_RAM_LO, CLUSTER_RAM_HI)
}

fn in_cluster_ram(addr: u32, len: u32) -> bool {
    in_range(addr, len, CLUSTER_RAM_LO, CLUSTER_RAM_HI)
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        let mut i = 0;
        while i < 8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            i += 1;
        }
    }
    !crc
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_hex_u32(tok: &[u8]) -> Option<u32> {
    if tok.is_empty() || tok.len() > 8 {
        return None;
    }
    let mut val: u32 = 0;
    for &b in tok {
        val = (val << 4) | (hex_nibble(b)? as u32);
    }
    Some(val)
}

fn write_hex_u32(uart: &Rlin3Uart, val: u32) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut buf = [0u8; 8];
    let mut i = 0;
    while i < 8 {
        buf[i] = HEX[((val >> (28 - i * 4)) & 0xF) as usize];
        i += 1;
    }
    // SAFETY: UART is initialized before main loop.
    let _ = unsafe { uart.write_bytes(&buf, IO_TIMEOUT) };
}

fn write_hex_bytes(uart: &Rlin3Uart, data: &[u8]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &b in data {
        let pair = [HEX[(b >> 4) as usize], HEX[(b & 0xF) as usize]];
        // SAFETY: UART is initialized before main loop.
        let _ = unsafe { uart.write_bytes(&pair, IO_TIMEOUT) };
    }
}

fn send_line(uart: &Rlin3Uart, msg: &[u8]) {
    // SAFETY: UART is initialized before main loop.
    unsafe {
        let _ = uart.write_bytes(msg, IO_TIMEOUT);
        let _ = uart.write_byte(b'\n', IO_TIMEOUT);
        let _ = uart.flush(IO_TIMEOUT);
    }
}

fn split_tokens<'a>(line: &'a [u8], out: &mut [&'a [u8]; 5]) -> usize {
    let mut count = 0;
    let mut i = 0;
    while i < line.len() && count < out.len() {
        while i < line.len() && line[i] == b' ' {
            i += 1;
        }
        if i >= line.len() {
            break;
        }
        let start = i;
        while i < line.len() && line[i] != b' ' {
            i += 1;
        }
        out[count] = &line[start..i];
        count += 1;
    }
    count
}

fn read_line(uart: &Rlin3Uart, buf: &mut [u8; MAX_LINE_LEN]) -> Option<usize> {
    let mut len = 0;
    loop {
        // SAFETY: UART is initialized before main loop.
        let b = match unsafe { uart.read_byte(RX_POLL_TIMEOUT) } {
            Ok(v) => v,
            Err(_) => return None,
        };
        if b == b'\r' {
            continue;
        }
        if b == b'\n' {
            return Some(len);
        }
        if len < buf.len() {
            buf[len] = b;
            len += 1;
        } else {
            return None;
        }
    }
}

fn handle_zero(uart: &Rlin3Uart, toks: &[&[u8]], ntoks: usize) {
    if ntoks != 3 {
        send_line(uart, b"ERR SYNTAX");
        return;
    }
    let (Some(addr), Some(len)) = (parse_hex_u32(toks[1]), parse_hex_u32(toks[2])) else {
        send_line(uart, b"ERR SYNTAX");
        return;
    };
    if !in_hil_ram(addr, len) {
        send_line(uart, b"ERR RANGE");
        return;
    }
    let mut off = 0u32;
    while off < len {
        // SAFETY: Verified `[addr, addr + len)` is strictly within HIL RAM.
        unsafe {
            write_volatile((addr + off) as *mut u8, 0);
        }
        off += 1;
    }
    send_line(uart, b"OK");
}

fn handle_write(uart: &Rlin3Uart, toks: &[&[u8]], ntoks: usize, scratch: &mut [u8; MAX_WRITE_LEN]) {
    if ntoks != 5 {
        send_line(uart, b"ERR SYNTAX");
        return;
    }
    let (Some(addr), Some(len), Some(want_crc)) = (
        parse_hex_u32(toks[1]),
        parse_hex_u32(toks[2]),
        parse_hex_u32(toks[4]),
    ) else {
        send_line(uart, b"ERR SYNTAX");
        return;
    };
    let n = len as usize;
    if n > MAX_WRITE_LEN || toks[3].len() != n * 2 {
        send_line(uart, b"ERR SYNTAX");
        return;
    }
    if !in_hil_ram(addr, len) {
        send_line(uart, b"ERR RANGE");
        return;
    }
    let mut i = 0;
    while i < n {
        let (Some(hi), Some(lo)) = (hex_nibble(toks[3][i * 2]), hex_nibble(toks[3][i * 2 + 1]))
        else {
            send_line(uart, b"ERR SYNTAX");
            return;
        };
        scratch[i] = (hi << 4) | lo;
        i += 1;
    }
    if crc32_ieee(&scratch[..n]) != want_crc {
        send_line(uart, b"ERR CRC");
        return;
    }
    let mut off = 0;
    while off < n {
        // SAFETY: Verified `[addr, addr + len)` is strictly within HIL RAM.
        unsafe {
            write_volatile((addr + off as u32) as *mut u8, scratch[off]);
        }
        off += 1;
    }
    send_line(uart, b"OK");
}

fn handle_run(uart: &Rlin3Uart, toks: &[&[u8]], ntoks: usize) {
    if ntoks != 4 {
        send_line(uart, b"ERR SYNTAX");
        return;
    }
    let (Some(entry), Some(halt), Some(mb)) = (
        parse_hex_u32(toks[1]),
        parse_hex_u32(toks[2]),
        parse_hex_u32(toks[3]),
    ) else {
        send_line(uart, b"ERR SYNTAX");
        return;
    };
    if !in_cluster_ram(entry, 2)
        || !in_cluster_ram(halt, 8)
        || !halt.is_multiple_of(2)
        || !in_hil_ram(mb, MAILBOX_LEN)
    {
        send_line(uart, b"ERR RANGE");
        return;
    }

    // Zero mailbox before running the target test.
    let mut i = 0u32;
    while i < MAILBOX_LEN {
        // SAFETY: Verified `[mb, mb + 64)` is strictly within HIL RAM.
        unsafe {
            write_volatile((mb + i) as *mut u8, 0);
        }
        i += 1;
    }

    // Patch target `_halt` with 8-byte `mov _u2b24e_loader_return, r1; jmp [r1]`.
    let ret_addr = (&raw const _u2b24e_loader_return) as u32;
    let tramp: [u8; 8] = [
        0x21,
        0x06,
        (ret_addr & 0xFF) as u8,
        ((ret_addr >> 8) & 0xFF) as u8,
        ((ret_addr >> 16) & 0xFF) as u8,
        ((ret_addr >> 24) & 0xFF) as u8,
        0x61,
        0x00,
    ];
    let mut j = 0usize;
    while j < tramp.len() {
        // SAFETY: Verified `[halt, halt + 8)` is 2-byte aligned inside CLUSTER_RAM.
        unsafe {
            write_volatile((halt + j as u32) as *mut u8, tramp[j]);
        }
        j += 1;
    }
    syncm();
    synci();

    // SAFETY: Caller uploaded a validated RAM-only HIL image to CLUSTER_RAM/LOCAL_RAM
    // and `_halt` now jumps back to `_u2b24e_loader_return`.
    unsafe {
        u2b24e_invoke_ram_target(entry);
    }

    // Check whether the loader trap handler intercepted a fault.
    // SAFETY: Reading word array populated by `_loader_trap` on fault.
    let trap_flag = unsafe { read_volatile(&raw const LOADER_TRAP_INFO[0]) };
    if trap_flag != 0 {
        // SAFETY: Reading saved exception registers from `LOADER_TRAP_INFO`.
        let (eipc, eiic, fepc, feic) = unsafe {
            (
                read_volatile(&raw const LOADER_TRAP_INFO[1]),
                read_volatile(&raw const LOADER_TRAP_INFO[2]),
                read_volatile(&raw const LOADER_TRAP_INFO[3]),
                read_volatile(&raw const LOADER_TRAP_INFO[4]),
            )
        };
        // SAFETY: UART is initialized and restored after target returns.
        unsafe {
            let _ = uart.write_bytes(b"ERR TRAP eipc=", IO_TIMEOUT);
            write_hex_u32(uart, eipc);
            let _ = uart.write_bytes(b" eiic=", IO_TIMEOUT);
            write_hex_u32(uart, eiic);
            let _ = uart.write_bytes(b" fepc=", IO_TIMEOUT);
            write_hex_u32(uart, fepc);
            let _ = uart.write_bytes(b" feic=", IO_TIMEOUT);
            write_hex_u32(uart, feic);
            let _ = uart.write_byte(b'\n', IO_TIMEOUT);
            let _ = uart.flush(IO_TIMEOUT);
        }
        return;
    }

    let mut raw = [0u8; MAILBOX_LEN as usize];
    let mut k = 0usize;
    while k < raw.len() {
        // SAFETY: Verified `[mb, mb + 64)` is strictly within HIL RAM.
        raw[k] = unsafe { read_volatile((mb + k as u32) as *const u8) };
        k += 1;
    }
    let crc = crc32_ieee(&raw);
    // SAFETY: UART is initialized and active.
    unsafe {
        let _ = uart.write_bytes(b"RESULT ", IO_TIMEOUT);
        write_hex_bytes(uart, &raw);
        let _ = uart.write_byte(b' ', IO_TIMEOUT);
        write_hex_u32(uart, crc);
        let _ = uart.write_byte(b'\n', IO_TIMEOUT);
        let _ = uart.flush(IO_TIMEOUT);
    }
}

/// Entry point called by `start_loader.s`.
#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> ! {
    let uart = init_board_uart();
    send_line(&uart, b"READY U2B24E-LOADER v1");

    let mut line_buf = [0u8; MAX_LINE_LEN];
    let mut scratch = [0u8; MAX_WRITE_LEN];
    loop {
        let Some(len) = read_line(&uart, &mut line_buf) else {
            continue;
        };
        if len == 0 {
            continue;
        }
        let mut toks: [&[u8]; 5] = [b""; 5];
        let ntoks = split_tokens(&line_buf[..len], &mut toks);
        if ntoks == 0 {
            continue;
        }
        match toks[0] {
            b"PING" => send_line(&uart, b"PONG U2B24E-LOADER v1"),
            b"ZERO" => handle_zero(&uart, &toks, ntoks),
            b"WRITE" => handle_write(&uart, &toks, ntoks, &mut scratch),
            b"RUN" => handle_run(&uart, &toks, ntoks),
            _ => send_line(&uart, b"ERR CMD"),
        }
    }
}
