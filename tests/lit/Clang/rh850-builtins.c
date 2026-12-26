// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c11 -O2 -ffreestanding -S %s -o - | %FileCheck %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c11 -O2 -ffreestanding -DUSE_HEADERS -I %repo/runtime/c/include -S %s -o - | %FileCheck %s
// RUN: %not %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c11 -ffreestanding -DTEST_BAD_IMM -fsyntax-only %s 2>&1 | %FileCheck %s --check-prefix=ERR

#ifdef USE_HEADERS
#include "rustauto_ccrh.h"
#endif

#ifndef TEST_BAD_IMM

// CHECK-LABEL: test_ccrh_direct:
// CHECK: set1 2, 0[r6]
// CHECK: clr1 4, 0[r6]
// CHECK: not1 6, 0[r6]
// CHECK: tst1 7, 0[r6]
// CHECK: setf nz,
// CHECK: caxi [r6],
// CHECK: ldl.w [r6],
// CHECK: stc.w {{r[0-9]+}}, [r6]
unsigned int test_ccrh_direct(volatile unsigned int *p, unsigned int cmp,
                              unsigned int val) {
  __set1((volatile unsigned char *)p, 2);
  __clr1((volatile unsigned char *)p, 4);
  __not1((volatile unsigned char *)p, 6);
  unsigned int t = __tst1((volatile unsigned char *)p, 7);
  unsigned int old = __caxi(p, cmp, val);
  unsigned int lv = __ldlw(p);
  unsigned int sv = __stcw(p, lv);
  return t + old + sv;
}

// CHECK-LABEL: test_builtin_prefix:
// CHECK: stsr 5, {{r[0-9]+}}, 0
// CHECK: ldsr {{r[0-9]+}}, 5, 0
// CHECK: di
// CHECK: ei
// CHECK: synci
// CHECK: syncm
// CHECK: syncp
// CHECK: synce
// CHECK: cll
// CHECK: nop
// CHECK: halt
// CHECK: snooze
unsigned int test_builtin_prefix(unsigned int v) {
  unsigned int psw = __builtin_rh850_stsr(5, 0);
  __builtin_rh850_ldsr(v, 5, 0);
  __builtin_rh850_di();
  __builtin_rh850_ei();
  __builtin_rh850_synci();
  __builtin_rh850_syncm();
  __builtin_rh850_syncp();
  __builtin_rh850_synce();
  __builtin_rh850_cll();
  __builtin_rh850_nop();
  __builtin_rh850_halt();
  __builtin_rh850_snooze();
  return psw;
}

// CHECK-LABEL: test_ccrh_sys_and_pure:
// CHECK: stsr 5, {{r[0-9]+}}, 0
// CHECK: ldsr {{r[0-9]+}}, 5, 0
// CHECK: stsr 6, {{r[0-9]+}}, 1
// CHECK: ldsr {{r[0-9]+}}, 6, 1
// CHECK: di
// CHECK: ei
// CHECK: bsw
// CHECK: bsh
// CHECK: hsw
// CHECK: hsh
// CHECK: sch0r
// CHECK: sch1r
// CHECK: sch0l
// CHECK: sch1l
// CHECK: satadd
// CHECK: satsub
int test_ccrh_sys_and_pure(int a, int b) {
  unsigned int r = __stsr(5);
  __ldsr(5, r);
  r += __stsr_rh(6, 1);
  __ldsr_rh(6, 1, r);
  __DI();
  __EI();
  r = __bsw(r);
  r = __bsh(r);
  r = __hsw(r);
  r = __hsh(r);
  r = __sch0r(r);
  r = __sch1r(r);
  r = __sch0l(r);
  r = __sch1l(r);
  int s = __satadd((int)r, b);
  return __satsub(s, a);
}

#else

void test_bad_imms(volatile unsigned char *p, int dyn) {
  // ERR: error: argument value 8 is outside the valid range [0, 7]
  __builtin_rh850_set1(p, 8);
  // ERR: error: argument to '__builtin_rh850_clr1' must be a constant integer
  __builtin_rh850_clr1(p, dyn);
  // ERR: error: argument value 32 is outside the valid range [0, 31]
  (void)__builtin_rh850_stsr(32, 0);
  // ERR: error: argument value 32 is outside the valid range [0, 31]
  __builtin_rh850_ldsr(0, 5, 32);
}

#endif
