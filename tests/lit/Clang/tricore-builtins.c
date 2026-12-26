// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c11 -O2 -ffreestanding -S %s -o - | %FileCheck %s
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c11 -O2 -ffreestanding -DUSE_HEADERS -I %repo/runtime/c/include -S %s -o - | %FileCheck %s
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c11 -ffreestanding -DTEST_BAD_IMM -fsyntax-only %s 2>&1 | %FileCheck %s --check-prefix=ERR

#ifdef USE_HEADERS
#include "IfxCpu_IntrinsicsRustAuto.h"
#endif

#ifndef TEST_BAD_IMM

// CHECK-LABEL: test_hightec_prefix:
// CHECK: clo
// CHECK: cls
// CHECK: clz
// CHECK: absdif
// CHECK: abss
// CHECK: abs
// CHECK: parity
// CHECK: dextr
// CHECK: dextr
// CHECK: min
// CHECK: max
// CHECK: min.u
// CHECK: max.u
// CHECK: sat.b
// CHECK: sat.bu
// CHECK: sat.h
// CHECK: sat.hu
// CHECK: crc32
// CHECK: extr.u {{d[0-9]+}}, {{d[0-9]+}}, 4, 8
// CHECK: extr {{d[0-9]+}}, {{d[0-9]+}}, 4, 8
// CHECK: ins.t {{d[0-9]+}}, {{d[0-9]+}}, 3, {{d[0-9]+}}, 5
// CHECK: insn.t {{d[0-9]+}}, {{d[0-9]+}}, 2, {{d[0-9]+}}, 6
int test_hightec_prefix(int a, int b) {
  unsigned int r = __builtin_tricore_clo((unsigned int)a);
  r = __builtin_tricore_cls((int)r);
  r = __builtin_tricore_clz(r);
  int s = __builtin_tricore_absdif((int)r, b);
  s = __builtin_tricore_abss(s);
  s = __builtin_tricore_abs(s);
  r = __builtin_tricore_parity((unsigned int)s);
  r = __builtin_tricore_rol(r, (unsigned int)b);
  r = __builtin_tricore_ror(r, (unsigned int)a);
  s = __builtin_tricore_min((int)r, b);
  s = __builtin_tricore_max(s, a);
  r = __builtin_tricore_minu((unsigned int)s, (unsigned int)b);
  r = __builtin_tricore_maxu(r, (unsigned int)a);
  s = __builtin_tricore_satb((int)r);
  r = __builtin_tricore_satbu((unsigned int)s);
  s = __builtin_tricore_sath((int)r);
  r = __builtin_tricore_sathu((unsigned int)s);
  r = __builtin_tricore_crc32(r, (unsigned int)b);
  r = __builtin_tricore_extru(r, 4, 8);
  s = __builtin_tricore_extr((int)r, 4, 8);
  r = __builtin_tricore_ins((unsigned int)s, 3, (unsigned int)b, 5);
  r = __builtin_tricore_insn(r, 2, (unsigned int)a, 6);
  return (int)r;
}

// CHECK-LABEL: test_tasking_direct:
// CHECK: mfcr {{d[0-9]+}}, 65028
// CHECK: mtcr 65028, {{d[0-9]+}}
// CHECK: isync
// CHECK: dsync
// CHECK: lsync
// CHECK: nop
// CHECK: wait
// CHECK: debug
// CHECK: disable
// CHECK: enable
// CHECK: disable {{d[0-9]+}}
// CHECK: restore {{d[0-9]+}}
// CHECK: svlcx
// CHECK: rslcx
// CHECK: bisr 10
// CHECK: syscall 3
// CHECK: ldmst [{{a[0-9]+}}]0, {{e[0-9]+}}
// CHECK: swap.w [{{a[0-9]+}}]0, {{d[0-9]+}}
// CHECK: cmpswap.w [{{a[0-9]+}}]0, {{e[0-9]+}}
// CHECK: swapmsk.w [{{a[0-9]+}}]0, {{e[0-9]+}}
unsigned int test_tasking_direct(volatile unsigned int *p, unsigned int v,
                                 unsigned int m) {
  unsigned int psw = __mfcr(0xFE04);
  __mtcr(0xFE04, v);
  __isync();
  __dsync();
  __lsync();
  __nop();
  __wait();
  __debug();
  __disable();
  __enable();
  unsigned int s = __disable_and_save();
  __restore(s);
  __svlcx();
  __rslcx();
  __bisr(10);
  __syscall(3);
  __ldmst(p, m, v);
  unsigned int r0 = __swap(p, v);
  unsigned int r1 = __cmpAndSwap(p, v, m);
  unsigned int r2 = __swapmskw(p, v, m);
  return psw + r0 + r1 + r2;
}

#else

void test_bad_imms(unsigned int a, int dyn) {
  // ERR: error: argument value 65536 is outside the valid range [0, 65535]
  (void)__builtin_tricore_mfcr(0x10000);
  // ERR: error: argument to '__builtin_tricore_mtcr' must be a constant integer
  __builtin_tricore_mtcr(dyn, a);
  // ERR: error: argument value 256 is outside the valid range [0, 255]
  __builtin_tricore_bisr(256);
  // ERR: error: argument value 32 is outside the valid range [0, 31]
  (void)__builtin_tricore_extru(a, 32, 4);
}

#endif
