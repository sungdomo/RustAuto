#![no_std]
#![no_main]

use core::arch::global_asm;
use core::panic::PanicInfo;
use core::ptr::{read_volatile, write_volatile};
use rustauto_rh850 as rh;

// Override weak _hvtrap_handler from start_ram.s (EBASE + 0x020).
// Saves caller-clobbered registers, passes EIIC (vector5) in r6 to Rust,
// then returns to Guest/Host mode via `eiret`.
global_asm!(
    r#"
    .section .text.hv_trap_table,"ax",@progbits
    .globl _hvtrap_handler
    .p2align 2
_hvtrap_handler:
    pushsp r1-r2
    pushsp r6-r19
    pushsp r30-r31
    stsr 13, r6, 0		/* HMEIIC holds hvtrap vector5 */
    jarl rust_hvtrap_handler, r31
    popsp r30-r31
    popsp r6-r19
    popsp r1-r2
    eiret

    .text
    .globl enter_guest_trampoline
    .p2align 2
enter_guest_trampoline:
    /* r6 = guest entry PC, r7 = guest GMPSW */
    ldsr r6, 0, 0		/* EIPC = guest entry */
    ldsr r7, 5, 9		/* GMPSW = guest PSW (CU0|ID) */
    mov 0x80000000, r8		/* EIPSWH.GM = 1 (transition to Guest mode on eiret) */
    ldsr r8, 18, 0		/* EIPSWH */
    mov 0x00000000, r8
    ldsr r8, 1, 0		/* EIPSW = host PSW on return */
    synci
    eiret
"#
);

unsafe extern "C" {
    static _reset_vector: u8;
    fn enter_guest_trampoline(guest_entry: u32, guest_psw: u32);
}

#[repr(C)]
pub struct HvMailbox {
    pub magic: u32,
    pub version: u32,
    pub hvcfg: u32,
    pub pswh_host: u32,
    pub gmpeid: u32,
    pub hvtrap_count: u32,
    pub last_vec: u32,
    pub guest_post: u32,
    pub status: u32,
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".hil_mailbox")]
pub static mut HIL_MAILBOX: HvMailbox = HvMailbox {
    magic: 0,
    version: 0,
    hvcfg: 0,
    pswh_host: 0,
    gmpeid: 0,
    hvtrap_count: 0,
    last_vec: 0,
    guest_post: 0,
    status: 0,
};

static mut HV_CALL_COUNT: u32 = 0;
static mut HV_LAST_VEC: u32 = 0;
static mut GUEST_POST: u32 = 0;

#[unsafe(no_mangle)]
pub extern "C" fn rust_hvtrap_handler(eiic: u32) {
    let vec = eiic & 0x1F;
    unsafe {
        let cnt = read_volatile(core::ptr::addr_of!(HV_CALL_COUNT)).wrapping_add(1);
        write_volatile(core::ptr::addr_of_mut!(HV_CALL_COUNT), cnt);
        write_volatile(core::ptr::addr_of_mut!(HV_LAST_VEC), vec);
        if vec == 21 {
            // Second hypercall signals end of guest test: return to host rust_main exit.
            let eipswh = rh::stsr::<{ rh::sr::EIPSWH.0 }, { rh::sr::EIPSWH.1 }>();
            rh::ldsr::<{ rh::sr::EIPSWH.0 }, { rh::sr::EIPSWH.1 }>(eipswh & !(1u32 << 31));
            rh::ldsr::<{ rh::sr::EIPC.0 }, { rh::sr::EIPC.1 }>(
                guest_exit_to_host as *const () as usize as u32,
            );
        }
    }
}

#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn guest_entry() {
    unsafe {
        rh::hvtrap::<7>();
        write_volatile(core::ptr::addr_of_mut!(GUEST_POST), 0x796D);
        rh::hvtrap::<21>();
    }
    loop {
        unsafe { rh::halt() };
    }
}

#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn guest_exit_to_host() {
    let hvcfg = unsafe { rh::stsr::<{ rh::sr::HVCFG.0 }, { rh::sr::HVCFG.1 }>() };
    let pswh = unsafe { rh::stsr::<{ rh::sr::PSWH.0 }, { rh::sr::PSWH.1 }>() };
    let gmpeid = unsafe { rh::stsr::<{ rh::sr::GMPEID.0 }, { rh::sr::GMPEID.1 }>() };
    let cnt = unsafe { read_volatile(core::ptr::addr_of!(HV_CALL_COUNT)) };
    let last_vec = unsafe { read_volatile(core::ptr::addr_of!(HV_LAST_VEC)) };
    let guest_post = unsafe { read_volatile(core::ptr::addr_of!(GUEST_POST)) };

    let ok = (hvcfg & 1) == 1
        && (pswh & (1u32 << 31)) == 0
        && gmpeid == 1
        && cnt == 2
        && last_vec == 21
        && guest_post == 0x796D;

    let mb = core::ptr::addr_of_mut!(HIL_MAILBOX);
    unsafe {
        write_volatile(core::ptr::addr_of_mut!((*mb).magic), 0x5248_4856);
        write_volatile(core::ptr::addr_of_mut!((*mb).version), 1);
        write_volatile(core::ptr::addr_of_mut!((*mb).hvcfg), hvcfg);
        write_volatile(core::ptr::addr_of_mut!((*mb).pswh_host), pswh);
        write_volatile(core::ptr::addr_of_mut!((*mb).gmpeid), gmpeid);
        write_volatile(core::ptr::addr_of_mut!((*mb).hvtrap_count), cnt);
        write_volatile(core::ptr::addr_of_mut!((*mb).last_vec), last_vec);
        write_volatile(core::ptr::addr_of_mut!((*mb).guest_post), guest_post);
        write_volatile(core::ptr::addr_of_mut!((*mb).status), if ok { 1 } else { 0xDEAD_0003 });
    }
    loop {
        unsafe { rh::halt() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    unsafe {
        // Enable G4MH virtualization mode (HVCFG.HVE = 1) right after startup.
        rh::ldsr::<{ rh::sr::HVCFG.0 }, { rh::sr::HVCFG.1 }>(1);
        rh::synci();
        // Configure guest context registers (GMEBASE = RAM vectors, GMPEID = 1).
        let ebase = core::ptr::addr_of!(_reset_vector) as usize as u32;
        rh::ldsr::<{ rh::sr::GMEBASE.0 }, { rh::sr::GMEBASE.1 }>(ebase);
        rh::ldsr::<{ rh::sr::GMPEID.0 }, { rh::sr::GMPEID.1 }>(1);
        rh::ldsr::<{ rh::sr::GMCFG.0 }, { rh::sr::GMCFG.1 }>(0);
        // Enter Guest mode with FPU enabled (CU0 = bit 16, ID = bit 5).
        enter_guest_trampoline(guest_entry as *const () as usize as u32, 0x0001_0020);
    }
    0
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        unsafe { rh::halt() };
    }
}
