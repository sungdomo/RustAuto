// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,TC
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,RH
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -fsyntax-only -DTEST_BAD_KIND %s 2>&1 | %FileCheck %s --check-prefix=ERR-KIND
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -fsyntax-only -DTEST_BAD_FLAG %s 2>&1 | %FileCheck %s --check-prefix=ERR-FLAG
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -fsyntax-only -DTEST_BAD_SYNTAX %s 2>&1 | %FileCheck %s --check-prefix=ERR-SYNTAX
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -fsyntax-only -DTEST_BAD_ALIGN %s 2>&1 | %FileCheck %s --check-prefix=ERR-ALIGN

#if defined(TEST_BAD_KIND)
// ERR-KIND: error: unknown section kind 'bogus_kind' in '#pragma section'
#pragma section bogus_kind ".bad"
#elif defined(TEST_BAD_FLAG)
// ERR-FLAG: error: unsupported section flag 'Q' in '#pragma section'
#pragma section ".bad_flag" awQ
#elif defined(TEST_BAD_SYNTAX)
// ERR-SYNTAX: error: invalid syntax in '#pragma section'
#pragma section ".missing_flags"
#elif defined(TEST_BAD_ALIGN)
// ERR-ALIGN: error: requested alignment '3' in '#pragma section' is not a power of two
#pragma section ".bad_align" aw 3
#else

/* --- TASKING VX-toolset MemMap.h syntax & nested restore stack --- */
#pragma section code ".tasking_code"
int tasking_fn(int x) { return x + 1; }
#pragma section code ".tasking_inner_code"
int tasking_inner_fn(int x) { return x + 10; }
#pragma section code restore
int tasking_restored_fn(int x) { return x + 20; }
#pragma section code restore

#pragma section farrom ".tasking_ro"
const int tasking_ro = 11;
#pragma section fardata ".tasking_data"
int tasking_data = 22;
#pragma section farbss ".tasking_bss"
int tasking_bss = 0;
#pragma section restore

int default_after_tasking = 33;

/* --- HighTec AURIX GCC MemMap.h syntax (alignment, small-data, noclear) --- */
#pragma section ".hightec_code" ax 4
int hightec_fn(int x) { return x + 2; }
#pragma section ".hightec_ro" a
const int hightec_ro = 44;
#pragma section ".hightec_data" aw 16
int hightec_data = 55;
#pragma section ".hightec_bss" awB 64
int hightec_bss = 0;
#pragma section ".hightec_noclear" awc
int hightec_noclear;
#pragma section ".hightec_sdata" aws
int hightec_sdata = 7;
#pragma section ".hightec_zdata" awz
int hightec_zdata = 8;
#pragma section

int default_after_hightec = 66;

int read_hightec_small(void) { return hightec_sdata + hightec_zdata; }

/* --- Renesas CC-RH MemMap.h syntax (basic, addressing modes, prefix-only) --- */
#pragma section text .ccrh_code
int ccrh_fn(int x) { return x + 3; }
#pragma section text default

#pragma section const ".ccrh_ro"
const int ccrh_ro = 77;
#pragma section data .ccrh_data
int ccrh_data = 88;
#pragma section bss .ccrh_bss
int ccrh_bss = 0;
#pragma section default

int default_after_ccrh = 99;

#pragma section r0_disp16 .ccrh_r0_16
int ccrh_r0_16 = 101;
#pragma section r0_disp23 .ccrh_r0_23
int ccrh_r0_23 = 102;
#pragma section gp_disp16 .ccrh_gp_16
int ccrh_gp_16 = 103;
#pragma section gp_disp23 .ccrh_gp_23
int ccrh_gp_23 = 104;
#pragma section ep_disp16 .ccrh_ep_16
int ccrh_ep_16 = 105;
#pragma section ep_disp23 .ccrh_ep_23
int ccrh_ep_23 = 106;
#pragma section ep_disp32 .ccrh_ep_32
int ccrh_ep_32 = 107;
#pragma section default

