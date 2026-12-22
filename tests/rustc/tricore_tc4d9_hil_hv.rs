#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::panic::PanicInfo;
use core::ptr::{read_volatile, write_volatile};
use rustauto_tricore as tc;

// 256-byte aligned TC1.8 hypervisor trap vector table placed in PSPR0 via ram-hil.x.
// HVTCN=0 (offset 0x00) is HVCALL; entries 1..7 halt safely for diagnostics.
global_asm!(
    r#"
    .section .text.hv_trap_table,"ax",@progbits
    .globl __HV_TRAP_TABLE
    .p2align 8
__HV_TRAP_TABLE:
    .p2align 5
    svlcx
    mov d4, d15
    call rust_hv_trap_handler
    rslcx
    rfh
    .p2align 5
    debug
    j .
    .p2align 5
    debug
    j .
    .p2align 5
    debug
    j .
    .p2align 5
    debug
    j .
    .p2align 5
    debug
    j .
    .p2align 5
    debug
    j .
    .p2align 5
    debug
    j .
    .text
    .globl launch_vm1_trampoline
    .p2align 2
launch_vm1_trampoline:
    /* d4 = vm1_pcxi, d5 = vm1_entry */
    /* Clear PSW.CDC so RFH does not raise a NEST trap (IO=10b supervisor, IS=1). */
    mov d1, 0x0B80
    mtcr 0xFE04, d1
    isync
    mtcr 0xFE00, d4        /* PCXI = VM1 initial upper-context CSA (UL=1) */
    mov d2, 1
    mtcr 0xB008, d2        /* VCON2 = (L2_PRS=0, VMN=1) */
    mov.a a11, d5          /* A11 = VM1 entry PC */
    isync
    rfh
"#
);

unsafe extern "C" {
    static __HV_TRAP_TABLE: u8;
    fn launch_vm1_trampoline(vm1_pcxi: u32, vm1_entry: u32) -> !;
    fn _halt() -> !;
}

const MAILBOX_ADDR: usize = 0x7003_0000;

#[repr(C, align(64))]
struct Csa([u32; 16]);

#[repr(C, align(64))]
struct CsaPool([Csa; 16]);

#[repr(C, align(8))]
struct Stack2K([u8; 2048]);

static mut VM1_CSA_POOL: CsaPool = CsaPool([const { Csa([0; 16]) }; 16]);
static mut VM1_INIT_CSA: Csa = Csa([0; 16]);
static mut VM1_STACK: Stack2K = Stack2K([0; 2048]);
static mut HV_STACK: Stack2K = Stack2K([0; 2048]);

static mut GUEST_REQ: u32 = 0;
static mut GUEST_POST: u32 = 0;
static mut GUEST_RESUMED: u32 = 0;
static mut HV_REPLY: u32 = 0;
static mut HV_CALL_COUNT: u32 = 0;
static mut HV_FIRST_TIN: u32 = 0;
static mut HV_LAST_TIN: u32 = 0;
static mut HV_VCON1_SEEN: u32 = 0xFFFF_FFFF;
static mut SAVED_VCON0_ORIG: u32 = 0;
static mut SAVED_VCON0_AFTER: u32 = 0;
static mut SAVED_BHV_AFTER: u32 = 0;
static mut SAVED_DPR0: u64 = 0;
static mut SAVED_CPR0: u64 = 0;

#[repr(C)]
struct HvResult {
    magic: u32,
    done: u32,
    vcon0_orig: u32,
    vcon0_after: u32,
    vcon1_in_hv: u32,
    bhv_after: u32,
    dpr0_lo: u32,
    dpr0_hi: u32,
    cpr0_lo: u32,
    cpr0_hi: u32,
    hv_call_count: u32,
    first_tin: u32,
    last_tin: u32,
    hv_reply: u32,
    guest_resumed: u32,
    guest_post: u32,
}

#[inline(always)]
fn encode_csa(addr: u32) -> u32 {
    ((addr >> 28) << 16) | ((addr >> 6) & 0xFFFF)
}

