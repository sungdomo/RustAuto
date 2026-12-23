// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -S %s -o - | %FileCheck %s

#include <stdint.h>

// CHECK-LABEL: ei_handler:
// CHECK: eiret
__attribute__((interrupt)) void ei_handler(void) {
  volatile int x = 1;
  (void)x;
}

// CHECK-LABEL: fe_handler:
// CHECK: feret
__attribute__((interrupt("fe"))) void fe_handler(void) {
  volatile int y = 2;
  (void)y;
}

// CHECK-LABEL: ei_bank_handler:
// CHECK: eiret
__attribute__((interrupt("ei-bank"))) void ei_bank_handler(void) {
  volatile int z = 3;
  (void)z;
}

// CHECK-LABEL: ccrh_add:
// CHECK: add r6, r7
// CHECK: mov r7, r10
uint32_t ccrh_add(uint32_t a, uint32_t b) {
  return a + b;
}
