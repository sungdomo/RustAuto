// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,G4MH
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -ffreestanding -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,FXU

#include <stdint.h>

extern void helper_fn(void);
volatile float g_fp_out;
typedef float v4f32 __attribute__((vector_size(16)));
volatile v4f32 g_vec_a, g_vec_b, g_vec_out;

// Pure integer leaf ISRs must emit zero FPSR, FXSR, or WR save instructions.
// CHECK-LABEL: ei_handler:
// CHECK-NOT: stsr 6,
// CHECK-NOT: ldsr {{.*}}, 6,
// CHECK-NOT: stv.w
// CHECK: eiret
__attribute__((interrupt)) void ei_handler(void) {
  volatile int x = 1;
  (void)x;
}

// CHECK-LABEL: fe_handler:
// CHECK-NOT: stsr 6,
// CHECK-NOT: ldsr {{.*}}, 6,
// CHECK-NOT: stv.w
// CHECK: feret
__attribute__((interrupt("fe"))) void fe_handler(void) {
  volatile int y = 2;
  (void)y;
}

// CHECK-LABEL: ei_bank_handler:
// CHECK-NOT: stsr 6,
// CHECK-NOT: ldsr {{.*}}, 6,
// CHECK-NOT: stv.w
// CHECK: resbank
// CHECK: eiret
__attribute__((interrupt("ei-bank"))) void ei_bank_handler(void) {
  volatile int z = 3;
  (void)z;
}

// FPU leaf ISR must preserve FPSR (SR6, 0).
// CHECK-LABEL: ei_fpu_handler:
// CHECK: stsr 6, r1, 0
// CHECK: ldsr r1, 6, 0
// CHECK: eiret
__attribute__((interrupt)) void ei_fpu_handler(void) {
  float a = g_fp_out;
  g_fp_out = (a > 1.0f) ? (a + 2.0f) : (a - 1.0f);
}

// Banked EI FPU ISR must restore FPSR strictly before resbank and eiret.
// CHECK-LABEL: ei_bank_fpu_handler:
// CHECK: stsr 6, r1, 0
// CHECK: ldsr r1, 6, 0
// CHECK: resbank
// CHECK: eiret
__attribute__((interrupt("ei-bank"))) void ei_bank_fpu_handler(void) {
  g_fp_out = g_fp_out + 1.5f;
}

// Non-leaf ISR with calls must preserve FPSR (and FXSR guarded by PSW.CU1 under +simd).
// CHECK-LABEL: ei_call_handler:
// CHECK: stsr 6, r1, 0
// G4MH-NOT: stv.w
// G4MH-NOT: stsr 6, r1, 10
// FXU: stsr 5, r1, 0
// FXU: shr 17, r1
// FXU: andi 1, r1, r1
// FXU: stv.w
// FXU: stsr 6, r1, 10
// CHECK: jarl helper_fn, r31
// FXU: stsr 5, r1, 0
// FXU: shr 17, r1
// FXU: andi 1, r1, r1
// FXU: ldsr r1, 6, 10
// FXU: ldv.w
// CHECK: ldsr r1, 6, 0
// CHECK: eiret
__attribute__((interrupt)) void ei_call_handler(void) {
  helper_fn();
}

// Nested EI leaf integer ISR saves EIPC/EIPSW bracketed by ei/di without FPSR.
// CHECK-LABEL: ei_nested_leaf_handler:
// CHECK-NOT: stsr 6,
// CHECK: stsr 0, r1, 0
// CHECK: stsr 1, r1, 0
// CHECK: ei
// CHECK: di
// CHECK: ldsr r1, 1, 0
// CHECK: ldsr r1, 0, 0
// CHECK-NOT: ldsr {{.*}}, 6,
// CHECK: eiret
__attribute__((interrupt("ei-nested"))) void ei_nested_leaf_handler(void) {
  volatile int n = 4;
  (void)n;
}

// Nested EI FPU ISR saves FPSR plus EIPC/EIPSW bracketed by ei/di.
// CHECK-LABEL: ei_nested_fpu_handler:
// CHECK: stsr 6, r1, 0
// CHECK: stsr 0, r1, 0
// CHECK: stsr 1, r1, 0
// CHECK: ei
// CHECK: di
// CHECK: ldsr r1, 1, 0
// CHECK: ldsr r1, 0, 0
// CHECK: ldsr r1, 6, 0
// CHECK: eiret
__attribute__((interrupt("ei-nested"))) void ei_nested_fpu_handler(void) {
  g_fp_out = g_fp_out * 2.0f;
}

// G4MH-FXU (+simd) vector ISR spills touched WR registers and FXSR guarded by PSW.CU1.
// CHECK-LABEL: ei_fxu_handler:
// FXU: stsr 5, r1, 0
// FXU: shr 17, r1
// FXU: andi 1, r1, r1
// FXU: stv.w
// FXU: stsr 6, r1, 10
// FXU: stsr 5, r1, 0
// FXU: shr 17, r1
// FXU: andi 1, r1, r1
// FXU: ldsr r1, 6, 10
// FXU: ldv.w
// G4MH-NOT: stv.w
// G4MH-NOT: stsr 6, r1, 10
// CHECK: eiret
__attribute__((interrupt)) void ei_fxu_handler(void) {
  g_vec_out = g_vec_a + g_vec_b;
}

// CHECK-LABEL: ccrh_add:
// CHECK: add r6, r7
// CHECK: mov r7, r10
uint32_t ccrh_add(uint32_t a, uint32_t b) {
  return a + b;
}
