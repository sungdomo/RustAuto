#![no_std]
#![crate_type = "staticlib"]

#[panic_handler]
fn bench_panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

#[inline]
fn crc16_u16(mut crc: u16, data: u16) -> u16 {
    crc ^= data;
    let mut i = 0u32;
    while i < 16 {
        if (crc & 1) != 0 {
            crc = (crc >> 1) ^ 0xA001;
        } else {
            crc >>= 1;
        }
        i += 1;
    }
    crc
}

#[unsafe(no_mangle)]
pub extern "C" fn bench_coremark(iters: u32) -> u32 {
    let mut a = [0i32; 144];
    let mut b = [0i32; 144];
    let mut c = [0i32; 144];
    let mut seed = 0x1357_9BDFu32;
    let mut crc = 0u16;
    let mut state = 0u32;

    let mut iter = 0u32;
    while iter < iters {
        let mut i = 0usize;
        while i < 144 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            a[i] = ((seed >> 16) & 0xFF) as i32 - 128;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            b[i] = ((seed >> 16) & 0xFF) as i32 - 128;
            i += 1;
        }

        let mut r = 0usize;
        while r < 12 {
            let mut col = 0usize;
            while col < 12 {
                let mut acc = 0i32;
                let mut k = 0usize;
                while k < 12 {
                    acc = acc.wrapping_add(a[r * 12 + k].wrapping_mul(b[k * 12 + col]));
                    k += 1;
                }
                c[r * 12 + col] = acc;
                col += 1;
            }
            r += 1;
        }

        let mut j = 0usize;
        while j < 144 {
            let v = c[j];
            let cls = (v as u32) & 3;
            state = match state {
                0 => {
                    if cls == 0 {
                        1
                    } else {
                        2
                    }
                }
                1 => {
                    if cls == 1 {
                        3
                    } else {
                        0
                    }
                }
                2 => {
                    if cls == 2 {
                        0
                    } else {
                        3
                    }
                }
                _ => {
                    if cls == 3 {
                        2
                    } else {
                        1
                    }
                }
            };
            crc = crc16_u16(crc, (((v as u32) ^ (state << 4)) & 0xFFFF) as u16);
            j += 1;
        }
        iter += 1;
    }
    ((crc as u32) << 16) | (state & 0xFFFF)
}

#[unsafe(no_mangle)]
pub extern "C" fn bench_crc32(iters: u32) -> u32 {
    let mut buf = [0u8; 256];
    let mut seed = 0xCAFE_BABEu32;
    let mut i = 0usize;
    while i < 256 {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        buf[i] = (seed >> 16) as u8;
        i += 1;
    }

    let mut crc = 0xFFFF_FFFFu32;
    let mut iter = 0u32;
    while iter < iters {
        let mut idx = 0usize;
        while idx < 256 {
            crc ^= buf[idx] as u32;
            let mut bit = 0u32;
            while bit < 8 {
                let mask = (0u32).wrapping_sub(crc & 1);
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
                bit += 1;
            }
            idx += 1;
        }
        crc ^= iter;
        iter += 1;
    }
    !crc
}

#[unsafe(no_mangle)]
pub extern "C" fn bench_fir(iters: u32) -> u32 {
    let mut taps = [0i32; 32];
    let mut samples = [0i32; 64];
    let mut seed = 0x2468_ACE0u32;

    let mut i = 0usize;
    while i < 32 {
        taps[i] = ((i as i32) + 1) * 3 - 48;
        i += 1;
    }
    let mut s = 0usize;
    while s < 64 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        samples[s] = ((seed >> 18) & 0x3FF) as i32 - 512;
        s += 1;
    }

    let mut hash = 0x811C_9DC5u32;
    let mut iter = 0u32;
    while iter < iters {
        let shift = (iter & 7) as i32;
        let mut n = 0usize;
        while n < 32 {
            let mut acc = 0i32;
            let mut k = 0usize;
            while k < 32 {
                acc = acc.wrapping_add(samples[n + k].wrapping_add(shift).wrapping_mul(taps[k]));
                k += 1;
            }
            hash ^= acc as u32;
            hash = hash.wrapping_mul(0x0100_0193);
            n += 1;
        }
        iter += 1;
    }
    hash
}

#[unsafe(no_mangle)]
pub extern "C" fn bench_dfpu(iters: u32) -> u32 {
    let m: [f64; 9] = [
        0.9995, -0.0250, 0.0125,
        0.0250, 0.9990, -0.03125,
        -0.0125, 0.03125, 0.99925,
    ];
    let mut v: [f64; 3] = [1.25, -2.5, 0.75];
    let mut acc_f: f32 = 1.0;

    let mut iter = 0u32;
    while iter < iters {
        let mut nv = [0.0f64; 3];
        let mut r = 0usize;
        while r < 3 {
            let s = m[r * 3] * v[0] + m[r * 3 + 1] * v[1] + m[r * 3 + 2] * v[2];
            nv[r] = s + 0.0009765625 * ((iter + r as u32) as f64);
            r += 1;
        }
        v = nv;
        acc_f = acc_f * 0.9921875 + (v[0] * 0.125 - v[1] * 0.0625 + v[2] * 0.25) as f32;
        iter += 1;
    }

    let q0 = (v[0] * 1024.0) as i32;
    let q1 = (v[1] * 1024.0) as i32;
    let q2 = (v[2] * 1024.0) as i32;
    let qf = (acc_f * 1024.0) as i32;
    ((q0 as u32).wrapping_mul(2654435761))
        ^ ((q1 as u32).wrapping_mul(2246822519))
        ^ ((q2 as u32).wrapping_mul(3266489917))
        ^ (qf as u32)
}
