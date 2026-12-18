#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[derive(Clone, Copy)]
enum State {
    Start,
    Digit,
    Alpha,
    Err,
}

#[inline(never)]
fn matmul_4x4(a: &[i32; 16], b: &[i32; 16]) -> i32 {
    let mut acc: i32 = 0;
    let mut r = 0;
    while r < 4 {
        let mut c = 0;
        while c < 4 {
            let mut dot: i32 = 0;
            let mut k = 0;
            while k < 4 {
                dot = dot.wrapping_add(a[r * 4 + k].wrapping_mul(b[k * 4 + c]));
                k += 1;
            }
            acc = acc.wrapping_add(dot.wrapping_mul((r * 4 + c + 1) as i32));
            c += 1;
        }
        r += 1;
    }
    acc
}

#[inline(never)]
fn state_machine(buf: &[u8; 16]) -> u32 {
    let mut state = State::Start;
    let mut hash: u32 = 0x811c_9dc5;
    let mut i = 0;
    while i < buf.len() {
        let ch = buf[i];
        state = match (state, ch) {
            (State::Start | State::Digit | State::Alpha, b'0'..=b'9') => State::Digit,
            (State::Start | State::Digit | State::Alpha, b'a'..=b'z') => State::Alpha,
            _ => State::Err,
        };
        let code = match state {
            State::Start => 1u32,
            State::Digit => 2u32,
            State::Alpha => 3u32,
            State::Err => 4u32,
        };
        hash = hash.wrapping_mul(33).wrapping_add((ch as u32) ^ code);
        i += 1;
    }
    hash
}

#[inline(never)]
fn list_sort_checksum(data: &mut [i32; 8]) -> u32 {
    let mut i = 1;
    while i < data.len() {
        let key = data[i];
        let mut j = i;
        while j > 0 && data[j - 1] > key {
            data[j] = data[j - 1];
            j -= 1;
        }
        data[j] = key;
        i += 1;
    }
    let mut sum: u32 = 0;
    let mut idx = 0;
    while idx < data.len() {
        sum = sum.wrapping_add((data[idx] as u32).wrapping_mul((idx as u32) + 1));
        idx += 1;
    }
    sum
}

#[inline(never)]
fn crc16_ccitt(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    let mut i = 0;
    while i < bytes.len() {
        crc ^= (bytes[i] as u16) << 8;
        let mut b = 0;
        while b < 8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
            b += 1;
        }
        i += 1;
    }
    crc
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let a = black_box([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
    let b = black_box([16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1]);
    let m = matmul_4x4(&a, &b) as u32;

    let stream = black_box(*b"12a4x90b3z56c78d");
    let sm = state_machine(&stream);

    let mut list = black_box([42, 7, 19, 3, 88, 15, 1, 64]);
    let ls = list_sort_checksum(&mut list);

    let m_b = m.to_le_bytes();
    let sm_b = sm.to_le_bytes();
    let ls_b = ls.to_le_bytes();
    let buf = [
        m_b[0], m_b[1], m_b[2], m_b[3],
        sm_b[0], sm_b[1], sm_b[2], sm_b[3],
        ls_b[0], ls_b[1], ls_b[2], ls_b[3],
    ];
    black_box(crc16_ccitt(&buf) as u32)
}