int read_ccrh_gp(void) { return ccrh_gp_16 + ccrh_gp_23; }

#pragma section CCRH_MOD
int ccrh_pref_fn(int x) { return x + 4; }
const int ccrh_pref_ro = 111;
int ccrh_pref_data = 112;
int ccrh_pref_bss = 0;
#pragma section default

// CHECK: .section .tasking_code,"ax",@progbits
// CHECK: tasking_fn:
// CHECK: .section .tasking_inner_code,"ax",@progbits
// CHECK: tasking_inner_fn:
// CHECK: .section .tasking_code,"ax",@progbits
// CHECK: tasking_restored_fn:
// CHECK: .section .hightec_code,"ax",@progbits
// CHECK: .p2align 2
// CHECK: hightec_fn:
// CHECK: read_hightec_small:
// TC-DAG: ld.w {{d[0-9]+}}, [a0]hightec_sdata
// TC-NOT: hi:hightec_zdata
// RH-DAG: ld.w hightec_sdata[gp], r{{[0-9]+}}
// CHECK: .section .ccrh_code,"ax",@progbits
// CHECK: ccrh_fn:
// CHECK: read_ccrh_gp:
// RH-DAG: ld.w ccrh_gp_16[gp], r{{[0-9]+}}
// RH-DAG: ld.w ccrh_gp_23[gp], r{{[0-9]+}}
// CHECK: .section CCRH_MOD.text,"ax",@progbits
// CHECK: ccrh_pref_fn:
// CHECK: .section .tasking_ro,"a",@progbits
// CHECK: tasking_ro:
// CHECK: .section .tasking_data,"aw",@progbits
// CHECK: tasking_data:
// CHECK: .section .tasking_bss,"aw",@nobits
// CHECK: tasking_bss:
// CHECK: .data
// CHECK: default_after_tasking:
// CHECK: .section .hightec_ro,"a",@progbits
// CHECK: hightec_ro:
// CHECK: .section .hightec_data,"aw",@progbits
// CHECK: .p2align 4
// CHECK: hightec_data:
// CHECK: .section .hightec_bss,"aw",@nobits
// CHECK: .p2align 6
// CHECK: hightec_bss:
// CHECK: .section .hightec_sdata,"aw",@progbits
// CHECK: hightec_sdata:
// CHECK: .section .hightec_zdata,"aw",@progbits
// CHECK: hightec_zdata:
// CHECK: .data
// CHECK: default_after_hightec:
// CHECK: .section .ccrh_ro,"a",@progbits
// CHECK: ccrh_ro:
// CHECK: .section .ccrh_data,"aw",@progbits
// CHECK: ccrh_data:
// CHECK: .section .ccrh_bss,"aw",@nobits
// CHECK: ccrh_bss:
// CHECK: .data
// CHECK: default_after_ccrh:
// CHECK: .section .ccrh_r0_16,"aw",@progbits
// CHECK: ccrh_r0_16:
// CHECK: .section .ccrh_r0_23,"aw",@progbits
// CHECK: ccrh_r0_23:
// CHECK: .section .ccrh_gp_16,"aw",@progbits
// CHECK: ccrh_gp_16:
// CHECK: .section .ccrh_gp_23,"aw",@progbits
// CHECK: ccrh_gp_23:
// CHECK: .section .ccrh_ep_16,"aw",@progbits
// CHECK: ccrh_ep_16:
// CHECK: .section .ccrh_ep_23,"aw",@progbits
// CHECK: ccrh_ep_23:
// CHECK: .section .ccrh_ep_32,"aw",@progbits
// CHECK: ccrh_ep_32:
// CHECK: .section CCRH_MOD.const,"a",@progbits
// CHECK: ccrh_pref_ro:
// CHECK: .section CCRH_MOD.data,"aw",@progbits
// CHECK: ccrh_pref_data:
// CHECK: .section CCRH_MOD.bss,"aw",@nobits
// CHECK: ccrh_pref_bss:
// CHECK: .section .hightec_noclear,"aw",@nobits
// CHECK: hightec_noclear:

#endif