#[inline(never)]
unsafe fn write_mailbox_and_halt() -> ! {
    unsafe {
        let dpr0 = read_volatile(core::ptr::addr_of!(SAVED_DPR0));
        let cpr0 = read_volatile(core::ptr::addr_of!(SAVED_CPR0));
        let out = MAILBOX_ADDR as *mut HvResult;
        write_volatile(
            out,
            HvResult {
                magic: 0x4856_3138, // "HV18"
                done: 0xCAFE_BABE,
                vcon0_orig: read_volatile(core::ptr::addr_of!(SAVED_VCON0_ORIG)),
                vcon0_after: read_volatile(core::ptr::addr_of!(SAVED_VCON0_AFTER)),
                vcon1_in_hv: read_volatile(core::ptr::addr_of!(HV_VCON1_SEEN)),
                bhv_after: read_volatile(core::ptr::addr_of!(SAVED_BHV_AFTER)),
                dpr0_lo: dpr0 as u32,
                dpr0_hi: (dpr0 >> 32) as u32,
                cpr0_lo: cpr0 as u32,
                cpr0_hi: (cpr0 >> 32) as u32,
                hv_call_count: read_volatile(core::ptr::addr_of!(HV_CALL_COUNT)),
                first_tin: read_volatile(core::ptr::addr_of!(HV_FIRST_TIN)),
                last_tin: read_volatile(core::ptr::addr_of!(HV_LAST_TIN)),
                hv_reply: read_volatile(core::ptr::addr_of!(HV_REPLY)),
                guest_resumed: read_volatile(core::ptr::addr_of!(GUEST_RESUMED)),
                guest_post: read_volatile(core::ptr::addr_of!(GUEST_POST)),
            },
        );
        tc::dsync();
        _halt();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_hv_trap_handler(tin: u32) {
    unsafe {
        let vcon1 = tc::mfcr::<{ tc::csfr::VCON1 }>();
        write_volatile(core::ptr::addr_of_mut!(HV_VCON1_SEEN), vcon1);
        let cnt = read_volatile(core::ptr::addr_of!(HV_CALL_COUNT)).wrapping_add(1);
        write_volatile(core::ptr::addr_of_mut!(HV_CALL_COUNT), cnt);
        write_volatile(core::ptr::addr_of_mut!(HV_LAST_TIN), tin);

        if tin == 7 {
            write_volatile(core::ptr::addr_of_mut!(HV_FIRST_TIN), tin);
            let req = read_volatile(core::ptr::addr_of!(GUEST_REQ));
            write_volatile(core::ptr::addr_of_mut!(HV_REPLY), req.wrapping_add(0x1000));
            tc::dsync();
            return;
        }

        if tin == 42 {
            write_mailbox_and_halt();
        }

        tc::debug();
        loop {}
    }
}

#[inline(never)]
extern "C" fn vm1_guest_entry() -> ! {
    unsafe {
        write_volatile(core::ptr::addr_of_mut!(GUEST_REQ), 0x1337);
        tc::dsync();
        asm!("hvcall 7", options(nostack));

        // Resumed in VM1 (HRA) after hypervisor RFH.
        let reply = read_volatile(core::ptr::addr_of!(HV_REPLY));
        write_volatile(core::ptr::addr_of_mut!(GUEST_POST), reply ^ 0x5A5A);
        write_volatile(core::ptr::addr_of_mut!(GUEST_RESUMED), 1);
        tc::dsync();
        asm!("hvcall 42", options(nostack));
    }
    tc::debug();
    loop {}
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() {
    tc::lsync();

    unsafe {
        let vcon0_orig = tc::mfcr::<{ tc::csfr::VCON0 }>();
        write_volatile(core::ptr::addr_of_mut!(SAVED_VCON0_ORIG), vcon0_orig);

        // Enable TC1.8 virtualization (write-once until reset).
        tc::mtcr::<{ tc::csfr::VCON0 }>(1);
        tc::isync();
        let vcon0_after = tc::mfcr::<{ tc::csfr::VCON0 }>();
        write_volatile(core::ptr::addr_of_mut!(SAVED_VCON0_AFTER), vcon0_after);

        // If VCON0.EN did not latch, report state without executing RFH/HVCALL.
        if (vcon0_after & 1) == 0 {
            write_mailbox_and_halt();
        }

        // Configure Level 2 MPU (PRS 0) via native TC1.8 64-bit mtdcr/mfdcr.
        let dpr0_val: u64 = (0x7003_8000u64 << 32) | 0x7003_0000u64; // upper DSPR0
        let cpr0_val: u64 = (0x7011_0000u64 << 32) | 0x7010_0000u64; // PSPR0
        tc::mtdcr::<0xC000>(dpr0_val);
        tc::mtdcr::<0xD000>(cpr0_val);
        tc::isync();
        write_volatile(core::ptr::addr_of_mut!(SAVED_DPR0), tc::mfdcr::<0xC000>());
        write_volatile(core::ptr::addr_of_mut!(SAVED_CPR0), tc::mfdcr::<0xD000>());

        tc::mtcr::<0xE000>(1); // CPXE_0 = region 0 execute
        tc::mtcr::<0xE010>(1); // DPRE_0 = region 0 read
        tc::mtcr::<0xE020>(1); // DPWE_0 = region 0 write
        tc::isync();

        // Install 256B-aligned Hypervisor Trap Vector Table (BHV) and HV ISP.
        let bhv_addr = core::ptr::addr_of!(__HV_TRAP_TABLE) as u32;
        tc::mtcr::<{ tc::csfr::BHV }>(bhv_addr);
        tc::isync();
        let bhv_after = tc::mfcr::<{ tc::csfr::BHV }>();
        write_volatile(core::ptr::addr_of_mut!(SAVED_BHV_AFTER), bhv_after);

        if bhv_after != bhv_addr {
            write_mailbox_and_halt();
        }

        let hv_isp = (core::ptr::addr_of!(HV_STACK) as u32) + 2048;
        tc::mtcr::<{ tc::csfr::ISP }>(hv_isp);

        // Build HRA (VM1) CSA free list and program HRA CSFRs via const[1:0] == 01b.
        let pool_ptr = core::ptr::addr_of_mut!(VM1_CSA_POOL) as *mut Csa;
        for i in 0..15 {
            let next_addr = pool_ptr.add(i + 1) as u32;
            write_volatile(&mut (*pool_ptr.add(i)).0[0], encode_csa(next_addr));
        }
        write_volatile(&mut (*pool_ptr.add(15)).0[0], 0);
        let hra_fcx = encode_csa(pool_ptr as u32);
        let hra_lcx = encode_csa(pool_ptr.add(14) as u32);
        tc::mtcr::<0xFE39>(hra_fcx); // HRA_FCX
        tc::mtcr::<0xFE3D>(hra_lcx); // HRA_LCX
        tc::mtcr::<0xFE15>(0);       // HRA_CORECON (L1 MPU off; L2 MPU active)
        tc::isync();

        // Prepare initial VM1 upper-context CSA (UL=1 in PCXI[20]).
        let init_csa = core::ptr::addr_of_mut!(VM1_INIT_CSA);
        let vm1_sp = (core::ptr::addr_of!(VM1_STACK) as u32) + 2048;
        write_volatile(&mut (*init_csa).0[0], 0);           // PCXI
        write_volatile(&mut (*init_csa).0[1], 0x0000_0B80); // PSW: IO=10b (Sup), IS=1, CDC=0
        write_volatile(&mut (*init_csa).0[2], vm1_sp);      // A10 (SP)
        write_volatile(&mut (*init_csa).0[3], 0);           // A11 (RA)
        tc::dsync();

        let vm1_pcxi = encode_csa(init_csa as u32) | (1 << 20);
        let vm1_entry = vm1_guest_entry as *const () as usize as u32;
        launch_vm1_trampoline(vm1_pcxi, vm1_entry);
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    tc::debug();
    loop {}
}
