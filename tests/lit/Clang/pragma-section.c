// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -S %s -o - | %FileCheck %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -S %s -o - | %FileCheck %s
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -fsyntax-only -DTEST_BAD_KIND %s 2>&1 | %FileCheck %s --check-prefix=ERR-KIND
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -fsyntax-only -DTEST_BAD_FLAG %s 2>&1 | %FileCheck %s --check-prefix=ERR-FLAG
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -fsyntax-only -DTEST_BAD_SYNTAX %s 2>&1 | %FileCheck %s --check-prefix=ERR-SYNTAX

#if defined(TEST_BAD_KIND)
// ERR-KIND: error: unknown section kind 'bogus_kind' in '#pragma section'
#pragma section bogus_kind ".bad"
#elif defined(TEST_BAD_FLAG)
// ERR-FLAG: error: unsupported section flag 'Q' in '#pragma section'
#pragma section ".bad_flag" awQ
#elif defined(TEST_BAD_SYNTAX)
// ERR-SYNTAX: error: invalid syntax in '#pragma section'
#pragma section ".missing_flags"
#else

/* --- TASKING VX-toolset MemMap.h syntax --- */
#pragma section code ".tasking_code"
int tasking_fn(int x) { return x + 1; }
#pragma section code restore

#pragma section farrom ".tasking_ro"
const int tasking_ro = 11;
#pragma section fardata ".tasking_data"
int tasking_data = 22;
#pragma section farbss ".tasking_bss"
int tasking_bss = 0;
#pragma section restore

int default_after_tasking = 33;

/* --- HighTec AURIX GCC MemMap.h syntax --- */
#pragma section ".hightec_code" ax 4
int hightec_fn(int x) { return x + 2; }
#pragma section ".hightec_ro" a
const int hightec_ro = 44;
#pragma section ".hightec_data" aw
int hightec_data = 55;
#pragma section ".hightec_bss" awB
int hightec_bss = 0;
#pragma section

int default_after_hightec = 66;

/* --- Renesas CC-RH MemMap.h syntax --- */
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

// CHECK: .section .tasking_code,"ax",@progbits
// CHECK: tasking_fn:
// CHECK: .section .hightec_code,"ax",@progbits
// CHECK: hightec_fn:
// CHECK: .section .ccrh_code,"ax",@progbits
// CHECK: ccrh_fn:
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
// CHECK: hightec_data:
// CHECK: .section .hightec_bss,"aw",@nobits
// CHECK: hightec_bss:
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

#endif
