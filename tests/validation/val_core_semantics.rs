#![no_std]
#![no_main]

use core::hint::black_box;
use core::num::NonZeroU32;
use core::panic::PanicInfo;
use core::ptr::{read_volatile, write_volatile};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[derive(Clone, Copy)]
enum Msg {
    Ping(u32),
    Add(i32, i32),
    Flag(bool),
}

trait Compute {
    fn apply(&self, x: u32) -> u32;
}

struct Affine {
    mul: u32,
    add: u32,
}

impl Compute for Affine {
    #[inline(never)]
    fn apply(&self, x: u32) -> u32 {
        x.wrapping_mul(self.mul).wrapping_add(self.add)
    }
}

#[inline(never)]
fn fn_ptr_double(x: u32) -> u32 {
    x.wrapping_mul(2).wrapping_add(1)
}

static mut DROP_TRACE: u32 = 0;

struct DropGuard {
    tag: u32,
}

impl Drop for DropGuard {
    fn drop(&mut self) {
        unsafe {
            DROP_TRACE = DROP_TRACE.wrapping_mul(10).wrapping_add(self.tag);
        }
    }
}

#[inline(never)]
fn run_drops() -> u32 {
    unsafe {
        DROP_TRACE = 0;
    }
    {
        let _g1 = DropGuard { tag: 1 };
        {
            let _g2 = DropGuard { tag: 2 };
            let _g3 = DropGuard { tag: 3 };
        }
        let _g4 = DropGuard { tag: 4 };
    }
    // Drops occur in order: _g3(3), _g2(2), _g4(4), _g1(1) => 3241
    unsafe { black_box(DROP_TRACE) }
}

static mut VOLATILE_SLOT: u32 = 0x10;

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let mut sum: u32 = 0;

    // 1. Enums, Option<NonZeroU32>, Result, slice iteration
    let msgs = [Msg::Ping(7), Msg::Add(-3, 19), Msg::Flag(true)];
    for m in msgs.iter().copied() {
        let v = match m {
            Msg::Ping(x) => x.wrapping_mul(3),
            Msg::Add(a, b) => (a + b) as u32,
            Msg::Flag(true) => 5,
            Msg::Flag(false) => 0,
        };
        sum = sum.wrapping_add(black_box(v)); // 21 + 16 + 5 = 42
    }

    let nz = NonZeroU32::new(black_box(9));
    let nz_res: Result<u32, u8> = match nz {
        Some(v) => Ok(v.get().wrapping_mul(2)),
        None => Err(1),
    };
    if let Ok(v) = nz_res {
        sum = sum.wrapping_add(v); // +18 -> 60
    }

    // 2. Deterministic RAII Drop order
    sum = sum.wrapping_add(run_drops()); // +3241 -> 3301

    // 3. Overflow semantics & 64-bit math
    let w = black_box(u32::MAX).wrapping_add(black_box(5)); // 4
    let s = black_box(u32::MAX).saturating_add(black_box(5)); // u32::MAX
    let c_none = black_box(u32::MAX).checked_add(1).is_none() as u32; // 1
    let (ov_val, ov_flag) = black_box(100u8).overflowing_add(black_box(200u8)); // 44, true
    sum = sum.wrapping_add(w); // +4 -> 3305
    sum = sum.wrapping_add((s == u32::MAX) as u32 + c_none + ov_val as u32 + ov_flag as u32);
    // +(1 + 1 + 44 + 1 = 47) -> 3352

    let x64 = black_box(0x0001_0000_0003_u64);
    let y64 = (x64 * black_box(7u64)) / black_box(3u64); // 0x0002_5555_0007 (hi=2, lo=0x5555_0007)
    let rem64 = black_box(100_000_000_007_u64) % black_box(97u64);
    sum = sum.wrapping_add(((y64 >> 32) as u32).wrapping_add(rem64 as u32));

    // 4. IEEE-754 f32 edge cases
    let pzero = black_box(0.0f32);
    let nzero = black_box(-0.0f32);
    let nan = black_box(f32::NAN);
    let pinf = black_box(f32::INFINITY);
    let ninf = black_box(f32::NEG_INFINITY);

    let fp_bits = ((pzero == nzero) as u32)
        | (((nan != nan) as u32) << 1)
        | (((!(nan < black_box(1.0f32))) as u32) << 2)
        | (((!(nan > black_box(-1.0f32))) as u32) << 3)
        | (((pinf > black_box(1.0e30f32)) as u32) << 4)
        | (((ninf < black_box(-1.0e30f32)) as u32) << 5);
    sum = sum.wrapping_add(fp_bits); // +63 -> ...

    let trunc_s = black_box(-7.9f32) as i32; // -7
    let trunc_u = black_box(42.9f32) as u32; // 42
    let bits_rt = f32::from_bits(black_box(3.5f32).to_bits()).to_bits();
    sum = sum.wrapping_add(((trunc_s + trunc_u as i32) as u32).wrapping_add(bits_rt & 0xFF));

    // 5. Volatile MMIO ordering
    unsafe {
        let ptr = &raw mut VOLATILE_SLOT;
        let v0 = read_volatile(ptr); // 0x10 (16)
        write_volatile(ptr, v0.wrapping_add(16)); // 32
        let v1 = read_volatile(ptr); // 32
        write_volatile(ptr, v1.wrapping_add(5)); // 37
        sum = sum.wrapping_add(read_volatile(ptr)); // +37
    }

    // 6. Indirect call via fn pointer & &dyn Trait
    let fp: fn(u32) -> u32 = black_box(fn_ptr_double);
    let aff = Affine { mul: 3, add: 7 };
    let dyn_obj: &dyn Compute = black_box(&aff);
    sum = sum.wrapping_add(fp(black_box(11))).wrapping_add(dyn_obj.apply(black_box(5))); // +23 + 22 = +45

    black_box(sum)
}
