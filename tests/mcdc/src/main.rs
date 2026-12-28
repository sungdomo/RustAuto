#![no_std]
#![no_main]

use core::hint::black_box;
use mcdc_safety::rust_safety_decision;

#[repr(C, align(8))]
pub struct AlignedProfBuf([u8; 4096]);

#[unsafe(no_mangle)]
pub static mut g_prof_buf: AlignedProfBuf = AlignedProfBuf([0u8; 4096]);

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    rustauto_profile::reset_counters();

    // ISO 26262-6 ASIL D MC/DC independence vectors for:
    //   speed_ok != 0 && (obstacle != 0 || manual_override != 0)
    let mut r = 0i32;
    #[cfg(feature = "complement-only")]
    {
        r = r.wrapping_add(rust_safety_decision(
            black_box(1),
            black_box(0),
            black_box(1),
        ));
    }
    #[cfg(not(feature = "complement-only"))]
    {
        r = r.wrapping_add(rust_safety_decision(
            black_box(1),
            black_box(1),
            black_box(0),
        ));
        r = r.wrapping_add(rust_safety_decision(
            black_box(0),
            black_box(1),
            black_box(0),
        ));
        #[cfg(feature = "full-vectors")]
        {
            r = r.wrapping_add(rust_safety_decision(
                black_box(1),
                black_box(0),
                black_box(1),
            ));
        }
        r = r.wrapping_add(rust_safety_decision(
            black_box(1),
            black_box(0),
            black_box(0),
        ));
    }

    if r < 0 {
        return 0;
    }

    // SAFETY: Single-core bare-metal exit sequence after all test vectors complete.
    let buf: &mut [u8] =
        unsafe { core::slice::from_raw_parts_mut((&raw mut g_prof_buf.0) as *mut u8, 4096) };

    #[cfg(feature = "streaming")]
    {
        let mut scratch = [0u8; 64];
        let mut cursor = 0usize;
        let res = rustauto_profile::stream_chunks(&mut scratch, |chunk| -> Result<(), ()> {
            let end = cursor.saturating_add(chunk.len());
            if end > buf.len() {
                return Err(());
            }
            buf[cursor..end].copy_from_slice(chunk);
            cursor = end;
            Ok(())
        });
        return match res {
            Ok(written) => written as u32,
            Err(_) => 0,
        };
    }

    #[cfg(not(feature = "streaming"))]
    {
        match rustauto_profile::write_buffer(buf) {
            Ok(written) => written as u32,
            Err(_) => 0,
        }
    }
}
