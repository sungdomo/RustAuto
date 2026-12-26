// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,TC37
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc49x -ffreestanding -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,TC49

#include <stdint.h>

struct PtrWrap {
  int *p;
};

extern void helper(void);

// CHECK-LABEL: isr_handler:
// CHECK-NOT: svlcx
// CHECK-NOT: rslcx
// CHECK: rfe
__attribute__((interrupt)) void isr_handler(void) {
  volatile int x = 1;
  (void)x;
}

// CHECK-LABEL: hv_handler:
// CHECK-NOT: svlcx
// CHECK-NOT: rslcx
// TC49: rfh
// TC37: rfe
__attribute__((interrupt("hv"))) void hv_handler(void) {
  volatile int y = 2;
  (void)y;
}

// CHECK-LABEL: isr_call_handler:
// CHECK: svlcx
// CHECK: call helper
// CHECK: rslcx
// CHECK: rfe
__attribute__((interrupt)) void isr_call_handler(void) {
  helper();
}

// CHECK-LABEL: hv_call_handler:
// CHECK: svlcx
// CHECK: call helper
// CHECK: rslcx
// TC49: rfh
// TC37: rfe
__attribute__((interrupt("hv"))) void hv_call_handler(void) {
  helper();
}

// CHECK-LABEL: eabi_ptr_wrap:
// CHECK: mov.aa a2, a4
struct PtrWrap eabi_ptr_wrap(struct PtrWrap w) {
  return w;
}

// CHECK-LABEL: eabi_data_add:
// CHECK: d2
uint32_t eabi_data_add(uint32_t a, uint32_t b) {
  return a + b;
}

// CHECK-LABEL: eabi_u64_id:
uint64_t eabi_u64_id(uint64_t x) {
  return x;
}
