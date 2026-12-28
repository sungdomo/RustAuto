// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -S %s -o - | %FileCheck %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -S %s -o - | %FileCheck %s
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -fsyntax-only -DTEST_BAD_ALIGN %s 2>&1 | %FileCheck %s --check-prefix=ERR-ALIGN

#if defined(TEST_BAD_ALIGN)
// ERR-ALIGN: error: requested alignment '6' in '#pragma align' is not a power of two
#pragma align 6
int bad_aligned = 1;
#else

/* --- TASKING #pragma align <N> and #pragma align restore --- */
#pragma align 16
int aligned_outer = 1;
#pragma align 64
int aligned_inner = 2;
#pragma align restore
int aligned_restored = 3;
#pragma align restore
int aligned_default = 4;

/* --- TASKING #pragma noclear, #pragma endnoclear, #pragma clear --- */
#pragma noclear
int noclear_buf[4];
int init_in_noclear = 42;
#pragma endnoclear
int normal_bss_after_end;

#pragma noclear
int noclear_buf2[2];
#pragma clear
int normal_bss_after_clear;

// CHECK: .data
// CHECK: .p2align 4
// CHECK: aligned_outer:
// CHECK: .p2align 6
// CHECK: aligned_inner:
// CHECK: .p2align 4
// CHECK: aligned_restored:
// CHECK: .p2align 2
// CHECK: aligned_default:
// CHECK: init_in_noclear:
// CHECK: .section .noinit,"aw",@nobits
// CHECK: noclear_buf:
// CHECK: .bss
// CHECK: normal_bss_after_end:
// CHECK: .section .noinit,"aw",@nobits
// CHECK: noclear_buf2:
// CHECK: .bss
// CHECK: normal_bss_after_clear:

#endif
